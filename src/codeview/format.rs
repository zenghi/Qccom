//! 编辑器右键和快捷键共用的整理操作。只把文档快照交给后台，工具不接触源文件。
//! 完成时按标签、版本和磁盘状态复核，通过后作为一笔普通编辑应用。
use super::*;
use crate::app::menu_item;
use std::ops::Range;
use std::process::{Command, Stdio};
use std::time::Duration;

const MAX_BYTES: usize = 8 << 20;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Mode {
    Auto,
    Indent(&'static str),
    Trim,
    OnSave,
}

#[derive(Default)]
struct Scope {
    selection: Option<Range<usize>>,
    lines: Option<(usize, usize)>,
}

impl Scope {
    fn new(d: &Doc, mode: Mode) -> Result<Self, &'static str> {
        if mode == Mode::OnSave {
            return Ok(Self::default());
        }
        if d.ed.sels.len() != 1 {
            return Err(t("请选择一处连续的代码"));
        }
        let selection = d.ed.primary_sel().range();
        if selection.is_empty() || selection == (0..d.buf.text.len()) {
            return Ok(Self::default());
        }
        let (start, end) = d.ed.sel_line_span(&d.buf);
        Ok(Self {
            selection: Some(selection),
            lines: Some((start + 1, end + 1)),
        })
    }
}

type Edit = (Range<usize>, String);
struct Output {
    edit: Option<Edit>,
    indented: bool,
    trimmed: usize,
}

pub(super) struct Pending {
    path: PathBuf,
    ver: u64,
    lang: Lang,
    encoding: (bool, bool, bool),
    mtime: Option<std::time::SystemTime>,
    mode: Mode,
    rx: Receiver<Result<Output, String>>,
}

impl Pending {
    fn current(&self, d: &Doc) -> bool {
        self.path == d.path
            && self.ver == d.buf.ver
            && self.lang == d.lang
            && self.mtime == d.mtime
            && !d.ext_changed
            && self.encoding == (d.crlf, d.gbk, d.bom)
            && d.textual()
            && !d.show_special
            && (self.mode != Mode::OnSave || (!d.dirty() && self.mtime.is_some() && self.mtime == std::fs::metadata(&d.path).and_then(|m| m.modified()).ok()))
    }
}

impl CodeView {
    pub(super) fn format_menu(&mut self, ui: &mut Ui, km: &dyn Fn(Act) -> String) {
        let Some(d) = self.tabs.get(self.active).filter(|d| d.textual() && !d.show_special) else { return };
        let lang = d.lang;
        let selected = !d.ed.primary_sel().empty() && d.ed.primary_sel().range() != (0..d.buf.text.len());
        let pending = d.format_job.is_some();
        ui.menu_button(t("整理代码"), |ui| {
            ui.set_min_width(220.);
            if pending {
                ui.weak(t("正在整理…"));
                return;
            }
            let mut pick = None;
            if matches!(lang, Lang::C | Lang::Asm | Lang::Json | Lang::Go | Lang::Rust) {
                if selected && matches!(lang, Lang::Go | Lang::Rust) {
                    ui.weak(t("此格式化工具仅支持整个文件"));
                } else if menu_item(ui, if selected { t("整理选中部分") } else { t("整理整个文件") }, &km(Act::FormatDoc)) {
                    pick = Some(Mode::Auto);
                }
            }
            if lang == Lang::C {
                ui.menu_button(t("整理缩进"), |ui| {
                    for (label, indent) in [(t("2 个空格"), "  "), (t("4 个空格"), "    "), (t("制表符"), "\t")] {
                        if menu_item(ui, label, "") {
                            pick = Some(Mode::Indent(indent));
                        }
                    }
                });
            }
            if menu_item(ui, if selected { t("清理选中行的行尾空格") } else { t("删除行尾空格") }, &km(Act::TrimWhitespace)) {
                pick = Some(Mode::Trim);
            }
            if matches!(lang, Lang::C | Lang::Asm) {
                ui.separator();
                crate::app::switch_row(ui, &mut self.s.fmt_on_save, t("保存时应用 .clang-format"), "clang-format  ·  .clang-format / _clang-format");
            }
            if let Some(mode) = pick {
                ui.close_menu();
                // 菜单获得了键盘焦点，关闭时交还给发起整理的编辑器。结果返回时不再抢焦点。
                let editor = &mut self.tabs[self.active].ed;
                ui.memory_mut(|m| m.request_focus(editor.id));
                editor.focus_req = true;
                ui.ctx().request_repaint();
                self.start_format(ui.ctx(), mode);
            }
        });
    }

    pub(super) fn start_format(&mut self, ctx: &egui::Context, mode: Mode) {
        let Some(d) = self.tabs.get_mut(self.active).filter(|d| d.textual() && !d.show_special) else {
            return;
        };
        let on_save = mode == Mode::OnSave;
        if on_save && !matches!(d.lang, Lang::C | Lang::Asm) {
            return;
        }
        if d.format_job.is_some() {
            if !on_save {
                self.toast(t("正在整理…"), TEXT3());
            }
            return;
        }
        if d.buf.text.len() > MAX_BYTES {
            if !on_save {
                self.toast(t("超出范围"), WARN());
            }
            return;
        }
        let scope = match Scope::new(d, mode) {
            Ok(s) => s,
            Err(e) => {
                self.toast(e, WARN());
                return;
            }
        };
        let (tx, rx) = mpsc::channel();
        let (path, lang, encoding) = (d.path.clone(), d.lang, (d.crlf, d.gbk, d.bom));
        let pending = Pending {
            path: path.clone(),
            ver: d.buf.ver,
            lang,
            encoding,
            mtime: d.mtime,
            mode,
            rx,
        };
        let source = d.buf.text.clone();
        let clangd = self.s.clangd_path.clone();
        let ctx = ctx.clone();
        let worker = std::thread::Builder::new().name("qc-format".into()).spawn(move || {
            let result = prepare(&source, lang, &path, mode, &scope, &clangd).and_then(|out| {
                // Ctrl+S 已先保存原文。等待期间磁盘变过（包括同时间戳的改写）就放弃第二次写入。
                if on_save && out.edit.is_some() {
                    let (crlf, gbk, bom) = encoding;
                    let bytes = encoded_bytes(source, crlf, gbk, bom);
                    if !same_file(&path, &bytes) {
                        return Err(t("内容已改变，已忽略本次整理结果").to_owned());
                    }
                }
                Ok(out)
            });
            if tx.send(result).is_ok() {
                ctx.request_repaint();
            }
        });
        match worker {
            Ok(_) => d.format_job = Some(pending),
            Err(e) => self.toast(tf("格式化失败：{}", &[&e]), ERR()),
        }
    }

    pub(super) fn poll_formats(&mut self, ctx: &egui::Context) {
        for i in 0..self.tabs.len() {
            let d = &mut self.tabs[i];
            let Some(job) = &d.format_job else { continue };
            let result = match job.rx.try_recv() {
                Err(mpsc::TryRecvError::Empty) => continue,
                Err(_) => Err(t("格式化工具无响应或输出异常").to_string()),
                Ok(r) => r,
            };
            let job = d.format_job.take().unwrap();
            let on_save = job.mode == Mode::OnSave;
            if !job.current(d) || (on_save && !self.s.fmt_on_save) {
                if !on_save {
                    self.toast(t("内容已改变，已忽略本次整理结果"), WARN());
                }
                continue;
            }
            let out = match result {
                Err(e) => {
                    if !on_save {
                        self.toast(tf("格式化失败：{}", &[&e]), ERR());
                    }
                    continue;
                }
                Ok(out) => out,
            };
            let Some(edit) = out.edit else {
                if !on_save {
                    self.toast(if job.mode == Mode::Trim { t("没有行尾空格") } else { t("已经是格式化好的") }, TEXT3());
                }
                continue;
            };
            let now = ctx.input(|i| i.time);
            d.ed.replace_format(&mut d.buf, edit, now);
            d.syms_stale = Some(now);
            d.edited_at = Some(now);
            if on_save {
                match d.save() {
                    Ok(()) => self.after_save(&job.path),
                    Err(e) => self.toast(e, ERR()),
                }
            } else if job.mode == Mode::Trim {
                self.toast(tf("已清理 {} 行的行尾空格", &[&out.trimmed]), OK());
            } else {
                self.toast(if out.indented { t("已整理缩进") } else { t("已整理代码") }, OK());
            }
            if i == self.active {
                self.update_find();
            }
            ctx.request_repaint();
        }
    }
}

fn same_file(path: &Path, bytes: &[u8]) -> bool {
    use std::io::Read;
    let mut actual = Vec::with_capacity(bytes.len());
    std::fs::File::open(path).and_then(|f| f.take(bytes.len() as u64 + 1).read_to_end(&mut actual)).is_ok() && actual == bytes
}

/// 找 clang-format：PATH → clang-format-NN → 和设置里的 clangd 同目录 → Windows 下 LLVM 默认目录
fn find_clang_format(clangd: &str) -> Option<PathBuf> {
    let exe = if cfg!(windows) { "clang-format.exe" } else { "clang-format" };
    let dirs: Vec<PathBuf> = std::env::var_os("PATH").map(|p| std::env::split_paths(&p).filter(|p| p.is_absolute()).collect()).unwrap_or_default();
    if let Some(p) = dirs.iter().map(|d| d.join(exe)).find(|p| p.is_file()) {
        return Some(p);
    }
    if let Some(p) = Path::new(clangd.trim()).parent().filter(|p| p.is_absolute()).map(|d| d.join(exe)).filter(|p| p.is_file()) {
        return Some(p);
    }
    if cfg!(windows) {
        ["C:\\Program Files\\LLVM\\bin", "C:\\Program Files (x86)\\LLVM\\bin"]
            .iter()
            .map(|b| Path::new(b).join(exe))
            .find(|p| p.is_file())
    } else {
        (10..=30).rev().flat_map(|v| dirs.iter().map(move |d| d.join(format!("clang-format-{v}")))).find(|p| p.is_file())
    }
}

/// 文件所在目录往上找 .clang-format
fn has_style(path: &Path) -> bool {
    path.ancestors().skip(1).any(|d| d.join(".clang-format").is_file() || d.join("_clang-format").is_file())
}

fn prepare(source: &str, lang: Lang, path: &Path, mode: Mode, scope: &Scope, clangd: &str) -> Result<Output, String> {
    let mut indented = false;
    let mut trimmed = 0;
    let new = match mode {
        Mode::Trim => {
            let new = trim_lines(source, lang, scope.lines)?;
            trimmed = source.lines().zip(new.lines()).filter(|(a, b)| a != b).count();
            new
        }
        Mode::Indent(indent) if lang == Lang::C => {
            indented = true;
            c_indent::format(source, indent, scope.lines, false)?
        }
        Mode::Auto if lang == Lang::Json => pretty_json(source, scope.selection.clone())?,
        Mode::Auto if matches!(lang, Lang::Rust | Lang::Go) => {
            if scope.selection.is_some() {
                return Err(t("此格式化工具仅支持整个文件").into());
            }
            let name = if lang == Lang::Go { "gofmt" } else { "rustfmt" };
            let exe = std::env::var_os("PATH")
                .and_then(|p| {
                    std::env::split_paths(&p)
                        .filter(|d| d.is_absolute())
                        .map(|d| d.join(format!("{name}{}", std::env::consts::EXE_SUFFIX)))
                        .find(|p| p.is_file())
                })
                .ok_or_else(|| tf("未找到 {}，请先安装并加入 PATH", &[&name]))?;
            let mut cmd = Command::new(exe);
            if lang == Lang::Rust {
                cmd.args(["--edition", "2021", "--emit", "stdout"]);
            }
            run_tool(cmd, source, Duration::from_secs(6))?
        }
        Mode::OnSave | Mode::Auto if matches!(lang, Lang::C | Lang::Asm) => {
            let style = has_style(path);
            if let Some(exe) = style.then(|| find_clang_format(clangd)).flatten() {
                let mut cmd = Command::new(exe);
                cmd.arg("-style=file").arg(format!("--assume-filename={}", path.display()));
                if let Some((a, b)) = scope.lines {
                    cmd.arg(format!("--lines={a}:{b}"));
                }
                let out = run_tool(cmd, source, Duration::from_secs(6))?;
                // clang-format can expand a range to adjacent statements or #include blocks.
                if let Some((a, b)) = scope.lines {
                    if !inside_lines(source, &out, a, b) {
                        return Err(t("格式化工具改动了选区以外的行").into());
                    }
                }
                out
            } else if mode == Mode::OnSave {
                return Ok(Output {
                    edit: None,
                    indented: false,
                    trimmed: 0,
                });
            } else if lang == Lang::C {
                indented = true;
                c_indent::format(source, detect_indent(source), scope.lines, false)?
            } else if !style {
                return Err(t("工程里没有 .clang-format 文件，不知道要什么风格，先不格式化").into());
            } else {
                return Err(t("没有找到 clang-format，请安装 LLVM（clangd 同一个包里就有）").into());
            }
        }
        _ => return Err(t("该语言暂不支持自动整理").into()),
    };
    if new.len() > MAX_BYTES {
        return Err(t("超出范围").into());
    }
    Ok(Output {
        edit: editx::middle_diff(source, &new),
        indented,
        trimmed,
    })
}

fn detect_indent(source: &str) -> &'static str {
    for line in source.lines().take(500) {
        let content = line.trim_start();
        if content.is_empty() || content.starts_with(['*', '#', '/']) {
            continue;
        }
        if line.starts_with('\t') {
            return "\t";
        }
        match line.len() - content.len() {
            2 => return "  ",
            4 => return "    ",
            _ => {}
        }
    }
    "    "
}

fn inside_lines(source: &str, new: &str, first: usize, last: usize) -> bool {
    let start = source.split_inclusive('\n').take(first - 1).map(str::len).sum::<usize>();
    let end = source.split_inclusive('\n').take(last).map(str::len).sum::<usize>();
    let (prefix, suffix) = (&source[..start], &source[end..]);
    new.strip_prefix(prefix)
        .and_then(|s| s.strip_suffix(suffix))
        .is_some_and(|middle| suffix.is_empty() || middle.ends_with('\n'))
}

fn trim_lines(source: &str, lang: Lang, lines: Option<(usize, usize)>) -> Result<String, &'static str> {
    if matches!(lang, Lang::C | Lang::Asm) {
        return c_indent::format(source, "    ", lines, true);
    }
    // Don't treat spaces inside literal blocks as trailing code whitespace.
    let unsafe_literals = match lang {
        Lang::Rust => source.contains("r#") || source.contains("r\"") || source.lines().any(|line| line.matches('"').count() % 2 != 0),
        Lang::Go | Lang::Js => source.contains('`'),
        Lang::Python | Lang::Java => source.contains("\"\"\"") || source.contains("'''"),
        Lang::Lua => source.contains("[[") || source.contains("[="),
        Lang::Shell => source.contains("<<") || source.lines().any(|line| line.matches(['\'', '"']).count() % 2 != 0),
        Lang::Xml => source.contains("<![CDATA["),
        _ => false,
    };
    if unsafe_literals {
        return Err(t("该语言暂不支持自动整理"));
    }
    let mut out = String::with_capacity(source.len());
    let (first, last) = lines.unwrap_or((1, usize::MAX));
    for (index, line) in source.split_inclusive('\n').enumerate() {
        let body = line.strip_suffix('\n').unwrap_or(line);
        let trimmed = body.trim_end_matches([' ', '\t']);
        if (first..=last).contains(&(index + 1)) && !trimmed.ends_with('\\') {
            out.push_str(trimmed);
            out.push_str(&line[body.len()..]);
        } else {
            out.push_str(line);
        }
    }
    Ok(out)
}

fn tool_error() -> String {
    t("格式化工具无响应或输出异常").to_owned()
}

// Anonymous files avoid pipe deadlocks and allow a bounded wait even if a formatter
// stalls before consuming stdin or a descendant inherits its handles.
fn run_tool(mut cmd: Command, source: &str, timeout: Duration) -> Result<String, String> {
    use std::io::{Read, Seek, Write};
    let io = |e: std::io::Error| e.to_string();
    let mut input = tempfile::tempfile().map_err(io)?;
    input.write_all(source.as_bytes()).map_err(io)?;
    input.rewind().map_err(io)?;
    let mut output = tempfile::tempfile().map_err(io)?;
    let mut errors = tempfile::tempfile().map_err(io)?;
    cmd.stdin(Stdio::from(input))
        .stdout(Stdio::from(output.try_clone().map_err(io)?))
        .stderr(Stdio::from(errors.try_clone().map_err(io)?));
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    let mut child = cmd.spawn().map_err(io)?;
    let start = Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if start.elapsed() < timeout && output.metadata().is_ok_and(|m| m.len() <= MAX_BYTES as u64) && errors.metadata().is_ok_and(|m| m.len() <= 1 << 20) => {
                std::thread::sleep(Duration::from_millis(15));
            }
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(tool_error());
            }
        }
    };
    if !status.success() {
        let mut bytes = Vec::new();
        errors.rewind().map_err(io)?;
        errors.take(1024).read_to_end(&mut bytes).map_err(io)?;
        return Err(String::from_utf8_lossy(&bytes).lines().find(|s| !s.trim().is_empty()).map(str::to_owned).unwrap_or_else(tool_error));
    }
    let mut new = String::new();
    output.rewind().map_err(io)?;
    output.take(MAX_BYTES as u64 + 1).read_to_string(&mut new).map_err(io)?;
    if new.len() > MAX_BYTES || new.contains('\0') || (!source.trim().is_empty() && new.trim().is_empty()) {
        return Err(tool_error());
    }
    Ok(if new.contains("\r\n") { new.replace("\r\n", "\n") } else { new })
}

// Validate without building a map. Rendering from the original tokens keeps key order,
// duplicate names, number spelling (including very long integers) and escapes intact.
fn pretty_json(source: &str, selection: Option<Range<usize>>) -> Result<String, String> {
    let validate = |s: &str| serde_json::from_str::<serde::de::IgnoredAny>(s);
    validate(source).map_err(|e| e.to_string())?;
    let (before, input, after) = if let Some(range) = selection {
        let raw = &source[range.clone()];
        let value = raw.trim_matches([' ', '\n', '\r', '\t']);
        let offset = range.start + raw.len() - raw.trim_start_matches([' ', '\n', '\r', '\t']).len();
        let prefix = &source[..offset];
        let mut in_string = false;
        let mut escaped = false;
        for ch in prefix.bytes() {
            if escaped {
                escaped = false;
            } else if ch == b'"' {
                in_string = !in_string;
            } else if in_string && ch == b'\\' {
                escaped = true;
            }
        }
        if in_string || validate(value).is_err() {
            return Err(t("请选择完整的 JSON 值").to_owned());
        }
        (prefix, value, &source[offset + value.len()..])
    } else {
        ("", source, if source.ends_with('\n') { "\n" } else { "" })
    };
    let line = before.rsplit('\n').next().unwrap_or_default();
    let base = &line[..line.len() - line.trim_start_matches([' ', '\t']).len()];
    let mut output = String::with_capacity(source.len());
    output.push_str(before);
    let newline = |out: &mut String, depth: usize| -> Result<(), String> {
        if depth > 128 || out.len() + base.len() + depth * 2 + 1 > MAX_BYTES {
            return Err(t("超出范围").to_owned());
        }
        out.push('\n');
        out.push_str(base);
        for _ in 0..depth {
            out.push_str("  ");
        }
        Ok(())
    };
    let mut depth = 0;
    let mut prev = '\0';
    let mut chars = input.chars();
    while let Some(ch) = chars.next() {
        if matches!(ch, ' ' | '\t' | '\r' | '\n') {
            continue;
        }
        if matches!(ch, '}' | ']') {
            depth -= 1;
            if !matches!(prev, '{' | '[') {
                newline(&mut output, depth)?;
            }
        } else if matches!(prev, '{' | '[' | ',') {
            newline(&mut output, depth)?;
        } else if prev == ':' {
            output.push(' ');
        }
        output.push(ch);
        if ch == '"' {
            while let Some(c) = chars.next() {
                output.push(c);
                match c {
                    '"' => break,
                    '\\' => output.push(chars.next().ok_or_else(tool_error)?),
                    _ => {}
                }
            }
        } else if matches!(ch, '{' | '[') {
            depth += 1;
        }
        prev = ch;
    }
    output.push_str(after);
    Ok(output)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn json_preserves_duplicates_original_lexemes_and_terminal_newline() {
        let source = concat!(r#"{"z":-0.50E+01,"z":184467440737095516170,"a":[{},[],"文,{:} \" \\ \u4e2d"]}"#, "\n");
        let formatted = pretty_json(source, None).unwrap();
        assert_eq!(
            formatted,
            concat!(
                "{\n  \"z\": -0.50E+01,\n  \"z\": 184467440737095516170,\n  \"a\": [\n    {},\n    [],\n    ",
                r#""文,{:} \" \\ \u4e2d""#,
                "\n  ]\n}\n"
            )
        );
        assert_eq!(pretty_json(&formatted, None).unwrap(), formatted);
        assert_eq!(pretty_json(" [ {}, [] ]  ", None).unwrap(), "[\n  {},\n  []\n]");
    }

    #[test]
    fn json_selection_only_changes_a_complete_value_outside_strings() {
        let source = "{\n  \"raw\":\"[1,2]\",\n  \"value\": [1,2] , \"other\":4\n}";
        let in_string = source.find('[').unwrap();
        let at = source.rfind('[').unwrap();
        assert!(pretty_json(source, Some(in_string..in_string + 5)).is_err());
        assert!(pretty_json(source, Some(at..at + 3)).is_err());
        assert!(pretty_json("{\"bad\": 1,}", None).is_err());
        let expected = format!("{}[\n    1,\n    2\n  ]{}", &source[..at], &source[at + 5..]);
        assert_eq!(pretty_json(source, Some(at - 1..at + 6)).unwrap(), expected);
        let deep = format!("{}1{}", "[".repeat(130), "]".repeat(130));
        assert!(pretty_json(&deep, None).is_err());
    }

    #[test]
    fn c_selection_stops_before_next_line_and_undo_preserves_encoding() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("firmware.c");
        let original = "\u{feff}void f(){\r\n一();\r\nb();\r\nc();\r\n}\r\n";
        std::fs::write(&path, original).unwrap();
        let mut d = Doc::load(&path, dir.path()).unwrap();
        d.ed.select(d.buf.start(1), d.buf.start(3));
        d.ed.bookmarks.insert(2);
        let scope = Scope::new(&d, Mode::Auto).unwrap();
        assert_eq!(scope.lines, Some((2, 3)));
        assert!(Scope::new(&d, Mode::OnSave).unwrap().selection.is_none());
        let result = prepare(&d.buf.text, d.lang, &d.path, Mode::Indent("  "), &scope, "").unwrap();
        d.ed.replace_format(&mut d.buf, result.edit.unwrap(), 1.);
        assert_eq!(d.buf.text, "void f(){\n  一();\n  b();\nc();\n}\n");
        assert_eq!(d.ed.selected_text(&d.buf), "  一();\n  b();\n");
        assert!(d.ed.bookmarks.contains(&2));
        let formatted = encoded_bytes(d.buf.text.clone(), d.crlf, d.gbk, d.bom);
        assert_eq!(formatted, "\u{feff}void f(){\r\n  一();\r\n  b();\r\nc();\r\n}\r\n".as_bytes());
        assert!(d.ed.undo(&mut d.buf));
        assert_eq!(encoded_bytes(d.buf.text.clone(), d.crlf, d.gbk, d.bom), original.as_bytes());
        assert!(!d.ed.undo(&mut d.buf));
        assert!(d.ed.redo(&mut d.buf));
        assert_eq!(d.ed.selected_text(&d.buf), "  一();\n  b();\n");
    }

    #[test]
    fn outside_selected_lines_and_partial_external_tools_are_rejected() {
        let source = "A\nB\nC\n";
        assert!(inside_lines(source, "A\n  B\n  B\nC\n", 2, 2));
        assert!(!inside_lines(source, " A\nB\nC\n", 2, 2));
        assert!(!inside_lines(source, "A\nBC\n", 2, 2));
        assert!(!inside_lines(source, "A\nB\nC", 2, 2));
        let selection = Scope {
            selection: Some(2..3),
            lines: Some((2, 2)),
        };
        for lang in [Lang::Go, Lang::Rust] {
            assert!(prepare(source, lang, Path::new("firmware"), Mode::Auto, &selection, "").is_err());
        }
    }

    #[test]
    fn trim_is_scoped_and_protects_literals_and_line_splices() {
        let original = "A  \nB\t \nC  \n";
        assert_eq!(trim_lines(original, Lang::Plain, Some((2, 2))).unwrap(), "A  \nB\nC  \n");
        let code = "const char *s = R\"(msg  \nbody  \n)\";\n#define X \\  \n ok  \nend();  \n";
        assert_eq!(trim_lines(code, Lang::C, None).unwrap(), code.replace("end();  ", "end();"));
        assert!(trim_lines("x = `data   \n`", Lang::Go, None).is_err());
        assert_eq!(detect_indent("int main() {\n  call();\n}"), "  ");
    }

    #[test]
    fn missing_project_style_never_reformats_on_save() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("unit.c");
        let source = "int f() {\nreturn 0;\n}\n";
        if !has_style(&path) {
            let scope = Scope::default();
            assert!(prepare(source, Lang::C, &path, Mode::OnSave, &scope, "").unwrap().edit.is_none());
            assert!(prepare(source, Lang::C, &path, Mode::Auto, &scope, "").unwrap().indented);
        }
    }

    #[test]
    fn stale_result_cannot_replace_later_edits_or_another_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("input.c");
        let source = "int foo;";
        std::fs::write(&path, source).unwrap();
        let mut d = Doc::load(&path, dir.path()).unwrap();
        let (tx, rx) = mpsc::channel();
        let job = Pending {
            path: path.clone(),
            ver: d.buf.ver,
            lang: d.lang,
            encoding: (d.crlf, d.gbk, d.bom),
            mtime: d.mtime,
            mode: Mode::Auto,
            rx,
        };
        assert!(job.current(&d));
        d.path = dir.path().join("different.c");
        assert!(!job.current(&d));
        d.path = path.clone();
        d.ed.replace_ranges(&mut d.buf, vec![(0..0, "// work\n".to_owned())], 1.);
        assert!(!job.current(&d));
        assert!(d.ed.undo(&mut d.buf));
        assert!(!job.current(&d));
        d.format_job = Some(job);
        let mut view = CodeView::new(CodeSettings::default());
        view.tabs.push(d);
        tx.send(Ok(Output {
            edit: Some((0..1, "X".into())),
            indented: false,
            trimmed: 0,
        }))
        .unwrap();
        view.poll_formats(&egui::Context::default());
        assert_eq!(view.tabs[0].buf.text, source);
        assert!(view.tabs[0].format_job.is_none());
        assert!(same_file(&path, source.as_bytes()));
        std::fs::write(&path, "int bar;").unwrap();
        assert!(!same_file(&path, source.as_bytes()));
    }

    #[cfg(unix)]
    #[test]
    fn external_tool_handles_large_input_errors_and_timeout() {
        let source = "wire();\n".repeat(20000);
        assert_eq!(run_tool(Command::new("cat"), &source, Duration::from_secs(2)).unwrap(), source);
        assert!(run_tool(Command::new("false"), "input", Duration::from_secs(2)).is_err());
        assert!(run_tool(Command::new("true"), "input", Duration::from_secs(2)).is_err());
        let mut cmd = Command::new("sleep");
        cmd.arg("4");
        let start = Instant::now();
        assert!(run_tool(cmd, "input", Duration::from_millis(50)).is_err());
        assert!(start.elapsed() < Duration::from_secs(3));
    }
}
