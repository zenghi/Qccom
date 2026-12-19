//! Read-only discovery and a two-step create operation. Never switch the caller's checkout.
use super::*;

#[derive(Default)]
pub(super) struct Snapshot {
    pub rows: Vec<Row>,
    pub branches: Vec<Branch>,
}

#[derive(Default)]
pub(super) struct Row {
    pub hash: String,
    pub title: String,
    pub detail: String,
    pub subject: String,
    pub previous: String,
    pub path: Option<PathBuf>,
    pub available: bool,
    search: String,
}

impl Snapshot {
    pub fn load(root: &Path, worktrees: bool) -> Result<Self, String> {
        let mut data = if worktrees {
            Self {
                rows: trees(root)?,
                branches: git::branches(root)?,
            }
        } else {
            let output = git::git(root, &["reflog", "show", "--all", "--date=iso", "-n2000", "--format=%H%x00%gD%x00%gs%x00%s"])?;
            Self {
                rows: reflog(&output),
                ..Self::default()
            }
        };
        for r in &mut data.rows {
            r.search = format!("{} {} {} {} {}", r.hash, r.title, r.detail, r.subject, r.previous).to_lowercase();
        }
        Ok(data)
    }

    pub fn filter(&self, query: &str) -> Vec<usize> {
        let words = query.to_lowercase();
        let mut matches: Vec<_> = self
            .rows
            .iter()
            .enumerate()
            .filter(|(_, row)| words.split_whitespace().all(|w| row.search.contains(w)))
            .map(|(i, _)| i)
            .collect();
        // "checkout: moving from lost to main" points at main. For a search for
        // 'lost', show the HEAD that was checked out *before* that move first.
        if !words.trim().is_empty() {
            matches.sort_by_key(|i| self.rows[*i].previous.to_lowercase() != words.trim());
        }
        matches
    }
}

fn reflog(output: &str) -> Vec<Row> {
    let mut previous = std::collections::HashMap::new();
    let mut rows = Vec::new();
    for line in output.lines() {
        let mut fields = line.splitn(4, '\0');
        let (Some(hash), Some(selector), Some(event), Some(subject)) = (fields.next(), fields.next(), fields.next(), fields.next()) else {
            continue;
        };
        if !valid_oid(hash) {
            continue;
        }
        let mut row = Row {
            hash: hash.into(),
            title: event.into(),
            detail: selector.into(),
            subject: subject.into(),
            ..Row::default()
        };
        // The HEAD log and local/remote branch logs may be interleaved.
        let log = selector.split_once("@{").map_or(selector, |(log, _)| log);
        if matches!(log, "HEAD" | "main-worktree/HEAD") || (log.starts_with("worktrees/") && log.ends_with("/HEAD")) {
            row.previous = previous.remove(log).unwrap_or_default();
            if let Some((from, _)) = event.strip_prefix("checkout: moving from ").and_then(|s| s.split_once(" to ")) {
                previous.insert(log, from.to_owned());
            }
        }
        rows.push(row);
    }
    rows
}

fn trees(root: &Path) -> Result<Vec<Row>, String> {
    // -z preserves spaces and newlines. Older Git for Windows only knows line-delimited porcelain.
    let (out, sep, end) = match git::git(root, &["worktree", "list", "--porcelain", "-z"]) {
        Ok(s) => (s, '\0', "\0\0"),
        Err(_) => (git::git(root, &["worktree", "list", "--porcelain"])?.replace("\r\n", "\n"), '\n', "\n\n"),
    };
    let current = root.canonicalize().ok();
    let mut rows = Vec::new();
    for record in out.split(end) {
        let mut fields = record.split(sep);
        let Some(dir) = fields.next().and_then(|v| v.strip_prefix("worktree ")) else { continue };
        let path = PathBuf::from(dir);
        let mut row = Row {
            title: t("分离头指针"),
            detail: dir.into(),
            ..Row::default()
        };
        let mut locked = false;
        let mut stale = false;
        let mut bare = false;
        for field in fields {
            if let Some(hash) = field.strip_prefix("HEAD ") {
                row.hash = hash.into();
            } else if let Some(branch) = field.strip_prefix("branch refs/heads/") {
                row.title = branch.into();
            }
            locked |= field.starts_with("locked");
            stale |= field.starts_with("prunable");
            bare |= field == "bare";
        }
        let real = path.canonicalize().ok();
        row.available = !bare && !stale && real.is_some() && real != current && path.is_absolute() && !dir.contains('\u{fffd}');
        if bare {
            row.title = t("裸仓库");
        } else if stale || real.is_none() {
            row.title.push_str(&format!(" · {}", t("目录不可用")));
        } else if real == current {
            row.title.push_str(&format!(" · {}", t("当前工作树")));
        }
        if locked {
            row.title.push_str(&format!(" · {}", t("已锁定")));
        }
        row.path = Some(path);
        rows.push(row);
    }
    Ok(rows)
}

pub(super) fn verify_tree(root: &Path, path: PathBuf) -> Result<PathBuf, String> {
    let canonical = |p: &Path| p.canonicalize().map_err(|e| e.to_string());
    // A missing worktree's directory might have been recycled for a different repository.
    let common = |p: &Path| {
        let dir = git::git(p, &["rev-parse", "--git-common-dir"])?;
        canonical(&p.join(dir.trim_end_matches(['\r', '\n'])))
    };
    if !trees(root)?.iter().any(|r| r.available && r.path.as_ref() == Some(&path)) || canonical(&git::find_root(&path)?)? != canonical(&path)? || common(root)? != common(&path)? {
        return Err(t("工作树已变化，请刷新后重试。"));
    }
    Ok(path)
}

fn valid_oid(hash: &str) -> bool {
    matches!(hash.len(), 40 | 64) && hash.bytes().all(|b| b.is_ascii_hexdigit())
}

#[derive(Clone)]
pub(super) struct Draft {
    pub source: String,
    pub branch: String,
    pub destination: Option<String>,
}

pub(super) struct Plan {
    pub draft: Draft,
    pub hash: String,
    pub subject: String,
}

fn check_destination(root: &Path, destination: &str) -> Result<(), String> {
    let path = Path::new(destination);
    if !path.is_absolute() || path.file_name().is_none() || path.symlink_metadata().is_ok() {
        return Err(t("请填写尚不存在的新目录的绝对路径。"));
    }
    let parent = path.parent().ok_or_else(|| t("请选择已存在的上级目录。"))?;
    if !parent.is_dir() {
        return Err(t("请选择已存在的上级目录。"));
    }
    if parent.canonicalize().map_err(|e| e.to_string())?.starts_with(root.canonicalize().map_err(|e| e.to_string())?) {
        return Err(t("请在当前工程目录之外创建工作树。"));
    }
    Ok(())
}

impl Draft {
    pub fn preview(self, root: &Path) -> Result<Plan, String> {
        if let Some(path) = &self.destination {
            check_destination(root, path)?;
        }
        let name = self.branch.as_str();
        if !name.is_empty() || self.destination.is_none() {
            if name.starts_with('-') || name.is_empty() || git::git(root, &["check-ref-format", "--branch", name])?.trim_end() != name {
                return Err(t("请输入有效的新分支名。"));
            }
            if git::git(root, &["show-ref", "--verify", "--quiet", &format!("refs/heads/{name}")]).is_ok() {
                return Err(t("同名分支已存在"));
            }
        }
        let source = self.source.trim();
        if source.is_empty() || source.starts_with('-') || source.contains([':', '\r', '\n', '\0']) || (self.destination.is_none() && !valid_oid(source)) {
            return Err(t("请选择分支或输入提交哈希。"));
        }
        let hash = git::git(root, &["rev-parse", "--verify", &format!("{source}^{{commit}}")])?.trim().to_owned();
        if !valid_oid(&hash) {
            return Err(t("请选择分支或输入提交哈希。"));
        }
        let subject = git::git(root, &["show", "-s", "--format=%s", "--no-show-signature", &hash, "--"])?;
        Ok(Plan {
            draft: self,
            hash,
            subject: subject.trim_end().into(),
        })
    }
}

impl Plan {
    pub fn apply(self, root: &Path) -> Result<String, String> {
        // Pin the exact object shown in the preview, even if the source ref moved.
        let commit = format!("{}^{{commit}}", self.hash);
        let name = self.draft.branch.as_str();
        if let Some(path) = &self.draft.destination {
            check_destination(root, path)?;
            // Reserve the new directory atomically. Never delete it recursively on errors.
            std::fs::create_dir(path).map_err(|e| e.to_string())?;
            let mut args = vec!["worktree", "add"];
            if name.is_empty() {
                args.push("--detach");
            } else {
                args.extend(["-b", name]);
            }
            args.extend(["--", path, &commit]);
            if let Err(e) = git::git(root, &args) {
                let _ = std::fs::remove_dir(path); // Only succeeds if still empty.
                return Err(e);
            }
            Ok(tf("已创建工作树 {}，当前工程未切换。", &[path]))
        } else {
            git::git(root, &["branch", "--no-track", "--", name, &commit])?;
            Ok(tf("已恢复到新分支 {}，当前工程未切换。", &[&name]))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn repo() -> (tempfile::TempDir, PathBuf) {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("repo");
        std::fs::create_dir(&root).unwrap();
        for args in [
            &["init", "-q"][..],
            &["symbolic-ref", "HEAD", "refs/heads/main"],
            &["config", "user.name", "Test"],
            &["config", "user.email", "test@example.org"],
            &["config", "commit.gpgSign", "false"],
            &["commit", "-q", "--allow-empty", "-m", "initial"],
        ] {
            git::git(&root, args).unwrap();
        }
        (tmp, root)
    }

    fn oid(dir: &Path, name: &str) -> String {
        git::git(dir, &["rev-parse", name]).unwrap().trim().to_owned()
    }

    #[test]
    fn previous_branch_is_inferred_within_each_worktrees_head_log() {
        let hash = "a".repeat(40);
        let lines = [
            ("HEAD", "checkout: moving from lost to main"),
            ("worktrees/sensor/HEAD", "checkout: moving from ble to main"),
            ("worktrees/wifi/HEAD", "checkout: moving from network to main"),
            ("main-worktree/HEAD", "checkout: moving from fw to main"),
            ("refs/heads/main", "commit: ignored"),
            ("worktrees/sensor/HEAD", "commit: use low power mode"),
            ("HEAD", "commit: serial init"),
            ("worktrees/wifi/HEAD", "commit: faster reconnect"),
            ("main-worktree/HEAD", "commit: firmware"),
            ("HEAD", "commit: earlier"),
        ]
        .map(|(log, event)| format!("{hash}\0{log}@{{time}}\0{event}\0subject"));
        let rows = reflog(&lines.join("\n"));
        assert_eq!(rows.iter().map(|r| r.previous.as_str()).collect::<Vec<_>>(), ["", "", "", "", "", "ble", "lost", "network", "fw", ""]);
    }

    #[test]
    fn finds_deleted_branch_tip_and_recovers_without_switching() {
        let (_tmp, repo) = repo();
        git::git(&repo, &["checkout", "-qb", "lost"]).unwrap();
        git::git(&repo, &["commit", "--allow-empty", "-qm", "lost work"]).unwrap();
        let lost = oid(&repo, "HEAD");
        git::git(&repo, &["checkout", "-q", "main"]).unwrap();
        git::git(&repo, &["branch", "-D", "lost"]).unwrap();
        std::fs::write(repo.join("untracked"), "keep").unwrap();
        let data = Snapshot::load(&repo, false).unwrap();
        let row = &data.rows[data.filter("LOST")[0]];
        assert_eq!(row.previous, "lost");
        assert_eq!(row.hash, lost);
        let draft = Draft {
            source: row.hash.clone(),
            branch: "recover/lost".into(),
            destination: None,
        };
        let plan = draft.clone().preview(&repo).unwrap();
        assert_eq!(plan.subject, "lost work");
        let duplicate = draft.clone().preview(&repo).unwrap();
        plan.apply(&repo).unwrap();
        assert_eq!(oid(&repo, "recover/lost"), lost);
        assert!(duplicate.apply(&repo).is_err());
        assert!(draft.preview(&repo).is_err());
        assert_eq!(oid(&repo, "HEAD"), oid(&repo, "main"));
        assert_eq!(std::fs::read_to_string(repo.join("untracked")).unwrap(), "keep");
    }

    #[test]
    fn linked_trees_pin_preview_and_revalidate_paths() {
        let (tmp, repo) = repo();
        let target = tmp.path().join("独立 1");
        let draft = Draft {
            source: "refs/heads/main".into(),
            branch: "inspect".into(),
            destination: Some(target.display().to_string()),
        };
        let plan = draft.preview(&repo).unwrap();
        let initial = oid(&repo, "HEAD");
        git::git(&repo, &["commit", "--allow-empty", "-qm", "after preview"]).unwrap();
        plan.apply(&repo).unwrap();
        assert_eq!(oid(&target, "HEAD"), initial);
        assert_eq!(oid(&repo, "inspect"), initial);
        assert_ne!(oid(&repo, "HEAD"), initial);
        let data = Snapshot::load(&repo, true).unwrap();
        let row = &data.rows[data.filter("inspect")[0]];
        let path = verify_tree(&repo, row.path.clone().unwrap()).unwrap();
        assert_eq!(path.canonicalize().unwrap(), target.canonicalize().unwrap());
        assert!(verify_tree(&repo, repo.clone()).is_err());
        let other = tmp.path().join("detached");
        let draft = Draft {
            source: initial,
            branch: String::new(),
            destination: Some(other.display().to_string()),
        };
        draft.preview(&repo).unwrap().apply(&repo).unwrap();
        assert!(git::git(&other, &["symbolic-ref", "-q", "HEAD"]).is_err());
        // A replacement Git repository at the same path is not this linked tree.
        std::fs::rename(&target, tmp.path().join("moved")).unwrap();
        std::fs::create_dir(&target).unwrap();
        git::git(&target, &["init", "-q"]).unwrap();
        assert!(verify_tree(&repo, path).is_err());
    }

    #[test]
    fn rejects_options_and_conflicting_worktree_paths_even_after_preview() {
        let (tmp, repo) = repo();
        let target = tmp.path().join("occupied");
        let destination = Some(target.display().to_string());
        let draft = Draft {
            source: "HEAD".into(),
            branch: String::new(),
            destination,
        };
        for path in [repo.join("nested"), tmp.path().to_owned(), PathBuf::from("relative")] {
            assert!(check_destination(&repo, &path.display().to_string()).is_err());
        }
        for invalid in ["--help", "main", "@{-1}", "bad..branch"] {
            assert!(Draft {
                branch: invalid.into(),
                ..draft.clone()
            }
            .preview(&repo)
            .is_err());
        }
        assert!(Draft {
            source: "--help".into(),
            ..draft.clone()
        }
        .preview(&repo)
        .is_err());
        let plan = draft.preview(&repo).unwrap();
        std::fs::create_dir(&target).unwrap();
        assert!(plan.apply(&repo).is_err());
        assert_eq!(std::fs::read_dir(target).unwrap().count(), 0);
    }
}
