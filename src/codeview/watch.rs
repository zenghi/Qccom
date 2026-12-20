use super::*;
use notify::{event::ModifyKind, Config, Event, EventKind, RecommendedWatcher, RecursiveMode, Watcher};
use std::sync::{atomic::AtomicBool, Mutex};
use std::time::Duration;

const QUIET: Duration = Duration::from_millis(140);
const MAX_DELAY: Duration = Duration::from_secs(1);
const MAX_PATHS: usize = 256;

/// Keep one bounded batch, including while the editor is hidden. Never enqueue
/// an event or schedule a new repaint per object file in a large checkout.
#[derive(Default)]
struct Changes {
    paths: HashSet<PathBuf>,
    all_paths: bool,
    tree: bool,
    index: bool,
    head: bool,
    status: bool,
    search: bool,
}

impl Changes {
    fn rescan(&mut self) {
        self.all_paths = true;
        self.paths.clear();
        self.tree = true;
        self.index = true;
        self.head = true;
        self.status = true;
        self.search = true;
    }

    fn record(&mut self, root: &Path, metadata: &[PathBuf], event: &Event) -> bool {
        if event.need_rescan() {
            self.rescan();
            return true;
        }
        if matches!(event.kind, EventKind::Access(_)) {
            return false;
        }
        if event.paths.is_empty() {
            self.rescan();
            return true;
        }
        let structure = matches!(event.kind, EventKind::Any | EventKind::Create(_) | EventKind::Remove(_) | EventKind::Modify(ModifyKind::Name(_)));
        let mut changed = false;
        for path in &event.paths {
            if let Some(rel) = metadata.iter().find_map(|dir| path.strip_prefix(dir).ok()) {
                let first = rel.iter().next().and_then(|c| c.to_str()).unwrap_or("");
                // Ignore Git's lock files, object writes and diagnostic logs.
                match first {
                    "" | "HEAD" | "refs" | "packed-refs" | "reftable" => self.head = true,
                    "index" | "config" | "config.worktree" | "MERGE_HEAD" | "CHERRY_PICK_HEAD" | "rebase-merge" | "rebase-apply" => {}
                    _ => continue,
                }
                self.status = true;
                changed = true;
                continue;
            }
            let Ok(rel) = path.strip_prefix(root) else { continue };
            let ignored = rel.iter().any(|c| c.to_str().is_some_and(cindex::skip_dir));
            // Build folders stay out of the symbol index, but an expanded
            // output folder still needs to show added and removed files.
            if ignored && (!structure || rel.starts_with(".git") || rel.starts_with(".svn")) {
                continue;
            }
            if !self.all_paths {
                if self.paths.len() >= MAX_PATHS {
                    self.all_paths = true;
                    self.paths.clear();
                } else {
                    self.paths.insert(path.clone());
                }
            }
            self.tree |= structure;
            // Ctrl+P and F1 index *all* paths, including plain text, configuration
            // files and directories. Content-only changes need no path rebuild.
            if !ignored {
                self.index |= structure || Lang::from_path(rel).is_code();
                self.search = true;
                self.status = true;
            }
            changed = true;
        }
        changed
    }
}

struct Batch {
    first: Instant,
    due: Instant,
    changes: Changes,
}

impl Batch {
    fn record(slot: &mut Option<Self>, now: Instant, add: impl FnOnce(&mut Changes) -> bool) -> bool {
        let first = slot.is_none();
        let batch = slot.get_or_insert_with(|| Self {
            first: now,
            due: now,
            changes: Changes::default(),
        });
        if !add(&mut batch.changes) {
            if first {
                *slot = None;
            }
            return false;
        }
        batch.due = (now + QUIET).min(batch.first + MAX_DELAY);
        first
    }
}

pub(super) struct ProjectWatch {
    pending: Arc<Mutex<Option<Batch>>>,
    unavailable: Arc<AtomicBool>,
    fallback: Instant,
    _stop: mpsc::Sender<()>,
}

impl ProjectWatch {
    fn start(root: PathBuf, ctx: egui::Context) -> Self {
        let (stop, closed) = mpsc::channel();
        let pending = Arc::new(Mutex::new(None));
        let unavailable = Arc::new(AtomicBool::new(false));
        let queue = pending.clone();
        let initial = pending.clone();
        let failed = unavailable.clone();
        std::thread::spawn(move || {
            // The project may be a subfolder or a linked Git worktree.
            let dirs = crate::gitview::watch_dirs(root.clone()).unwrap_or_else(|| [root.clone(), root.join(".git"), root.join(".git")]);
            let watched = dirs.clone();
            let repaint = ctx.clone();
            let callback = move |event: notify::Result<Event>| {
                let wake = Batch::record(&mut queue.lock().unwrap(), Instant::now(), |changes| match event {
                    Ok(event) => changes.record(&watched[0], &watched[1..], &event),
                    Err(_) => {
                        changes.rescan();
                        true
                    }
                });
                if wake {
                    repaint.request_repaint_after(QUIET);
                }
            };
            if let Ok(mut watcher) = RecommendedWatcher::new(callback, Config::default()) {
                let mut roots: Vec<&PathBuf> = vec![];
                for dir in [&dirs[0], &dirs[2], &dirs[1]] {
                    if roots.iter().any(|seen| dir.starts_with(seen)) {
                        continue;
                    }
                    if watcher.watch(dir, RecursiveMode::Recursive).is_err() {
                        failed.store(true, Ordering::Release);
                        ctx.request_repaint();
                        break;
                    }
                    roots.push(dir);
                }
                // Close the window between first reading the tree and entering
                // the watch loop. Only visible folders will be read again.
                Batch::record(&mut initial.lock().unwrap(), Instant::now(), |changes| {
                    changes.all_paths = true;
                    changes.tree = true;
                    changes.status = true;
                    true
                });
                ctx.request_repaint_after(QUIET);
                let _ = closed.recv();
            } else {
                failed.store(true, Ordering::Release);
                ctx.request_repaint();
            }
        });
        Self {
            pending,
            unavailable,
            fallback: Instant::now(),
            _stop: stop,
        }
    }

    fn take(&mut self, ctx: &egui::Context) -> Option<Changes> {
        let now = Instant::now();
        let mut slot = self.pending.lock().unwrap();
        if self.unavailable.load(Ordering::Acquire) {
            if now >= self.fallback {
                self.fallback = now + Duration::from_secs(8);
                ctx.request_repaint_after(self.fallback - now);
                let mut changes = Changes::default();
                changes.rescan();
                *slot = None;
                return Some(changes);
            }
            ctx.request_repaint_after(self.fallback - now);
        }
        let batch = slot.as_ref()?;
        if batch.due > now {
            ctx.request_repaint_after(batch.due - now);
            return None;
        }
        slot.take().map(|batch| batch.changes)
    }
}

impl CodeView {
    pub(crate) fn request_refresh(&mut self) {
        self.refresh_requested = true;
    }

    /// Run even when the only visible consumer is the Files pane, the
    /// comparison sidebar, or the branch label on the serial page.
    pub(crate) fn poll_workspace(&mut self, ctx: &egui::Context) {
        if self.disk_watch.is_none() {
            if let Some(root) = self.root.clone() {
                self.disk_watch = Some(ProjectWatch::start(root, ctx.clone()));
            }
        }
        let check = std::mem::take(&mut self.refresh_requested);
        let changes = self.disk_watch.as_mut().and_then(|watch| watch.take(ctx)).unwrap_or_default();
        if check || (changes.tree && changes.all_paths) {
            // Lazily reload visible folders, keeping expansion, selection and scroll.
            self.tree.clear();
        } else if changes.tree {
            for path in &changes.paths {
                if let Some(parent) = path.parent() {
                    self.tree.remove(parent);
                }
                self.tree.remove(path);
            }
        }
        let force = check || changes.all_paths;
        if changes.index {
            self.index_dirty_at.get_or_insert_with(Instant::now);
        } else if changes.search {
            self.refresh_search_results(ctx);
        }
        if changes.head {
            self.invalidate_git_lines();
        }
        self.poll_disk(ctx, force, &changes.paths);
        if let Some(rx) = &self.git_rx {
            match rx.try_recv() {
                Ok(mut marks) => {
                    let branch = marks.keys().find_map(|k| k.strip_prefix('\u{2}').map(String::from)).unwrap_or_default();
                    if branch != self.git_branch {
                        self.git_branch = branch;
                        self.invalidate_git_lines();
                    }
                    marks.retain(|k, _| !k.starts_with(['\u{1}', '\u{2}']) && !k.is_empty());
                    if self.git_marks != marks {
                        self.git_marks = marks;
                        if let Some(finder) = &mut self.finder {
                            finder.refresh(ctx.input(|i| i.time), true);
                        }
                    }
                    self.git_rx = None;
                }
                Err(mpsc::TryRecvError::Empty) => {}
                Err(mpsc::TryRecvError::Disconnected) => self.git_rx = None,
            }
        }
        if check || changes.status || (self.git_pending && self.git_rx.is_none()) {
            self.queue_git_refresh();
        }
        if self.git_rx.is_some() {
            ctx.request_repaint_after(Duration::from_millis(100));
        }
    }

    pub(super) fn refresh_search_results(&mut self, ctx: &egui::Context) {
        let now = ctx.input(|i| i.time);
        if let Some(finder) = &mut self.finder {
            finder.refresh(now, false);
        }
        if self.side == Side::Search && !self.search_q.is_empty() && self.search_q == self.results_for {
            self.replace_confirm = None;
            self.search_due.get_or_insert(now + 0.18);
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn watcher_coalesces_output_bursts_and_ignores_git_object_writes() {
        use notify::event::{CreateKind, RenameMode};
        let root = PathBuf::from("gateway");
        let meta = [root.join(".git")];
        let mut changes = Changes::default();
        let create = |path| Event::new(EventKind::Create(CreateKind::File)).add_path(path);
        assert!(!changes.record(&root, &meta, &create(root.join(".git/objects/a/1"))));
        assert!(!changes.record(&root, &meta, &create(root.join(".git/index.lock"))));
        assert!(changes.record(&root, &meta, &create(root.join("target/gateway.bin"))));
        assert!(changes.tree && !changes.index && !changes.status);
        let rename = Event::new(EventKind::Modify(ModifyKind::Name(RenameMode::Both)))
            .add_path(root.join("old.ini"))
            .add_path(root.join("cfg/new.ini"));
        assert!(changes.record(&root, &meta, &rename));
        assert!(changes.paths.contains(&root.join("old.ini")) && changes.paths.contains(&root.join("cfg/new.ini")));
        assert!(changes.index && changes.status && !changes.head);
        assert!(changes.record(&root, &meta, &create(meta[0].join("refs/heads/main"))));
        assert!(changes.head);
        let mut slot = None;
        let first = Instant::now();
        for i in 0..MAX_PATHS + 5 {
            let stamp = first + Duration::from_millis(i as u64 * 5);
            assert_eq!(Batch::record(&mut slot, stamp, |b| b.record(&root, &meta, &create(root.join(format!("file-{i}.c"))))), i == 0);
        }
        let batch = slot.unwrap();
        assert!(batch.changes.all_paths && batch.changes.paths.is_empty());
        assert_eq!(batch.due, first + MAX_DELAY);
    }

    #[test]
    fn files_only_pane_tracks_external_renames_and_branch_changes() {
        let dir = tempfile::tempdir().unwrap();
        let root = strip_unc(dir.path().canonicalize().unwrap());
        let run = |args: &[&str]| git::git(&root, args).unwrap();
        run(&["init", "-q", "-b", "main"]);
        let old = root.join("sensor.ini");
        let new = root.join("board.ini");
        std::fs::write(&old, "baud=9600").unwrap();
        run(&["add", "sensor.ini"]);
        run(&["-c", "user.name=Test", "-c", "user.email=test@example.com", "commit", "-qm", "first"]);
        let ctx = egui::Context::default();
        let mut view = CodeView::new(CodeSettings::default());
        view.root = Some(root.clone());
        view.expanded.insert(root.clone());
        view.load_dir(&root);
        let wait = |view: &mut CodeView, predicate: fn(&CodeView) -> bool| {
            let deadline = Instant::now() + Duration::from_secs(6);
            loop {
                let _ = ctx.run(egui::RawInput::default(), |ctx| view.poll_workspace(ctx));
                if predicate(view) {
                    break;
                }
                assert!(Instant::now() < deadline, "workspace did not update");
                std::thread::sleep(Duration::from_millis(25));
            }
        };
        wait(&mut view, |v| v.branch() == "main");
        view.load_dir(&root);
        std::fs::rename(old, new).unwrap();
        wait(&mut view, |v| v.tree.is_empty() && v.git_marks.get("board.ini") == Some(&'U'));
        assert!(view.expanded.contains(&root) && view.index_dirty_at.is_some());
        view.load_dir(&root);
        assert_eq!(view.tree[&root].len(), 1);
        assert_eq!(view.tree[&root][0].name, "board.ini");
        run(&["checkout", "-qb", "topic"]);
        wait(&mut view, |v| v.branch() == "topic");
        assert!(view.tabs.is_empty());
    }

    #[test]
    fn workspace_writes_rebuild_symbols_even_for_closed_files() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("driver.c");
        std::fs::write(&path, "int device(void) { return 1; }").unwrap();
        let ctx = egui::Context::default();
        let mut view = CodeView::new(CodeSettings::default());
        view.root = Some(dir.path().to_owned());
        view.index = Some(Arc::new(cindex::build(dir.path(), &cindex::shared_progress())));
        let poll = |view: &mut CodeView| {
            let _ = ctx.run(egui::RawInput::default(), |ctx| {
                view.poll_workspace(ctx);
                view.poll(ctx)
            });
        };
        poll(&mut view);
        let deadline = Instant::now() + std::time::Duration::from_secs(5);
        while view.index_dirty_at.is_none() {
            assert!(Instant::now() < deadline, "missing notification for a source file");
            std::fs::write(&path, "\n\nint device(void) { return 2; }").unwrap();
            std::thread::sleep(std::time::Duration::from_millis(25));
            poll(&mut view);
        }
        while view.definitions("device").first().is_none_or(|d| d.1 != 2) {
            assert!(Instant::now() < deadline, "index did not refresh after an external edit");
            std::thread::sleep(std::time::Duration::from_millis(25));
            poll(&mut view);
        }
        assert_eq!(view.definitions("device").len(), 1);
        assert!(view.tabs.is_empty());
    }
}
