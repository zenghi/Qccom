//! 历史修复证据。只看本机引用，绝不检出分支，也不把包含某次提交解释为当前版本已修复。
use super::*;
use std::collections::HashSet;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};

const MAX_TIPS: usize = 32;
const DEPTH: usize = 128;

#[derive(Debug, PartialEq, Clone)]
enum Evidence {
    Original,
    Equivalent(String),
    NoMatch,
    Unknown,
    Limited,
    Checking,
}

impl Evidence {
    fn label(&self) -> String {
        match self {
            Self::Original => t("含原提交"),
            Self::Equivalent(_) => t("等效补丁"),
            Self::NoMatch => t("范围内未发现"),
            Self::Unknown => t("无法判定"),
            Self::Limited => t("补丁未扫描"),
            Self::Checking => t("核对中…"),
        }
    }

    fn color(&self) -> Color32 {
        match self {
            Self::Original => ACCENT(),
            Self::Equivalent(_) => VIOLET(),
            Self::Unknown | Self::Limited => WARN(),
            _ => TEXT3(),
        }
    }

    fn matched<'a>(&'a self, hash: &'a str) -> Option<&'a str> {
        match self {
            Self::Original => Some(hash),
            Self::Equivalent(id) => Some(id),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Scope {
    All,
    Local,
    Remote,
}

struct Row {
    reference: String,
    tip: String,
    folded: String,
    evidence: Evidence,
}

impl Row {
    fn remote(&self) -> bool {
        self.reference.starts_with("refs/remotes/")
    }

    fn matches(&self, scope: Scope, query: &str) -> bool {
        (scope == Scope::All || (scope == Scope::Remote) == self.remote()) && self.folded.contains(query)
    }
}

enum Event {
    Rows(Vec<Row>),
    Checked(String, Evidence),
    Finished(Result<(), String>),
}

fn valid_id(s: &str) -> bool {
    matches!(s.len(), 40 | 64) && s.bytes().all(|b| b.is_ascii_hexdigit())
}

// 以不可变的提交 ID 核对，避免扫描过程中移动分支导致同一个结果里混用两个版本。
fn branches(root: &Path, hash: &str, scope: Scope, query: &str) -> Result<(Vec<Row>, Vec<String>), String> {
    if !valid_id(hash) {
        return Err(t("无效的提交 ID"));
    }
    let refs = git::git(
        root,
        &["for-each-ref", "--format=%(objectname)%00%(refname)%00%(symref)", "--sort=-committerdate", "refs/heads", "refs/remotes"],
    )?;
    let containing = git::git(root, &["for-each-ref", "--format=%(objectname)", &format!("--contains={hash}"), "refs/heads", "refs/remotes"])?;
    let direct: HashSet<_> = containing.lines().collect();
    let mut rows: Vec<Row> = refs
        .lines()
        .filter_map(|line| {
            let mut fields = line.split('\0');
            let tip = fields.next()?;
            let reference = fields.next()?;
            if !fields.next()?.is_empty() || !valid_id(tip) {
                return None;
            } // 排除 origin/HEAD 等符号引用
            let folded = reference.splitn(3, '/').nth(2)?.to_lowercase();
            let evidence = if direct.contains(tip) { Evidence::Original } else { Evidence::Limited };
            Some(Row {
                reference: reference.into(),
                tip: tip.into(),
                folded,
                evidence,
            })
        })
        .collect();
    // 同一分支的本地和远程引用常常同指一个提交，只计算一次。
    let mut seen = HashSet::new();
    let tips: Vec<_> = rows
        .iter()
        .filter(|r| r.evidence == Evidence::Limited && r.matches(scope, query))
        .filter(|r| seen.insert(r.tip.clone()))
        .take(MAX_TIPS)
        .map(|r| r.tip.clone())
        .collect();
    for row in &mut rows {
        if seen.contains(&row.tip) {
            row.evidence = Evidence::Checking;
        }
    }
    Ok((rows, tips))
}

// 将差异直接通过管道交给 Git，内存中只保留短小的 patch-id / commit-id 对。
pub(super) fn patch_ids(root: &Path, tip: &str, single: bool) -> Option<Vec<(String, String)>> {
    let git = || {
        let mut cmd = Command::new("git");
        cmd.arg("-C").arg(root).env("GIT_TERMINAL_PROMPT", "0").env("GIT_NO_LAZY_FETCH", "1").stderr(Stdio::null());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(0x0800_0000);
        }
        cmd
    };
    let mut log = git();
    log.arg("log");
    if single {
        log.arg("--no-walk");
    } else {
        log.arg(format!("--max-count={DEPTH}"));
    }
    let mut child = log
        .args([
            "--format=commit %H",
            "--no-merges",
            "--root",
            "--no-color",
            "--no-ext-diff",
            "--no-textconv",
            "--no-renames",
            "--full-index",
            "-p",
            tip,
            "--",
        ])
        .stdout(Stdio::piped())
        .spawn()
        .ok()?;
    let ids = git().args(["patch-id", "--stable"]).stdin(child.stdout.take().unwrap()).output();
    if ids.is_err() {
        let _ = child.kill();
    }
    let success = child.wait().ok()?.success();
    let output = ids.ok()?;
    if !success || !output.status.success() {
        return None;
    }
    let text = String::from_utf8(output.stdout).ok()?;
    text.lines()
        .map(|line| {
            let (id, commit) = line.split_once(' ')?;
            (valid_id(id) && valid_id(commit)).then(|| (id.to_owned(), commit.to_owned()))
        })
        .collect()
}

fn scan(root: &Path, hash: &str, scope: Scope, query: &str, cancel: &AtomicBool, mut publish: impl FnMut(Event)) -> Result<(), String> {
    let (rows, tips) = branches(root, hash, scope, query)?;
    publish(Event::Rows(rows));
    if tips.is_empty() || cancel.load(Ordering::Relaxed) {
        return Ok(());
    }
    // 空提交和合并提交没有可直接核对的单一补丁。
    let target = patch_ids(root, hash, true).and_then(|ids| ids.into_iter().find(|(_, commit)| commit == hash));
    for tip in tips {
        if cancel.load(Ordering::Relaxed) {
            break;
        }
        let evidence = match target.as_ref().and_then(|(target_id, _)| patch_ids(root, &tip, false).map(|ids| (target_id, ids))) {
            Some((target_id, ids)) => match ids.into_iter().find(|(id, _)| id == target_id) {
                Some((_, commit)) if commit == hash => Evidence::Original,
                Some((_, commit)) => Evidence::Equivalent(commit),
                None => Evidence::NoMatch,
            },
            None => Evidence::Unknown,
        };
        publish(Event::Checked(tip, evidence));
    }
    Ok(())
}

pub(super) struct Panel {
    root: PathBuf,
    hash: String,
    rows: Vec<Row>,
    scope: Scope,
    query: String,
    pending_only: bool,
    copied: Option<Instant>,
    rx: Option<Receiver<Event>>,
    cancel: Arc<AtomicBool>,
    error: Option<String>,
}

impl Drop for Panel {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}

impl Panel {
    pub(super) fn new(root: PathBuf, hash: String, ctx: egui::Context) -> Self {
        let mut panel = Self {
            root,
            hash,
            rows: vec![],
            scope: Scope::All,
            query: String::new(),
            pending_only: false,
            copied: None,
            rx: None,
            cancel: Arc::new(AtomicBool::new(false)),
            error: None,
        };
        panel.refresh(ctx);
        panel
    }

    fn refresh(&mut self, ctx: egui::Context) {
        self.cancel.store(true, Ordering::Relaxed);
        self.cancel = Arc::new(AtomicBool::new(false));
        let cancel = self.cancel.clone();
        let (tx, rx) = mpsc::channel();
        self.rx = Some(rx);
        self.rows.clear();
        self.error = None;
        self.copied = None;
        let (root, hash, scope, query) = (self.root.clone(), self.hash.clone(), self.scope, self.query.trim().to_lowercase());
        std::thread::spawn(move || {
            let publish = |event| {
                if tx.send(event).is_ok() {
                    ctx.request_repaint();
                }
            };
            publish(Event::Finished(scan(&root, &hash, scope, &query, &cancel, &publish)));
        });
    }

    fn poll(&mut self) {
        while let Some(rx) = &self.rx {
            match rx.try_recv() {
                Ok(Event::Rows(rows)) => self.rows = rows,
                Ok(Event::Checked(tip, evidence)) => {
                    for row in self.rows.iter_mut().filter(|r| r.tip == tip) {
                        row.evidence = evidence.clone();
                    }
                }
                Ok(Event::Finished(result)) => {
                    self.error = result.err();
                    self.rx = None;
                }
                Err(mpsc::TryRecvError::Empty) => break,
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.error = Some(t("核对中断"));
                    self.rx = None;
                }
            }
        }
    }

    pub(super) fn ui(&mut self, ui: &mut Ui) {
        self.poll();
        let mut refresh = false;
        ui.horizontal_wrapped(|ui| {
            if hash_chip(ui, self.hash.get(..8).unwrap_or(&self.hash), ACCENT()).on_hover_text(&self.hash).clicked() {
                ui.ctx().copy_text(self.hash.clone());
            }
            for (scope, label) in [(Scope::All, t("全部分支")), (Scope::Local, t("本地分支")), (Scope::Remote, t("远程分支"))] {
                ui.selectable_value(&mut self.scope, scope, label);
            }
            search_box(ui, &mut self.query, &t("筛选客户分支…"), 172.);
            refresh = ui.button(t("按筛选核对")).clicked();
            if self.rx.is_some() {
                ui.spinner();
            }
        });
        if refresh {
            self.refresh(ui.ctx().clone());
        }
        ui.label(RichText::new(t("仅核对本地及已获取的远程历史。命中后可能已撤销，未发现也不代表未修复。")).color(TEXT2()).size(12.));
        ui.label(
            RichText::new(tf("补丁核对限筛选结果中最近更新的 {} 个不同分支顶端，各查 {} 条非合并提交，忽略空白。", &[&MAX_TIPS, &DEPTH]))
                .size(11.5)
                .color(TEXT3()),
        );
        if let Some(error) = &self.error {
            ui.colored_label(ERR(), error);
            return;
        }

        let query = self.query.trim().to_lowercase();
        let mut visible: Vec<_> = self.rows.iter().filter(|r| r.matches(self.scope, &query)).collect();
        let count = visible.len();
        let hits = visible.iter().filter(|r| r.evidence.matched(&self.hash).is_some()).count();
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new(tf("{} 个分支 · {} 个历史命中", &[&count, &hits])).strong());
            ui.checkbox(&mut self.pending_only, t("仅看待确认"));
            if self.pending_only {
                visible.retain(|r| r.evidence.matched(&self.hash).is_none());
            }
            let copied = self.copied.is_some_and(|at| at.elapsed() < Duration::from_secs(2));
            let button = egui::Button::new(if copied { t("已复制") } else { t("复制结果") });
            if ui.add_enabled(!visible.is_empty() && self.rx.is_none(), button).clicked() {
                let mut out = format!("{}\t{}\t{}\t{}\t{}\n", t("目标提交"), t("分支"), t("分支顶端"), t("历史证据"), t("命中提交"));
                for row in &visible {
                    out.push_str(&format!(
                        "{}\t{}\t{}\t{}\t{}\n",
                        self.hash,
                        row.reference,
                        row.tip,
                        row.evidence.label(),
                        row.evidence.matched(&self.hash).unwrap_or("")
                    ));
                }
                ui.ctx().copy_text(out);
                self.copied = Some(Instant::now());
                ui.ctx().request_repaint_after(Duration::from_secs(2));
            }
        });
        if count > 0 {
            let originals = self.rows.iter().filter(|r| r.matches(self.scope, &query) && r.evidence == Evidence::Original).count();
            let (track, _) = ui.allocate_exact_size(vec2(ui.available_width(), 4.), Sense::hover());
            let x = |n: usize| track.left() + track.width() * n as f32 / count as f32;
            let p = ui.painter();
            p.rect_filled(track, 2., tint(20));
            if originals > 0 {
                p.rect_filled(track.with_max_x(x(originals)), 2., ACCENT());
            }
            if hits > originals {
                p.rect_filled(track.with_min_x(x(originals)).with_max_x(x(hits)), 2., VIOLET());
            }
            ui.add_space(4.);
        }
        if visible.is_empty() {
            ui.weak(if self.rx.is_some() { t("核对中…") } else { t("没有匹配项") });
            return;
        }
        ui.spacing_mut().item_spacing.y = 1.;
        egui::ScrollArea::vertical().auto_shrink([false, false]).show_rows(ui, BRANCH_ROW_H, visible.len(), |ui, range| {
            for i in range {
                let row = visible[i];
                let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), BRANCH_ROW_H), Sense::click());
                let p = ui.painter();
                let col = row.evidence.color();
                list_selection(p, rect, &resp, false, col);
                let y = rect.center().y;
                let x = rect.left() + 12.;
                let (kind, color) = if row.remote() { (t("远程分支"), VIOLET()) } else { (t("本地分支"), ACCENT()) };
                draw_icon(p, Rect::from_center_size(pos2(x, y), vec2(14., 14.)), Icon::Branch, color);
                let text = p.layout_no_wrap(row.evidence.label(), FontId::proportional(12.), col);
                let state = Align2::RIGHT_CENTER.anchor_size(pos2(rect.right() - 12., y), text.size());
                p.rect_filled(state.expand2(vec2(7., 3.)), 5., col.gamma_multiply(0.09));
                p.galley(state.min, text, col);
                let mut right = state.left() - 16.;
                let matched = row.evidence.matched(&self.hash);
                if rect.width() > 440. {
                    let id = matched.map(|s| &s[..8]).unwrap_or("—");
                    let id_end = (rect.right() - 162.).min(right - 5.);
                    p.text(pos2(id_end, y), Align2::RIGHT_CENTER, id, FontId::monospace(11.5), col);
                    right = id_end - 74.;
                }
                let mut left = x + 14.;
                if rect.width() > 500. {
                    let tag = p.text(pos2(left, y), Align2::LEFT_CENTER, &kind, FontId::proportional(11.5), color);
                    left = tag.right() + 12.;
                }
                draw_ref_name(
                    p,
                    Rect::from_min_max(pos2(left, rect.top()), pos2(right, rect.bottom())),
                    row.reference.splitn(3, '/').nth(2).unwrap_or(&row.reference),
                    FontId::proportional(13.),
                    TEXT(),
                );
                let copy_label = if matched.is_some() { t("命中提交") } else { t("分支顶端") };
                let tip = format!(
                    "{} · {}\n{}  {}\n{}  {}\n{} · {}",
                    kind,
                    row.reference,
                    t("分支顶端"),
                    row.tip,
                    t("命中提交"),
                    matched.unwrap_or("—"),
                    t("点击复制"),
                    copy_label
                );
                if resp.on_hover_text(tip).on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                    ui.ctx().copy_text(matched.unwrap_or(&row.tip).to_owned());
                }
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    fn repo() -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        for args in [
            &["init", "-q"][..],
            &["symbolic-ref", "HEAD", "refs/heads/main"],
            &["config", "user.name", "QCCOM"],
            &["config", "user.email", "test@example.invalid"],
            &["config", "commit.gpgsign", "false"],
        ] {
            git::git(root, args).unwrap();
        }
        std::fs::write(root.join("modem"), "waiting\n").unwrap();
        git::git(root, &["add", "modem"]).unwrap();
        git::git(root, &["commit", "-qm", "base"]).unwrap();
        dir
    }

    fn run(root: &Path, hash: &str, scope: Scope, query: &str) -> HashMap<String, Evidence> {
        let mut rows = vec![];
        scan(root, hash, scope, query, &AtomicBool::new(false), |event| match event {
            Event::Rows(data) => rows = data,
            Event::Checked(tip, evidence) => {
                for row in rows.iter_mut().filter(|r| r.tip == tip) {
                    row.evidence = evidence.clone();
                }
            }
            Event::Finished(_) => unreachable!(),
        })
        .unwrap();
        rows.into_iter().map(|r| (r.reference, r.evidence)).collect()
    }

    #[test]
    fn historical_evidence_distinguishes_reverts_backports_and_unrelated_branches() {
        let repo = repo();
        let root = repo.path();
        let g = |args: &[&str]| git::git(root, args).unwrap().trim().to_owned();
        g(&["branch", "old"]);
        std::fs::write(root.join("modem"), "connected\n").unwrap();
        g(&["commit", "-qam", "fix"]);
        let fix = g(&["rev-parse", "HEAD"]);
        g(&["update-ref", "refs/remotes/origin/main", &fix]);
        g(&["symbolic-ref", "refs/remotes/origin/HEAD", "refs/remotes/origin/main"]);
        g(&["revert", "--no-edit", "HEAD"]);
        g(&["checkout", "-qb", "customer", "old"]);
        g(&["commit", "--allow-empty", "-qm", "customer divergence"]);
        g(&["cherry-pick", &fix]);
        let backport = g(&["rev-parse", "HEAD"]);
        assert_ne!(fix, backport);
        g(&["update-ref", "refs/remotes/origin/customer", &backport]);
        let all = run(root, &fix, Scope::All, "");
        assert_eq!(all.len(), 5);
        assert_eq!(all["refs/heads/main"], Evidence::Original); // 上面已 revert，只代表历史命中。
        assert_eq!(all["refs/remotes/origin/main"], Evidence::Original);
        assert_eq!(all["refs/heads/customer"], Evidence::Equivalent(backport.clone()));
        assert_eq!(all["refs/remotes/origin/customer"], Evidence::Equivalent(backport.clone()));
        assert_eq!(all["refs/heads/old"], Evidence::NoMatch);
        let filtered = run(root, &fix, Scope::Remote, "origin/customer");
        assert_eq!(filtered["refs/remotes/origin/customer"], Evidence::Equivalent(backport));
        assert_eq!(filtered["refs/heads/old"], Evidence::Limited);
        assert!(g(&["status", "--porcelain"]).is_empty());
    }

    #[test]
    fn empty_target_cannot_prove_a_patch_match() {
        let repo = repo();
        let root = repo.path();
        git::git(root, &["branch", "old"]).unwrap();
        git::git(root, &["commit", "--allow-empty", "-qm", "empty"]).unwrap();
        let hash = git::git(root, &["rev-parse", "HEAD"]).unwrap();
        let results = run(root, hash.trim(), Scope::All, "");
        assert_eq!(results["refs/heads/main"], Evidence::Original);
        assert_eq!(results["refs/heads/old"], Evidence::Unknown);
        assert!(branches(root, "--all", Scope::All, "").is_err());
    }
}
