//! Backward-compatible provider.json. The active connection remains at the
//! top level. Each other service keeps its own model and opt-in DPAPI blob.
//! Session keys are never serialized and never move between API roots.
use super::*;
use std::fs;
use std::io::Write;
use std::path::Path;

#[derive(Serialize, Deserialize)]
struct Disk {
    #[serde(flatten)]
    current: Profile,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    others: Vec<Profile>,
}

impl Profile {
    fn recognized(&self) -> bool {
        let preset = self.provider();
        preset.0 == self.name && (preset.1.is_empty() || preset.1 == self.base) && self.validate_address().is_ok()
    }
    fn unlock(&self) -> Self {
        let mut p = self.clone();
        #[cfg(windows)]
        if !p.sealed.is_empty() {
            if let Ok(bytes) = mqtt_ui::dpapi(&p.sealed, false) {
                if let Ok((name, base, key)) = serde_json::from_slice::<(String, String, String)>(&bytes) {
                    if name == p.name && base == p.base {
                        p.key = key;
                    }
                }
            }
        }
        p.sealed.clear();
        p
    }
    fn for_disk(&self, remember: bool) -> Result<Self, String> {
        self.validate_address()?;
        if !self.recognized() {
            return Err(t("服务与地址不匹配").into());
        }
        let mut p = self.clone();
        p.sealed.clear();
        if remember && !p.key.is_empty() {
            #[cfg(windows)]
            {
                let bytes = serde_json::to_vec(&(&p.name, &p.base, &p.key)).map_err(|e| e.to_string())?;
                p.sealed = mqtt_ui::dpapi(&bytes, true)?;
            }
            #[cfg(not(windows))]
            return Err(t("当前平台仅支持本次会话使用密钥").into());
        }
        p.key.clear();
        Ok(p)
    }
}

#[derive(Default)]
pub(in crate::app::studio) struct Accounts {
    // Most recent first. Only the service being edited is decrypted.
    disk: Vec<Profile>,
    session: std::collections::HashMap<String, (String, String)>,
}
impl Accounts {
    fn read(path: &Path) -> Result<Vec<Profile>, String> {
        let mut rows = vec![];
        let bytes = match fs::read(path) {
            Ok(bytes) => bytes,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(rows),
            Err(e) => return Err(e.to_string()),
        };
        let d: Disk = serde_json::from_slice(&bytes).map_err(|_| t("连接配置损坏，已保留原文件"))?;
        for item in std::iter::once(d.current).chain(d.others) {
            if item.recognized() && !rows.iter().any(|p: &Profile| p.name == item.name) {
                rows.push(item);
            }
        }
        Ok(rows)
    }
    pub fn load() -> (Profile, Self) {
        let disk = Self::read(&Profile::config_path()).unwrap_or_default();
        let current = disk.first().map(Profile::unlock).unwrap_or_default();
        (current, Self { disk, ..Self::default() })
    }
    pub fn models_at<'a>(&'a self, draft: &Profile) -> impl Iterator<Item = &'a str> {
        let same_address = self.disk.iter().any(|p| p.name == draft.name && p.endpoint(false) == draft.endpoint(false));
        self.models(&draft.name).filter(move |_| same_address)
    }
    /// Listing saved IDs never calls get/unlock or needs a credential.
    pub fn models(&self, name: &str) -> impl Iterator<Item = &str> {
        let saved = self.disk.iter().find(|p| p.name == name);
        let key = self.session.get(name).map(|(_, key)| key.as_str()).unwrap_or_default();
        saved
            .into_iter()
            .flat_map(|p| [&p.model, &p.quick_model, &p.review_model].into_iter().chain(p.recent.iter().take(24)))
            .map(String::as_str)
            .filter(move |id| valid_deployment(id, key))
    }
    #[cfg(test)]
    pub fn fixture(disk: Vec<Profile>) -> Self {
        Self { disk, ..Default::default() }
    }
    pub fn has_credential(&self, name: &str) -> bool {
        self.session.contains_key(name) || self.disk.iter().any(|p| p.name == name && !p.sealed.is_empty())
    }
    pub fn reload(&mut self) -> (Profile, bool) {
        let (active, new) = Self::load();
        self.retain_unchanged(&new.disk);
        self.disk = new.disk;
        self.get(&active.name).unwrap_or((active, false))
    }
    pub fn names(&self) -> impl Iterator<Item = &str> {
        self.disk.iter().map(|p| p.name.as_str())
    }
    pub fn get(&self, name: &str) -> Option<(Profile, bool)> {
        let stored = self.disk.iter().find(|p| p.name == name)?;
        let mut p = stored.unlock();
        let remember = !p.key.is_empty();
        if let Some((base, key)) = self.session.get(name).filter(|(base, _)| *base == p.base) {
            debug_assert_eq!(base, &p.base);
            p.key = key.clone();
        }
        Some((p, remember))
    }
    pub fn save(&mut self, p: &Profile, remember: bool) -> Result<(), String> {
        self.update(&Profile::config_path(), p, remember, false)
    }
    pub fn clear(&mut self, name: &str) -> Result<(), String> {
        let Some(stored) = self.disk.iter().find(|p| p.name == name).cloned() else { return Ok(()) };
        self.update(&Profile::config_path(), &stored, false, true)
    }
    fn retain_unchanged(&mut self, rows: &[Profile]) {
        self.session.retain(|name, _| {
            let a = self.disk.iter().find(|x| &x.name == name);
            let b = rows.iter().find(|x| &x.name == name);
            serde_json::to_vec(&a).ok() == serde_json::to_vec(&b).ok()
        });
    }
    fn update(&mut self, path: &Path, p: &Profile, remember: bool, clear: bool) -> Result<(), String> {
        let parent = path.parent().ok_or("Missing configuration directory")?;
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        let lock = fs::OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(false)
            .open(path.with_extension("lock"))
            .map_err(|e| e.to_string())?;
        lock.try_lock().map_err(|_| t("其他窗口正在保存连接，请重试"))?;
        let result = self.write_locked(path, p, remember, clear);
        let _ = lock.unlock();
        result
    }
    fn write_locked(&mut self, path: &Path, p: &Profile, remember: bool, clear: bool) -> Result<(), String> {
        let mut rows = Self::read(path)?;
        let prev = self.disk.iter().find(|old| old.name == p.name);
        let new = rows.iter().find(|old| old.name == p.name);
        if serde_json::to_vec(&prev).ok() != serde_json::to_vec(&new).ok() {
            return Err(t("连接已在其他窗口更改，请重新载入").into());
        }
        if clear {
            if let Some(old) = rows.iter_mut().find(|old| old.name == p.name) {
                old.change_host();
            }
        } else {
            let mut next = p.for_disk(remember)?;
            next.model = next.model.trim().to_owned();
            next.quick_model = next.quick_model.trim().to_owned();
            next.review_model = next.review_model.trim().to_owned();
            next.recent.clear();
            if let Some(previous) = new.filter(|v| v.base == p.base) {
                for model in std::iter::once(&previous.model).chain(&previous.recent) {
                    if model != &next.model
                        && !model.trim().is_empty()
                        && !model.chars().any(char::is_control)
                        && model.chars().count() <= 256
                        && !next.recent.contains(model)
                        && (p.key.is_empty() || !model.contains(&p.key))
                    {
                        next.recent.push(model.clone());
                        if next.recent.len() == 5 {
                            break;
                        }
                    }
                }
            }
            rows.retain(|old| old.name != p.name);
            rows.insert(0, next);
        }
        let Some((current, others)) = rows.split_first() else { return Ok(()) };
        let data = Disk {
            current: current.clone(),
            others: others.to_vec(),
        };
        let bytes = serde_json::to_vec(&data).map_err(|e| e.to_string())?;
        let mut tmp = tempfile::NamedTempFile::new_in(path.parent().unwrap()).map_err(|e| e.to_string())?;
        tmp.write_all(&bytes).and_then(|_| tmp.as_file().sync_all()).map_err(|e| e.to_string())?;
        tmp.persist(path).map_err(|e| e.to_string())?;
        // A different window may have cleared a service since our last read.
        self.retain_unchanged(&rows);
        self.session.remove(&p.name);
        if !clear && !remember && !p.key.is_empty() {
            self.session.insert(p.name.clone(), (p.base.clone(), p.key.clone()));
        }
        if clear {
            // An inactive service can be cleared mid-edit. Keep the baselines for
            // other drafts so they cannot resurrect credentials cleared elsewhere.
            if let Some(changed) = rows.into_iter().find(|row| row.name == p.name) {
                if let Some(old) = self.disk.iter_mut().find(|row| row.name == p.name) {
                    *old = changed;
                }
            }
        } else {
            self.disk = rows;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn old_profile_migrates_without_mixing_session_keys_or_saved_models() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("provider.json");
        let mut one = Profile::preset(0);
        one.model = "old-model".into();
        fs::write(&path, serde_json::to_vec(&one).unwrap()).unwrap();
        let mut accounts = Accounts {
            disk: Accounts::read(&path).unwrap(),
            ..Default::default()
        };
        assert_eq!(accounts.get(&one.name).unwrap().0.model, "old-model");
        one.key = "sk-model-1-secret".into();
        accounts.update(&path, &one, false, false).unwrap();
        let mut two = Profile::preset(1);
        two.key = "sk-model-2-secret".into();
        accounts.update(&path, &two, false, false).unwrap();
        assert_eq!(accounts.get(&one.name).unwrap().0.key, one.key);
        assert_eq!(accounts.get(&two.name).unwrap().0.key, two.key);
        let serialized = fs::read_to_string(&path).unwrap();
        assert!(!serialized.contains("secret"));
        assert_eq!(serde_json::from_str::<Profile>(&serialized).unwrap().name, two.name);
        let refreshed = Accounts {
            disk: Accounts::read(&path).unwrap(),
            ..Default::default()
        };
        assert!(refreshed.get(&one.name).unwrap().0.key.is_empty());
        accounts.update(&path, &one, false, true).unwrap();
        assert!(accounts.get(&one.name).unwrap().0.key.is_empty());
        assert_eq!(accounts.get(&two.name).unwrap().0.key, two.key);
        assert_eq!(accounts.names().next(), Some(two.name.as_str()));
    }
    #[test]
    fn saved_names_are_bounded_deduplicated_and_isolated_by_api_root() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("provider.json");
        let mut a = Accounts::default();
        let mut p = Profile::custom(Wire::Chat, "https://one.example".into(), String::new(), String::new());
        for i in [0, 1, 2, 3, 4, 5, 6, 3, 3] {
            p.model = format!(" vendor/model:{i} ");
            a.update(&path, &p, false, false).unwrap();
        }
        let stored = Accounts::read(&path).unwrap().remove(0);
        assert_eq!(stored.model, "vendor/model:3");
        assert_eq!(stored.recent, ["vendor/model:6", "vendor/model:5", "vendor/model:4", "vendor/model:2", "vendor/model:1"]);
        p.base = "https://two.example".into();
        a.update(&path, &p, false, false).unwrap();
        assert!(a.get(&p.name).unwrap().0.recent.is_empty());
    }
    #[test]
    fn clearing_inactive_service_cannot_rebase_other_pending_drafts() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("provider.json");
        let mut a = Accounts::default();
        let mut one = Profile::preset(0);
        let two = Profile::preset(1);
        a.update(&path, &one, false, false).unwrap();
        a.update(&path, &two, false, false).unwrap();
        let mut b = Accounts {
            disk: Accounts::read(&path).unwrap(),
            ..Default::default()
        };
        one.model = "external-change".into();
        b.update(&path, &one, false, false).unwrap();
        a.update(&path, &two, false, true).unwrap();
        assert!(a.update(&path, &Profile::preset(0), false, false).is_err());
    }
    #[test]
    fn concurrent_profile_writes_merge_or_stop_and_never_restore_revoked_credentials() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("provider.json");
        let mut a = Accounts::default();
        let mut b = Accounts::default();
        let cloud = Profile::preset(0);
        let other = Profile::preset(2);
        a.update(&path, &cloud, false, false).unwrap();
        b.update(&path, &other, false, false).unwrap();
        assert_eq!(b.names().count(), 2);
        let mut next = cloud.clone();
        next.model = "different".into();
        a.update(&path, &next, false, false).unwrap();
        assert!(b.update(&path, &cloud, false, false).is_err());
        fs::write(&path, b"corrupt").unwrap();
        assert!(a.update(&path, &next, false, false).is_err());
        assert_eq!(fs::read(&path).unwrap(), b"corrupt");
    }
}
