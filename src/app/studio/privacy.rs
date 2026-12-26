//! Policies apply to the checkout, even when opened via a junction or symlink.
//! Older settings contain user-entered paths. Resolve those lazily, keeping the
//! original path match for disconnected drives. Never cache the active root
//! across checks: an alias may have been retargeted since the last request.
use super::*;
use std::cell::{OnceCell, RefCell};
use std::path::Path;

#[derive(Default)]
pub(super) struct ProjectPaths(RefCell<BTreeMap<PathBuf, PathBuf>>);

pub(super) struct Project<'a> {
    paths: &'a ProjectPaths,
    root: &'a Path,
    canonical: OnceCell<Option<PathBuf>>,
}

impl ProjectPaths {
    pub(super) fn project<'a>(&'a self, root: &'a Path) -> Project<'a> {
        Project {
            paths: self,
            root,
            canonical: OnceCell::new(),
        }
    }
}

impl Project<'_> {
    fn canonical(&self) -> Option<&PathBuf> {
        self.canonical.get_or_init(|| self.root.canonicalize().ok()).as_ref()
    }

    fn matches(&self, stored: &Path) -> bool {
        if stored == self.root {
            return true;
        }
        let Some(current) = self.canonical() else { return false };
        if current == stored {
            return true;
        }
        let mut paths = self.paths.0.borrow_mut();
        if let Some(resolved) = paths.get(stored) {
            return current == resolved;
        }
        let Ok(resolved) = stored.canonicalize() else { return false };
        let same = resolved == *current;
        paths.insert(stored.to_path_buf(), resolved);
        same
    }

    pub(super) fn in_list(&self, list: &[PathBuf]) -> bool {
        // Exact matches and empty lists do not touch the filesystem.
        list.iter().any(|p| p == self.root) || list.iter().any(|p| self.matches(p))
    }

    pub(super) fn set(&self, list: &mut Vec<PathBuf>, enabled: bool) {
        list.retain(|p| !self.matches(p));
        if enabled {
            list.push(self.canonical().cloned().unwrap_or_else(|| self.root.to_path_buf()));
        }
        self.paths.0.borrow_mut().clear();
    }
}

impl App {
    pub(super) fn ids_local_at(&self, root: &Path) -> bool {
        self.studio.project_paths.project(root).in_list(&self.s.ai_ids_local)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn categories_follow_aliases_and_toggle_together() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("checkout");
        std::fs::create_dir_all(root.join("src")).unwrap();
        let alias = root.join("src").join("..");
        let mut app = super::super::tests::fixture();
        app.gitv.s.root = alias.display().to_string();
        app.s.ai_code_local.push(root.clone());
        app.s.ai_ids_local.push(root.clone());
        assert!(app.draft_must_stay_local(true, false));
        assert!(!app.draft_must_stay_local(false, true));
        assert!(app.ids_local_at(&alias));
        assert!(!app.ids_local_at(dir.path()));
        app.s.ai_logs_local.push(alias.clone());
        assert!(app.restricted_at(&root, false, true));
        let p = app.studio.project_paths.project(&alias);
        p.set(&mut app.s.ai_logs_local, false);
        assert!(!app.restricted_at(&root, false, true));
        p.set(&mut app.s.ai_attachments_local, true);
        assert!(app.restricted_at(&root, false, true));
        assert!(!app.restricted_at(&root, false, false));
        app.s.local_ai_projects.extend([root.clone(), alias.clone()]);
        assert!(app.local_project());
        p.set(&mut app.s.local_ai_projects, false);
        assert!(app.s.local_ai_projects.is_empty());
    }

    #[cfg(unix)]
    #[test]
    fn saved_target_protected_after_symlink_moves() {
        use std::os::unix::fs::symlink;
        let d = tempfile::tempdir().unwrap();
        let (one, two, link) = (d.path().join("one"), d.path().join("two"), d.path().join("current"));
        std::fs::create_dir(&one).unwrap();
        std::fs::create_dir(&two).unwrap();
        symlink(&one, &link).unwrap();
        let paths = ProjectPaths::default();
        let mut rules = vec![];
        paths.project(&link).set(&mut rules, true);
        assert!(paths.project(&one).in_list(&rules));
        assert!(paths.project(&link).in_list(&rules));
        std::fs::remove_file(&link).unwrap();
        symlink(&two, &link).unwrap();
        assert!(!paths.project(&link).in_list(&rules));
        assert!(paths.project(&one).in_list(&rules));
        assert!(paths.project(&two).in_list(&[link]));
    }
}
