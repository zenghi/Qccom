//! Local language servers. Automatic requests never call the model service.
use super::*;
use lsp::Server;
use serde_json::{json, Value};
use std::ops::Range;
use std::time::Duration;

mod edits;

pub(super) fn server_for(d: &Doc) -> Option<Server> {
    if d.virt || d.missing || !d.textual() || d.show_special || d.buf.text.len() > 2 * 1024 * 1024 {
        return None;
    }
    match d.lang {
        Lang::C if !matches!(d.path.extension()?.to_str()?.to_ascii_lowercase().as_str(), "m" | "cs") => Some(Server::Clang),
        Lang::Rust => Some(Server::Rust),
        Lang::Python => Some(Server::Python),
        _ => None,
    }
}

#[derive(Default)]
pub(super) struct State {
    enabled: HashSet<Server>,
    disabled: HashSet<Server>,
    pending: Option<Request>,
    popup: Option<Panel>,
    problems: HashMap<PathBuf, (u64, Vec<Value>)>,
    undo: Vec<(PathBuf, u64, String)>,
    last: Option<(PathBuf, u64)>,
    deferred: Option<(Instant, PathBuf, u64, usize)>,
    escape: bool,
    severity: Option<u64>,
}
impl State {
    // A reopened file may start with the same buffer version. Never recycle
    // diagnostics or requests from an earlier lifetime of that path.
    pub(super) fn invalidate(&mut self, path: &Path) {
        self.problems.remove(path);
        if self.last.as_ref().is_some_and(|(p, _)| p == path) {
            self.last = None;
            self.deferred = None;
        }
        if self.pending.as_ref().is_some_and(|r| r.path == path || r.snapshots.contains_key(path)) {
            self.pending = None;
        }
        if self.undo.iter().any(|(p, _, _)| p == path) {
            self.undo.clear();
        }
    }
    pub(super) fn modal(&self) -> bool {
        self.popup.is_some()
    }
}
enum Panel {
    Problems,
    References(Vec<(PathBuf, usize, usize)>),
    Rename(String, String),
    Fixes(Vec<Value>, Request),
    Review(edits::Review),
}
struct Request {
    action: Act,
    path: PathBuf,
    ver: u64,
    head: usize,
    rx: Receiver<Value>,
    started: Instant,
    automatic: bool,
    word: String,
    snapshots: HashMap<PathBuf, (u64, Option<i64>)>,
}

fn point(buf: &Buf, byte: usize) -> Value {
    let line = buf.line_of(byte);
    json!({"line":line,"character":lsp::utf16_col(buf.line(line),byte-buf.start(line))})
}

fn offset(buf: &Buf, p: &Value) -> Option<usize> {
    let line = usize::try_from(p["line"].as_u64()?).ok()?;
    let col = usize::try_from(p["character"].as_u64()?).ok()?;
    if line >= buf.lines() {
        return None;
    }
    let text = buf.line(line);
    let b = lsp::byte_col(text, col);
    (lsp::utf16_col(text, b) == col).then_some(buf.start(line) + b)
}
fn span(buf: &Buf, r: &Value) -> Option<Range<usize>> {
    let a = offset(buf, &r["start"])?;
    let b = offset(buf, &r["end"])?;
    (a <= b).then_some(a..b)
}
// Prefer the diagnostic touching the cursor, including multi-line diagnostics.
// If the cursor is elsewhere on the same line choose the nearest range.
fn near_diagnostic<'a>(buf: &Buf, rows: &'a [Value], head: usize) -> Option<&'a Value> {
    let line = buf.line_of(head);
    rows.iter()
        .filter_map(|row| {
            let r = span(buf, &row["range"])?;
            if !(buf.line_of(r.start)..=buf.line_of(r.end)).contains(&line) {
                return None;
            }
            let inside = r.contains(&head) || (r.is_empty() && head == r.start);
            Some(((!inside, head.abs_diff(head.clamp(r.start, r.end)), r.len()), row))
        })
        .min_by_key(|x| x.0)
        .map(|x| x.1)
}

fn trigger(buf: &Buf, h: usize) -> Option<Act> {
    let before = &buf.text[buf.start(buf.line_of(h))..h];
    let stem = before.trim_end_matches(is_ident);
    if stem.ends_with('.') || stem.ends_with("->") || stem.ends_with("::") {
        return Some(Act::SemanticComplete);
    }
    if before.ends_with(['(', ',']) {
        return Some(Act::SignatureHelp);
    }
    None
}
fn completions(v: &Value, buf: &Buf, h: usize) -> Vec<String> {
    let mut words = Vec::new();
    let (start, _) = buf.word_at(h).unwrap_or((h, h));
    let prefix = &buf.text[start..h];
    if let Some(items) = v.as_array().or_else(|| v["items"].as_array()) {
        for item in items.iter().take(4096) {
            if item["insertTextFormat"] == 2 || item["additionalTextEdits"].as_array().is_some_and(|a| !a.is_empty()) {
                continue;
            }
            let edit = &item["textEdit"];
            if !edit.is_null() {
                let range = edit.get("range").unwrap_or(&edit["insert"]);
                if span(buf, range) != Some(start..h) {
                    continue;
                }
            }
            let Some(s) = edit["newText"].as_str().or_else(|| item["insertText"].as_str()).or_else(|| item["label"].as_str()) else {
                continue;
            };
            let w = s.trim();
            if !w.is_empty() && w.len() <= 160 && w.chars().all(is_ident) && w.starts_with(prefix) && w != prefix && !words.iter().any(|x| x == w) {
                words.push(w.to_owned());
                if words.len() == 7 {
                    break;
                }
            }
        }
    }
    words
}
fn signature(v: &Value) -> Option<String> {
    let i = v["activeSignature"].as_u64().unwrap_or(0) as usize;
    let sig = v["signatures"].get(i)?;
    let label = sig["label"].as_str()?;
    let n = sig["activeParameter"].as_u64().or_else(|| v["activeParameter"].as_u64()).unwrap_or(0) as usize;
    let param = &sig["parameters"][n]["label"];
    let active = param
        .as_str()
        .or_else(|| {
            let a = lsp::byte_col(label, param.get(0)?.as_u64()? as usize);
            let b = lsp::byte_col(label, param.get(1)?.as_u64()? as usize);
            label.get(a..b)
        })
        .unwrap_or_default();
    Some(format!(
        "{}  ·  #{} {}",
        label.chars().take(200).collect::<String>(),
        n.saturating_add(1),
        active.chars().take(70).collect::<String>()
    ))
}
fn fallback() -> &'static str {
    t("语言服务未就绪，使用内置索引。右键可启用语言服务。")
}
fn changed() -> String {
    t("文件或草稿已变化，请重新预览。").to_owned()
}
fn nothing() -> &'static str {
    t("语言服务没有返回可用结果。")
}
fn inline(d: &Doc, root: &Path) -> Option<(String, String)> {
    if !d.textual() || d.show_special || d.ed.sels.len() != 1 {
        return None;
    }
    let path = d.path.strip_prefix(root).ok()?.to_str()?.replace('\\', "/");
    if path.is_empty() || path.split('/').any(|v| matches!(v, "" | ".." | ".")) {
        return None;
    }
    let text = d.buf.text.get(d.ed.primary_sel().range())?;
    if text.trim().is_empty() || text.chars().take(24001).count() > 24000 {
        return None;
    }
    Some((path, text.to_owned()))
}

impl CodeView {
    pub(super) fn semantic_poll(&mut self, ctx: &egui::Context) {
        let active = self.tabs.get(self.active);
        let server = active.and_then(server_for);
        let want = self.root.as_ref().zip(server).and_then(|(r, server)| {
            if self.semantic.disabled.contains(&server) || !active?.path.starts_with(r) {
                return None;
            }
            let manual = self.semantic.enabled.contains(&server);
            (manual || (server == Server::Clang && self.s.clangd)).then(|| (r.clone(), server, manual, self.s.clangd_path.clone()))
        });
        if want != self.lsp_for {
            self.lsp = None;
            self.lsp_def = None;
            self.semantic.pending = None;
            self.semantic.deferred = None;
            self.semantic.problems.clear();
            self.semantic.last = None;
            if let Some((root, server, manual, path)) = &want {
                let db = lsp::compile_db(root);
                if *manual || db.is_some() {
                    if let Some(exe) = server.find(path) {
                        self.lsp = lsp::Lsp::start(*server, &exe, root, db.as_deref(), ctx.clone()).ok();
                    }
                    if self.lsp.is_none() && *manual {
                        self.toast(tf("无法启动 {}，请检查安装和 PATH。", &[&server.name()]), WARN());
                    }
                }
            }
            self.lsp_for = want;
        }
        let Some(l) = self.lsp.as_mut().filter(|l| l.ready()) else { return };
        let Some(d) = self.tabs.get(self.active) else { return };
        let first = l.revision(&d.path).is_none();
        if self.semantic.last.as_ref().is_none_or(|(path, v)| *path != d.path || *v != d.buf.ver) {
            self.semantic.last = Some((d.path.clone(), d.buf.ver));
            self.semantic.deferred = Some((Instant::now(), d.path.clone(), d.buf.ver, d.ed.head()));
            self.semantic.escape = false;
        }
        if ctx.input(|i| i.key_pressed(Key::Escape)) {
            self.semantic.escape = true;
            self.semantic.pending = None;
        }
        if let Some((at, path, ver, head)) = &self.semantic.deferred {
            let due = Duration::from_millis(92);
            if first || at.elapsed() >= due {
                let auto = !first
                    && !self.semantic.escape
                    && *path == d.path
                    && *ver == d.buf.ver
                    && *head == d.ed.head()
                    && d.ed.primary_sel().empty()
                    && ctx.memory(|m| m.has_focus(d.ed.id))
                    && self.semantic.pending.as_ref().is_none_or(|r| r.automatic);
                l.sync(&d.path, d.buf.ver, &d.buf.text);
                self.semantic.deferred = None;
                if auto {
                    if let Some(key) = trigger(&d.buf, d.ed.head()) {
                        self.semantic_request(key, None, true);
                    }
                }
            } else {
                ctx.request_repaint_after(due.saturating_sub(at.elapsed()));
            }
        }
        let d = &self.tabs[self.active];
        let l = self.lsp.as_ref().unwrap();
        if l.synced(&d.path, d.buf.ver) {
            if let Some(Value::Array(mut rows)) = l.take_diagnostics(&d.path) {
                rows.retain(|v| span(&d.buf, &v["range"]).is_some() && v["message"].is_string());
                rows.sort_by_key(|v| (v["range"]["start"]["line"].as_u64(), v["range"]["start"]["character"].as_u64()));
                self.semantic.problems.insert(d.path.clone(), (d.buf.ver, rows));
            }
        }
        let Some(req) = self.semantic.pending.take() else { return };
        if d.path != req.path || d.buf.ver != req.ver || d.ed.head() != req.head {
            return;
        }
        match req.rx.try_recv() {
            Err(mpsc::TryRecvError::Empty) if req.started.elapsed() < Duration::from_secs(10) => {
                self.semantic.pending = Some(req);
                ctx.request_repaint_after(Duration::from_millis(160));
            }
            Ok(value) => self.semantic_response(req, value),
            _ if !req.automatic => self.toast(nothing(), WARN()),
            _ => {}
        }
    }
    fn diagnostics(&self) -> &[Value] {
        self.tabs
            .get(self.active)
            .and_then(|d| self.semantic.problems.get(&d.path).filter(|(n, _)| *n == d.buf.ver))
            .map_or(&[], |v| v.1.as_slice())
    }
    pub(super) fn semantic_status(&self) -> Option<(String, Color32)> {
        let d = self.tabs.get(self.active)?;
        let l = self.lsp.as_ref()?;
        if Some(l.server) != server_for(d) {
            return None;
        }
        let name = l.server.name();
        if l.dead() {
            return Some((fallback().into(), WARN()));
        }
        if !l.ready() {
            return Some((format!("{name} …"), TEXT3()));
        }
        let rows = self.diagnostics();
        let status = if self.semantic.pending.is_some() { " …" } else { "" };
        if rows.is_empty() {
            return Some((format!("{name} · {} 0{status}", t("代码诊断")), TEXT2()));
        }
        let msg = rows.iter().find(|v| v["range"]["start"]["line"].as_u64() == Some(d.cursor.0 as u64)).unwrap_or(&rows[0]);
        Some((
            format!(
                "{} {} · {} · {}",
                t("代码诊断"),
                rows.len(),
                name,
                msg["message"].as_str().unwrap_or_default().lines().next().unwrap_or_default()
            ),
            if msg["severity"] == 1 { ERR() } else { WARN() },
        ))
    }
    pub(super) fn show_problems(&mut self) {
        self.semantic.popup = Some(Panel::Problems);
    }
    pub(super) fn semantic_keys(&mut self, _ctx: &egui::Context, acts: &[Act]) {
        for &key in acts {
            match key {
                Act::InlineAssistant => match self.tabs.get(self.active).zip(self.root.as_deref()).and_then(|(d, r)| inline(d, r)) {
                    Some((path, text)) => self.events.push(CodeEvt::Inline { path, text }),
                    None => self.toast(t("请在工程文件中选择一段代码，最多 24000 个字符。"), WARN()),
                },
                Act::Problems => self.show_problems(),
                Act::SemanticRename => {
                    if !self.lsp.as_ref().is_some_and(|l| l.ready()) {
                        self.toast(fallback(), WARN())
                    } else if let Some(word) = self.cursor_word() {
                        self.semantic.popup = Some(Panel::Rename(word, String::new()))
                    } else {
                        self.toast(nothing(), WARN())
                    }
                }
                Act::FindRefs | Act::SignatureHelp | Act::QuickFix | Act::SemanticComplete => self.semantic_request(key, None, false),
                _ => {}
            }
        }
    }
    fn semantic_request(&mut self, key: Act, new: Option<&str>, auto: bool) {
        self.semantic_request_at(key, new, auto, None);
    }
    fn semantic_request_at(&mut self, key: Act, new: Option<&str>, auto: bool, diagnostic: Option<usize>) {
        let Some(d) = self.tabs.get(self.active) else { return };
        let head = d.ed.head();
        let word = self.cursor_word().unwrap_or_default();
        let pos = point(&d.buf, head);
        let mut params = json!({"textDocument":{"uri":lsp::to_uri(&d.path)},"position":pos});
        let method = match key {
            Act::SemanticComplete => "textDocument/completion",
            Act::SignatureHelp => "textDocument/signatureHelp",
            Act::FindRefs => {
                params["context"] = json!({"includeDeclaration":true});
                "textDocument/references"
            }
            Act::SemanticRename => {
                params["newName"] = json!(new);
                "textDocument/rename"
            }
            Act::QuickFix => {
                let rows = self.diagnostics();
                let picked = diagnostic.and_then(|i| rows.get(i)).or_else(|| near_diagnostic(&d.buf, rows, head));
                let diags: Vec<_> = picked.into_iter().collect();
                let range = diags.first().map_or_else(|| json!({"start":pos,"end":pos}), |x| x["range"].clone());
                params = json!({"textDocument":{"uri":lsp::to_uri(&d.path)},"range":range,"context":{"diagnostics":diags,"only":["quickfix"]}});
                "textDocument/codeAction"
            }
            _ => return,
        };
        let in_project = self.root.as_ref().is_some_and(|root| d.path.starts_with(root));
        let Some(l) = self.lsp.as_mut().filter(|l| in_project && l.ready() && server_for(d) == Some(l.server)) else {
            if !auto {
                self.toast(fallback(), WARN());
                if key == Act::FindRefs && !word.is_empty() {
                    self.find_references(&word);
                }
            }
            return;
        };
        l.sync(&d.path, d.buf.ver, &d.buf.text);
        let mut snapshots = HashMap::new();
        if matches!(key, Act::FindRefs | Act::SemanticRename | Act::QuickFix) {
            for doc in &self.tabs {
                if doc.dirty() && server_for(doc) == Some(l.server) && self.root.as_ref().is_some_and(|r| doc.path.starts_with(r)) {
                    l.sync(&doc.path, doc.buf.ver, &doc.buf.text);
                }
                snapshots.insert(doc.path.clone(), (doc.buf.ver, l.revision(&doc.path)));
            }
        }
        self.semantic.pending = Some(Request {
            action: key,
            path: d.path.clone(),
            ver: d.buf.ver,
            head,
            rx: l.request(method, params),
            started: Instant::now(),
            automatic: auto,
            word,
            snapshots,
        });
    }
    fn semantic_response(&mut self, req: Request, v: Value) {
        let Some(d) = self.tabs.get_mut(self.active) else { return };
        match req.action {
            Act::SemanticComplete => {
                let list = completions(&v, &d.buf, req.head);
                if !list.is_empty() {
                    d.ed.suggest(&d.buf, list);
                    return;
                }
            }
            Act::SignatureHelp => {
                if let Some(s) = signature(&v) {
                    d.ed.signature = Some((req.ver, req.head, s));
                    return;
                }
            }
            Act::FindRefs => {
                let mut refs = lsp::locations(&v);
                refs.truncate(1000);
                if !refs.is_empty() {
                    self.semantic.popup = Some(Panel::References(refs));
                    return;
                }
                if !req.word.is_empty() {
                    self.find_references(&req.word);
                    self.toast(t("没有语义引用结果，已改用全字搜索。"), WARN());
                    return;
                }
            }
            Act::SemanticRename => {
                self.review_workspace(&req, &v);
                return;
            }
            Act::QuickFix => {
                let list: Vec<_> = v
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter(|a| a["edit"].is_object() && a["disabled"].is_null() && a["command"].is_null())
                    .take(30)
                    .cloned()
                    .collect();
                if !list.is_empty() {
                    self.semantic.popup = Some(Panel::Fixes(list, req));
                    return;
                }
            }
            _ => {}
        }
        if !req.automatic {
            self.toast(v["error"]["message"].as_str().unwrap_or_else(|| nothing()), WARN());
        }
    }
}

impl CodeView {
    pub(super) fn semantic_controls(&mut self, ui: &mut Ui) {
        if let Some(server) = self.tabs.get(self.active).and_then(server_for) {
            let running = self.lsp.as_ref().is_some_and(|l| l.server == server && !l.dead());
            let text = if running { t("停用本工程语言服务") } else { t("启动本工程语言服务") };
            if ui
                .button(format!("{text} · {}", server.name()))
                .on_hover_text(t("仅在可信工程启用。语言服务读取本机工程，缺失时使用内置索引。"))
                .clicked()
            {
                if running {
                    self.semantic.disabled.insert(server);
                    self.semantic.enabled.remove(&server);
                } else {
                    self.semantic.disabled.remove(&server);
                    self.semantic.enabled.insert(server);
                }
                self.lsp_for = None;
                self.lsp = None;
                ui.close_menu();
            }
        }
        if !self.semantic.undo.is_empty() && ui.button(t("撤销上次跨文件编辑")).clicked() {
            self.undo_workspace();
            ui.close_menu();
        }
    }
    pub(super) fn semantic_ui(&mut self, ctx: &egui::Context) {
        let Some(mut panel) = self.semantic.popup.take() else { return };
        let mut close = false;
        let mut jump = None;
        let mut request = None;
        let mut fix = None;
        let mut fix_diagnostic = None;
        let mut apply = false;
        let modal = egui::Modal::new(egui::Id::new("semantic-tools")).show(ctx, |ui| {
            let screen = ctx.screen_rect();
            ui.set_width((screen.width() - 54.).clamp(210., 700.));
            let title = match &panel {
                Panel::Rename(..) => t("语义重命名"),
                Panel::References(_) => t("语义引用"),
                Panel::Problems => t("代码诊断"),
                Panel::Fixes(..) => t("快速修复"),
                Panel::Review(_) => t("跨文件编辑预览"),
            };
            ui.horizontal_wrapped(|ui| {
                ui.heading(title);
                if let Some(l) = &self.lsp {
                    ui.colored_label(ACCENT(), l.server.name());
                }
                if ui.button(t("关闭")).clicked() {
                    close = true;
                }
            });
            ui.separator();
            egui::ScrollArea::vertical().max_height((screen.height() - 144.).max(100.)).show(ui, |ui| match &mut panel {
                Panel::Rename(word, new) => {
                    ui.label(RichText::new(word.as_str()).monospace().color(TEXT2()));
                    let r = ui.add(egui::TextEdit::singleline(new).char_limit(128).hint_text(t("新名字")).desired_width(f32::INFINITY));
                    if !r.has_focus() {
                        r.request_focus();
                    }
                    let valid = new != word && new.chars().next().is_some_and(highlight::is_ident_start) && new.chars().all(is_ident);
                    if ui.add_enabled(valid, egui::Button::new(t("预览"))).clicked() || (valid && r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter))) {
                        request = Some(new.clone());
                    }
                }
                Panel::References(items) => {
                    ui.weak(format!("{} · {}", self.cursor_word().unwrap_or_default(), items.len()));
                    for (path, line, col) in items {
                        let label = path.strip_prefix(self.root.as_deref().unwrap_or(Path::new(""))).unwrap_or(path).display();
                        if ui.link(format!("{}  {}:{}", label, *line + 1, *col + 1)).clicked() {
                            jump = Some((path.clone(), *line, *col));
                        }
                    }
                }
                Panel::Problems => {
                    self.semantic_controls(ui);
                    if !self.lsp.as_ref().is_some_and(|l| l.ready()) {
                        ui.weak(fallback());
                    } else if self.diagnostics().is_empty() {
                        ui.weak(t("当前文件暂无诊断。"));
                    } else if let Some(d) = self.tabs.get(self.active) {
                        let mut severity = self.semantic.severity;
                        let rows = self.diagnostics();
                        ui.horizontal_wrapped(|ui| {
                            for (kind, label) in [(None, t("全部")), (Some(1u64), t("错误")), (Some(2), t("警告"))] {
                                let n = rows.iter().filter(|r| kind.is_none() || r["severity"].as_u64() == kind).count();
                                ui.selectable_value(&mut severity, kind, format!("{label} {n}"));
                            }
                        });
                        for (i, row) in rows.iter().enumerate() {
                            if severity.is_some() && severity != row["severity"].as_u64() {
                                continue;
                            }
                            let p = &row["range"]["start"];
                            let (line, col) = (p["line"].as_u64().unwrap_or(0) as usize, p["character"].as_u64().unwrap_or(0) as usize);
                            let label = format!("{}:{}   {}", line + 1, col + 1, row["message"].as_str().unwrap_or_default());
                            let color = match row["severity"].as_u64() {
                                Some(1) => ERR(),
                                Some(2) => WARN(),
                                _ => TEXT2(),
                            };
                            ui.horizontal_top(|ui| {
                                if ui.small_button(t("快速修复")).clicked() {
                                    fix_diagnostic = Some(i);
                                }
                                if ui
                                    .add(egui::Label::new(RichText::new(label).color(color)).wrap().sense(Sense::click()))
                                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                                    .clicked()
                                {
                                    jump = Some((d.path.clone(), line, col));
                                }
                            });
                        }
                        self.semantic.severity = severity;
                        ui.weak(t("单击定位诊断，快速修复会先显示修改预览。"));
                    }
                }
                Panel::Fixes(items, _) => {
                    for (i, row) in items.iter().enumerate() {
                        if ui.button(row["title"].as_str().unwrap_or("…")).clicked() {
                            fix = Some(i)
                        }
                    }
                }
                Panel::Review(review) => review.draw(ui),
            });
            if let Panel::Review(review) = &panel {
                ui.weak(t("应用到编辑器草稿，遵循自动保存设置。可从语言服务菜单整体撤销。"));
                apply = ui.add_enabled(review.selected(), egui::Button::new(t("应用"))).clicked();
            }
        });
        if let Some((p, l, c)) = jump {
            self.open_file(&p, None);
            if let Some(d) = self.tabs.get_mut(self.active).filter(|d| d.path == p) {
                if let Some(at) = offset(&d.buf, &json!({"line":l,"character":c})) {
                    d.goto = Some((l, Some((at, d.buf.word_at(at).map_or(at, |w| w.1)))));
                }
            }
        } else if let Some(i) = fix_diagnostic {
            self.semantic_request_at(Act::QuickFix, None, false, Some(i));
        } else if let Some(new) = request {
            self.semantic_request(Act::SemanticRename, Some(&new), false)
        } else if let Some(i) = fix {
            if let Panel::Fixes(items, req) = &panel {
                self.review_workspace(req, &items[i]["edit"])
            }
        } else if apply {
            if let Panel::Review(review) = panel {
                self.apply_workspace(review, ctx.input(|i| i.time));
            }
        } else if !close && !modal.should_close() {
            self.semantic.popup = Some(panel);
        } else if let Some(d) = self.tabs.get_mut(self.active) {
            d.ed.focus_req = true;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn diagnostic_selection_uses_columns_and_multiline_ranges() {
        let buf = Buf::new(
            "😀a b
c"
            .into(),
        );
        let diag = |a: usize, b: usize| json!({"range":{"start":point(&buf,a),"end":point(&buf,b)}});
        let rows = [diag(4, 5), diag(6, 9)];
        assert_eq!(near_diagnostic(&buf, &rows, 6), Some(&rows[1]));
        assert_eq!(near_diagnostic(&buf, &rows, 8), Some(&rows[1]));
        assert_eq!(near_diagnostic(&buf, &rows, 4), Some(&rows[0]));
    }

    #[test]
    fn closed_file_cannot_reuse_diagnostics_or_cross_file_undo() {
        let path = PathBuf::from("driver.c");
        let mut state = State::default();
        state.last = Some((path.clone(), 0));
        state.problems.insert(path.clone(), (0, vec![json!({"message":"stale"})]));
        state.undo.push((path.clone(), 0, "old".into()));
        state.invalidate(&path);
        assert!(state.last.is_none() && state.problems.is_empty() && state.undo.is_empty());
    }

    #[test]
    fn utf16_ranges_triggers_and_member_candidates() {
        let b = Buf::new("😀中client->".into());
        let h = b.text.len();
        assert_eq!(point(&b, h), json!({"line":0,"character":11}));
        assert_eq!(offset(&b, &json!({"line":0,"character":1})), None);
        assert_eq!(offset(&b, &json!({"line":1,"character":0})), None);
        assert!(trigger(&b, h) == Some(Act::SemanticComplete));
        let pos = point(&b, h);
        let v =
            json!({"items":[{"label":" retries","textEdit":{"newText":"retries","range":{"start":pos,"end":pos}}},{"insertTextFormat":2,"label":"ignore"},{"label":"connected"},{"label":"retries"}]});
        assert_eq!(completions(&v, &b, h), ["retries", "connected"]);
        let call = Buf::new("f(a,".into());
        assert!(trigger(&call, 4) == Some(Act::SignatureHelp));
        let sig = json!({"signatures":[{"label":"f(中😀, num)","parameters":[{"label":"中😀"},{"label":[7,10]}]}],"activeParameter":1});
        assert!(signature(&sig).unwrap().ends_with("#2 num"));
    }
    #[test]
    fn inline_keeps_exact_draft_selection_and_relative_path() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let path = root.join("driver.c");
        std::fs::write(&path, "x\n  中();\n").unwrap();
        let mut d = Doc::load(&path, root).unwrap();
        assert!(inline(&d, root).is_none());
        d.ed.select(2, d.buf.text.len());
        assert_eq!(inline(&d, root).unwrap(), ("driver.c".to_owned(), "  中();\n".to_owned()));
        assert!(inline(&d, &root.join("wrong")).is_none());
    }
}
