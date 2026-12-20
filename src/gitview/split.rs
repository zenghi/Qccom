//! Suggested groups are display-only. Always stage the exact reviewed Git hunks,
//! in their original file order, in a single cached patch transaction.
use super::*;
use std::io::Read;
use std::ops::Range;
use std::process::{Command, Stdio};

#[derive(Clone, Copy, PartialEq, Debug)]
enum Group {
    Source,
    Test,
    Config,
    Docs,
    Log,
    Generated,
}

impl Group {
    const ALL: [Self; 6] = [Self::Source, Self::Test, Self::Config, Self::Docs, Self::Log, Self::Generated];

    fn label(self) -> (String, Color32) {
        match self {
            Self::Source => (t("功能代码"), ACCENT()),
            Self::Test => (t("测试"), OK()),
            Self::Config => (t("配置文件"), DEBUG()),
            Self::Docs => (t("文档"), VIOLET()),
            Self::Log => (t("调试日志"), WARN()),
            Self::Generated => (t("生成产物"), TEXT2()),
        }
    }

    fn classify(path: &str, lines: &[DiffLine]) -> Self {
        let path = path.to_ascii_lowercase();
        let name = path.rsplit('/').next().unwrap_or_default();
        let ext = name.rsplit('.').next().unwrap_or_default();
        let under = |dirs: &[&str]| path.split('/').any(|d| dirs.contains(&d));
        if under(&["target", "dist", "build", "generated", "out", "obj", "objects", "listings", "cmakefiles"])
            || matches!(ext, "hex" | "bin" | "elf" | "map" | "lst" | "srec" | "ihex" | "o" | "d" | "axf")
            || name.contains(".generated.")
            || name.ends_with(".min.js")
        {
            return Self::Generated;
        }
        if under(&["doc", "docs"]) || matches!(ext, "md" | "rst" | "adoc") || name.starts_with("readme") {
            return Self::Docs;
        }
        if under(&["test", "tests", "spec", "__tests__"]) || name.starts_with("test_") || name.contains("_test.") || name.contains(".spec.") || name.contains(".test.") {
            return Self::Test;
        }
        if name.starts_with(".env")
            || matches!(name, "makefile" | "cmakelists.txt" | ".gitignore" | ".gitattributes")
            || matches!(
                ext,
                "ini" | "toml" | "cfg" | "conf" | "json" | "yaml" | "yml" | "xml" | "lock" | "cmake" | "pem" | "key" | "ioc" | "uvprojx"
            )
        {
            return Self::Config;
        }
        if ext == "log" {
            return Self::Log;
        }
        // Mixed hunks stay in Source. Never split adjacent lines by heuristics.
        let mut log = false;
        for line in lines.iter().filter(|l| matches!(l.kind, DiffKind::Add | DiffKind::Del)) {
            let s = line.text.trim();
            if s.is_empty() {
                continue;
            }
            if ![
                "printf(",
                "puts(",
                "print(",
                "dbg!(",
                "println!(",
                "eprintln!(",
                "log::",
                "tracing::",
                "LOG_",
                "ESP_LOG",
                "debug!(",
                "trace!(",
                "console.log(",
                "console.debug(",
                "Serial.print",
                "logging.debug(",
            ]
            .iter()
            .any(|prefix| s.starts_with(prefix))
            {
                return Self::Source;
            }
            log = true;
        }
        if log {
            Self::Log
        } else {
            Self::Source
        }
    }
}

struct File {
    status: StatusFile,
    patch: String,
    header: usize,
}

struct Piece {
    file: usize,
    bytes: Range<usize>,
    group: Group,
    line: u32,
    chosen: bool,
    preview: DiffView,
}

#[derive(Clone, Copy)]
enum Row {
    Group(Group),
    Piece(usize),
}

#[derive(Default)]
struct Plan {
    branch: String,
    head: Option<String>,
    files: Vec<File>,
    pieces: Vec<Piece>,
    rows: Vec<Row>,
    skipped: usize,
    active: usize,
}

const FILE_LIMIT: usize = 1024 * 1024;

// git diff --no-index returns 1 for a valid new file. Keep raw bytes until
// UTF-8 validation: replacement characters must never enter an index patch.
fn read_patch(root: &Path, f: &StatusFile) -> Result<Option<String>, String> {
    let new = f.x == '?';
    if f.y != 'D' && !std::fs::symlink_metadata(root.join(&f.path)).is_ok_and(|m| m.is_file() && m.len() <= FILE_LIMIT as u64) {
        return Ok(None);
    }
    let mut cmd = Command::new("git");
    cmd.env("GIT_TERMINAL_PROMPT", "0").arg("-C").arg(root).args(["--literal-pathspecs", "diff"]);
    if new {
        cmd.arg("--no-index");
    }
    cmd.args([
        "--no-color",
        "--no-ext-diff",
        "--no-textconv",
        "--ignore-submodules=all",
        "--full-index",
        "--no-renames",
        "--src-prefix=a/",
        "--dst-prefix=b/",
        "-U3",
        "--",
    ]);
    if new {
        cmd.arg("/dev/null");
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    let mut child = cmd.arg(&f.path).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().map_err(|e| e.to_string())?;
    let mut raw = Vec::new();
    let read = child.stdout.take().unwrap().take(FILE_LIMIT as u64 + 1).read_to_end(&mut raw);
    let status = child.wait().map_err(|e| e.to_string())?;
    read.map_err(|e| e.to_string())?;
    if raw.len() > FILE_LIMIT || status.code() != Some(i32::from(new)) || raw.contains(&0) {
        return Ok(None);
    }
    Ok(String::from_utf8(raw).ok())
}

// Canonicalize the longest existing prefix. A deleted file can still be open
// under a symlinked project directory, even when its own path no longer resolves.
fn real_path(path: &Path) -> PathBuf {
    for parent in path.ancestors() {
        if let Ok(mut base) = parent.canonicalize() {
            if let Ok(tail) = path.strip_prefix(parent) {
                if !tail.as_os_str().is_empty() {
                    base.push(tail);
                }
            }
            return base;
        }
    }
    path.to_path_buf()
}

#[cfg(any(windows, test))]
fn windows_key(path: &Path) -> PathBuf {
    let lower = path.to_string_lossy().replace('/', "\\").to_lowercase();
    if let Some(unc) = lower.strip_prefix(r"\\?\unc\") {
        return PathBuf::from(format!(r"\\{unc}"));
    }
    PathBuf::from(lower.strip_prefix(r"\\?\").or_else(|| lower.strip_prefix(r"\\.\")).unwrap_or(&lower))
}

#[cfg(unix)]
fn file_id(path: &Path) -> Option<(u64, u64)> {
    use std::os::unix::fs::MetadataExt;
    let meta = path.metadata().ok()?;
    meta.is_file().then(|| (meta.dev(), meta.ino()))
}

#[cfg(windows)]
fn file_id(path: &Path) -> Option<(u64, u64)> {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Storage::FileSystem::{GetFileInformationByHandle, BY_HANDLE_FILE_INFORMATION};
    let file = std::fs::File::open(path).ok()?;
    let mut info = BY_HANDLE_FILE_INFORMATION::default();
    // SAFETY: file owns the handle for this synchronous call and info is writable.
    if unsafe { GetFileInformationByHandle(file.as_raw_handle(), &mut info) } == 0 {
        return None;
    }
    let id = ((info.nFileIndexHigh as u64) << 32) | info.nFileIndexLow as u64;
    (id != 0).then_some((info.dwVolumeSerialNumber as u64, id))
}

#[cfg(not(any(unix, windows)))]
fn file_id(_: &Path) -> Option<(u64, u64)> {
    None
}

struct FileKey {
    path: PathBuf,
    id: Option<(u64, u64)>,
}

impl FileKey {
    fn new(path: &Path) -> Self {
        let id = file_id(path);
        let path = real_path(path);
        #[cfg(windows)]
        let path = windows_key(&path);
        Self { path, id }
    }

    fn same(&self, other: &Self) -> bool {
        self.path == other.path || self.id.is_some() && self.id == other.id
    }
}

impl Plan {
    fn scan(root: &Path) -> Result<Self, String> {
        let status = git::status(root)?;
        let mut plan = Self {
            branch: status.branch,
            head: git::git(root, &["rev-parse", "--verify", "HEAD"]).ok(),
            ..Default::default()
        };
        let mut bytes = 0;
        let mut attempts = 0;
        for f in status.files {
            if f.y == ' ' {
                continue;
            }
            let ordinary = matches!((f.x, f.y), (' ' | 'M' | 'A' | 'R' | 'C', 'M' | 'D') | ('?', '?'));
            if !ordinary || f.path.contains('\u{fffd}') || attempts >= 160 || bytes >= 6 * FILE_LIMIT || plan.pieces.len() >= 2500 {
                plan.skipped += 1;
                continue;
            }
            attempts += 1;
            let Some(patch) = read_patch(root, &f)? else {
                plan.skipped += 1;
                continue;
            };
            bytes += patch.len();
            if !plan.insert(f, patch) {
                plan.skipped += 1;
            }
        }
        for g in Group::ALL {
            let first = plan.rows.len();
            for (i, piece) in plan.pieces.iter().enumerate().filter(|(_, p)| p.group == g) {
                if plan.rows.len() == first {
                    plan.rows.push(Row::Group(piece.group));
                }
                plan.rows.push(Row::Piece(i));
            }
        }
        if let Some(Row::Piece(i)) = plan.rows.get(1) {
            plan.active = *i;
        }
        Ok(plan)
    }

    fn insert(&mut self, status: StatusFile, patch: String) -> bool {
        let mut starts: Vec<_> = patch.match_indices("\n@@ -").map(|(i, _)| i + 1).collect();
        let Some(&header) = starts.first() else { return false };
        // A selected text hunk must never silently stage chmod, links or a second path.
        if !patch.starts_with("diff --git ")
            || patch.contains("\ndiff --git ")
            || patch[..header].contains("\nold mode ")
            || patch[..header].contains(" 120000")
            || patch[..header].contains(" 160000")
            || self.pieces.len() + starts.len() > 2500
            || patch.lines().take(50001).count() > 50000
        {
            return false;
        }
        starts.push(patch.len());
        for pair in starts.windows(2) {
            let bytes = pair[0]..pair[1];
            let content = DiffContent::prepare((patch[bytes.clone()].to_owned(), 0));
            let group = Group::classify(&status.path, &content.lines);
            let line = content
                .lines
                .iter()
                .find(|l| matches!(l.kind, DiffKind::Add | DiffKind::Del))
                .and_then(|l| l.new.or(l.old))
                .unwrap_or(1);
            self.pieces.push(Piece {
                file: self.files.len(),
                bytes,
                group,
                line,
                chosen: false,
                preview: DiffView {
                    scroll_to_blame: false,
                    title: String::new(),
                    path: status.path.clone(),
                    lang: Lang::from_path(Path::new(&status.path)),
                    lines: content.lines,
                    adds: content.adds,
                    dels: content.dels,
                    loading: false,
                    err: None,
                    index: content.index,
                    reader: diff_ui::Reader::default(),
                    raw: String::new(),
                    work: None,
                    staged_hunks: 0,
                },
            });
        }
        self.files.push(File { status, patch, header });
        true
    }

    fn stage(&self, root: &Path, unsaved: &[PathBuf]) -> Result<(), String> {
        let stale = || t("分支、暂存区或文件已变更，请刷新后重新选择");
        let selected = self.files.iter().enumerate().filter(|(i, _)| self.pieces.iter().any(|p| p.file == *i && p.chosen)).collect::<Vec<_>>();
        if selected.is_empty() {
            return Err(t("先选择差异块"));
        }
        let paths = selected.iter().map(|(_, file)| file.status.path.as_str()).collect::<Vec<_>>();
        // Porcelain v2 captures branch, HEAD and full index blob IDs in one
        // invocation. Recheck after all potentially expensive per-file reads.
        let mut args = vec!["--literal-pathspecs", "status", "--porcelain=v2", "--branch", "-z", "-uall", "--"];
        args.extend(paths.iter().copied());
        let before = git::git(root, &args)?;
        let state = git::status(root)?;
        if self.branch != state.branch || self.head != git::git(root, &["rev-parse", "--verify", "HEAD"]).ok() {
            return Err(stale());
        }
        let dirty: Vec<_> = unsaved.iter().map(|p| FileKey::new(&root.join(p))).collect();
        let mut patch = String::new();
        for (index, file) in selected {
            let f = &file.status;
            if !dirty.is_empty() {
                let key = FileKey::new(&root.join(&f.path));
                if dirty.iter().any(|other| key.same(other)) {
                    return Err(tf("请先保存编辑器中的 {}", &[&f.path]));
                }
            }
            let mut matches = state.files.iter().filter(|now| now.path == f.path);
            if !matches.next().is_some_and(|now| now.x == f.x && now.y == f.y) || matches.next().is_some() || read_patch(root, f)?.as_ref() != Some(&file.patch) {
                return Err(stale());
            }
            patch.push_str(&file.patch[..file.header]);
            for p in self.pieces.iter().filter(|p| p.file == index && p.chosen) {
                patch.push_str(&file.patch[p.bytes.clone()]);
            }
        }
        // Ask Git itself to decode quoted/new-file paths. A no-index patch
        // must resolve to exactly its previewed relative destination on Windows too.
        let stats = git::git_with_input(root, &["apply", "--numstat", "-z", "-"], Some(patch.as_bytes()))?;
        let destinations = stats.split_terminator('\0').filter_map(|row| row.splitn(3, '\t').nth(2));
        if destinations.ne(paths) || git::git(root, &args)? != before {
            return Err(stale());
        }
        git::git_with_input(root, &["apply", "--cached", "--whitespace=nowarn", "-"], Some(patch.as_bytes())).map(|_| ())
    }
}

impl Plan {
    fn list(&mut self, ui: &mut Ui) {
        ui.spacing_mut().item_spacing = vec2(5., 0.);
        egui::ScrollArea::vertical()
            .id_salt("split-list")
            .auto_shrink([false, false])
            .show_rows(ui, 28., self.rows.len(), |ui, rows| {
                for row in rows {
                    ui.horizontal(|ui| {
                        ui.set_height(28.);
                        match self.rows[row] {
                            Row::Group(group) => {
                                let (label, tone) = group.label();
                                let members = self.pieces.iter().filter(|p| p.group == group);
                                let n = members.clone().count();
                                let count = members.filter(|p| p.chosen).count();
                                let mut all = count == n;
                                let check = egui::Checkbox::new(&mut all, RichText::new(label).strong().color(tone)).indeterminate(count > 0 && count < n);
                                if ui.add(check).changed() {
                                    for p in self.pieces.iter_mut().filter(|p| p.group == group) {
                                        p.chosen = all;
                                    }
                                }
                                ui.weak(format!("{count}/{n}"));
                            }
                            Row::Piece(i) => {
                                let piece = &mut self.pieces[i];
                                if ui.checkbox(&mut piece.chosen, "").changed() {
                                    self.active = i;
                                }
                                let status = &self.files[piece.file].status;
                                let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width().max(1.), 26.), Sense::click());
                                let p = ui.painter_at(rect);
                                list_selection(&p, rect, &response, self.active == i, ACCENT());
                                let name = status.path.rsplit('/').next().unwrap_or_default();
                                file_badge(&p, pos2(rect.left() + 12., rect.center().y), name);
                                let mut right = rect.right() - 5.;
                                if rect.width() > 215. {
                                    for (s, tone) in [(format!("−{}", piece.preview.dels), ERR()), (format!("+{}", piece.preview.adds), OK())] {
                                        let r = p.text(pos2(right, rect.center().y), Align2::RIGHT_CENTER, s, FontId::monospace(11.), tone);
                                        right -= r.width().max(20.) + 5.;
                                    }
                                }
                                let line = p.text(pos2(right, rect.center().y), Align2::RIGHT_CENTER, format!("L{}", piece.line), FontId::monospace(11.), TEXT3());
                                let left = rect.left() + 26.;
                                if line.left() > left + 6. {
                                    draw_ref_name(
                                        &p,
                                        rect.with_min_x(left).with_max_x(line.left() - 6.),
                                        name,
                                        FontId::proportional(12.5),
                                        if self.active == i { TEXT() } else { TEXT2() },
                                    );
                                }
                                if response.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(&status.path).clicked() {
                                    self.active = i;
                                }
                            }
                        }
                    });
                }
            });
    }

    fn detail(&mut self, ui: &mut Ui) {
        let piece = &mut self.pieces[self.active];
        let file = &self.files[piece.file].status;
        ui.horizontal(|ui| {
            ui.set_height(24.);
            ui.checkbox(&mut piece.chosen, t("选入此块"));
            ui.separator();
            if file.x == '?' {
                ui.colored_label(OK(), t("新文件"));
            } else if file.y == 'D' {
                ui.colored_label(ERR(), t("删除"));
            }
            ui.add(egui::Label::new(RichText::new(&file.path).color(TEXT2())).truncate()).on_hover_text(&file.path);
        });
        piece.preview.body(ui, self.active as u64, None, true, &mut None, &mut None);
    }

    fn panes(&mut self, ui: &mut Ui) {
        let size = ui.available_size();
        let layout = egui::Layout::top_down(egui::Align::Min);
        if size.x < 565. {
            ui.allocate_ui_with_layout(vec2(size.x, (size.y * 0.44).max(28.)), layout, |ui| self.list(ui));
            ui.separator();
            self.detail(ui);
        } else {
            ui.horizontal_top(|ui| {
                let w = (size.x * 0.38).clamp(230., 375.);
                ui.allocate_ui_with_layout(vec2(w, size.y), layout, |ui| self.list(ui));
                ui.separator();
                ui.allocate_ui_with_layout(ui.available_size(), layout, |ui| self.detail(ui));
            });
        }
    }
}

pub(super) struct Panel {
    root: PathBuf,
    ctx: egui::Context,
    plan: Plan,
    job: Option<Receiver<Result<Plan, String>>>,
    error: Option<String>,
    writing: bool,
    changed: bool,
}

impl Panel {
    pub(super) fn new(root: PathBuf, ctx: egui::Context) -> Self {
        let mut panel = Self {
            root,
            ctx,
            plan: Plan::default(),
            job: None,
            error: None,
            writing: false,
            changed: false,
        };
        panel.start(None);
        panel
    }

    fn start(&mut self, stage: Option<Vec<PathBuf>>) {
        let (tx, rx) = mpsc::channel();
        self.job = Some(rx);
        self.error = None;
        self.writing = stage.is_some();
        let root = self.root.clone();
        let ctx = self.ctx.clone();
        let plan = std::mem::take(&mut self.plan);
        std::thread::spawn(move || {
            let result = if let Some(unsaved) = stage {
                plan.stage(&root, &unsaved).map(|_| Plan::default())
            } else {
                Plan::scan(&root)
            };
            let _ = tx.send(result);
            ctx.request_repaint();
        });
    }

    pub(super) fn staging(&self) -> bool {
        self.writing
    }

    pub(super) fn take_changed(&mut self) -> bool {
        std::mem::take(&mut self.changed)
    }

    pub(super) fn ui(&mut self, ui: &mut Ui, unsaved: &[PathBuf]) {
        if let Some(job) = &self.job {
            match job.try_recv() {
                Ok(Ok(plan)) => {
                    self.plan = plan;
                    self.changed = self.writing;
                }
                Ok(Err(e)) => self.error = Some(e),
                Err(mpsc::TryRecvError::Disconnected) => self.error = Some(t("后台任务已停止，请刷新重试")),
                Err(mpsc::TryRecvError::Empty) => {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label(if self.writing {
                            t("正在校验并暂存所选差异块…")
                        } else {
                            t("正在分析未暂存的改动…")
                        });
                    });
                    return;
                }
            }
            self.job = None;
            self.writing = false;
        }
        let n = self.plan.pieces.iter().filter(|p| p.chosen).count();
        let mut submit = false;
        let mut refresh = false;
        ui.horizontal_wrapped(|ui| {
            let button = egui::Button::new(RichText::new(tf("暂存所选 {} 块", &[&n])).strong().color(ON_ACCENT()))
                .fill(ACCENT())
                .min_size(vec2(0., 26.));
            submit = ui.add_enabled(n > 0, button).clicked();
            refresh = icon_button(ui, Icon::Refresh, &t("重新分析"), false).clicked();
            ui.weak(t("保留已有暂存，不自动提交"));
            if self.plan.skipped > 0 {
                ui.colored_label(WARN(), tf("跳过 {} 个文件", &[&self.plan.skipped]))
                    .on_hover_text(t("二进制、超限、特殊状态或非 UTF-8 文件请在工作区处理"));
            }
        });
        ui.separator();
        if submit {
            self.start(Some(unsaved.to_vec()));
        } else if refresh {
            self.start(None);
        } else if let Some(error) = &self.error {
            ui.colored_label(ERR(), error);
        } else if self.changed {
            ui.colored_label(OK(), t("已暂存所选差异块"));
        } else if self.plan.pieces.is_empty() {
            ui.weak(t("没有可拆分的文本改动"));
        } else {
            self.plan.panes(ui);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn repo() -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        git::git(dir.path(), &["init", "-q"]).unwrap();
        git::git(dir.path(), &["config", "core.autocrlf", "false"]).unwrap();
        dir
    }

    #[test]
    fn selected_hunk_keeps_other_staged_content_and_does_not_commit() {
        let dir = repo();
        let root = dir.path();
        let gap = (0..14).map(|i| format!("// {i}\n")).collect::<String>();
        let staged = format!("int baud = 9600;\n{gap}return;\n");
        fs::write(root.join("main.c"), &staged).unwrap();
        fs::write(root.join("already.txt"), "already staged").unwrap();
        git::git(root, &["add", "main.c", "already.txt"]).unwrap();
        let source = staged.replace("9600", "115200");
        let work = source.replace("return;", "printf(\"debug\");\nreturn;");
        fs::write(root.join("main.c"), &work).unwrap();
        let mut plan = Plan::scan(root).unwrap();
        assert_eq!(plan.pieces.iter().map(|p| p.group).collect::<Vec<_>>(), [Group::Source, Group::Log]);
        assert!(plan.pieces.iter().all(|p| !p.chosen));
        plan.pieces[0].chosen = true;
        plan.stage(root, &[]).unwrap();
        assert_eq!(git::git(root, &["show", ":main.c"]).unwrap(), source);
        assert_eq!(git::git(root, &["show", ":already.txt"]).unwrap(), "already staged");
        assert_eq!(fs::read_to_string(root.join("main.c")).unwrap(), work);
        assert!(git::git(root, &["rev-parse", "--verify", "HEAD"]).is_err());
        assert!(plan.stage(root, &[]).is_err());
    }

    #[test]
    fn new_text_file_stages_literal_name_and_preserves_missing_final_newline() {
        let dir = repo();
        let root = dir.path();
        fs::write(root.join("board [1].hex"), ":00000001FF").unwrap();
        fs::write(root.join("board 1.hex"), ":must stay untracked").unwrap();
        fs::write(root.join("firmware.bin"), [0, 1, 2]).unwrap();
        fs::write(root.join("invalid.c"), [0xff, 0x41]).unwrap();
        let mut plan = Plan::scan(root).unwrap();
        assert_eq!(plan.skipped, 2);
        assert_eq!(plan.pieces.len(), 2);
        assert!(plan.pieces.iter().all(|p| p.group == Group::Generated));
        for p in &mut plan.pieces {
            p.chosen = plan.files[p.file].status.path == "board [1].hex";
        }
        plan.stage(root, &[]).unwrap();
        assert_eq!(git::git(root, &["show", ":board [1].hex"]).unwrap(), ":00000001FF");
        assert_eq!(git::git(root, &["ls-files"]).unwrap(), "board [1].hex\n");
    }

    #[test]
    fn grouped_preview_at_narrow_and_wide_sizes_keeps_selection_empty() {
        let dir = repo();
        let root = dir.path();
        fs::write(root.join("board.toml"), "baud = 9600\n").unwrap();
        fs::write(root.join("test_uart.c"), "check();\n").unwrap();
        let mut plan = Plan::scan(root).unwrap();
        assert_eq!(plan.pieces[plan.active].group, Group::Test);
        assert!(plan.pieces.iter().any(|p| p.group == Group::Config));
        let ctx = egui::Context::default();
        crate::theme::load_fonts(&ctx);
        for width in [290., 920.] {
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(pos2(0., 0.), vec2(width, 410.))),
                ..Default::default()
            };
            let _ = ctx.run(input, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| plan.panes(ui));
            });
            assert!(plan.pieces.iter().all(|p| !p.chosen));
        }
    }

    #[test]
    fn dirty_aliases_do_not_bypass_the_editor_guard() {
        let dir = repo();
        let root = dir.path();
        fs::create_dir(root.join("src")).unwrap();
        let path = root.join("src/main.c");
        fs::write(&path, "int main() {}\n").unwrap();
        fs::hard_link(&path, root.join("alias.c")).unwrap();
        let mut plan = Plan::scan(root).unwrap();
        let i = plan.files.iter().position(|f| f.status.path == "src/main.c").unwrap();
        plan.pieces.iter_mut().find(|p| p.file == i).unwrap().chosen = true;
        for alias in [PathBuf::from("src/../src/main.c"), root.join("alias.c")] {
            assert!(plan.stage(root, &[alias]).is_err());
        }
        assert!(git::git(root, &["ls-files"]).unwrap().is_empty());
    }

    #[cfg(unix)]
    #[test]
    fn deleted_path_under_linked_directory_is_still_protected() {
        let dir = repo();
        let root = dir.path();
        fs::create_dir(root.join("src")).unwrap();
        let path = root.join("src/main.c");
        fs::write(&path, "before deletion\n").unwrap();
        git::git(root, &["add", "src/main.c"]).unwrap();
        std::os::unix::fs::symlink(root.join("src"), root.join("link")).unwrap();
        fs::remove_file(path).unwrap();
        let mut plan = Plan::scan(root).unwrap();
        plan.pieces[0].chosen = true;
        assert!(plan.stage(root, &[root.join("link/main.c")]).is_err());
        assert_eq!(git::git(root, &["show", ":src/main.c"]).unwrap(), "before deletion\n");
    }

    #[test]
    fn extended_drive_and_unc_prefixes_are_equivalent() {
        assert_eq!(windows_key(Path::new(r"\\?\C:\Work\Main.c")), windows_key(Path::new("c:/work/main.C")));
        assert_eq!(windows_key(Path::new(r"\\?\UNC\Server\Share\Main.c")), windows_key(Path::new(r"\\server\share\main.c")));
    }

    #[test]
    fn new_nested_unicode_filename_checks_destination_and_head() {
        let dir = repo();
        let root = dir.path();
        fs::create_dir(root.join("设备 A")).unwrap();
        let file = "设备 A/串口 [1].c";
        fs::write(root.join(file), "void init(void);\n").unwrap();
        let mut plan = Plan::scan(root).unwrap();
        plan.pieces[0].chosen = true;
        git::git(root, &["symbolic-ref", "HEAD", "refs/heads/review-other"]).unwrap();
        assert!(plan.stage(root, &[]).is_err());
        assert!(git::git(root, &["ls-files"]).unwrap().is_empty());
        let mut current = Plan::scan(root).unwrap();
        current.pieces[0].chosen = true;
        current.stage(root, &[]).unwrap();
        assert_eq!(git::git(root, &["show", &format!(":{file}")]).unwrap(), "void init(void);\n");
    }

    #[test]
    fn unsaved_or_stale_later_file_prevents_partial_writes() {
        let dir = repo();
        let root = dir.path();
        let later = root.join("z.md");
        fs::write(root.join("a.c"), "int main() {}\n").unwrap();
        fs::write(&later, "first\n").unwrap();
        let mut plan = Plan::scan(root).unwrap();
        assert_eq!(plan.pieces.len(), 2);
        assert_eq!(plan.pieces[1].group, Group::Docs);
        for piece in &mut plan.pieces {
            piece.chosen = true;
        }
        assert!(plan.stage(root, std::slice::from_ref(&later)).is_err());
        assert!(git::git(root, &["ls-files"]).unwrap().is_empty());
        fs::write(later, "changed externally\n").unwrap();
        assert!(plan.stage(root, &[]).is_err());
        assert!(git::git(root, &["ls-files"]).unwrap().is_empty());
    }
}
