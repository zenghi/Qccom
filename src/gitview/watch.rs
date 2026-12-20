use super::*;
use notify::{Config, Event, EventKind, RecommendedWatcher, RecursiveMode, Watcher};
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::sync::Arc;

pub(super) const WORK: u8 = 1;
pub(super) const REFS: u8 = 2;
pub(super) const EXTRA: u8 = 4;
pub(super) const ALL: u8 = WORK | REFS | EXTRA;

const SETTLE: Duration = Duration::from_millis(230);
const MAX_WAIT: Duration = Duration::from_millis(1200);

/// Merge checkout / build bursts but keep updating even while a log or build
/// directory is being written continuously.
pub(super) struct Pending {
    pub changes: u8,
    pub due: Instant,
    deadline: Instant,
}

impl Pending {
    pub(super) fn immediate(now: Instant) -> Self {
        Self {
            changes: ALL,
            due: now,
            deadline: now,
        }
    }

    pub(super) fn queue(slot: &mut Option<Self>, now: Instant, changes: u8) -> Instant {
        let batch = slot.get_or_insert(Self {
            changes: 0,
            due: now,
            deadline: now + MAX_WAIT,
        });
        batch.changes |= changes;
        batch.due = (now + SETTLE).min(batch.deadline);
        batch.due
    }
}

// --path-format=absolute requires Git 2.31. On old Git, rev-parse may
// even succeed and echo the unknown option as part of the path.
pub(crate) fn watch_dirs(root: PathBuf) -> Option<[PathBuf; 3]> {
    let root = watch_path(&root)?;
    let paths = git::git(&root, &["rev-parse", "--git-dir", "--git-common-dir"]).ok()?;
    let mut lines = paths.lines();
    let git_dir = watch_path(&root.join(lines.next()?))?;
    let common_dir = match lines.next() {
        None | Some("--git-common-dir") => git_dir.clone(),
        Some(path) => watch_path(&root.join(path))?,
    };
    Some([root, git_dir, common_dir])
}

// rev-parse can return e.g. ../../.git for a project opened below the repo root.
// Compare notifications using the same ordinary drive/UNC paths we registered.
fn watch_path(path: &Path) -> Option<PathBuf> {
    let path = path.canonicalize().ok()?;
    #[cfg(windows)]
    if let Some(tail) = path.to_str().and_then(|s| s.strip_prefix(r"\\?\")) {
        if let Some(unc) = tail.strip_prefix(r"UNC\") {
            return Some(PathBuf::from(format!(r"\\{unc}")));
        }
        if tail.as_bytes().get(1) == Some(&b':') {
            return Some(PathBuf::from(tail));
        }
    }
    Some(path)
}

pub(super) struct RepoWatch {
    changed: Arc<AtomicU8>,
    active: Arc<AtomicBool>,
    _stop: Sender<()>,
}

impl RepoWatch {
    pub(super) fn start(root: PathBuf, ctx: egui::Context) -> Self {
        let (stop, closed) = mpsc::channel();
        let changed = Arc::new(AtomicU8::new(0));
        let active = Arc::new(AtomicBool::new(false));
        let dirty = changed.clone();
        let ready = active.clone();
        std::thread::spawn(move || {
            let Some(dirs) = watch_dirs(root) else { return };
            let watched = dirs.clone();
            let signal = dirty.clone();
            let repaint = ctx.clone();
            let health = ready.clone();
            let Ok(mut watcher) = RecommendedWatcher::new(
                move |event: notify::Result<Event>| {
                    let changes = match event {
                        Ok(event) => classify(&watched, event),
                        Err(_) => {
                            health.store(false, Ordering::Release);
                            ALL
                        }
                    };
                    if changes != 0 && signal.fetch_or(changes, Ordering::AcqRel) & changes != changes {
                        repaint.request_repaint();
                    }
                },
                Config::default(),
            ) else {
                return;
            };
            // A linked worktree keeps its index and HEAD in a separate directory.
            let mut roots: Vec<PathBuf> = Vec::new();
            for dir in [&dirs[0], &dirs[2], &dirs[1]] {
                if !roots.iter().any(|p| dir.starts_with(p)) {
                    if watcher.watch(dir, RecursiveMode::Recursive).is_err() {
                        return;
                    }
                    roots.push(dir.clone());
                }
            }
            ready.store(true, Ordering::Release);
            dirty.fetch_or(ALL, Ordering::AcqRel);
            ctx.request_repaint();
            let _ = closed.recv();
        });
        Self { changed, active, _stop: stop }
    }

    pub(super) fn take(&self) -> u8 {
        self.changed.swap(0, Ordering::AcqRel)
    }

    pub(super) fn active(&self) -> bool {
        self.active.load(Ordering::Acquire)
    }
}

fn classify(dirs: &[PathBuf; 3], event: Event) -> u8 {
    if event.need_rescan() {
        return ALL;
    }
    if matches!(event.kind, EventKind::Access(_)) {
        return 0;
    }
    if event.paths.is_empty() {
        return ALL;
    }
    event.paths.iter().fold(0, |changes, path| {
        if let Some(p) = path.strip_prefix(&dirs[1]).ok().or_else(|| path.strip_prefix(&dirs[2]).ok()) {
            let first = p.components().next().and_then(|c| c.as_os_str().to_str()).unwrap_or("");
            if first == "refs" || first == "logs" || first == "reftable" || matches!(first, "" | "HEAD" | "packed-refs" | "shallow" | "config" | "config.worktree") {
                return changes | ALL;
            }
            if matches!(first, "index" | "MERGE_HEAD" | "REBASE_HEAD" | "CHERRY_PICK_HEAD" | "rebase-merge" | "rebase-apply" | "sequencer") {
                return changes | WORK;
            }
            if first == "qccom-sizes.jsonl" {
                return changes | EXTRA;
            }
            if first == "worktrees" && (p.components().count() <= 2 || p.ends_with("HEAD")) {
                return changes | REFS;
            }
            if first == "modules" && (p.ends_with("HEAD") || p.ends_with("index")) {
                return changes | WORK | EXTRA;
            }
            return changes;
        }
        if let Ok(p) = path.strip_prefix(&dirs[0]) {
            return changes | if p == Path::new(".git") || p == Path::new(".gitmodules") { ALL } else { WORK };
        }
        changes
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn continuous_writes_preserve_all_requests_without_postponing_forever() {
        let start = Instant::now();
        let mut pending = None;
        assert_eq!(Pending::queue(&mut pending, start, REFS), start + SETTLE);
        for i in 1..=20 {
            let now = start + Duration::from_millis(100 * i);
            assert_eq!(Pending::queue(&mut pending, now, WORK), (now + SETTLE).min(start + MAX_WAIT));
        }
        assert_eq!(pending.unwrap().changes, WORK | REFS);
    }

    #[test]
    fn linked_worktree_and_nested_project_paths_match_git_notifications() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("main project");
        let linked = dir.path().join("linked project");
        let nested = root.join("sub/source");
        std::fs::create_dir_all(&nested).unwrap();
        let run = |args: &[&str]| git::git(&root, args).unwrap();
        run(&["init", "-q", "-b", "main"]);
        run(&["-c", "user.name=Test", "-c", "user.email=user@example.com", "commit", "-qm", "base", "--allow-empty"]);
        run(&["worktree", "add", "-q", "-b", "other", linked.to_str().unwrap()]);
        let [project, repo, common] = watch_dirs(nested.clone()).unwrap();
        assert_eq!(project, watch_path(&nested).unwrap());
        assert_eq!(repo, watch_path(&root.join(".git")).unwrap());
        assert_eq!(common, repo);
        let dirs = watch_dirs(linked).unwrap();
        assert_eq!(dirs[2], common);
        assert_ne!(dirs[1], common);
        let change = |base: usize, path: &str| classify(&dirs, Event::new(EventKind::Any).add_path(dirs[base].join(path)));
        assert_eq!(change(0, "driver.c"), WORK);
        assert_eq!(change(1, "HEAD"), ALL);
        assert_eq!(change(1, "index"), WORK);
        assert_eq!(change(1, "index.lock"), 0);
        assert_eq!(change(2, "objects/ab/object"), 0);
        assert_eq!(change(2, "refs/remotes/origin/test"), ALL);
        assert_eq!(change(2, "worktrees/another/HEAD"), REFS);
        assert_eq!(change(1, "qccom-sizes.jsonl"), EXTRA);
        assert_eq!(classify(&dirs, Event::new(EventKind::Any)), ALL);
    }

    #[test]
    fn pending_refresh_waits_for_latest_status_and_preserves_draft() {
        let mut view = GitView::new(GitSettings::default(), egui::Context::default());
        view.request_refresh();
        assert!(view.pending_refresh.is_none());
        let (stop, _closed) = mpsc::channel();
        view.watcher = Some(RepoWatch {
            changed: Arc::new(AtomicU8::new(0)),
            active: Arc::new(AtomicBool::new(true)),
            _stop: stop,
        });
        view.ops.msg = "local draft".into();
        view.status_gen = 5;
        view.status_loading = true;
        view.request_refresh();
        view.pending_refresh.as_mut().unwrap().due = Instant::now();
        view.tx.send((view.repo_gen, Msg::Status(4, Ok(Status::default())))).unwrap();
        view.poll();
        assert!(view.status_loading && view.pending_refresh.is_some());
        assert_eq!(view.status_gen, 5);
        view.tx.send((view.repo_gen, Msg::Status(5, Ok(Status::default())))).unwrap();
        view.poll();
        assert_eq!(view.status_gen, 6);
        assert!(view.pending_refresh.is_none() && view.events.is_empty());
        assert_eq!(view.ops.msg, "local draft");
    }

    #[test]
    fn a_failed_write_wakes_the_editor_even_after_switching_views() {
        let mut view = GitView::new(GitSettings::default(), egui::Context::default());
        view.busy = Some("pull".into());
        view.tx.send((view.repo_gen, Msg::Op("pull".into(), Err("interrupted".into())))).unwrap();
        view.poll_pending_operation();
        assert!(view.busy.is_none());
        assert!(view.events.iter().any(|event| matches!(event, GitEvt::WorkspaceChanged)));
    }

    #[test]
    fn terminal_edits_staging_and_commits_update_open_git_view() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let run = |args: &[&str]| git::git(root, args).unwrap();
        run(&["init", "-q", "-b", "main"]);
        run(&["config", "user.name", "Test"]);
        run(&["config", "user.email", "test@example.com"]);
        let path = root.join("driver.c");
        std::fs::write(&path, "int value = 0;\n").unwrap();
        run(&["add", "--", "driver.c"]);
        run(&["commit", "-qm", "initial"]);
        let mut view = GitView::new(GitSettings::default(), egui::Context::default());
        view.set_repo(Some(root.to_owned()), false);
        fn wait(view: &mut GitView, predicate: impl Fn(&GitView) -> bool) {
            let deadline = Instant::now() + Duration::from_secs(6);
            loop {
                view.poll();
                if predicate(view) {
                    break;
                }
                assert!(Instant::now() < deadline, "repository data stayed stale");
                std::thread::sleep(Duration::from_millis(20));
            }
        }
        wait(&mut view, |v| v.watcher.as_ref().is_some_and(RepoWatch::active) && v.status.is_some());
        std::fs::write(&path, "int value = 11;\n").unwrap();
        wait(&mut view, |v| v.status.as_ref().is_some_and(|s| s.files.iter().any(|f| f.path == "driver.c" && f.y == 'M')));
        view.sel = Sel::Work;
        view.open_work_diff(view.status.as_ref().unwrap().files[0].clone());
        wait(&mut view, |v| v.diff.as_ref().is_some_and(|d| d.raw.contains("+int value = 11;")));
        let scroll_id = view.diff_scroll_id;
        std::fs::write(&path, "int value = 22;\n").unwrap();
        wait(&mut view, |v| v.diff.as_ref().is_some_and(|d| d.raw.contains("+int value = 22;")));
        run(&["add", "--", "driver.c"]);
        wait(&mut view, |v| {
            v.diff.as_ref().is_some_and(|d| d.staged_hunks == 1 && d.work.as_ref().is_some_and(|f| f.x == 'M' && f.y == ' '))
        });
        assert_eq!(view.diff_scroll_id, scroll_id);
        run(&["commit", "-qm", "from terminal"]);
        wait(&mut view, |v| {
            v.diff.is_none() && v.dirty_count() == 0 && v.commits.first().is_some_and(|c| c.subject == "from terminal")
        });
        run(&["switch", "-qc", "external"]);
        wait(&mut view, |v| v.head_name() == "external");
        run(&["update-ref", "refs/remotes/origin/remote", "HEAD"]);
        wait(&mut view, |v| v.branches.iter().any(|b| b.name == "origin/remote"));
        run(&["update-ref", "-d", "refs/remotes/origin/remote"]);
        wait(&mut view, |v| !v.branches.iter().any(|b| b.name == "origin/remote"));
        assert!(!view.events.iter().any(|event| matches!(event, GitEvt::WorkspaceChanged)));
    }
}
