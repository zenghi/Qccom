//! Git 视图：本地 / 远程分支和标签、提交图谱、提交详情、文件差异、工作区更改，
//! 以及拉取、切换分支。所有 git 命令都在后台线程里跑。

use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use eframe::egui::{self, epaint::CubicBezierShape, pos2, vec2, Align2, Color32, CornerRadius, FontFamily, FontId, Key, Rect, RichText, Sense, Ui};
use serde::{Deserialize, Serialize};

use crate::app::{draw_icon, hgrad_line, icon_button, Icon};
use crate::codeview::{chevron, file_badge, tree_row};
use crate::git::{self, Branch, Commit, CommitInfo, DiffKind, DiffLine, GraphRow, RefKind, Status, StatusFile};
use crate::highlight::{self, Lang};
use crate::i18n::{t as tr, tf};
use crate::keymap::Act;
use crate::theme::*;

mod archive;
mod diff_ui;
mod evolution;
mod inspector;
mod matrix;
mod recovery;
mod registers;
mod split;
mod stashes;

use inspector::{Inspector, Tool};
mod atlas;
mod divergence;
mod firmware;
mod history_checkout;
mod history_compare;
mod history_ui;
mod ops;
mod panorama;
mod svn;
mod watch;

pub(crate) use inspector::Tool as GuideTool;
pub(crate) use watch::watch_dirs;

const BRANCH_ROW_H: f32 = 28.0;
const LANE_W: f32 = 29.0;
const PAGE: usize = 1500;

fn lane_colors() -> [Color32; 8] {
    [
        ACCENT(),
        VIOLET(),
        OK(),
        WARN(),
        ink(Color32::from_rgb(0xf4, 0x72, 0xb6)),
        DEBUG(),
        ink(Color32::from_rgb(0xfb, 0x92, 0x3c)),
        ink(Color32::from_rgb(0x2d, 0xd4, 0xbf)),
    ]
}

#[derive(Serialize, Deserialize, Clone)]
#[serde(default)]
pub struct GitSettings {
    pub root: String,
    pub side_width: f32,
    pub detail_width: f32,
    layout: atlas::Layout,
}

impl Default for GitSettings {
    fn default() -> Self {
        Self {
            root: String::new(),
            side_width: 270.0,
            detail_width: 388.0,
            layout: Default::default(),
        }
    }
}

pub enum GitEvt {
    ReleaseSerial,
    ReleaseMqtt,
    ReleaseReview(String),
    TraceSelection,
    Toast(String, Color32),
    /// 写操作已结束。即使命令报错，索引或工作区也可能已经变化。
    WorkspaceChanged,
    /// 在代码查看里打开文件（行号从 0 开始）
    OpenFile(PathBuf, usize),
    /// 在 Git 页打开了别的文件夹：代码页跟着换工程
    Project(PathBuf),
    /// 在比较页比较；带名字的一边是只读的临时文件
    Compare(PathBuf, Option<String>, PathBuf, Option<String>),
    /// 三方合并解决冲突：(仓库根, 相对路径)
    Conflict(PathBuf, String),
}

enum Msg {
    Branches(u64, Result<Vec<Branch>, String>),
    Log(u64, Result<atlas::Prepared, String>, Option<divergence::Divergence>),
    Atlas(atlas::Reply),
    Info(String, Result<history_ui::Details, String>),
    Comparison(u64, Result<(String, git::ComparedFiles), String>),
    Diff(u64, Result<DiffContent, String>),
    Status(u64, Result<Status, String>),
    SvnStatus(Result<svn::Status, String>),
    SvnCompare(Result<GitEvt, String>),
    HistoryRefs(String, Result<Vec<Branch>, String>, Option<Status>),
    Checkout(String, Result<String, String>),
    Op(String, Result<String, String>),
    Ops(ops::OpMsg),
}

#[derive(Clone, PartialEq)]
enum Sel {
    None,
    Work,
    Commit(String),
    Compare(history_compare::Comparison),
    /// 固件体积历史
    Sizes,
}

// Parse and measure large patches on the same worker that read them.
struct DiffContent {
    raw: String,
    staged_hunks: usize,
    lines: Vec<DiffLine>,
    adds: usize,
    dels: usize,
    index: diff_ui::PatchIndex,
}

impl DiffContent {
    fn prepare((raw, staged_hunks): (String, usize)) -> Self {
        let lines = git::parse_diff(&raw);
        let adds = lines.iter().filter(|l| l.kind == DiffKind::Add).count();
        let dels = lines.iter().filter(|l| l.kind == DiffKind::Del).count();
        let index = diff_ui::PatchIndex::new(&lines);
        Self {
            raw,
            staged_hunks,
            lines,
            adds,
            dels,
            index,
        }
    }
}

struct DiffView {
    scroll_to_blame: bool,
    title: String,
    path: String,
    lang: Lang,
    lines: Vec<DiffLine>,
    adds: usize,
    dels: usize,
    loading: bool,
    err: Option<String>,
    index: diff_ui::PatchIndex,
    reader: diff_ui::Reader,
    /// 原始 diff 文本（逐块暂存时取补丁用）
    raw: String,
    /// 工作区文件的 diff：可以逐块暂存 / 取消暂存；前 staged_hunks 块是已暂存的
    work: Option<git::StatusFile>,
    staged_hunks: usize,
}

enum HistoryTarget {
    Branch(Branch),
    Commit(String),
}

struct Confirm {
    input_armed: bool,
    history_tip: Option<HistoryTarget>,
    title: String,
    body: String,
    ok: String,
    args: Vec<String>,
    label: String,
}

pub struct GitView {
    inspector: Option<Box<Inspector>>,
    pub s: GitSettings,
    ctx: egui::Context,
    root: Option<PathBuf>,
    svn: Option<svn::WorkingCopy>,
    err: Option<String>,
    tx: Sender<(u64, Msg)>,
    rx: Receiver<(u64, Msg)>,
    repo_gen: u64,
    watcher: Option<watch::RepoWatch>,
    pending_refresh: Option<watch::Pending>,
    fallback_at: Instant,
    status_gen: u64,
    status_loading: bool,
    branches: Vec<Branch>,
    branches_gen: u64,
    branches_loading: bool,
    branches_error: Option<String>,
    status: Option<Arc<Status>>,
    work_filter: String,
    work_groups_open: [bool; 4],
    commits: Vec<Commit>,
    history_refs: history_ui::RefIndex,
    rows: Vec<GraphRow>,
    atlas: atlas::State,
    panorama: panorama::State,
    firmware: firmware::Firmware,
    graph_w: usize,
    log_gen: u64,
    log_scroll_id: u64,
    loading_log: bool,
    limit: usize,
    scope: Option<Branch>,
    divergence: Option<divergence::Divergence>,
    direction: divergence::Direction,
    query: String,
    query_sent: String,
    query_at: Option<Instant>,
    sel: Sel,
    blame_target: Option<git::BlameTarget>,
    info: Option<history_ui::Details>,
    diff: Option<DiffView>,
    diff_gen: u64,
    diff_scroll_id: u64,
    file_sel: Option<String>,
    open_local: bool,
    open_remote: bool,
    open_tags: bool,
    branch_filter: String,
    confirm: Option<Confirm>,
    history_click: Option<(String, Instant)>,
    compare_anchor: Option<String>,
    compare_filter: String,
    history_choices: Vec<Branch>,
    checkout_error: Option<String>,
    occupied_worktree: Option<(String, String)>,
    busy: Option<String>,
    scroll_to_sel: bool,
    show_narrow_commit: bool,
    activated: bool,
    ops: ops::Ops,
    /// 代码页里还没保存的文件（提交前检查用），每帧由 App 更新
    pub unsaved: Vec<PathBuf>,
    /// 敏感文件规则（和本地历史共用）
    pub sensitive: String,
    pub events: Vec<GitEvt>,
}

impl GitView {
    pub fn new(s: GitSettings, ctx: egui::Context) -> Self {
        let (tx, rx) = mpsc::channel();
        Self {
            inspector: None,
            s,
            ctx,
            root: None,
            svn: None,
            err: None,
            tx,
            rx,
            repo_gen: 0,
            watcher: None,
            pending_refresh: None,
            fallback_at: Instant::now(),
            status_gen: 0,
            status_loading: false,
            branches: vec![],
            branches_gen: 0,
            branches_loading: false,
            branches_error: None,
            status: None,
            work_filter: String::new(),
            work_groups_open: [true; 4],
            commits: vec![],
            history_refs: Default::default(),
            rows: vec![],
            atlas: Default::default(),
            panorama: Default::default(),
            firmware: Default::default(),
            graph_w: 1,
            log_gen: 0,
            log_scroll_id: 0,
            loading_log: false,
            limit: PAGE,
            scope: None,
            divergence: None,
            direction: Default::default(),
            query: String::new(),
            query_sent: String::new(),
            query_at: None,
            sel: Sel::None,
            blame_target: None,
            info: None,
            diff: None,
            diff_gen: 0,
            diff_scroll_id: 0,
            file_sel: None,
            open_local: true,
            open_remote: true,
            open_tags: false,
            branch_filter: String::new(),
            confirm: None,
            history_click: None,
            compare_anchor: None,
            compare_filter: String::new(),
            history_choices: Vec::new(),
            checkout_error: None,
            occupied_worktree: None,
            busy: None,
            scroll_to_sel: false,
            show_narrow_commit: false,
            activated: false,
            ops: Default::default(),
            unsaved: vec![],
            sensitive: String::new(),
            events: vec![],
        }
    }

    /// 第一次进入 Git 页面：打开上次的仓库，没有的话用代码查看里的文件夹
    pub fn activate(&mut self, code_root: Option<&Path>) {
        if self.activated {
            // 再次进入时刷新一下工作区状态
            if self.svn.is_some() {
                self.load_svn();
            } else if self.root.is_some() {
                self.refresh();
            }
            return;
        }
        self.activated = true;
        // 代码页和 Git 页共用一个工程：优先用代码页当前的文件夹
        let saved = (!self.s.root.is_empty()).then(|| PathBuf::from(&self.s.root));
        if let Some(p) = code_root.map(Path::to_path_buf).or(saved) {
            self.open_root(&p);
            if self.root.is_none() && code_root.is_some() && self.s.root.is_empty() {
                self.err = None; // 代码文件夹不是仓库时安静地停在欢迎页
            }
        }
    }

    pub fn open_root(&mut self, p: &Path) {
        match repo_root(p) {
            Ok((root, svn)) => {
                self.set_repo(Some(root), svn);
            }
            Err(e) => {
                self.err = Some(if e.contains("not a git repository") {
                    tf("「{}」不是 Git 或 SVN 工作副本", &[&p.display()])
                } else {
                    e
                });
            }
        }
    }

    fn set_repo(&mut self, root: Option<PathBuf>, svn: bool) {
        self.blame_target = None;
        self.inspector = None;
        self.repo_gen += 1;
        self.clear_history();
        self.atlas = Default::default();
        self.panorama = Default::default();
        self.firmware = Default::default();
        self.s.root = root.as_ref().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default();
        self.show_narrow_commit = false;
        self.root = root;
        self.svn = svn.then(svn::WorkingCopy::default);
        self.err = None;
        self.branches.clear();
        self.branches_error = None;
        self.branch_filter.clear();
        self.open_local = true;
        self.open_remote = true;
        self.status = None;
        self.work_filter.clear();
        self.work_groups_open = [true; 4];
        self.scope = None;
        self.divergence = None;
        self.direction = Default::default();
        self.log_scroll_id += 1;
        self.query.clear();
        self.query_sent.clear();
        self.query_at = None;
        self.sel = Sel::None;
        self.info = None;
        self.diff = None;
        self.file_sel = None;
        self.history_refs = Default::default();
        self.limit = PAGE;
        self.confirm = None;
        self.history_click = None;
        self.compare_anchor = None;
        self.compare_filter.clear();
        self.history_choices.clear();
        self.checkout_error = None;
        self.occupied_worktree = None;
        self.busy = None;
        self.ops = Default::default();
        self.watcher = None;
        self.pending_refresh = None;
        self.status_loading = false;
        self.branches_loading = false;
        self.loading_log = false;
        if self.svn.is_some() {
            self.load_svn();
        } else if let Some(root) = &self.root {
            self.watcher = Some(watch::RepoWatch::start(root.clone(), self.ctx.clone()));
            self.refresh();
        }
    }

    fn pick_folder(&mut self) {
        if let Some(p) = crate::diagnostics::file_dialog().set_title(t("打开仓库文件夹")).pick_folder() {
            self.open_root(&p);
            if self.err.is_none() && self.root.is_some() {
                self.events.push(GitEvt::Project(p));
            }
        }
    }

    /// 代码页换了工程：已经进过 Git 页就跟着打开（不是仓库时停在欢迎页），没进过就等进来时再说
    pub fn follow_project(&mut self, p: &Path) {
        if !self.activated {
            self.s.root.clear();
            return;
        }
        match repo_root(p) {
            Ok((root, svn)) if self.root.as_ref() == Some(&root) && self.svn.is_some() == svn => {}
            Ok((root, svn)) => self.set_repo(Some(root), svn),
            Err(_) => {
                self.set_repo(None, false);
                self.err = Some(tf("「{}」不是 Git 或 SVN 工作副本", &[&p.display()]));
            }
        }
    }

    fn spawn(&self, f: impl FnOnce(PathBuf) -> Msg + Send + 'static) {
        let Some(root) = self.root.clone() else { return };
        let (tx, ctx) = (self.tx.clone(), self.ctx.clone());
        let repo_gen = self.repo_gen;
        std::thread::Builder::new()
            .name("git".into())
            .spawn(move || {
                let _ = tx.send((repo_gen, f(root)));
                ctx.request_repaint();
            })
            .ok();
    }

    fn refresh(&mut self) {
        self.refresh_parts(watch::ALL);
    }

    /// Focus and local shell hints use the same queue as OS notifications.
    /// A hidden Git view waits until it is shown instead of running git on every command.
    pub(crate) fn request_refresh(&mut self) {
        if self.watcher.is_some() {
            let now = Instant::now();
            let due = watch::Pending::queue(&mut self.pending_refresh, now, watch::ALL);
            self.ctx.request_repaint_after(due.saturating_duration_since(now));
        }
    }

    // A checkout may finish after the user has switched back to the editor.
    pub(crate) fn poll_pending_operation(&mut self) {
        if self.busy.is_some() || self.ops.checking {
            self.poll();
        }
    }

    fn finish_write(&mut self) {
        self.events.push(GitEvt::WorkspaceChanged);
        self.refresh();
    }

    fn refresh_parts(&mut self, changes: u8) {
        self.pending_refresh = None;
        if changes == watch::ALL {
            self.fallback_at = Instant::now() + Duration::from_secs(3);
        }
        if changes & (watch::WORK | watch::REFS) != 0 {
            self.load_status();
        }
        if changes & watch::REFS != 0 {
            self.load_branches();
            self.load_log();
        }
        if changes & watch::EXTRA != 0 {
            self.load_extra();
        }
    }

    fn poll_watch(&mut self) {
        let Some(watcher) = &self.watcher else { return };
        let now = Instant::now();
        let changes = watcher.take();
        if changes != 0 {
            watch::Pending::queue(&mut self.pending_refresh, now, changes);
        }
        if !watcher.active() {
            if now >= self.fallback_at {
                self.pending_refresh = Some(watch::Pending::immediate(now));
            } else {
                self.ctx.request_repaint_after(self.fallback_at - now);
            }
        }
        let Some(batch) = &self.pending_refresh else { return };
        if now < batch.due {
            self.ctx.request_repaint_after(batch.due - now);
            return;
        }
        // Every worker wakes us on completion. Avoid launching overlapping
        // reads that invalidate one another indefinitely on large repositories.
        let reading_work = self.status_loading || (self.sel == Sel::Work && self.diff.as_ref().is_some_and(|d| d.loading));
        let reading_refs = batch.changes & watch::REFS != 0 && (self.branches_loading || self.loading_log);
        if self.busy.is_none() && !self.ops.checking && !reading_work && !reading_refs {
            self.refresh_parts(batch.changes);
        }
    }

    fn load_branches(&mut self) {
        self.branches_loading = true;
        self.branches_gen += 1;
        let g = self.branches_gen;
        self.spawn(move |r| Msg::Branches(g, git::branches(&r)));
    }

    fn load_status(&mut self) {
        self.status_loading = true;
        self.status_gen += 1;
        let g = self.status_gen;
        self.spawn(move |r| Msg::Status(g, git::status(&r)));
    }

    fn update_status(&mut self, status: Status) {
        // Keep the selected path and apply the new XY state even when the file was
        // staged externally, or when further saves leave its XY state unchanged.
        if self.sel == Sel::Work {
            if let Some(path) = self.file_sel.as_deref() {
                if let Some(file) = status.files.iter().find(|f| f.path == path) {
                    self.load_work_diff(file.clone());
                } else {
                    self.diff_gen += 1;
                    self.diff = None;
                    self.file_sel = None;
                }
            }
        }
        self.status = Some(Arc::new(status));
    }

    fn reset_log(&mut self) {
        self.history_refs.follow = false;
        self.log_scroll_id += 1;
        self.panorama.reset();
        self.atlas.lane_start = 0;
        self.limit = PAGE;
        self.load_log();
    }

    fn load_log(&mut self) {
        self.log_gen += 1;
        self.loading_log = true;
        if self.scope.as_ref().is_none_or(|b| b.head || b.kind == RefKind::Tag) {
            self.direction = Default::default();
            self.divergence = None;
        }
        let (g, scope, mode, limit, query) = (self.log_gen, self.scope.clone(), self.direction, self.limit, self.query_sent.clone());
        self.spawn(move |root| divergence::read_log(&root, g, scope.as_ref(), mode, limit, &query));
    }

    fn load_info(&self, hash: &str) {
        let h = hash.to_string();
        self.spawn(move |r| Msg::Info(h.clone(), git::commit_info(&r, &h).map(history_ui::Details::new)));
    }

    /// Navigation only. Never route a blame click through history double-click / checkout.
    pub fn open_blame(&mut self, target: git::BlameTarget) {
        let changing = self.root.as_ref() != Some(&target.root) || self.svn.is_some();
        if self.busy.is_some() || self.ops.checking || self.confirm.is_some() || self.ops.tag_win.is_some() || !self.history_choices.is_empty() || self.occupied_worktree.is_some() {
            self.toast(t("正在处理"), WARN());
            return;
        }
        if changing && (!self.ops.msg.is_empty() || self.ops.issues.is_some()) {
            self.toast(t("另一个仓库有未完成的 Git 操作或提交说明，请先处理"), WARN());
            return;
        }
        self.activated = true;
        if changing {
            self.set_repo(Some(target.root.clone()), false);
        }
        self.s.layout = atlas::Layout::History;
        self.show_narrow_commit = true;
        self.history_click = None;
        self.scroll_to_sel = true;
        let hash = target.commit.hash.clone();
        let path = target.path.clone();
        let title = format!("{} · {}", &hash[..8], target.commit.subject);
        self.select_commit(&hash);
        self.open_diff(title, path.clone(), None, move |root| git::commit_diff(&root, &hash, &path).map(|patch| (patch, 0)));
        self.blame_target = Some(target);
        if let Some(d) = self.diff.as_mut() {
            d.scroll_to_blame = true;
        }
    }

    // A line can originate outside the history filter, or before the first loaded page.
    fn visible_commit(&self, hash: &str) -> Option<&Commit> {
        self.commit_index(hash)
            .and_then(|i| self.commits.get(i))
            .or_else(|| self.atlas.external.as_ref().filter(|c| c.hash == hash))
            .or_else(|| self.blame_target.as_ref().map(|b| &b.commit).filter(|c| c.hash == hash))
    }

    fn select_commit(&mut self, hash: &str) {
        if self.history_refs.head.and_then(|i| self.commits.get(i)).is_some_and(|c| c.hash == hash) {
            self.history_refs.seen = Some(hash.to_owned());
        } else if self.sel != Sel::None {
            self.history_refs.follow = false;
        }
        if self.sel == Sel::Commit(hash.into()) {
            self.atlas.cancel_reveal();
            return;
        }
        self.blame_target = None;
        self.atlas.on_select(hash);
        self.sel = Sel::Commit(hash.into());
        self.info = None;
        self.diff = None;
        self.file_sel = None;
        self.load_info(hash);
    }

    fn open_diff(&mut self, title: String, path: String, work: Option<git::StatusFile>, job: impl FnOnce(PathBuf) -> Result<(String, usize), String> + Send + 'static) {
        self.history_refs.follow = false;
        self.diff_gen += 1;
        self.diff_scroll_id += 1;
        let g = self.diff_gen;
        self.file_sel = Some(path.clone());
        self.diff = Some(DiffView {
            scroll_to_blame: false,
            title,
            lang: Lang::from_path(Path::new(&path)),
            path,
            lines: vec![],
            adds: 0,
            dels: 0,
            loading: true,
            err: None,
            index: diff_ui::PatchIndex::default(),
            reader: diff_ui::Reader::default(),
            raw: String::new(),
            work,
            staged_hunks: 0,
        });
        self.spawn(move |r| Msg::Diff(g, job(r).map(DiffContent::prepare)));
    }

    fn run_op(&mut self, label: String, args: Vec<String>) {
        self.run_checked_op(label, args, None);
    }

    fn run_checked_op(&mut self, label: String, args: Vec<String>, history_tip: Option<HistoryTarget>) {
        if self.busy.is_some() || self.ops.checking {
            return;
        }
        self.checkout_error = None;
        self.busy = Some(label.clone());
        let unsaved = self.unsaved.clone();
        self.spawn(move |r| {
            let a: Vec<&str> = args.iter().map(String::as_str).collect();
            if a.first() == Some(&"checkout") {
                let result = match history_tip {
                    Some(HistoryTarget::Branch(tip)) => history_checkout::verify_tip(&r, &tip, &args).and_then(|()| git::switch_at_tip(&r, &a, &unsaved, &tip.hash)),
                    Some(HistoryTarget::Commit(oid)) => git::switch_at_tip(&r, &a, &unsaved, &oid),
                    None => git::switch(&r, &a, &unsaved),
                };
                Msg::Checkout(label, result)
            } else {
                Msg::Op(label, git::git(&r, &a))
            }
        });
    }

    fn toast(&mut self, m: impl Into<String>, c: Color32) {
        self.events.push(GitEvt::Toast(m.into(), c));
    }

    fn poll(&mut self) {
        while let Ok((repo_gen, m)) = self.rx.try_recv() {
            if repo_gen != self.repo_gen {
                if let Msg::Log(_, Ok(prepared), _) = m {
                    Self::retire_history(prepared.commits.len(), prepared);
                }
                continue;
            }
            match m {
                Msg::Branches(g, Ok(branches)) if g == self.branches_gen => {
                    if let Some(scope) = &self.scope {
                        let was_head = scope.head;
                        self.scope = branches.iter().find(|b| b.refname == scope.refname).cloned();
                        if self.scope.as_ref().is_none_or(|b| b.head != was_head) {
                            self.load_log();
                        }
                    }
                    self.branches_loading = false;
                    self.branches_error = None;
                    self.history_refs.refresh_indexed(&branches, &self.commits, &self.atlas);
                    self.branches = branches;
                }
                Msg::Branches(g, Err(e)) if g == self.branches_gen => {
                    self.branches_loading = false;
                    self.branches_error = Some(e);
                }
                Msg::Branches(..) => {}
                Msg::Status(g, result) if g == self.status_gen => {
                    self.status_loading = false;
                    match result {
                        Ok(status) => self.update_status(status),
                        Err(e) => self.err = Some(e),
                    }
                }
                Msg::Status(..) => {}
                Msg::SvnStatus(result) => {
                    if let Some(svn) = &mut self.svn {
                        svn.status = Some(result);
                        svn.loading = false;
                    }
                }
                Msg::SvnCompare(Ok(event)) => self.events.push(event),
                Msg::SvnCompare(Err(error)) => self.toast(error, ERR()),
                Msg::Atlas(reply) => self.atlas_reply(reply),
                Msg::Log(g, r, delta) if g == self.log_gen => {
                    self.loading_log = false;
                    self.divergence = delta;
                    if self.divergence.is_none() {
                        self.direction = Default::default();
                    }
                    match r {
                        Ok(c) => {
                            self.install_history(c);
                            // A filtered-out commit must not leave a permanent loading panel.
                            if matches!(&self.sel, Sel::Commit(hash) if self.visible_commit(hash).is_none()) {
                                self.sel = Sel::None;
                                self.info = None;
                                self.diff = None;
                                self.file_sel = None;
                                self.show_narrow_commit = false;
                                self.history_click = None;
                            }
                            if self.sel == Sel::None && !self.atlas.revealing {
                                if let Some(c) = self.commits.first() {
                                    let h = c.hash.clone();
                                    self.select_commit(&h);
                                }
                            }
                        }
                        Err(e) => self.err = Some(e),
                    }
                }
                Msg::Log(_, Ok(prepared), _) => Self::retire_history(prepared.commits.len(), prepared),
                Msg::Log(..) => {}
                Msg::Info(h, r) => {
                    if self.sel == Sel::Commit(h) {
                        match r {
                            Ok(i) => self.info = Some(i),
                            Err(e) => self.toast(e, ERR()),
                        }
                    }
                }
                Msg::Comparison(id, result) => {
                    let target_label = result.as_ref().ok().map(|(resolved, _)| self.comparison_label(resolved));
                    if let Sel::Compare(c) = &mut self.sel {
                        if c.id == id && c.result.is_none() {
                            c.result = Some(result.map(|(resolved, changes)| {
                                if c.target == "HEAD" {
                                    Arc::make_mut(&mut c.labels)[1] = target_label.unwrap_or_default();
                                }
                                c.target = resolved;
                                Arc::new(changes)
                            }));
                        }
                    }
                }
                Msg::Diff(g, r) if g == self.diff_gen => {
                    if let Some(d) = self.diff.as_mut() {
                        d.loading = false;
                        match r {
                            Ok(content) => {
                                d.err = None;
                                d.staged_hunks = content.staged_hunks;
                                d.raw = content.raw;
                                d.lines = content.lines;
                                d.adds = content.adds;
                                d.dels = content.dels;
                                d.index = content.index;
                            }
                            Err(e) => d.err = Some(e),
                        }
                    }
                }
                Msg::Diff(..) => {}
                Msg::HistoryRefs(hash, result, status) => {
                    // Invalidate both background reads that predate the checkout check.
                    self.status_gen += 1;
                    self.status_loading = false;
                    if let Some(status) = status {
                        self.update_status(status);
                    } else {
                        self.status = None;
                    }
                    self.busy = None;
                    match result {
                        Ok(branches) => {
                            self.branches_gen += 1;
                            self.branches_loading = false;
                            self.branches_error = None;
                            self.history_refs.refresh_indexed(&branches, &self.commits, &self.atlas);
                            self.branches = branches;
                            self.resolve_history_checkout(&hash);
                        }
                        Err(e) => self.checkout_error = Some(e),
                    }
                }
                Msg::Checkout(label, r) => {
                    self.busy = None;
                    match r {
                        Ok(_) => {
                            // Ignore status and ref reads started before checkout finished.
                            self.repo_gen += 1;
                            self.atlas.cancel_reveal();
                            self.atlas.external = None;
                            self.panorama = Default::default();
                            self.compare_anchor = None;
                            if matches!(self.sel, Sel::Compare(_)) {
                                self.sel = Sel::None;
                            }
                            self.scope = None;
                            self.diff = None;
                            self.file_sel = None;
                            self.toast(tf("{} 完成", &[&label]), OK());
                        }
                        Err(e) => self.checkout_error = Some(tf("{} 失败：{}", &[&label, &e])),
                    }
                    self.finish_write();
                }
                Msg::Op(label, r) => {
                    self.busy = None;
                    match r {
                        Ok(_) => self.toast(tf("{} 完成", &[&label]), OK()),
                        Err(e) => self.toast(tf("{} 失败：{}", &[&label, &friendly_err(&e)]), ERR()),
                    }
                    self.finish_write();
                }
                Msg::Ops(m) => self.on_ops(m),
            }
        }
        self.sync_history_head();
        self.poll_watch();
        // 搜索框停止输入 350ms 后再查
        if let Some(at) = self.query_at {
            if at.elapsed().as_millis() > 350 {
                self.query_at = None;
                if self.query != self.query_sent {
                    if let Err(message) = git::HistoryFilter::parse(&self.query).dates() {
                        self.toast(message, WARN());
                    } else {
                        self.atlas.cancel_reveal();
                        self.atlas.external = None;
                        self.query_sent = self.query.clone();
                        self.reset_log();
                    }
                }
            } else {
                self.ctx.request_repaint_after(std::time::Duration::from_millis(100));
            }
        }
    }

    fn head_name(&self) -> String {
        self.branches
            .iter()
            .find(|b| b.head)
            .map(|b| b.name.clone())
            .unwrap_or_else(|| self.status.as_ref().map(|s| s.branch.split("...").next().unwrap_or("").to_string()).unwrap_or_default())
    }

    fn dirty_count(&self) -> usize {
        self.status.as_ref().map_or(0, |s| s.files.len())
    }

    fn ask_checkout(&mut self, b: &Branch) {
        let plan = git::switch_args(b, &self.branches);
        self.ask_checkout_with_args(b, plan, None);
    }

    fn ask_checkout_with_args(&mut self, b: &Branch, (args, target): (Vec<String>, String), history_tip: Option<Branch>) {
        if b.kind != RefKind::Tag {
            if let Some(used) = self.branches.iter().find(|x| x.kind == RefKind::Local && x.name == target && !x.head && !x.worktree.is_empty()) {
                self.occupied_worktree = Some((target, used.worktree.clone()));
                return;
            }
        }
        let mut body = tf("将当前分支切换到「{}」。", &[&target]);
        if b.kind == RefKind::Remote {
            body.push('\n');
            body.push_str(&tf("会创建（或使用已有的）本地分支 {} 并跟踪 {}。", &[&target, &b.name]));
        }
        if b.kind == RefKind::Tag {
            body.push('\n');
            body.push_str(&t("标签会以“分离头指针”方式检出，适合查看旧版本代码。"));
        }
        let n = self.dirty_count();
        if n > 0 {
            body.push_str("\n\n");
            body.push_str(&tf("工作区有 {} 个未提交的更改。git 会尽量把它们带过去；如果有冲突会拒绝切换，不会丢失修改。", &[&n]));
        }
        let history_tip = history_tip.map(HistoryTarget::Branch);
        if history_tip.is_some() && self.status.as_ref().is_some_and(|s| s.files.is_empty()) && !self.unsaved.iter().any(|p| self.root.as_ref().is_some_and(|r| p.starts_with(r))) {
            self.run_checked_op(tf("切换到 {}", &[&target]), args, history_tip);
            return;
        }
        self.confirm = Some(Confirm {
            input_armed: false,
            history_tip,
            title: t("切换分支"),
            body,
            ok: t("切换"),
            args,
            label: tf("切换到 {}", &[&target]),
        });
    }

    // ------------------------------------------------------------ 界面

    pub fn ui(&mut self, ctx: &egui::Context, acts: &[Act]) {
        egui::CentralPanel::default().frame(egui::Frame::NONE).show(ctx, |ui| self.ui_in(ui, acts, false));
    }

    /// compact = 副页面：不要左边的分支栏，窄时详情也不放旁边
    pub fn ui_in(&mut self, ui: &mut egui::Ui, acts: &[Act], compact: bool) {
        let ctx = &ui.ctx().clone();
        self.poll();
        if self.svn.is_some() {
            if acts.contains(&Act::GitRefresh) {
                self.load_svn();
            }
            egui::CentralPanel::default().frame(egui::Frame::new().fill(BG0())).show_inside(ui, |ui| self.svn_ui(ui));
            return;
        }
        if self.root.is_some() {
            for a in acts {
                match a {
                    Act::GitRefresh => self.refresh(),
                    Act::GitFetch => self.run_op(t("拉取"), vec!["fetch".into(), "--all".into(), "--prune".into()]),
                    Act::GitFind => {
                        if !matches!(self.sel, Sel::Work | Sel::Compare(_)) && (self.s.layout == atlas::Layout::Firmware || self.show_narrow_commit || self.diff.is_some() || self.sel == Sel::Sizes) {
                            self.s.layout = atlas::Layout::History;
                            self.show_narrow_commit = false;
                            if self.sel == Sel::Sizes {
                                self.sel = Sel::None;
                            }
                        }
                        self.diff = None;
                        self.file_sel = None;
                        let hint = if matches!(self.sel, Sel::Work | Sel::Compare(_)) {
                            t("筛选文件名…")
                        } else {
                            t("提交说明、author: 或 path:")
                        };
                        ctx.memory_mut(|m| m.request_focus(egui::Id::new(("search-box", hint.as_str()))));
                    }
                    _ => {}
                }
            }
        }
        if self.root.is_none() {
            egui::CentralPanel::default().frame(egui::Frame::new().fill(BG0())).show_inside(ui, |ui| self.welcome(ui));
            return;
        }
        let w = ui.available_width();
        self.atlas_toolbar(ui, compact);
        let history = self.s.layout == atlas::Layout::History || !matches!(self.sel, Sel::None | Sel::Commit(_)) || self.diff.is_some();
        let sidebar = history && self.atlas.sidebar;
        if !history {
            egui::CentralPanel::default().frame(egui::Frame::new().fill(BG0())).show_inside(ui, |ui| {
                if self.s.layout == atlas::Layout::Panorama {
                    self.panorama_ui(ui);
                } else {
                    self.firmware_ui(ui);
                }
            });
        } else {
            let dragging = ui.input(|i| i.pointer.primary_down());
            if sidebar {
                let max = (w * 0.26).clamp(220., 460.);
                let want = self.s.side_width.clamp(220., max);
                egui::SidePanel::left("git-side")
                    .frame(egui::Frame::new().fill(BG1()))
                    .default_width(want)
                    .width_range(if dragging { 220. } else { want }..=max)
                    .resizable(true)
                    .show_inside(ui, |ui| {
                        if dragging && (ui.available_width() - want).abs() > 0.5 {
                            self.s.side_width = ui.available_width();
                        }
                        self.side_panel(ui);
                    });
            }
            let narrow = self.atlas.narrow;
            if self.sel != Sel::None && !narrow {
                let max = (ui.available_width() - 310.).clamp(300., 760.);
                let want = self.s.detail_width.clamp(300., max);
                egui::SidePanel::right("git-detail")
                    .frame(egui::Frame::new().fill(BG1()))
                    .default_width(want)
                    .width_range(if dragging { 300. } else { want }..=max)
                    .resizable(true)
                    .show_inside(ui, |ui| {
                        if dragging && (ui.available_width() - want).abs() > 0.5 {
                            self.s.detail_width = ui.available_width();
                        }
                        match self.sel.clone() {
                            Sel::Work => self.work_panel(ui),
                            Sel::Commit(h) => self.commit_panel(ui, &h),
                            Sel::Compare(c) => self.comparison_panel(ui, c),
                            Sel::Sizes => self.sizes_panel(ui),
                            Sel::None => {}
                        }
                    });
            }
            egui::CentralPanel::default().frame(egui::Frame::new().fill(BG0())).show_inside(ui, |ui| {
                if narrow && self.diff.is_none() && matches!(self.sel, Sel::None | Sel::Work | Sel::Commit(_)) && !(self.show_narrow_commit && matches!(self.sel, Sel::Commit(_))) {
                    let work = self.sel == Sel::Work;
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 4.;
                        let w = ((ui.available_width() - 4.) / 2.).min(174.);
                        let count = self.dirty_count();
                        let mut changes = t("工作区更改").to_owned();
                        if count > 0 {
                            changes.push_str(&format!("  {count}"));
                        }
                        for (target, label) in [(false, t("提交历史").to_owned()), (true, changes)] {
                            let button = egui::Button::new(&label).selected(work == target).truncate();
                            if ui.add_sized(vec2(w, 26.), button).on_hover_text(label).clicked() && target != work {
                                if target {
                                    self.show_work();
                                } else {
                                    self.show_history();
                                }
                            }
                        }
                    });
                }
                if self.diff.is_some() {
                    self.diff_view(ui);
                } else if narrow && matches!(self.sel, Sel::Compare(_)) {
                    if let Sel::Compare(c) = self.sel.clone() {
                        self.comparison_panel(ui, c);
                    }
                } else if narrow && self.sel == Sel::Sizes {
                    if icon_button(ui, Icon::Back, &t("提交历史"), false).clicked() {
                        self.show_history();
                    }
                    self.sizes_panel(ui);
                } else if narrow && self.show_narrow_commit && matches!(self.sel, Sel::Commit(_)) {
                    if icon_button(ui, Icon::Back, &t("提交历史"), false).clicked() {
                        self.show_narrow_commit = false;
                    }
                    if let Sel::Commit(hash) = self.sel.clone() {
                        self.commit_panel(ui, &hash);
                    }
                } else if narrow && self.sel == Sel::Work {
                    self.work_panel(ui);
                } else {
                    self.commit_list(ui, !sidebar && !narrow, narrow);
                }
            });
        }
        let had_dialog =
            self.merge_preview_ui(ctx) || self.inspector.is_some() || self.checkout_error.is_some() || self.confirm.is_some() || self.occupied_worktree.is_some() || !self.history_choices.is_empty();
        self.checkout_error_panel(ctx);
        self.history_choice_window(ctx);
        self.occupied_worktree_modal(ctx);
        self.confirm_modal(ctx);
        self.tag_window(ctx);
        if !had_dialog && ctx.input(|i| i.key_pressed(Key::Escape)) && ctx.memory(|m| m.focused().is_none()) {
            if self.diff.is_some() {
                self.diff = None;
                self.file_sel = None;
            } else if matches!(self.sel, Sel::Compare(_)) {
                self.finish_comparison();
            } else {
                self.compare_anchor = None;
            }
        }
    }

    fn welcome(&mut self, ui: &mut Ui) {
        let r = ui.max_rect();
        let p = ui.painter();
        hgrad_line(p, r.top() + 0.5, r.x_range(), VIOLET().gamma_multiply(0.4));
        let c = r.center() - vec2(0.0, (r.height() * 0.5 - 76.).clamp(20., 90.));
        let ic = Rect::from_center_size(c - vec2(0.0, 40.0), vec2(56.0, 56.0));
        p.rect(ic, CornerRadius::same(14), BG2(), st(1.0, VIOLET().gamma_multiply(0.4)), egui::StrokeKind::Inside);
        draw_icon(p, ic.shrink(12.0), Icon::Branch, VIOLET());
        p.text(c + vec2(0.0, 14.0), Align2::CENTER_CENTER, "Git / SVN", FontId::new(22.0, bold()), TEXT());
        p.text(
            c + vec2(0.0, 42.0),
            Align2::CENTER_CENTER,
            t("查看 Git 历史、SVN 修订和工作区更改"),
            FontId::proportional(13.0),
            TEXT3(),
        );
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(Rect::from_center_size(c + vec2(0.0, 164.0), vec2(r.width().min(420.0), 160.0))));
        let ui = &mut child;
        ui.vertical_centered(|ui| {
            if ui
                .add(
                    egui::Button::new(RichText::new(t("打开仓库文件夹")).color(ON_ACCENT()).strong())
                        .fill(VIOLET())
                        .corner_radius(R_WIDGET)
                        .min_size(vec2(200.0, 36.0)),
                )
                .clicked()
            {
                self.pick_folder();
            }
            if let Some(e) = &self.err {
                ui.add_space(14.0);
                ui.label(RichText::new(e).color(WARN()));
            }
        });
    }

    // ------------------------------------------------------------ 左侧：分支

    fn side_panel(&mut self, ui: &mut Ui) {
        let root = self.root.clone().unwrap_or_default();
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            ui.add_space(12.0);
            let name = root.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
            ui.add_sized(
                vec2((ui.available_width() - 143.0).max(36.0), 24.0),
                egui::Label::new(RichText::new(name).font(FontId::new(13.0, bold())).color(TEXT())).truncate(),
            )
            .on_hover_text(root.to_string_lossy());
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.add_space(6.0);
                if icon_button(ui, Icon::Folder, &t("打开其他仓库"), false).clicked() {
                    self.pick_folder();
                }
                if icon_button(ui, Icon::Refresh, &t("刷新"), false).clicked() {
                    self.refresh();
                }
                self.more_menu(ui);
                let busy = self.busy.is_some();
                let r = icon_button(ui, Icon::Download, &t("拉取远程（git fetch --all --prune）"), busy);
                if r.clicked() && !busy {
                    self.run_op(t("拉取"), vec!["fetch".into(), "--all".into(), "--prune".into()]);
                }
            });
        });
        let r = ui.available_rect_before_wrap();
        ui.painter().hline(r.x_range(), r.top() + 3.0, st(1.0, LINE()));
        ui.add_space(10.0);

        // Keep the checkout target separate from the history filter below.
        let head = self.head_name();
        let current = self.branches.iter().find(|b| b.head);
        let (note, tone) = match current {
            Some(b) if b.gone => (tf("上游 {} 已删除", &[&b.upstream]), ERR()),
            Some(b) if b.upstream.is_empty() => (t("没有上游分支"), TEXT3()),
            Some(b) if b.ahead == 0 && b.behind == 0 => (tf("与 {} 同步", &[&b.upstream]), OK()),
            Some(b) => (format!("↑{} ↓{}  {}", b.ahead, b.behind, b.upstream), if b.behind > 0 { WARN() } else { OK() }),
            None if self.branches_loading => (t("加载中…"), TEXT3()),
            None => (t("分离头指针"), WARN()),
        };
        ui.horizontal(|ui| {
            ui.add_space(8.0);
            let w = ui.available_width() - 10.0;
            let (rect, response) = ui.allocate_exact_size(vec2(w, 54.0), if current.is_some() { Sense::click() } else { Sense::hover() });
            let p = &ui.painter().with_clip_rect(rect);
            let hot = current.is_some() && (response.hovered() || response.has_focus());
            glass_surface(p, rect, R_CARD.nw as f32, BG2(), hot);
            if hot {
                p.rect_stroke(rect, R_CARD, st(1.0, ACCENT()), egui::StrokeKind::Inside);
            }
            let icon = Rect::from_center_size(pos2(rect.left() + 23.0, rect.center().y), vec2(28.0, 28.0));
            p.rect_filled(icon, R_WIDGET, ACCENT().gamma_multiply(0.12));
            draw_icon(p, icon.shrink(6.0), Icon::Branch, ACCENT());
            let label = Rect::from_min_max(rect.min + vec2(46.0, 5.0), rect.max - vec2(10.0, 5.0));
            let mut name = label;
            name.max.y = name.min.y + 22.0;
            if current.is_some() {
                name.max.x -= 20.0;
                if name.width() >= 126.0 {
                    let badge = Rect::from_center_size(pos2(name.right() - 20., name.center().y), vec2(40., 16.));
                    p.rect_filled(badge, 4., ACCENT().gamma_multiply(0.14));
                    p.text(badge.center(), Align2::CENTER_CENTER, "HEAD", FontId::new(10.5, mono_bold()), ACCENT());
                    name.max.x -= 46.;
                }
                draw_icon(
                    p,
                    Rect::from_center_size(pos2(label.right() - 6.0, name.center().y), vec2(13.0, 13.0)),
                    Icon::Copy,
                    if hot { ACCENT() } else { TEXT3() },
                );
            }
            draw_ref_name(p, name, if head.is_empty() { "HEAD" } else { &head }, FontId::new(13.0, mono_bold()), TEXT());
            p.with_clip_rect(label)
                .text(pos2(label.left(), rect.bottom() - 17.0), Align2::LEFT_CENTER, &note, FontId::proportional(11.5), tone);
            let tip = format!("{head}\n{note}");
            if current.is_some() {
                let r = response.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(format!("{tip}\n{}", t("复制名称")));
                if r.clicked() {
                    ui.ctx().copy_text(head.clone());
                    self.events.push(GitEvt::Toast(t("已复制"), OK()));
                }
            } else {
                response.on_hover_text(tip);
            }
        });
        ui.add_space(5.0);

        ui.scope(|ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            let n = self.dirty_count();
            let r = nav_row(
                ui,
                Icon::Edit,
                &t("工作区更改"),
                (n > 0).then(|| n.to_string()),
                self.sel == Sel::Work,
                if n > 0 { WARN() } else { TEXT3() },
            );
            if r.clicked() {
                self.show_work();
            }
            let r = nav_row(
                ui,
                Icon::Commit,
                &t("全部分支的提交"),
                None,
                self.scope.is_none() && !matches!(self.sel, Sel::Work | Sel::Sizes),
                ACCENT(),
            );
            if r.clicked() {
                self.show_history();
            }
            if nav_row(ui, Icon::Toolbox, tr("Git 工具"), Some("›".into()), false, VIOLET()).clicked() {
                self.open_tool(Tool::Home, None);
                ui.close_menu();
            }
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ui.add_space(8.0);
                search_box(ui, &mut self.branch_filter, &t("筛选分支…"), (ui.available_width() - 10.0).max(60.0));
            });
            ui.add_space(5.0);
            egui::ScrollArea::vertical().id_salt("git-sidebar-refs").auto_shrink([false, false]).show(ui, |ui| {
                self.branch_sections(ui, false);
                self.side_extra(ui);
            });
        });
    }

    fn branch_sections(&mut self, ui: &mut Ui, picker: bool) {
        if let Some(error) = &self.branches_error {
            ui.colored_label(WARN(), error);
            if ui.small_button(t("刷新")).clicked() {
                self.load_branches();
            }
            if self.branches.is_empty() {
                return;
            }
        } else if self.branches_loading && self.branches.is_empty() {
            ui.weak(t("加载中…"));
            return;
        }
        let f = self.branch_filter.trim().to_lowercase();
        let mut act: Option<(Branch, bool)> = None;
        let mut matches = 0;
        for (kind, title) in [(RefKind::Local, t("本地分支")), (RefKind::Remote, t("远程分支")), (RefKind::Tag, t("标签"))] {
            let list: Vec<&Branch> = self.branches.iter().filter(|b| b.kind == kind && (f.is_empty() || b.name.to_lowercase().contains(&f))).collect();
            matches += list.len();
            if !f.is_empty() && list.is_empty() {
                continue;
            }
            let open = match kind {
                RefKind::Local => &mut self.open_local,
                RefKind::Remote => &mut self.open_remote,
                RefKind::Tag => &mut self.open_tags,
            };
            if section_header(ui, &title, list.len(), *open || !f.is_empty()).clicked() {
                *open = !*open;
            }
            if !*open && f.is_empty() {
                continue;
            }
            if list.is_empty() && self.branches_error.is_none() {
                if kind == RefKind::Remote {
                    ui.weak(t("没有已获取的远程分支"));
                    if ui.add_enabled(self.busy.is_none(), egui::Button::new(t("获取远程分支"))).on_hover_text("git fetch --all").clicked() {
                        self.run_op(t("获取远程分支"), vec!["fetch".into(), "--all".into()]);
                    }
                } else {
                    ui.weak(t("还没有结果"));
                }
                continue;
            }
            // Keep the full scroll range, but only construct widgets for visible refs.
            let stride = BRANCH_ROW_H + ui.spacing().item_spacing.y;
            let top = ui.next_widget_position().y;
            let clip = ui.clip_rect();
            let first = (((clip.top() - top) / stride).floor() as usize).min(list.len());
            let end = (((clip.bottom() - top) / stride).ceil() as usize).clamp(first, list.len());
            ui.add_space(first as f32 * stride);
            ui.skip_ahead_auto_ids(first);
            for b in &list[first..end] {
                let r = branch_row(ui, b, self.scope.as_ref().is_some_and(|s| s.refname == b.refname), picker);
                if self.busy.is_none() && (r.double_clicked() || (picker && r.clicked() && !b.head)) {
                    act = Some(((*b).clone(), true));
                } else if r.clicked() && (!picker || b.head) {
                    act = Some(((*b).clone(), false));
                }
                r.context_menu(|ui| {
                    if !b.head && ui.add_enabled(self.busy.is_none(), egui::Button::new(t("切换到此分支…"))).clicked() {
                        act = Some(((*b).clone(), true));
                        ui.close_menu();
                    }
                    if ui.button(t("只看此分支的提交")).clicked() {
                        act = Some(((*b).clone(), false));
                        ui.close_menu();
                    }
                    if ui.button(t("复制名称")).clicked() {
                        ui.ctx().copy_text(b.name.clone());
                        ui.close_menu();
                    }
                });
            }
            let remaining = list.len() - end;
            ui.add_space(remaining as f32 * stride);
            ui.skip_ahead_auto_ids(remaining);
            ui.add_space(4.0);
        }
        if !f.is_empty() && matches == 0 {
            ui.vertical_centered(|ui| ui.weak(t("没有匹配项")));
        }
        if let Some((b, checkout)) = act {
            if picker {
                ui.close_menu();
            }
            if checkout && !b.head {
                self.ask_checkout(&b);
            } else {
                self.show_narrow_commit = false;
                self.divergence = None;
                self.direction = Default::default();
                self.scope = Some(b.clone());
                self.reset_log();
                self.sel = Sel::None;
                self.info = None;
                self.diff = None;
                self.file_sel = None;
            }
        }
    }

    fn show_work(&mut self) {
        self.atlas.cancel_reveal();
        self.history_refs.follow = false;
        self.blame_target = None;
        self.history_click = None;
        if self.sel != Sel::Work {
            self.sel = Sel::Work;
            self.diff = None;
            self.file_sel = None;
        }
    }

    fn show_history(&mut self) {
        self.atlas.cancel_reveal();
        self.history_click = None;
        self.show_narrow_commit = false;
        let scoped = self.scope.take().is_some();
        if scoped || matches!(self.sel, Sel::Work | Sel::Sizes | Sel::Compare(_)) {
            self.sel = Sel::None;
            self.info = None;
        }
        self.diff = None;
        self.file_sel = None;
        if scoped {
            self.reset_log();
        } else if self.sel == Sel::None {
            if let Some(commit) = self.commits.first() {
                let hash = commit.hash.clone();
                self.select_commit(&hash);
            }
        }
    }

    // ------------------------------------------------------------ 中间：提交图谱

    fn compact_branch_picker(&mut self, ui: &mut Ui) {
        ui.menu_button(t("切换分支"), |ui| {
            ui.set_width(260.0);
            let hint = t("筛选分支…");
            search_with_id(ui, ui.make_persistent_id("branch-popup-search"), &mut self.branch_filter, &hint, ui.available_width());
            egui::ScrollArea::vertical().id_salt("git-branch-picker").max_height(280.0).show(ui, |ui| {
                self.branch_sections(ui, true);
            });
        })
        .response
        .on_hover_text(self.head_name());
    }

    fn commit_list(&mut self, ui: &mut Ui, work_button: bool, narrow: bool) {
        if work_button && self.sel != Sel::Work {
            let n = self.dirty_count();
            if nav_row(ui, Icon::Edit, &t("工作区更改"), (n > 0).then(|| n.to_string()), false, WARN()).clicked() {
                self.show_work();
            }
        }
        // 顶栏
        egui::Frame::new().fill(BG1()).inner_margin(egui::Margin::symmetric(12, 8)).show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            let stacked = ui.available_width() < 560.0;
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 7.;
                let search_width = if stacked { 0. } else { 248. };
                if self.compare_anchor.is_some() {
                    // Keep the toolbar and rows in place between choosing A and B.
                    ui.scope(|ui| {
                        ui.set_max_width(ui.available_width() - search_width);
                        self.comparison_banner(ui);
                    });
                } else {
                    let reserve = search_width + 52.;
                    let title_width = ui.available_width() - reserve - if self.history_refs.head.is_some() { 92. } else { 0. };
                    if title_width >= 36. {
                        let title = RichText::new(t("提交历史")).font(FontId::new(14.0, bold())).color(TEXT());
                        ui.scope(|ui| {
                            ui.set_max_width(title_width);
                            ui.add(egui::Label::new(title).truncate());
                        });
                    }
                    let n = self.commits.len();
                    self.head_controls(ui, reserve);
                    self.comparison_button(ui);
                    let available = ui.available_width() - if stacked { 0. } else { 248. };
                    if available > 32. {
                        let count = if self.loading_log && n == 0 { t("加载中…") } else { tf("{} 个提交", &[&n]) };
                        let label = if self.scope.is_none() && available >= 200. {
                            format!("{}  ·  {count}", t("全部分支"))
                        } else {
                            count
                        };
                        ui.add_sized(vec2(available.min(215.), 22.), egui::Label::new(RichText::new(label).size(11.5).color(TEXT3())).truncate());
                    }
                }
                if !stacked {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        self.history_search(ui, 230.);
                    });
                }
            });
            if let Some(branch) = self.scope.clone() {
                ui.horizontal(|ui| {
                    if ui.small_button("×").on_hover_text(t("显示全部分支")).clicked() {
                        self.scope = None;
                        self.reset_log();
                    }
                    if !branch.head && ui.add_enabled(self.busy.is_none(), egui::Button::new(t("切换…"))).clicked() {
                        self.ask_checkout(&branch);
                    }
                    ui.add(egui::Label::new(RichText::new(&branch.name).monospace().color(VIOLET())).truncate()).on_hover_text(&branch.name);
                });
                self.branch_comparison(ui, &branch);
            }
            if stacked {
                self.history_search(ui, ui.available_width());
            }
        });
        if self.commits.is_empty() {
            ui.add_space(40.0);
            ui.vertical_centered(|ui| {
                ui.label(
                    RichText::new(if self.loading_log {
                        t("正在读取提交…")
                    } else if self.query_sent.is_empty() {
                        t("没有提交")
                    } else {
                        t("没有匹配的提交")
                    })
                    .color(TEXT3()),
                );
            });
            return;
        }

        // 键盘上下切换提交
        let (up, down) = ui.input(|i| (i.key_pressed(Key::ArrowUp), i.key_pressed(Key::ArrowDown)));
        if (up || down) && ui.ctx().memory(|m| m.focused().is_none()) && self.confirm.is_none() && !self.inspecting() {
            let sel_idx = match &self.sel {
                Sel::Commit(h) => self.commit_index(h),
                _ => None,
            };
            let next = match (sel_idx, up, down) {
                (Some(i), true, _) if i > 0 => Some(i - 1),
                (Some(i), _, true) if i + 1 < self.commits.len() => Some(i + 1),
                (None, _, true) => Some(0),
                _ => None,
            };
            if let Some(k) = next {
                let h = self.commits[k].hash.clone();
                self.select_commit(&h);
                self.scroll_to_sel = true;
            }
        }

        let now = now_secs();
        let mut layout = history_ui::HistoryLayout::new(ui.available_width(), self.graph_w);
        self.graph_header(ui, &mut layout);
        let mut clicked: Option<usize> = None;
        let mut menu: Option<(usize, u8)> = None;
        let mut compare = None;
        let mut sa = egui::ScrollArea::vertical().auto_shrink([false, false]).id_salt(("git-log", self.log_scroll_id));
        let offset_id = ui.make_persistent_id(("git-log-offset", self.log_scroll_id));
        let previous = ui.data(|d| d.get_temp::<history_ui::ScrollAnchor>(offset_id)).unwrap_or_default();
        let offset = previous.offset(self, layout.height);
        if (offset - previous.offset_y).abs() > 0.1 {
            sa = sa.vertical_scroll_offset(offset);
        }
        if std::mem::take(&mut self.scroll_to_sel) {
            if let Sel::Commit(hash) = &self.sel {
                if let Some(i) = self.commit_index(hash) {
                    let vh = ui.available_height();
                    let y = i as f32 * layout.height;
                    if y < offset || y + layout.height > offset + vh {
                        sa = sa.vertical_scroll_offset((y + (layout.height - vh) * 0.5).max(0.));
                    }
                }
            }
        }
        let total = self.commits.len();
        ui.spacing_mut().item_spacing.y = 0.0; // 行之间不留缝，图谱的线才是连续的
        let out = sa.show_rows(ui, layout.height, total, |ui, range| {
            for i in range.clone() {
                let c = &self.commits[i];
                let (resp, pick_a) = self.history_row(ui, i, layout, now);
                if resp.clicked() {
                    if let Some(action) = history_compare::row_action(&c.hash, self.compare_anchor.as_deref(), pick_a) {
                        compare = Some((c.hash.clone(), action));
                    } else if resp.double_clicked() && self.history_click.as_ref().is_some_and(|(hash, at)| hash == &c.hash && Instant::now() <= *at) {
                        menu = Some((i, 2));
                    } else if !resp.double_clicked() || !matches!(self.sel, Sel::Compare(_)) {
                        clicked = Some(i);
                    }
                }
                resp.context_menu(|ui| {
                    if ui.button(t("合并预览")).clicked() {
                        menu = Some((i, 5));
                        ui.close_menu();
                    }
                    if ui.button(tr("浏览此版本")).clicked() {
                        menu = Some((i, 3));
                        ui.close_menu();
                    }
                    if ui.button(tr("分支修复矩阵")).clicked() {
                        menu = Some((i, 4));
                        ui.close_menu();
                    }
                    ui.separator();
                    if ui.button(t("复制提交哈希")).clicked() {
                        menu = Some((i, 0));
                        ui.close_menu();
                    }
                    if ui.button(t("复制提交说明")).clicked() {
                        menu = Some((i, 1));
                        ui.close_menu();
                    }
                    ui.separator();
                    if let Some(action) = history_compare::menu(ui, &c.hash, self.compare_anchor.as_deref()) {
                        compare = Some((c.hash.clone(), action));
                    }
                    ui.separator();
                    if ui.button(t("检出此提交…")).clicked() {
                        menu = Some((i, 2));
                        ui.close_menu();
                    }
                });
            }
            // 滚到底自动加载更多
            if range.end >= total && self.atlas.has_more && total >= self.limit && !self.loading_log {
                self.limit += PAGE;
                self.load_log();
            }
        });
        let anchor = history_ui::ScrollAnchor::new(&self.commits, out.state.offset.y, layout.height);
        ui.data_mut(|d| d.insert_temp(offset_id, anchor));
        if let Some(i) = clicked {
            let hash = self.commits[i].hash.clone();
            let delay = Duration::from_secs_f64(ui.ctx().options(|o| o.input_options.max_double_click_delay));
            self.history_click = Some((hash.clone(), Instant::now() + delay));
            if narrow {
                ui.ctx().request_repaint_after(delay);
            }
            self.select_commit(&hash);
        }
        if let Some((hash, action)) = compare {
            self.compare_action(hash, action);
            return;
        }
        if menu.is_some() {
            self.history_click = None;
        } else if self.history_click.as_ref().is_some_and(|(_, at)| Instant::now() >= *at) {
            let (hash, _) = self.history_click.take().unwrap();
            if narrow && self.sel == Sel::Commit(hash) {
                self.show_narrow_commit = true;
                ui.ctx().request_repaint();
            }
        }
        if let Some((i, what)) = menu {
            let c = &self.commits[i];
            match what {
                0 => {
                    ui.ctx().copy_text(c.hash.clone());
                    self.toast(t("已复制"), OK());
                }
                1 => {
                    ui.ctx().copy_text(c.subject.clone());
                    self.toast(t("已复制"), OK());
                }
                5 => self.start_merge_preview(c.hash.clone()),
                3 | 4 => self.open_tool(if what == 3 { Tool::Archive } else { Tool::Matrix }, Some(c.hash.clone())),
                _ => {
                    self.request_history_checkout(c.hash.clone());
                }
            }
        }
    }

    // ------------------------------------------------------------ 右侧：提交详情

    fn commit_panel(&mut self, ui: &mut Ui, hash: &str) {
        let Some(c) = self.visible_commit(hash).cloned() else {
            ui.add_space(20.0);
            ui.label(RichText::new(t("加载中…")).color(TEXT3()));
            return;
        };
        let now = now_secs();
        let mut open: Option<(String, Option<String>)> = None;
        let mut jump: Option<String> = None;
        let mut cmp: Option<git::FileChange> = None;
        let mut compare = None;
        let mut scroll = egui::ScrollArea::vertical().auto_shrink([false, false]).id_salt("git-commit-detail");
        let detail_id = ui.make_persistent_id("git-detail-hash");
        let key = egui::Id::new(hash);
        if ui.data(|d| d.get_temp::<egui::Id>(detail_id)) != Some(key) {
            ui.data_mut(|d| d.insert_temp(detail_id, key));
            scroll = scroll.vertical_scroll_offset(0.);
        }
        scroll.show(ui, |ui| {
            egui::Frame::new()
                .inner_margin(egui::Margin {
                    left: 16,
                    right: 14,
                    top: 14,
                    bottom: 10,
                })
                .show(ui, |ui| {
                    ui.label(RichText::new(&c.subject).font(FontId::new(15.0, bold())).color(TEXT()));
                    ui.add_space(10.0);
                    ui.horizontal(|ui| {
                        let (r, _) = ui.allocate_exact_size(vec2(34.0, 34.0), Sense::hover());
                        avatar(ui.painter(), r.center(), &c.author, 16.0);
                        ui.vertical(|ui| {
                            ui.spacing_mut().item_spacing.y = 2.0;
                            ui.add(egui::Label::new(RichText::new(&c.author).strong().color(TEXT())).truncate()).on_hover_text(&c.email);
                            let time = format!("{}  ·  {}", absolute(c.time), relative(now, c.time));
                            ui.add(egui::Label::new(RichText::new(&time).size(11.5).color(TEXT3())).truncate()).on_hover_text(time);
                        });
                    });
                    ui.add_space(10.0);
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
                        let short = &c.hash[..10.min(c.hash.len())];
                        if hash_chip(ui, short, ACCENT()).on_hover_text(t("点击复制完整哈希")).clicked() {
                            ui.ctx().copy_text(c.hash.clone());
                            self.events.push(GitEvt::Toast(t("已复制"), OK()));
                        }
                        ui.menu_button(t("比较"), |ui| {
                            compare = history_compare::menu(ui, hash, self.compare_anchor.as_deref());
                        });
                        if icon_button(ui, Icon::Folder, tr("浏览此版本"), false).clicked() {
                            self.open_tool(Tool::Archive, Some(c.hash.clone()));
                        }
                        if icon_button(ui, Icon::Relations, tr("分支修复矩阵"), false).clicked() {
                            self.open_tool(Tool::Matrix, Some(c.hash.clone()));
                        }
                        if ui.small_button(t("合并预览")).clicked() {
                            self.start_merge_preview(c.hash.clone());
                        }
                        if ui.small_button(RichText::new(t("AI 评审")).color(VIOLET())).clicked() {
                            self.review_selected();
                        }
                        self.evidence_button(ui, hash);
                        if ui.small_button(t("检出此提交…")).clicked() {
                            self.request_history_checkout(c.hash.clone());
                        }
                        for p in &c.parents {
                            let r = hash_chip(ui, &format!("← {}", &p[..7.min(p.len())]), TEXT3()).on_hover_text(t("父提交，点击跳转"));
                            if r.clicked() {
                                jump = Some(p.clone());
                            }
                        }
                    });
                    if !c.refs.is_empty() {
                        ui.add_space(6.0);
                        self.history_refs.detail_labels(ui, &c.refs);
                    }
                    if let Some(point) = self.ops.sizes.iter().rev().find(|p| p.hash == c.hash) {
                        ui.add_space(6.);
                        let footprint = format!("ROM {:.1} KiB   RAM {:.1} KiB", point.rom as f64 / 1024., point.ram as f64 / 1024.);
                        if hash_chip(ui, &footprint, VIOLET()).on_hover_text(t("固件发布")).clicked() {
                            self.release_commit(hash);
                        }
                    }
                    if let Some(detail) = &self.info {
                        let body = detail.info.body.trim();
                        let rest = body.strip_prefix(c.subject.trim()).unwrap_or(body).trim();
                        if !rest.is_empty() {
                            ui.add_space(10.0);
                            egui::Frame::new().fill(BG2()).corner_radius(R_WIDGET).inner_margin(egui::Margin::same(10)).show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                ui.label(RichText::new(rest).size(12.5).color(TEXT2()));
                            });
                        }
                    }
                });
            let r = ui.available_rect_before_wrap();
            ui.painter().hline(r.x_range(), r.top(), st(1.0, LINE()));
            ui.add_space(8.0);
            let Some(detail) = &self.info else {
                ui.horizontal(|ui| {
                    ui.add_space(16.0);
                    ui.spinner();
                    ui.label(RichText::new(t("读取改动的文件…")).color(TEXT3()));
                });
                return;
            };
            detail.file_summary(ui);
            let info = &detail.info;
            ui.add_space(4.0);
            ui.spacing_mut().item_spacing.y = 0.0;
            let visible = history_ui::visible_files(ui, info.files.len());
            ui.add_space(visible.start as f32 * history_ui::FILE_HEIGHT);
            ui.skip_ahead_auto_ids(visible.start);
            for f in &info.files[visible.clone()] {
                let active = self.file_sel.as_deref() == Some(f.path.as_str());
                let r = file_row(ui, f.status, &f.path, f.adds, f.dels, active);
                if r.clicked() {
                    open = Some((f.path.clone(), f.old_path.clone()));
                }
                let r = match &f.old_path {
                    Some(o) => r.on_hover_text(format!("{o} → {}", f.path)),
                    None => r,
                };
                r.context_menu(|ui| {
                    if ui.button(t("在比较页中比较")).clicked() {
                        cmp = Some(f.clone());
                        ui.close_menu();
                    }
                });
            }
            ui.add_space((info.files.len() - visible.end) as f32 * history_ui::FILE_HEIGHT);
            // Read the first patch only when its preview actually scrolls into
            // view. Reuse the map's cache and background read limit.
            if self.diff.is_none() && ui.next_widget_position().y < ui.clip_rect().bottom() {
                if let Some(path) = info.files.first().map(|f| f.path.clone()) {
                    ui.add_space(12.);
                    egui::Frame::new().fill(BG0()).corner_radius(7.).inner_margin(8.).outer_margin(8.).show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal(|ui| {
                            if icon_button(ui, Icon::Maximize, &t("文件差异"), false).clicked() {
                                open = Some((path.clone(), None));
                            }
                            ui.add(egui::Label::new(RichText::new(&path).monospace().color(TEXT2())).truncate()).on_hover_text(&path);
                        });
                        ui.add_space(6.);
                        self.ensure_snippet(hash.to_owned(), path.clone());
                        self.render_snippet(ui, hash, &path, 174.);
                    });
                }
            }
        });
        if let (Some(f), Some(root)) = (cmp, self.root.clone()) {
            // 父提交的版本 ↔ 这个提交的版本；新增 / 删除的一边是空文件
            let name = f.path.rsplit('/').next().unwrap_or(&f.path).to_string();
            let short = &c.hash[..c.hash.len().min(8)];
            let old = f.old_path.clone().unwrap_or_else(|| f.path.clone());
            let a = crate::compareview::git_blob(&root, &format!("{}^:{old}", c.hash)).unwrap_or_default();
            let b = crate::compareview::git_blob(&root, &format!("{}:{}", c.hash, f.path)).unwrap_or_default();
            let pa = crate::compareview::temp_file(&name, &a);
            let pb = crate::compareview::temp_file(&name, &b);
            self.events.push(GitEvt::Compare(pa, Some(format!("{name} ({short}^)")), pb, Some(format!("{name} ({short})"))));
        }
        if let Some(h) = jump {
            self.reveal_commit(&h);
        }
        if let Some(action) = compare {
            self.compare_action(hash.to_owned(), action);
            return;
        }
        if let Some((path, _)) = open {
            let title = c.subject.clone();
            let h = c.hash.clone();
            let p2 = path.clone();
            self.open_diff(title, path, None, move |r| git::commit_diff(&r, &h, &p2).map(|text| (text, 0)));
        }
    }

    // ------------------------------------------------------------ 右侧：工作区更改

    fn work_panel(&mut self, ui: &mut Ui) {
        let mut open: Option<StatusFile> = None;
        let mut to_code: Option<String> = None;
        let mut work_cmp: Option<(String, bool)> = None;
        egui::Frame::new()
            .inner_margin(egui::Margin {
                left: 16,
                right: 14,
                top: 14,
                bottom: 8,
            })
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(t("工作区更改")).font(FontId::new(15.0, bold())).color(TEXT()));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if icon_button(ui, Icon::Refresh, &t("刷新"), false).clicked() {
                            self.load_status();
                        }
                        if let Some(label) = &self.busy {
                            ui.spinner().on_hover_text(label);
                        } else if self.status.as_ref().is_some_and(|s| s.files.iter().any(|f| f.y != ' ' || f.x == '?')) {
                            self.stage_all_button(ui);
                        }
                    });
                });
                if let Some(s) = &self.status {
                    ui.add(egui::Label::new(RichText::new(&s.branch).font(FontId::new(11.5, FontFamily::Monospace)).color(ACCENT())).truncate())
                        .on_hover_text(&s.branch);
                }
            });
        let Some(st_) = self.status.clone() else { return };
        if st_.files.is_empty() {
            ui.add_space(30.0);
            ui.vertical_centered(|ui| {
                ui.label(RichText::new("✓").size(28.0).color(OK()));
                ui.label(RichText::new(t("工作区很干净，没有未提交的更改")).color(TEXT2()));
            });
            return;
        }
        self.commit_box(ui);
        egui::Frame::new().inner_margin(egui::Margin::symmetric(14, 2)).show(ui, |ui| {
            search_box(ui, &mut self.work_filter, &t("筛选文件名…"), ui.available_width());
        });
        let filter = self.work_filter.trim().to_lowercase();
        let mut groups = [Vec::new(), Vec::new(), Vec::new(), Vec::new()];
        for file in &st_.files {
            if !filter.is_empty() && !file.path.to_lowercase().contains(&filter) {
                continue;
            }
            if is_conflict(file) {
                groups[0].push(file);
            } else if file.x == '?' {
                groups[3].push(file);
            } else {
                if file.x != ' ' {
                    groups[1].push(file);
                }
                if file.y != ' ' {
                    groups[2].push(file);
                }
            }
        }
        if groups.iter().all(Vec::is_empty) {
            ui.add_space(14.0);
            ui.vertical_centered(|ui| ui.label(RichText::new(t("没有匹配项")).color(TEXT3())));
            return;
        }
        egui::ScrollArea::vertical().id_salt("git-work-files").auto_shrink([false, false]).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            for (group, (title, files)) in [t("合并冲突"), t("已暂存"), t("未暂存"), t("未跟踪")].into_iter().zip(groups).enumerate() {
                if files.is_empty() {
                    continue;
                }
                ui.add_space(6.0);
                let open_group = &mut self.work_groups_open[group];
                if section_header(ui, &title, files.len(), *open_group || !filter.is_empty()).clicked() {
                    *open_group = !*open_group;
                }
                if !*open_group && filter.is_empty() {
                    continue;
                }
                for f in files {
                    let conflict = group == 0;
                    let staged = group == 1;
                    let code = match group {
                        0 => '!',
                        1 => f.x,
                        2 => f.y,
                        _ => '?',
                    };
                    let active = self.file_sel.as_deref() == Some(f.path.as_str());
                    let r = if conflict {
                        file_row(ui, code, &f.path, None, None, active)
                    } else {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 0.0;
                            let w = ui.available_width();
                            let r = ui
                                .allocate_ui_with_layout(vec2((w - 44.0).max(0.0), 24.0), egui::Layout::top_down(egui::Align::Min), |ui| {
                                    file_row(ui, code, &f.path, None, None, active)
                                })
                                .inner;
                            let enabled = self.busy.is_none() && !self.ops.checking;
                            let tone = if staged { WARN() } else { OK() };
                            let button = egui::Button::new(RichText::new(if staged { "−" } else { "+" }).font(FontId::new(15.0, mono_bold())).color(tone))
                                .fill(tone.gamma_multiply(0.11))
                                .stroke(egui::Stroke::NONE)
                                .corner_radius(R_WIDGET)
                                .min_size(vec2(24.0, 20.0));
                            if ui.add_enabled(enabled, button).on_hover_text(t(if staged { "取消暂存" } else { "暂存" })).clicked() {
                                self.stage_file(f, staged);
                            }
                            r
                        })
                        .inner
                    };
                    let r = r.on_hover_text(&f.path);
                    if r.clicked() {
                        // 冲突文件单击直接进三方合并
                        if conflict {
                            work_cmp = Some((f.path.clone(), true));
                        } else {
                            open = Some(f.clone());
                        }
                    }
                    let r = if conflict { r.on_hover_text(t("单击用三方合并解决冲突")) } else { r };
                    r.context_menu(|ui| {
                        if !conflict {
                            self.file_ops_menu(ui, f);
                        }
                        if conflict && ui.button(t("解决冲突（三方合并）")).clicked() {
                            work_cmp = Some((f.path.clone(), true));
                            ui.close_menu();
                        }
                        if f.x != '?' && !conflict && ui.button(t("与 HEAD 比较")).clicked() {
                            work_cmp = Some((f.path.clone(), false));
                            ui.close_menu();
                        }
                        if ui.button(t("在代码查看中打开")).clicked() {
                            to_code = Some(f.path.clone());
                            ui.close_menu();
                        }
                        if ui.button(t("复制路径")).clicked() {
                            ui.ctx().copy_text(f.path.clone());
                            ui.close_menu();
                        }
                    });
                }
            }
        });
        if let Some(f) = open {
            self.open_work_diff(f);
        }
        if let (Some(p), Some(root)) = (to_code, &self.root) {
            self.events.push(GitEvt::OpenFile(root.join(p), 0));
        }
        if let (Some((p, conflict)), Some(root)) = (work_cmp, self.root.clone()) {
            if conflict {
                self.events.push(GitEvt::Conflict(root, p));
            } else {
                let name = p.rsplit('/').next().unwrap_or(&p).to_string();
                let head = crate::compareview::git_blob(&root, &format!("HEAD:{p}")).unwrap_or_default();
                let ph = crate::compareview::temp_file(&name, &head);
                self.events.push(GitEvt::Compare(ph, Some(format!("{name} (HEAD)")), root.join(&p), None));
            }
        }
    }

    // ------------------------------------------------------------ 差异

    fn open_work_diff(&mut self, file: git::StatusFile) {
        let work = (file.x != '?').then(|| file.clone());
        self.open_diff(t("工作区更改"), file.path.clone(), work, move |r| git::worktree_diff(&r, &file));
    }

    fn load_work_diff(&mut self, file: git::StatusFile) {
        let Some(diff) = self.diff.as_mut() else { return };
        diff.work = (file.x != '?').then(|| file.clone());
        diff.loading = true;
        self.diff_gen += 1;
        let g = self.diff_gen;
        self.spawn(move |r| Msg::Diff(g, git::worktree_diff(&r, &file).map(DiffContent::prepare)));
    }

    /// 第 k 块的补丁（文件头 + 这一块）
    fn hunk_patch(raw: &str, k: usize) -> Option<String> {
        let mut head = String::new();
        let mut in_head = false;
        let mut n = 0;
        let mut out: Option<String> = None;
        for l in raw.split_inclusive('\n') {
            if l.starts_with("diff --git") {
                if out.is_some() {
                    break;
                }
                head.clear();
                in_head = true;
            }
            if l.starts_with("@@") {
                if out.is_some() {
                    break;
                }
                in_head = false;
                if n == k {
                    out = Some(head.clone());
                }
                n += 1;
            }
            if in_head {
                head.push_str(l);
            } else if let Some(o) = out.as_mut() {
                o.push_str(l);
            }
        }
        out.filter(|p| p.contains("+++ ") || p.contains("--- "))
    }

    fn stage_hunk(&mut self, k: usize, staged: bool) {
        let Some(d) = self.diff.as_ref() else { return };
        if d.loading || d.err.is_some() || self.busy.is_some() {
            return;
        }
        let Some(patch) = Self::hunk_patch(&d.raw, k) else { return };
        let tmp = std::env::temp_dir().join(format!("qccom-hunk-{}.patch", std::process::id()));
        if std::fs::write(&tmp, patch).is_err() {
            return;
        }
        let mut args = vec!["apply".to_string(), "--cached".to_string(), "--recount".to_string()];
        if staged {
            args.push("-R".into());
        }
        args.push(tmp.to_string_lossy().into_owned());
        self.run_op(if staged { t("取消暂存此块") } else { t("暂存此块") }.to_string(), args);
    }

    fn diff_view(&mut self, ui: &mut Ui) {
        let mut hunk_act: Option<(usize, bool)> = None;
        self.diff_view_inner(ui, &mut hunk_act);
        if let Some((k, staged)) = hunk_act {
            self.stage_hunk(k, staged);
        }
    }

    fn diff_view_inner(&mut self, ui: &mut Ui, hunk_act: &mut Option<(usize, bool)>) {
        let Some(d) = self.diff.as_mut() else { return };
        let trace = self
            .blame_target
            .as_ref()
            .filter(|target| matches!(&self.sel, Sel::Commit(hash) if hash == &target.commit.hash) && d.path == target.path && d.work.is_none());
        let mut to_code = None;
        let comparison = matches!(self.sel, Sel::Compare(_));
        let back = d.title_bar(ui, comparison, trace.map(|t| t.line), &mut to_code);
        if d.loading && d.lines.is_empty() {
            ui.add_space(30.0);
            ui.vertical_centered(|ui| ui.spinner());
        } else if let Some(e) = &d.err {
            ui.add_space(30.0);
            ui.vertical_centered(|ui| ui.label(RichText::new(e).color(ERR())));
        } else if d.lines.is_empty() {
            ui.add_space(30.0);
            ui.vertical_centered(|ui| ui.label(RichText::new(t("没有文本差异（可能是二进制文件或只改了权限）")).color(TEXT3())));
        } else {
            d.body(ui, self.diff_scroll_id, trace.map(|t| t.line), comparison, &mut to_code, hunk_act);
        }
        if let Some(panel) = d.reader.register_request.take() {
            self.inspector = Some(Box::new(Inspector::Registers(panel)));
        }
        let path = d.path.clone();
        if back {
            self.diff = None;
            self.file_sel = None;
        }
        if let (Some(line), Some(root)) = (to_code, &self.root) {
            let (p, row) = if let Some(t) = trace {
                (t.current_path.clone(), if line == t.line as usize { t.current_line } else { line.saturating_sub(1) })
            } else {
                (root.join(&path), line.saturating_sub(1))
            };
            if p.exists() {
                self.events.push(GitEvt::OpenFile(p, row));
            } else {
                self.toast(t("文件在工作区里已不存在"), WARN());
            }
        }
    }

    fn occupied_worktree_modal(&mut self, ctx: &egui::Context) {
        let Some((branch, path)) = &self.occupied_worktree else { return };
        let mut refresh = false;
        let mut close = false;
        let dialog = egui::Modal::new(egui::Id::new("git-occupied-worktree")).show(ctx, |ui| {
            ui.set_max_width(420.0);
            ui.heading(branch.as_str());
            ui.label(tf("该分支已在工作树 {} 中使用。可打开该目录继续工作，或先在其中切换到其他分支。", &[path]));
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if ui.button(t("复制路径")).clicked() {
                    ctx.copy_text(path.clone());
                }
                if ui.button(t("刷新")).clicked() {
                    refresh = true;
                }
                if ui.button(t("关闭")).clicked() {
                    close = true;
                }
            });
        });
        if refresh || close || dialog.should_close() {
            self.occupied_worktree = None;
        }
        if refresh {
            self.load_branches();
        }
    }

    fn confirm_modal(&mut self, ctx: &egui::Context) {
        let Some(c) = &mut self.confirm else { return };
        // A chooser can open this confirmation during the same input pass.
        // Accept actions only after the opening gesture (including key repeat) has ended.
        let armed = c.input_armed;
        if !armed {
            c.input_armed = ctx.input(|i| !i.pointer.any_down() && [Key::Enter, Key::Space, Key::Escape].iter().all(|&key| !i.key_down(key)));
        }
        let mut done: Option<bool> = None;
        let dialog = egui::Modal::new(egui::Id::new("git-confirm"))
            .frame(egui::Frame::popup(&ctx.style()).inner_margin(egui::Margin::same(20)).corner_radius(R_CARD))
            .show(ctx, |ui| {
                ui.set_width(420.0);
                ui.horizontal(|ui| {
                    let (r, _) = ui.allocate_exact_size(vec2(18.0, 18.0), Sense::hover());
                    draw_icon(ui.painter(), r, Icon::Branch, VIOLET());
                    ui.label(RichText::new(&c.title).font(FontId::new(15.0, bold())).color(TEXT()));
                });
                ui.add_space(10.0);
                ui.label(RichText::new(&c.body).color(TEXT2()));
                ui.add_space(8.0);
                ui.label(RichText::new(format!("git {}", c.args.join(" "))).font(FontId::new(11.5, FontFamily::Monospace)).color(TEXT3()));
                ui.add_space(16.0);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui
                        .add(egui::Button::new(RichText::new(&c.ok).color(ON_ACCENT()).strong()).fill(VIOLET()).min_size(vec2(90.0, 30.0)))
                        .clicked()
                        || ui.input(|i| i.key_pressed(Key::Enter))
                    {
                        done = Some(true);
                    }
                    if ui.add(egui::Button::new(t("取消")).min_size(vec2(80.0, 30.0))).clicked() {
                        done = Some(false);
                    }
                });
            });
        let dismiss = dialog.should_close();
        if !armed {
            return;
        }
        if dismiss {
            done = Some(false);
        }
        match done {
            Some(true) => {
                let c = self.confirm.take().unwrap();
                self.run_checked_op(c.label, c.args, c.history_tip);
            }
            Some(false) => self.confirm = None,
            None => {}
        }
    }
}

// ---------------------------------------------------------------- 绘制

fn draw_graph_row(p: &egui::Painter, rect: Rect, g: &GraphRow, merge: bool, head: bool, active: bool, step: f32) {
    use egui::emath::GuiRounding;
    let x = |l: usize| (rect.left() + 15. + l as f32 * step).round_to_pixels(p.pixels_per_point());
    let palette = lane_colors();
    let lane_col = |l: usize| palette[l % palette.len()];
    let (y0, yc, y1) = (rect.top(), rect.center().y, rect.bottom());
    let inside = |lane| x(lane) >= p.clip_rect().left() - 8. && x(lane) <= p.clip_rect().right() + 8.;
    for &l in &g.pass {
        if inside(l) {
            p.vline(x(l), y0..=y1, st(2.1, lane_col(l).gamma_multiply(0.86)));
        }
    }
    let w = if active || g.first_parent { 2.65 } else { 2.1 };
    let curve = |a: egui::Pos2, b: egui::Pos2, l: usize| {
        if a.x.max(b.x) < p.clip_rect().left() || a.x.min(b.x) > p.clip_rect().right() {
            return;
        }
        let tone = lane_col(if l == 0 { g.lane } else { l });
        if (a.x - b.x).abs() < 0.5 {
            p.line_segment([a, b], st(w, tone));
        } else {
            let dy = (b.y - a.y) * 0.67;
            let points = [a, pos2(a.x, a.y + dy), pos2(b.x, b.y - dy), b];
            for stroke in [st(w + 3., BG0()), st(w, tone)] {
                p.add(CubicBezierShape::from_points_stroke(points, false, Color32::TRANSPARENT, stroke));
            }
        }
    };
    let c = pos2(x(g.lane), yc);
    for &l in &g.into {
        curve(pos2(x(l), y0), c, l);
    }
    for &l in &g.out {
        curve(c, pos2(x(l), y1), l);
    }
    if g.missing > 0 {
        for n in [10., 15.] {
            p.vline(c.x + if g.out.is_empty() { 0. } else { 5. }, yc + n..=(yc + n + 2.).min(y1), st(1.5, TEXT3()));
        }
    }
    let tone = if head { ACCENT() } else { lane_col(g.lane) };
    if inside(g.lane) {
        paint_commit(p, c, tone, g.tag, merge, head, active);
    }
}

fn paint_commit(p: &egui::Painter, c: egui::Pos2, tone: Color32, tag: bool, merge: bool, head: bool, active: bool) {
    if active {
        p.circle_filled(c, 15., tone.gamma_multiply(0.08));
        p.circle(c, 10.8, tone.gamma_multiply(0.14), st(1., tone.gamma_multiply(0.51)));
    }
    if tag {
        p.add(egui::Shape::convex_polygon(
            vec![c + vec2(0., -8.), c + vec2(8., 0.), c + vec2(0., 8.), c + vec2(-8., 0.)],
            BG0(),
            st(2., tone),
        ));
        p.circle_filled(c, 2.35, tone);
    } else if head || active || merge {
        let radius = if head || active { 7.2 } else { 5.8 };
        p.circle(c, radius, BG0(), st(2.2, tone));
        p.circle_filled(c, radius - 3.4, tone);
    } else {
        p.circle(c, 5., tone, st(1.4, BG0()));
    }
}

fn avatar(p: &egui::Painter, c: egui::Pos2, name: &str, r: f32) {
    let h = name.bytes().fold(7u32, |a, b| a.wrapping_mul(31).wrapping_add(b as u32));
    let col = lane_colors()[(h as usize) % 8];
    p.circle_filled(c, r, col.gamma_multiply(0.22));
    let ch = name.chars().next().map(|c| c.to_uppercase().to_string()).unwrap_or_default();
    p.text(c, Align2::CENTER_CENTER, ch, FontId::new(r * 1.05, bold()), col);
}

/// 带放大镜图标的搜索框，返回内容是否改变
fn search_box(ui: &mut Ui, v: &mut String, hint: &str, w: f32) -> bool {
    search_with_id(ui, egui::Id::new(("search-box", hint)), v, hint, w)
}

fn search_with_id(ui: &mut Ui, id: egui::Id, v: &mut String, hint: &str, w: f32) -> bool {
    let (rect, _) = ui.allocate_exact_size(vec2(w, 28.0), Sense::hover());
    let focused = ui.memory(|m| m.has_focus(id));
    ui.painter()
        .rect(rect, R_WIDGET, BG2(), st(1.0, if focused { ACCENT().gamma_multiply(0.7) } else { LINE() }), egui::StrokeKind::Inside);
    draw_icon(ui.painter(), Rect::from_center_size(pos2(rect.left() + 15.0, rect.center().y), vec2(13.0, 13.0)), Icon::Search, TEXT3());
    let mut cleared = false;
    let mut right = rect.right() - 6.0;
    if !v.is_empty() && w >= 88.0 {
        let clear = Rect::from_center_size(pos2(rect.right() - 15.0, rect.center().y), vec2(22.0, 22.0));
        let button = ui
            .interact(clear, id.with("clear"), Sense::click())
            .on_hover_text(t("清空搜索"))
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        let hot = button.hovered() || button.has_focus();
        if hot {
            ui.painter().rect_filled(clear, R_WIDGET, BG3());
        }
        draw_icon(ui.painter(), clear.shrink(5.0), Icon::Close, if hot { TEXT() } else { TEXT3() });
        if button.clicked() {
            v.clear();
            ui.memory_mut(|m| m.request_focus(id));
            cleared = true;
        }
        right = clear.left() - 3.0;
    }
    let inner = Rect::from_min_max(pos2(rect.left() + 28.0, rect.top()), pos2(right, rect.bottom()));
    let r = ui.put(
        inner,
        egui::TextEdit::singleline(v)
            .id(id)
            .hint_text(hint)
            .frame(false)
            .vertical_align(egui::Align::Center)
            .margin(vec2(0.0, 5.0)),
    );
    cleared || r.changed()
}

fn hash_chip(ui: &mut Ui, s: &str, col: Color32) -> egui::Response {
    let b = egui::Button::new(RichText::new(s).font(FontId::new(11.5, FontFamily::Monospace)).color(col))
        .fill(BG2())
        .stroke(st(1.0, LINE()))
        .corner_radius(CornerRadius::same(5))
        .min_size(vec2(0.0, 22.0));
    let r = ui.add(b);
    if r.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    r
}

fn list_selection(p: &egui::Painter, rect: Rect, response: &egui::Response, active: bool, color: Color32) {
    let bounds = rect.shrink2(vec2(4.0, 1.0));
    if active {
        p.rect_filled(bounds, R_WIDGET, color.gamma_multiply(if response.hovered() { 0.19 } else { 0.13 }));
        p.rect_filled(Rect::from_min_size(bounds.min + vec2(1.0, 4.0), vec2(2.5, bounds.height() - 8.0)), 2.0, color);
    } else if response.hovered() {
        p.rect_filled(bounds, R_WIDGET, tint(12));
    }
    if response.has_focus() {
        p.rect_stroke(bounds, R_WIDGET, st(1.0, color), egui::StrokeKind::Inside);
    }
}

fn nav_row(ui: &mut Ui, icon: Icon, label: &str, badge: Option<String>, active: bool, col: Color32) -> egui::Response {
    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 28.0), Sense::click());
    let p = ui.painter();
    list_selection(p, r, &resp, active, ACCENT());
    draw_icon(
        p,
        Rect::from_center_size(pos2(r.left() + 20.0, r.center().y), vec2(14.0, 14.0)),
        icon,
        if active { ACCENT() } else { TEXT2() },
    );
    p.text(
        pos2(r.left() + 36.0, r.center().y),
        Align2::LEFT_CENTER,
        label,
        FontId::proportional(13.0),
        if active { TEXT() } else { TEXT2() },
    );
    if let Some(b) = badge {
        let g = p.layout_no_wrap(b, FontId::new(10.5, mono_bold()), col);
        let br = Rect::from_center_size(pos2(r.right() - 14.0 - g.size().x / 2.0, r.center().y), vec2(g.size().x + 12.0, 16.0));
        p.rect_filled(br, CornerRadius::same(8), col.gamma_multiply(0.16));
        p.galley(br.center() - g.size() / 2.0, g, col);
    }
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    resp
}

fn section_header(ui: &mut Ui, title: &str, n: usize, open: bool) -> egui::Response {
    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 26.0), Sense::click());
    let p = ui.painter();
    let hot = resp.hovered() || resp.has_focus();
    if hot {
        p.rect_filled(r.shrink2(vec2(4.0, 1.0)), R_WIDGET, tint(12));
    }
    chevron(p, pos2(r.left() + 14.0, r.center().y), open, if hot { ACCENT() } else { TEXT3() });
    let count = p.layout_no_wrap(n.to_string(), FontId::new(10.5, mono_bold()), TEXT2());
    let badge = Rect::from_center_size(pos2(r.right() - 19.0 - count.size().x * 0.5, r.center().y), vec2(count.size().x + 12.0, 16.0));
    p.rect_filled(badge, R_WIDGET, BG3());
    p.galley(badge.center() - count.size() * 0.5, count, TEXT2());
    let label = p.with_clip_rect(Rect::from_min_max(r.min, pos2(badge.left() - 5.0, r.bottom()))).text(
        pos2(r.left() + 26.0, r.center().y),
        Align2::LEFT_CENTER,
        title,
        FontId::new(11.5, bold()),
        if hot { TEXT() } else { TEXT2() },
    );
    if label.right() + 20.0 < badge.left() {
        p.hline((label.right() + 10.0)..=(badge.left() - 8.0), r.center().y, st(1.0, LINE()));
    }
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// Keep the remote prefix and the distinguishing suffix when a ref is too long.
fn draw_ref_name(p: &egui::Painter, rect: Rect, name: &str, font: FontId, color: Color32) {
    if rect.width() <= 0.0 {
        return;
    }
    let mut galley = p.layout_no_wrap(name.to_owned(), font.clone(), color);
    if galley.size().x > rect.width() && !galley.rows.is_empty() {
        let glyphs = &galley.rows[0].glyphs;
        let budget = (rect.width() - p.layout_no_wrap("…".into(), font.clone(), color).size().x - 2.0).max(0.0);
        let prefix = glyphs.iter().take_while(|g| g.max_x() <= budget * 0.4).count();
        let used = glyphs.get(..prefix).and_then(|s| s.last()).map_or(0.0, |g| g.max_x());
        let suffix = glyphs.partition_point(|g| g.pos.x < galley.size().x - (budget - used));
        let short: String = glyphs[..prefix]
            .iter()
            .map(|g| g.chr)
            .chain(std::iter::once('…'))
            .chain(glyphs[suffix..].iter().map(|g| g.chr))
            .collect();
        galley = p.layout_no_wrap(short, font, color);
    }
    p.with_clip_rect(rect).galley(pos2(rect.left(), rect.center().y - galley.size().y / 2.0), galley, color);
}

fn branch_row(ui: &mut Ui, b: &Branch, active: bool, picker: bool) -> egui::Response {
    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), BRANCH_ROW_H), Sense::click());
    let p = ui.painter();
    list_selection(p, r, &resp, active, VIOLET());
    let x = r.left() + 30.0;
    let ic = Rect::from_center_size(pos2(x, r.center().y), vec2(13.0, 13.0));
    let col = match b.kind {
        RefKind::Local => OK(),
        RefKind::Remote => VIOLET(),
        RefKind::Tag => WARN(),
    };
    if b.head {
        p.circle_filled(ic.center(), 4.0, ACCENT());
        p.circle_stroke(ic.center(), 7.0, st(1.0, ACCENT().gamma_multiply(0.4)));
    } else if b.kind == RefKind::Tag {
        let c = ic.center();
        p.add(egui::Shape::convex_polygon(
            vec![c + vec2(0.0, -4.5), c + vec2(4.5, 0.0), c + vec2(0.0, 4.5), c + vec2(-4.5, 0.0)],
            col.gamma_multiply(0.25),
            st(1.0, col),
        ));
    } else {
        draw_icon(p, ic, Icon::Branch, col.gamma_multiply(0.85));
    }
    // 右侧：领先 / 落后，或者最后提交时间
    let mut right = r.right() - 12.0;
    let small = FontId::new(10.5, FontFamily::Monospace);
    if b.gone {
        let g = p.layout_no_wrap(t("上游已删"), FontId::proportional(10.5), ERR());
        right -= g.size().x;
        p.galley(pos2(right, r.center().y - g.size().y / 2.0), g, ERR());
        right -= 8.0;
    } else {
        for (n, arrow, c) in [(b.behind, "↓", WARN()), (b.ahead, "↑", OK())] {
            if n > 0 {
                let g = p.layout_no_wrap(format!("{arrow}{n}"), small.clone(), c);
                let br = Rect::from_min_max(pos2(right - g.size().x - 10.0, r.center().y - 8.0), pos2(right, r.center().y + 8.0));
                if br.left() < x + 78. {
                    continue;
                }
                p.rect_filled(br, CornerRadius::same(8), c.gamma_multiply(0.14));
                p.galley(br.center() - g.size() / 2.0, g, c);
                right = br.left() - 4.0;
            }
        }
        if b.head && right - x >= 140. {
            let badge = Rect::from_center_size(pos2(right - 20., r.center().y), vec2(40., 16.));
            p.rect_filled(badge, 4., ACCENT().gamma_multiply(0.14));
            p.text(badge.center(), Align2::CENTER_CENTER, "HEAD", FontId::new(10.5, mono_bold()), ACCENT());
            right -= 46.;
        } else if b.ahead == 0 && b.behind == 0 && b.time > 0 {
            let g = p.layout_no_wrap(relative(now_secs(), b.time), FontId::proportional(10.5), TEXT3());
            if right - g.size().x - x >= 134.0 {
                right -= g.size().x;
                p.galley(pos2(right, r.center().y - g.size().y / 2.0), g, TEXT3());
                right -= 8.0;
            }
        }
    }
    let name_r = Rect::from_min_max(pos2(x + 12.0, r.top()), pos2(right, r.bottom()));
    let font = if b.head { FontId::new(12.5, mono_bold()) } else { FontId::new(12.5, FontFamily::Monospace) };
    draw_ref_name(
        p,
        name_r,
        &b.name,
        font,
        if b.head {
            ACCENT()
        } else if active || resp.hovered() {
            TEXT()
        } else {
            TEXT2()
        },
    );
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    resp.on_hover_ui(|ui| {
        ui.set_max_width(380.);
        let category = match b.kind {
            RefKind::Local => t("本地分支"),
            RefKind::Remote => t("远程分支"),
            RefKind::Tag => t("标签"),
        };
        ui.horizontal_wrapped(|ui| {
            ui.colored_label(col, category);
            if b.head {
                ui.colored_label(ACCENT(), "HEAD");
            }
            if b.time > 0 {
                ui.weak(absolute(b.time));
            }
        });
        ui.strong(&b.name);
        if !b.upstream.is_empty() {
            if b.gone {
                ui.colored_label(ERR(), tf("上游 {} 已删除", &[&b.upstream]));
            } else {
                ui.weak(format!("↑{}  ↓{}  ·  {}", b.ahead, b.behind, b.upstream));
            }
        }
        if !b.subject.is_empty() {
            ui.label(&b.subject);
        }
        ui.monospace(&b.hash);
        if !b.head && !b.worktree.is_empty() {
            ui.colored_label(WARN(), tf("该分支已在工作树 {} 中使用。可打开该目录继续工作，或先在其中切换到其他分支。", &[&b.worktree]));
        }
        ui.separator();
        ui.weak(if b.head {
            t("只看此分支的提交")
        } else if picker {
            t("切换到此分支…")
        } else {
            t("单击：只看这个分支的提交  ·  双击：切换到此分支")
        });
    })
}

/// 合并冲突中的文件（porcelain 的 UU / AA / DD / AU / UA / DU / UD）
fn is_conflict(f: &StatusFile) -> bool {
    f.x == 'U' || f.y == 'U' || (f.x == 'A' && f.y == 'A') || (f.x == 'D' && f.y == 'D')
}

fn repo_root(path: &Path) -> Result<(PathBuf, bool), String> {
    if let Some(root) = svn::find_root(path) {
        return Ok((root, true));
    }
    git::find_root(path).map(|root| (root, false))
}

fn file_row(ui: &mut Ui, status: char, path: &str, adds: Option<u32>, dels: Option<u32>, active: bool) -> egui::Response {
    let (name, dir) = match path.rsplit_once('/') {
        Some((a, b)) => (b, a),
        None => (path, ""),
    };
    let mark = match status {
        'A' | 'U' | '?' => 'A',
        'D' => 'D',
        'R' | 'P' | '!' => status,
        _ => 'M',
    };
    let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width(), 24.0), Sense::click());
    let p = ui.painter();
    list_selection(p, rect, &r, active, ACCENT());
    let col = match mark {
        'A' => OK(),
        'D' | '!' => ERR(),
        'R' => VIOLET(),
        _ => WARN(),
    };
    let badge = Rect::from_center_size(pos2(rect.right() - 16., rect.center().y), vec2(18., 16.));
    p.rect_filled(badge, 4., col.gamma_multiply(0.11));
    let letter = if matches!(status, 'U' | '?') { 'U' } else { mark };
    p.text(badge.center(), Align2::CENTER_CENTER, letter.to_string(), FontId::new(11., mono_bold()), col);

    let mut right = badge.left() - 8.;
    if let (Some(a), Some(d)) = (adds, dels) {
        if a != 0 || d != 0 {
            if rect.width() >= 250. {
                for (sign, n, color) in [("−", d, ERR()), ("+", a, OK())] {
                    let value = format!("{sign}{n}");
                    let bounds = p.text(pos2(right, rect.center().y), Align2::RIGHT_CENTER, value, FontId::monospace(11.), color);
                    right -= bounds.width().max(22.) + 6.;
                }
            }
            if rect.width() >= 382. || rect.width() < 250. {
                let bar = Rect::from_min_size(pos2(right - 30., rect.center().y - 2.), vec2(30., 4.));
                let split = bar.left() + bar.width() * a as f32 / (a as f32 + d as f32);
                if a > 0 {
                    p.rect_filled(bar.with_max_x(split), 1., OK());
                }
                if d > 0 {
                    p.rect_filled(bar.with_min_x(split), 1., ERR());
                }
                right = bar.left() - 8.;
            }
        }
    }
    file_badge(p, pos2(rect.left() + 20., rect.center().y), name);
    let mut job = egui::text::LayoutJob::simple_singleline(name.to_owned(), FontId::proportional(12.5), if active { TEXT() } else { TEXT2() });
    if !dir.is_empty() {
        job.append(dir, 7., egui::TextFormat::simple(FontId::proportional(11.), TEXT3()));
    }
    let left = rect.left() + 34.;
    job.wrap = egui::text::TextWrapping::truncate_at_width((right - left).max(1.));
    let g = p.layout_job(job);
    let truncated = g.elided;
    p.galley(pos2(left, rect.center().y - g.size().y * 0.5), g, TEXT());
    let r = if truncated && adds.is_some() && status != 'R' { r.on_hover_text(path) } else { r };
    r.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// 本模块里的文字多半要存进 String，统一转成 String 省得到处 to_string
fn t(s: &'static str) -> String {
    tr(s).to_string()
}

/// git 的英文报错转成一句能看懂的话
fn friendly_err(e: &str) -> String {
    if e.contains("would be overwritten") {
        return t("工作区的修改会被覆盖，请先提交或暂存（git stash）后再切换");
    }
    if e.contains("Could not read from remote") || e.contains("Authentication failed") || e.contains("terminal prompts disabled") {
        return t("无法访问远程仓库（网络或登录凭据问题），请在命令行里先登录一次");
    }
    if e.contains("already exists") {
        return t("同名分支已存在");
    }
    e.lines()
        .map(str::trim)
        .find(|l| l.starts_with("error:") || l.starts_with("fatal:"))
        .map(|l| l.trim_start_matches("error:").trim_start_matches("fatal:").trim().to_string())
        .unwrap_or_else(|| e.lines().next().unwrap_or("").to_string())
}

pub fn now_secs() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0)
}

pub fn relative(now: i64, ts: i64) -> String {
    let d = (now - ts).max(0);
    if d < 60 {
        t("刚刚")
    } else if d < 3600 {
        tf("{} 分钟前", &[&(d / 60)])
    } else if d < 86400 {
        tf("{} 小时前", &[&(d / 3600)])
    } else if d < 86400 * 30 {
        tf("{} 天前", &[&(d / 86400)])
    } else if d < 86400 * 365 {
        tf("{} 个月前", &[&(d / (86400 * 30))])
    } else {
        tf("{} 年前", &[&(d / (86400 * 365))])
    }
}

fn absolute(ts: i64) -> String {
    chrono::DateTime::from_timestamp(ts, 0)
        .map(|d| d.with_timezone(&chrono::Local).format("%Y-%m-%d %H:%M").to_string())
        .unwrap_or_default()
}

#[cfg(test)]
mod branch_layout_tests {
    use super::*;

    fn old_blame() -> git::BlameTarget {
        git::BlameTarget {
            root: "other".into(),
            commit: Commit {
                hash: "0123456789".into(),
                ..Default::default()
            },
            path: "old.c".into(),
            line: 10,
            current_path: "new.c".into(),
            current_line: 11,
        }
    }

    #[test]
    fn blame_keeps_unlisted_commit_across_log_refresh() {
        let mut view = GitView::new(GitSettings::default(), egui::Context::default());
        let target = old_blame();
        let hash = target.commit.hash.clone();
        view.sel = Sel::Commit(hash.clone());
        view.blame_target = Some(target);
        view.tx.send((view.repo_gen, Msg::Log(view.log_gen, Ok(Vec::new().into()), None))).unwrap();
        view.poll();
        assert!(view.sel == Sel::Commit(hash.clone()));
        assert!(view.visible_commit(&hash).is_some());
        view.show_work();
        assert!(view.visible_commit(&hash).is_none());
    }

    #[test]
    fn blame_preserves_other_repository_commit_draft() {
        let mut view = GitView::new(GitSettings::default(), egui::Context::default());
        view.root = Some("original".into());
        view.ops.msg = "draft".into();
        view.open_blame(old_blame());
        assert_eq!(view.root.as_deref(), Some(Path::new("original")));
        assert_eq!(view.ops.msg, "draft");
        assert!(view.diff.is_none() && view.confirm.is_none() && view.busy.is_none());
    }

    #[test]
    fn filtering_history_retains_only_a_visible_selection() {
        let mut view = GitView::new(GitSettings::default(), egui::Context::default());
        view.sel = Sel::Commit("old".into());
        view.file_sel = Some("old.c".into());
        view.show_narrow_commit = true;
        view.tx
            .send((
                view.repo_gen,
                Msg::Log(
                    view.log_gen,
                    Ok(vec![Commit {
                        hash: "new".into(),
                        ..Default::default()
                    }]
                    .into()),
                    None,
                ),
            ))
            .unwrap();
        view.poll();
        assert!(view.sel == Sel::Commit("new".into()));
        assert!(view.file_sel.is_none() && !view.show_narrow_commit);
        view.tx.send((view.repo_gen, Msg::Log(view.log_gen, Ok(Vec::new().into()), None))).unwrap();
        view.poll();
        assert!(view.sel == Sel::None);
        view.sel = Sel::Work;
        view.tx.send((view.repo_gen, Msg::Log(view.log_gen, Ok(Vec::new().into()), None))).unwrap();
        view.poll();
        assert!(view.sel == Sel::Work);
    }

    #[test]
    fn long_branch_names_retain_their_identifying_suffix() {
        let ctx = egui::Context::default();
        crate::theme::load_fonts(&ctx);
        let output = ctx.run(egui::RawInput::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                let rect = Rect::from_min_size(ui.next_widget_position(), vec2(146.0, 24.0));
                draw_ref_name(ui.painter(), rect, "origin/long-team-name/feature/驱动/uart-125", FontId::new(12.5, FontFamily::Monospace), TEXT());
            });
        });
        assert!(output.shapes.iter().any(|shape| match &shape.shape {
            egui::Shape::Text(t) => t.galley.text().starts_with("ori") && t.galley.text().contains('…') && t.galley.text().ends_with("uart-125"),
            _ => false,
        }));
    }

    #[test]
    fn scrolling_reaches_last_branch_beyond_five_hundred_refs() {
        let ctx = egui::Context::default();
        crate::theme::load_fonts(&ctx);
        let mut view = GitView::new(GitSettings::default(), ctx.clone());
        for i in 0..750 {
            view.branches.push(Branch {
                kind: RefKind::Remote,
                name: format!("origin/topic-{i}"),
                ..Default::default()
            });
        }
        for offset in [None, Some(1_000_000.0), None] {
            let output = ctx.run(egui::RawInput::default(), |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    let mut area = egui::ScrollArea::vertical().max_height(180.0);
                    if let Some(offset) = offset {
                        area = area.vertical_scroll_offset(offset);
                    }
                    area.show(ui, |ui| {
                        view.branch_sections(ui, false);
                    });
                });
            });
            let visible: Vec<_> = output
                .shapes
                .iter()
                .filter_map(|clipped| {
                    let egui::Shape::Text(t) = &clipped.shape else { return None };
                    let name = t.galley.text();
                    (name.starts_with("origin/") && clipped.clip_rect.intersects(t.visual_bounding_rect())).then_some(name)
                })
                .collect();
            assert!(visible.len() < 12);
            if visible.contains(&"origin/topic-749") {
                return;
            }
        }
        panic!("Last remote branch was not visible after scrolling to the bottom");
    }

    #[test]
    fn wide_and_compact_layouts_expose_local_and_fetched_remote_branches() {
        for (width, compact, sidebar) in [(1200.0, false, true), (1000.0, true, false), (520.0, false, false)] {
            let ctx = egui::Context::default();
            crate::theme::load_fonts(&ctx);
            let mut view = GitView::new(GitSettings::default(), ctx.clone());
            view.root = Some(PathBuf::from("branch-layout-test"));
            for (kind, name) in [(RefKind::Local, "topic-local"), (RefKind::Remote, "origin/topic-remote")] {
                view.branches.push(Branch {
                    kind,
                    name: name.into(),
                    ..Default::default()
                });
            }
            let mut frame = |events| {
                let input = egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(width, 600.0))),
                    events,
                    ..Default::default()
                };
                let output = ctx.run(input, |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| view.ui_in(ui, &[], compact));
                });
                output
                    .shapes
                    .into_iter()
                    .filter_map(|shape| {
                        let egui::Shape::Text(text) = shape.shape else { return None };
                        let rect = text.visual_bounding_rect();
                        rect.intersects(shape.clip_rect).then(|| (text.galley.text().to_owned(), rect.center()))
                    })
                    .collect::<Vec<_>>()
            };
            let mut labels = frame(vec![]);
            if !sidebar {
                let pos = labels.iter().find(|(s, _)| s == &t("切换分支")).unwrap().1;
                frame(vec![egui::Event::PointerMoved(pos)]);
                for pressed in [true, false] {
                    frame(vec![egui::Event::PointerButton {
                        pos,
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers: egui::Modifiers::NONE,
                    }]);
                }
                labels = frame(vec![]);
            }
            for name in ["topic-local", "origin/topic-remote"] {
                assert!(labels.iter().any(|(s, _)| s == name), "{width}px: {name} missing from {labels:?}");
            }
        }
    }
}
