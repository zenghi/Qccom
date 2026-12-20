//! Follow the selected editor lines through their committed history. Both the
//! line projection and line log use the same immutable commit, never the index.
use super::*;
use crate::compare::diff;

const MAX_VERSIONS: usize = 40;
const MAX_BYTES: usize = 8 * 1024 * 1024;
const MAX_ROWS: usize = 60_000;

struct Revision {
    hash: String,
    author: String,
    date: String,
    subject: String,
    patch: DiffView,
    code: DiffView,
}

struct History {
    versions: Vec<Revision>,
    head: (usize, usize),
    dirty: bool,
    limited: bool,
}

fn hashes(s: &str) -> Vec<u64> {
    use std::hash::{Hash, Hasher};
    s.lines()
        .map(|line| {
            let mut h = std::collections::hash_map::DefaultHasher::new();
            line.hash(&mut h);
            h.finish()
        })
        .collect()
}

// Map a 1-based inclusive editor selection back to HEAD. A replacement
// of unequal length has no unique inverse; show the entire replaced block.
// Pure insertions have no history and must not point to an unrelated line.
fn project(old: &str, current: &str, start: usize, end: usize) -> Option<((usize, usize), bool)> {
    let count = current.lines().count();
    if start == 0 || start > end || start > count {
        return None;
    }
    if old.lines().eq(current.lines()) {
        return Some(((start, end.min(count)), old.ends_with('\n') != current.ends_with('\n')));
    }
    let (a, b) = (hashes(old), hashes(current));
    let (mut first, mut last) = (usize::MAX, 0);
    let mut include = |old: usize, new: usize, old_len: usize, new_len: usize| {
        let lo = new.max(start - 1);
        let hi = (new + new_len).min(end);
        if lo < hi && old_len > 0 {
            let exact = old_len == new_len;
            first = first.min(if exact { old + (lo - new) } else { old });
            last = last.max(if exact { old + (hi - new) } else { old + old_len });
        }
    };
    let (mut i, mut j) = (0, 0);
    for h in diff::hunks(&a, &b) {
        include(i, j, h.a - i, h.b - j);
        include(h.a, h.b, h.an, h.bn);
        (i, j) = (h.a + h.an, h.b + h.bn);
    }
    include(i, j, a.len() - i, b.len() - j);
    (first < last).then(|| ((first + 1, last), true))
}

fn view(raw: String, lines: Vec<DiffLine>, name: &str) -> DiffView {
    DiffView {
        scroll_to_blame: false,
        title: String::new(),
        path: name.to_owned(),
        lang: Lang::from_path(Path::new(name)),
        adds: lines.iter().filter(|l| l.kind == DiffKind::Add).count(),
        dels: lines.iter().filter(|l| l.kind == DiffKind::Del).count(),
        index: diff_ui::PatchIndex::new(&lines),
        reader: diff_ui::Reader::default(),
        lines,
        loading: false,
        err: None,
        raw,
        work: None,
        staged_hunks: 0,
    }
}

fn revisions(data: &[u8], name: &str, clipped: bool) -> Result<(Vec<Revision>, bool), String> {
    let malformed = || t("无法读取这段代码的提交记录");
    let mut versions = Vec::new();
    let mut rows = 0;
    // NUL cannot occur in a patch for a text file. Decode metadata as UTF-8
    // and each patch separately, since e.g. a C source may be GBK.
    let mut fields = data.split(|&b| b == 0).skip(1).peekable();
    while let Some(oid) = fields.next() {
        if versions.len() == MAX_VERSIONS {
            return Ok((versions, true));
        }
        let (Some(author), Some(date), Some(subject), Some(raw)) = (fields.next(), fields.next(), fields.next(), fields.next()) else {
            if clipped {
                break;
            }
            return Err(malformed());
        };
        // A partial last patch would silently corrupt the copied snippet.
        if clipped && fields.peek().is_none() {
            break;
        }
        if !matches!(oid.len(), 40 | 64) || !oid.iter().all(u8::is_ascii_hexdigit) {
            return Err(malformed());
        }
        rows += raw.iter().filter(|&&b| b == b'\n').count();
        if rows > MAX_ROWS {
            if versions.is_empty() {
                return Err(t("代码演变记录太大，请缩小选区"));
            }
            return Ok((versions, true));
        }
        let (text, _) = crate::cindex::decode(raw).ok_or_else(malformed)?;
        let text = text.trim_start_matches(['\r', '\n']);
        let lines = git::parse_diff(text);
        let mut snippet = Vec::new();
        let mut code = String::new();
        for line in lines.iter().filter(|l| l.new.is_some()) {
            let body = if line.new == Some(1) { line.text.trim_start_matches('\u{feff}') } else { line.text.as_str() };
            code.push_str(body);
            code.push('\n');
            snippet.push(DiffLine {
                kind: DiffKind::Ctx,
                old: None,
                new: line.new,
                text: body.to_owned(),
            });
        }
        if snippet.is_empty() {
            continue;
        }
        versions.push(Revision {
            hash: String::from_utf8_lossy(oid).into_owned(),
            author: String::from_utf8_lossy(author).into_owned(),
            date: String::from_utf8_lossy(date).into_owned(),
            subject: String::from_utf8_lossy(subject).into_owned(),
            patch: view(text.to_owned(), lines, name),
            code: view(code, snippet, name),
        });
    }
    if versions.is_empty() {
        return Err(if clipped { t("代码演变记录太大，请缩小选区") } else { malformed() });
    }
    Ok((versions, clipped))
}

fn load(root: &Path, path: &Path, start: usize, end: usize, text: &str) -> Result<History, String> {
    let path = root.join(path);
    let dir = path.parent().ok_or_else(|| t("无法读取这段代码的提交记录"))?;
    let name = path.file_name().and_then(|s| s.to_str()).ok_or_else(|| t("无法读取这段代码的提交记录"))?;
    // Running in the file's directory also handles projects opened below a
    // repository root, nested repositories and linked worktrees.
    let oid = git::git(dir, &["rev-parse", "--verify", "HEAD^{commit}"])?;
    let oid = oid.trim();
    let (blob, clipped) = archive::read_git(dir, &["cat-file", "blob", &format!("{oid}:./{name}")], MAX_BYTES)
        .map_err(|e| format!("{}\n{}", t("HEAD 中没有可读取的文件，请检查新建或改名的文件是否已提交"), friendly_err(&e)))?;
    if clipped {
        return Err(t("HEAD 中的文件超过 8 MB，无法映射选区"));
    }
    let (source, _) = crate::cindex::decode(&blob).ok_or_else(|| t("无法读取这段代码的提交记录"))?;
    let (head, dirty) = project(&source, text, start, end).ok_or_else(|| t("选区在 HEAD 中没有对应行，请先提交新增代码"))?;
    let range = format!("-L{},{}:{name}", head.0, head.1);
    let (raw, clipped) = archive::read_git(
        dir,
        &[
            "-c",
            "diff.suppressBlankEmpty=false",
            "-c",
            "core.quotepath=off",
            "log",
            "--no-ext-diff",
            "--no-textconv",
            "--no-show-signature",
            "--no-color",
            "--no-decorate",
            "--no-notes",
            "-M",
            "--date=short",
            "--encoding=UTF-8",
            "--format=%x00%H%x00%an%x00%ad%x00%s%x00",
            &format!("--max-count={}", MAX_VERSIONS + 1),
            &range,
            oid,
        ],
        MAX_BYTES,
    )?;
    let (versions, limited) = revisions(&raw, name, clipped)?;
    Ok(History { versions, head, dirty, limited })
}

pub(super) struct Panel {
    rx: Receiver<Result<History, String>>,
    history: Option<Result<History, String>>,
    path: PathBuf,
    local: (usize, usize),
    selected: usize,
    changes: bool,
    copied: Option<Instant>,
}

fn range_label((a, b): (usize, usize)) -> String {
    if a == b {
        format!("L{a}")
    } else {
        format!("L{a}–{b}")
    }
}

impl Panel {
    pub(super) fn new(root: PathBuf, path: PathBuf, start: usize, end: usize, text: String, ctx: egui::Context) -> Self {
        let (tx, rx) = mpsc::channel();
        let file = path.clone();
        let worker = std::thread::Builder::new().name("git-line-history".into()).spawn(move || {
            let result = load(&root, &file, start, end, &text);
            if tx.send(result).is_ok() {
                ctx.request_repaint();
            }
        });
        Self {
            rx,
            history: worker.err().map(|e| Err(e.to_string())),
            path,
            local: (start, end),
            selected: 0,
            changes: true,
            copied: None,
        }
    }

    pub(super) fn ui(&mut self, ui: &mut Ui) {
        if self.history.is_none() {
            match self.rx.try_recv() {
                Ok(result) => self.history = Some(result),
                Err(mpsc::TryRecvError::Disconnected) => self.history = Some(Err(t("无法读取这段代码的提交记录"))),
                Err(mpsc::TryRecvError::Empty) => {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label(t("正在追溯所选代码的演变…"));
                    });
                    return;
                }
            }
        }
        let history = match self.history.as_mut() {
            Some(Ok(data)) => data,
            Some(Err(err)) => {
                ui.colored_label(WARN(), err.as_str());
                return;
            }
            None => return,
        };
        let count = history.versions.len();
        let wide = ui.available_width() >= 610.;
        ui.horizontal(|ui| {
            let caption = if history.limited { tf("最近 {} 版", &[&count]) } else { tf("{} 个版本", &[&count]) };
            ui.label(RichText::new(caption).color(ACCENT()).strong());
            ui.label(RichText::new(range_label(self.local)).monospace().color(TEXT2()));
            let file = self.path.file_name().unwrap_or_default().to_string_lossy();
            ui.add(egui::Label::new(file.as_ref()).truncate()).on_hover_text(self.path.display().to_string());
        });
        if history.dirty {
            let note = tf("编辑器与 HEAD 不同，按 HEAD {} 近似追溯，不含本地修改", &[&range_label(history.head)]);
            ui.add(egui::Label::new(RichText::new(&note).small().color(WARN())).truncate()).on_hover_text(note);
        }
        ui.separator();
        if !wide {
            let width = ui.available_width();
            let label = |i: usize| {
                let v = &history.versions[i];
                format!("{}  ·  {}  ·  {}", v.date, v.author, v.subject)
            };
            egui::ComboBox::from_id_salt("evolution-version")
                .width(width)
                .truncate()
                .selected_text(label(self.selected))
                .show_ui(ui, |ui| {
                    ui.set_max_width(width);
                    for i in 0..count {
                        ui.selectable_value(&mut self.selected, i, label(i));
                    }
                });
        }
        let rect = ui.available_rect_before_wrap();
        ui.allocate_rect(rect, Sense::hover());
        let mut preview = rect;
        if wide {
            let x = rect.left() + (rect.width() * 0.32).clamp(220., 310.);
            let mut timeline = ui.new_child(egui::UiBuilder::new().max_rect(rect.with_max_x(x - 5.)));
            let old = self.selected;
            ui.input_mut(|i| {
                if i.consume_key(egui::Modifiers::NONE, Key::ArrowUp) {
                    self.selected = self.selected.saturating_sub(1);
                }
                if i.consume_key(egui::Modifiers::NONE, Key::ArrowDown) {
                    self.selected = (self.selected + 1).min(count - 1);
                }
            });
            timeline.spacing_mut().item_spacing.y = 0.;
            egui::ScrollArea::vertical()
                .id_salt(("evolution-list", &self.path, self.local))
                .auto_shrink([false, false])
                .show(&mut timeline, |ui| {
                    for (i, version) in history.versions.iter().enumerate() {
                        let active = self.selected == i;
                        let row = version.row(ui, active, i, count);
                        if old != self.selected && active {
                            row.scroll_to_me(None);
                        }
                        if row.clicked() {
                            self.selected = i;
                        }
                    }
                });
            ui.painter().vline(x, rect.y_range(), st(1., LINE()));
            preview.min.x = x + 8.;
        }
        let mut pane = ui.new_child(egui::UiBuilder::new().max_rect(preview));
        let version = &mut history.versions[self.selected];
        let mut copy = None;
        pane.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 5.;
            ui.selectable_value(&mut self.changes, true, t("差异"));
            ui.selectable_value(&mut self.changes, false, t("代码"));
            let tip = if self.changes { t("复制此版本差异") } else { t("复制此版本代码") };
            if icon_button(ui, Icon::Copy, &tip, false).clicked() {
                copy = Some(if self.changes { version.patch.raw.clone() } else { version.code.raw.clone() });
            }
            if hash_chip(ui, &version.hash[..8], VIOLET()).on_hover_text(format!("{}\n{}", t("复制提交哈希"), version.hash)).clicked() {
                copy = Some(version.hash.clone());
            }
            if let Some(s) = copy {
                ui.ctx().copy_text(s);
                self.copied = Some(Instant::now());
                ui.ctx().request_repaint_after(Duration::from_secs(1));
            }
            if self.copied.is_some_and(|when| when.elapsed() < Duration::from_secs(1)) {
                ui.colored_label(OK(), t("已复制"));
            } else if ui.available_width() > 115. {
                ui.label(RichText::new(format!("+{}", version.patch.adds)).monospace().color(OK()));
                ui.label(RichText::new(format!("−{}", version.patch.dels)).monospace().color(ERR()));
            }
        });
        pane.separator();
        let id = egui::Id::new((&self.path, self.local, &version.hash, self.changes)).value();
        let view = if self.changes { &mut version.patch } else { &mut version.code };
        // Reuse the syntax-aware, virtualized Git diff reader in read-only mode.
        view.body(&mut pane, id, None, true, &mut None, &mut None);
    }
}

impl Revision {
    fn row(&self, ui: &mut Ui, active: bool, index: usize, count: usize) -> egui::Response {
        let (r, response) = ui.allocate_exact_size(vec2(ui.available_width(), 55.), Sense::click());
        if ui.is_rect_visible(r) {
            let p = ui.painter_at(r);
            list_selection(&p, r, &response, active, ACCENT());
            let dot = pos2(r.left() + 18., r.center().y);
            if count > 1 {
                let top = if index == 0 { dot.y } else { r.top() };
                let bottom = if index + 1 == count { dot.y } else { r.bottom() };
                p.vline(dot.x, top..=bottom, st(1., LINE()));
            }
            if active {
                p.circle_filled(dot, 7., ACCENT().gamma_multiply(0.20));
            }
            p.circle_filled(dot, 3.5, if active { ACCENT() } else { TEXT3() });
            let label = |y, text, font, color| {
                let mut job = egui::text::LayoutJob::simple_singleline(text, font, color);
                job.wrap = egui::text::TextWrapping::truncate_at_width((r.width() - 42.).max(1.));
                let galley = p.layout_job(job);
                p.galley(pos2(dot.x + 13., y - galley.size().y * 0.5), galley, color);
            };
            label(dot.y - 9., self.subject.clone(), FontId::proportional(13.), if active { ACCENT() } else { TEXT() });
            label(dot.y + 10., format!("{}   ·   {}", self.date, self.author), FontId::proportional(11.5), TEXT3());
        }
        response
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_text(format!("{}\n{}   ·   {}\n{}", self.subject, self.author, self.date, self.hash))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn editor_projection_handles_insertions_deletions_and_replacements() {
        let base = "a\nb\nc\nd\ne\n";
        assert_eq!(project(base, "a\r\nb\r\nc\r\nd\r\ne\r\n", 1, 2), Some(((1, 2), false)));
        assert_eq!(project(base, "extra\na\nb\nc\nd\ne\n", 3, 5), Some(((2, 4), true)));
        assert_eq!(project(base, "a\nextra\nb\nc\nd\ne\n", 2, 2), None);
        assert_eq!(project(base, "a\nb\nnew\ne\n", 3, 3), Some(((3, 4), true)));
        assert_eq!(project(base, "a\nb\ne\n", 2, 3), Some(((2, 5), true)));
        assert_eq!(project(base, "a\nb\ne\n", 3, 3), Some(((5, 5), true)));
        assert_eq!(project(base, base, 6, 6), None);
    }

    #[test]
    fn traces_real_git_history_without_touching_index_disk_or_head() {
        let repo = tempfile::tempdir().unwrap();
        let root = repo.path();
        let run = |args: &[&str]| git::git(root, args).unwrap();
        run(&["init", "-q"]);
        run(&["config", "user.name", "QC Test"]);
        run(&["config", "user.email", "git@example.invalid"]);
        run(&["config", "commit.gpgsign", "false"]);
        run(&["config", "core.autocrlf", "false"]);
        std::fs::create_dir(root.join("src")).unwrap();
        let name = "src/设备 驱动.c";
        let path = root.join(name);
        let first = "// UART\nint baud(void) {\n  return 9600;\n}\n";
        let second = first.replace("9600", "115200");
        for (source, subject) in [(first, "init"), (second.as_str(), "raise baud")] {
            std::fs::write(&path, source).unwrap();
            run(&["add", "--", name]);
            run(&["commit", "-qm", subject]);
        }
        let head = run(&["rev-parse", "HEAD"]);
        std::fs::write(&path, format!("// staged\n{second}")).unwrap();
        run(&["add", "--", name]);
        let staged = run(&["diff", "--cached"]);
        let disk = format!("// on disk\n{second}");
        std::fs::write(&path, &disk).unwrap();
        let editor = format!("// unsaved\n{disk}");
        let history = load(root, &path, 4, 6, &editor).unwrap();
        assert_eq!(history.head, (2, 4));
        assert!(history.dirty && !history.limited);
        assert_eq!(history.versions.len(), 2);
        let latest = &history.versions[0];
        assert_eq!(latest.hash, head.trim());
        assert_eq!(latest.author, "QC Test");
        assert_eq!(latest.subject, "raise baud");
        assert_eq!(latest.code.raw, "int baud(void) {\n  return 115200;\n}\n");
        assert_eq!(history.versions[1].code.raw, "int baud(void) {\n  return 9600;\n}\n");
        assert!(latest.patch.raw.contains("-  return 9600;\n+  return 115200;"));
        assert_eq!((latest.patch.adds, latest.patch.dels), (1, 1));
        assert!(load(root, &path, 1, 1, &editor).is_err());
        assert_eq!(run(&["rev-parse", "HEAD"]), head);
        assert_eq!(run(&["diff", "--cached"]), staged);
        assert_eq!(std::fs::read_to_string(&path).unwrap(), disk);
    }

    #[test]
    fn truncated_output_never_includes_a_partial_revision() {
        let record = format!("\0{}\0Alice\x002026-01-02\0one\0\n\n@@ -0,0 +1,1 @@\n+first\n", "a".repeat(40));
        let text = format!("{record}{record}incomplete");
        let (versions, clipped) = revisions(text.as_bytes(), "test.c", true).unwrap();
        assert!(clipped);
        assert_eq!(versions.len(), 1);
        assert_eq!(versions[0].code.raw, "first\n");
        assert!(revisions(record.as_bytes(), "test.c", true).is_err());
    }
}
