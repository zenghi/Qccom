//! F1 searches indexed paths and the latest editor text from one input.
use super::*;
use std::sync::atomic::{AtomicBool, AtomicUsize};
use std::time::Duration;

mod exact;
mod preview;

const PATH_LIMIT: usize = 20;
const TEXT_LIMIT: usize = 80;

fn finder_input(ui: &mut Ui, field: egui::TextEdit<'_>, margin: egui::Vec2) -> egui::Response {
    // egui 0.31 returns the text rect without its margin. Replace the native
    // focus stroke at the same outer edge without wrapping the widget.
    let stroke = ui.visuals().selection.stroke;
    ui.visuals_mut().selection.stroke = egui::Stroke::NONE;
    let response = ui.add(field.margin(margin));
    ui.visuals_mut().selection.stroke = stroke;
    if crate::editor::visible_focus(ui) == Some(response.id) {
        focus_ring(ui, response.rect.expand2(margin), 5., ACCENT());
    }
    response
}

enum Batch {
    Files(Vec<PathBuf>),
    Text(Vec<Hit>),
    Semantic(Vec<Hit>, Vec<usize>),
    Error(String),
}

struct Task {
    cancel: Arc<AtomicBool>,
    rx: Receiver<Batch>,
}

impl Drop for Task {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Results {
    #[default]
    All,
    Files,
    Text,
    Symbols,
}

#[derive(Clone, Default, PartialEq)]
struct Filters {
    results: Results,
    scope: cindex::Scope,
    changed_only: bool,
    case: bool,
    word: bool,
    regex: bool,
    exact: bool,
}

fn normalized_rules(s: &str) -> String {
    s.replace('\\', "/").replace(['，', '；'], ",")
}

impl Filters {
    fn exact_symbols(&self) -> bool {
        self.results == Results::Symbols && self.exact
    }
    fn pattern(&self, q: String) -> Pat {
        if self.exact_symbols() {
            return Pat {
                q: q.trim().to_owned(),
                case: true,
                word: true,
                regex: false,
            };
        }
        Pat {
            q,
            case: self.case,
            word: self.word,
            regex: self.regex,
        }
    }

    fn candidates(&self, root: Option<&Path>, files: Vec<PathBuf>, open: &[PathBuf]) -> Vec<PathBuf> {
        // Apply user rules first, including to unsaved buffers. Only the two
        // implicit project ignores allow explicitly opened files through.
        let mut scope = cindex::Scope {
            include: normalized_rules(&self.scope.include),
            exclude: normalized_rules(&self.scope.exclude),
            only_c: false,
            gitignore: false,
            no_build: false,
            ..self.scope.clone()
        };
        let mut candidates = if scope.narrowed() { scope.filter(Path::new(""), &files, open) } else { files };
        if self.scope.only_c {
            scope = cindex::Scope {
                only_c: true,
                gitignore: false,
                no_build: false,
                ..Default::default()
            };
            candidates = scope.filter(Path::new(""), &candidates, &[]);
        }
        if let Some(root) = root.filter(|_| !self.scope.open_only && (self.scope.gitignore || self.scope.no_build)) {
            let opened: HashSet<_> = open.iter().collect();
            let mut filtered = cindex::Scope {
                gitignore: self.scope.gitignore,
                no_build: self.scope.no_build,
                ..Default::default()
            }
            .filter(root, &candidates, &[]);
            filtered.extend(candidates.into_iter().filter(|p| opened.contains(p)));
            filtered.sort_unstable();
            filtered.dedup();
            filtered
        } else {
            candidates
        }
    }
}

// The action must never turn a punctuation character in a file name into a
// wildcard or a second rule. For separators, keep the safe extension action.
fn literal_rule(path: &str) -> Option<String> {
    if path.is_empty() || path.contains([',', ';', '，', '；', '\n', '\r']) || path.ends_with(' ') {
        return None;
    }
    Some(path.replace('[', "[[]").replace('*', "[*]").replace('?', "[?]"))
}

enum ScopeAction {
    Exclude(String),
    Only(String),
}

impl ScopeAction {
    fn apply(self, scope: &mut cindex::Scope) {
        match self {
            Self::Only(dir) => scope.include = dir,
            Self::Exclude(rule) => {
                let s = &mut scope.exclude;
                if !cindex::split_globs(&normalized_rules(s)).contains(&rule) {
                    if !s.trim().is_empty() {
                        s.push_str(", ");
                    }
                    s.push_str(&rule);
                }
            }
        }
    }
}

fn result_menu(ui: &mut egui::Ui, path: &Path, project: bool, action: &mut Option<ScopeAction>) {
    let rel = path.to_string_lossy().replace('\\', "/");
    if project {
        if let Some(file) = literal_rule(&rel) {
            if ui.button(t("从搜索中排除此文件")).clicked() {
                *action = Some(ScopeAction::Exclude(format!("/{file}")));
                ui.close_menu();
            }
        }
        if let Some((parent, _)) = rel.rsplit_once('/') {
            if let Some(dir) = literal_rule(parent) {
                if ui.button(tf("从搜索中排除文件夹 {}/", &[&parent])).clicked() {
                    *action = Some(ScopeAction::Exclude(format!("/{dir}/")));
                    ui.close_menu();
                }
                if ui.button(tf("只在 {}/ 中搜索", &[&parent])).clicked() {
                    *action = Some(ScopeAction::Only(format!("/{dir}/")));
                    ui.close_menu();
                }
            }
        }
    }
    if let Some(ext) = path.extension().and_then(|e| e.to_str()) {
        if let Some(rule) = literal_rule(ext) {
            if ui.button(tf("从搜索中排除 *.{} 文件", &[&ext])).clicked() {
                *action = Some(ScopeAction::Exclude(format!("*.{rule}")));
                ui.close_menu();
            }
        }
    }
    if ui.button(if project { t("复制相对路径") } else { t("复制路径") }).clicked() {
        ui.ctx().copy_text(rel);
        ui.close_menu();
    }
}

/// One explicit, literal project search. The query is never persisted.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Lookup {
    Text,
    Changed,
    Symbols,
}

#[derive(Default)]
pub(super) struct Finder {
    filters: Filters,
    patterns: bool,
    remember: bool,
    query: String,
    selected: usize,
    previous_focus: Option<egui::Id>,
    focus: bool,
    due: Option<f64>,
    task: Option<Task>,
    files: Vec<PathBuf>,
    text: Vec<Hit>,
    columns: Option<Vec<usize>>,
    error: Option<String>,
    preview: preview::Preview,
    hide_preview: bool,
}

impl Finder {
    pub(super) fn refresh(&mut self, now: f64, git_only: bool) {
        if (!git_only || self.filters.changed_only) && !self.query.trim().is_empty() {
            self.changed(now);
        }
    }

    fn changed(&mut self, now: f64) {
        self.task = None;
        self.selected = 0;
        self.files.clear();
        self.text.clear();
        self.columns = None;
        self.preview = Default::default();
        self.error = None;
        self.due = (!self.query.trim().is_empty()).then_some(now + 0.18);
    }

    fn poll(&mut self) {
        let Some(task) = &self.task else { return };
        loop {
            match task.rx.try_recv() {
                Ok(Batch::Files(files)) => self.files = files,
                Ok(Batch::Text(text)) => self.text = text,
                Ok(Batch::Semantic(text, columns)) => {
                    self.text = text;
                    self.columns = Some(columns);
                }
                Ok(Batch::Error(error)) => self.error = Some(error),
                Err(mpsc::TryRecvError::Empty) => break,
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.task = None;
                    break;
                }
            }
        }
    }
}

// Resolve copied path:line references only for file hits. Text and regex
// searches keep the full query, including any colons.
fn file_location(query: &str) -> (&str, Option<usize>) {
    let query = query.trim();
    if let Some((path, n)) = query.rsplit_once(':') {
        let name = path.rsplit(['/', '\\']).next().unwrap_or_default();
        if (name.contains('.') || name.eq_ignore_ascii_case("Makefile")) && !name.contains(':') {
            if let Ok(line) = n.parse::<usize>() {
                if line > 0 {
                    return (path, Some(line));
                }
            }
        }
    }
    (query, None)
}

fn ranked_files(files: &[PathBuf], query: &str, cancel: &AtomicBool) -> Vec<PathBuf> {
    let q = file_location(query).0.to_lowercase().replace('\\', "/");
    let mut ranked = Vec::new();
    for file in files {
        if cancel.load(Ordering::Relaxed) {
            return vec![];
        }
        let path = file.to_string_lossy().replace('\\', "/");
        let Some(score) = cindex::fuzzy(&path, &q) else { continue };
        let name = path.rsplit('/').next().unwrap_or(&path).to_lowercase();
        // Prefer the file itself over a fuzzy match in a parent directory.
        let rank = if name == q || path.eq_ignore_ascii_case(&q) {
            0
        } else if name.starts_with(&q) {
            1
        } else if path.to_lowercase().contains(&q) {
            2
        } else {
            3
        };
        ranked.push((rank, std::cmp::Reverse(score), file));
    }
    if ranked.len() > PATH_LIMIT {
        ranked.select_nth_unstable(PATH_LIMIT);
        ranked.truncate(PATH_LIMIT);
    }
    ranked.sort_unstable();
    ranked.into_iter().map(|(_, _, path)| path.clone()).collect()
}

impl CodeView {
    pub(super) fn open_finder(&mut self, ctx: &egui::Context) {
        self.finder_restore = None;
        let finder = self.finder.get_or_insert_with(|| {
            let saved = self
                .root
                .as_ref()
                .and_then(|r| self.s.projects.get(r.to_string_lossy().as_ref()))
                .and_then(|st| st.finder_scope.clone());
            Finder {
                previous_focus: ctx.memory(|m| m.focused()),
                patterns: saved.is_some(),
                remember: saved.is_some(),
                filters: Filters {
                    scope: saved.unwrap_or_default(),
                    ..Default::default()
                },
                ..Default::default()
            }
        });
        finder.focus = true;
        self.quick = None;
        self.pick = None;
        self.focus_search = false;
    }

    pub(crate) fn lookup_in_editor(&mut self, ctx: &egui::Context, kind: Lookup, query: &str) -> bool {
        if self.root.is_none() || query.trim().is_empty() || self.finder.is_some() {
            return false;
        }
        self.open_finder(ctx);
        let Some(f) = self.finder.as_mut() else { return false };
        // Use the existing search pipeline and remembered include/exclude
        // rules. Never inherit a regex or start a language server request.
        f.filters.results = if kind == Lookup::Symbols { Results::Symbols } else { Results::Text };
        f.filters.changed_only = kind == Lookup::Changed;
        f.query = query.to_owned();
        f.changed(ctx.input(|i| i.time));
        ctx.request_repaint();
        true
    }

    pub(crate) fn close_finder(&mut self) {
        self.finder = None;
        self.finder_restore = None;
    }

    fn save_finder_scope(&mut self, finder: &Finder) {
        let Some(root) = &self.root else { return };
        let key = root.to_string_lossy();
        if finder.remember {
            let scope = cindex::Scope {
                open_only: false,
                ..finder.filters.scope.clone()
            };
            self.s.projects.entry(key.into_owned()).or_default().finder_scope = Some(scope);
        } else if let Some(st) = self.s.projects.get_mut(key.as_ref()) {
            st.finder_scope = None;
        }
    }

    fn finder_task(&self, query: String, filters: Filters, ctx: egui::Context) -> Task {
        let index = self.index.clone();
        let root = self.root.clone();
        let mut open = Vec::new();
        let mut overrides = HashMap::new();
        let mut symbols = Vec::new();
        let semantic = if filters.exact_symbols() {
            self.lsp
                .as_ref()
                .filter(|l| l.ready())
                .map(|l| l.request("workspace/symbol", serde_json::json!({"query":query.trim()})))
        } else {
            None
        };
        for doc in self.tabs.iter().filter(|d| !d.virt) {
            let path = match &root {
                Some(root) => match doc.path.strip_prefix(root) {
                    Ok(rel) => rel.to_path_buf(),
                    Err(_) => continue,
                },
                None => doc.path.clone(),
            };
            if doc.textual() && doc.dirty() {
                overrides.insert(path.clone(), Arc::<str>::from(doc.buf.text.as_str()));
            }
            if filters.results == Results::Symbols && doc.textual() {
                symbols.push((path.clone(), doc.lang, doc.buf.text.clone()));
            }
            open.push(path);
        }
        // Reuse the project tree's background Git status, not one git process per keystroke.
        let changes = filters.changed_only.then(|| {
            self.git_marks
                .iter()
                .filter(|(_, mark)| matches!(mark, 'U' | 'M' | 'A'))
                .map(|(path, _)| PathBuf::from(path))
                .collect::<HashSet<_>>()
        });
        let (tx, rx) = mpsc::channel();
        let cancel = Arc::new(AtomicBool::new(false));
        let stop = cancel.clone();
        std::thread::spawn(move || {
            let mut files = index.as_ref().map_or_else(Vec::new, |idx| idx.files.clone());
            files.extend(open.iter().cloned());
            files.sort_unstable();
            files.dedup();
            if let Some(changes) = changes {
                files.retain(|p| changes.contains(p) || overrides.contains_key(p));
            }
            let files = filters.candidates(root.as_deref(), files, &open);
            if stop.load(Ordering::Relaxed) {
                return;
            }
            let paths = if matches!(filters.results, Results::Text | Results::Symbols) {
                vec![]
            } else {
                ranked_files(&files, query.trim(), &stop)
            };
            if stop.load(Ordering::Relaxed) || tx.send(Batch::Files(paths)).is_err() {
                return;
            }
            ctx.request_repaint();
            if filters.results == Results::Files {
                return;
            }
            let pat = filters.pattern(query);
            let re = match pat.compile() {
                Ok(re) => re,
                Err(err) => {
                    let _ = tx.send(Batch::Error(err));
                    ctx.request_repaint();
                    return;
                }
            };
            if filters.results == Results::Symbols {
                let allowed: HashSet<_> = files.into_iter().collect();
                if let (Some(rx), Some(root)) = (semantic, root.as_deref()) {
                    let start = Instant::now();
                    while start.elapsed() < Duration::from_secs(4) && !stop.load(Ordering::Relaxed) {
                        match rx.recv_timeout(Duration::from_millis(65)) {
                            Ok(value) => {
                                if let Some((rows, cols)) = exact::collect(&value, &pat.q, root, &allowed, &stop) {
                                    let _ = tx.send(Batch::Semantic(rows, cols));
                                    ctx.request_repaint();
                                    return;
                                }
                                break;
                            }
                            Err(mpsc::RecvTimeoutError::Timeout) => continue,
                            _ => break,
                        }
                    }
                    if stop.load(Ordering::Relaxed) {
                        return;
                    }
                }
                let mut results = Vec::new();
                let mut add = |path: &Path, sym: &Sym| {
                    if filters.exact_symbols() && sym.name != pat.q {
                        return stop.load(Ordering::Relaxed);
                    }
                    if let Some(m) = re.find(&sym.name).filter(|m| !m.is_empty()) {
                        results.push(Hit {
                            path: path.to_owned(),
                            line: sym.line,
                            text: format!("{}   {}", sym.name, sym.kind.label()),
                            m: (m.start(), m.end()),
                        });
                    }
                    results.len() >= TEXT_LIMIT || stop.load(Ordering::Relaxed)
                };
                for (path, lang, text) in symbols {
                    if !allowed.contains(&path) {
                        continue;
                    }
                    let mut parsed = Vec::new();
                    if matches!(lang, Lang::C | Lang::Asm) {
                        cindex::parse_c(&text, 0, &mut parsed);
                    } else if lang.is_code() {
                        cindex::parse_generic(&text, 0, &mut parsed);
                    }
                    if parsed.iter().any(|s| add(&path, s)) {
                        break;
                    }
                }
                if let Some(idx) = index {
                    let opened: HashSet<_> = open.iter().collect();
                    for sym in &idx.syms {
                        if stop.load(Ordering::Relaxed) {
                            return;
                        }
                        let path = idx.path_of(sym);
                        let rel = path.strip_prefix(&idx.root).unwrap_or(path);
                        if allowed.contains(rel) && !opened.contains(&rel.to_path_buf()) && add(rel, sym) {
                            break;
                        }
                    }
                }
                results.truncate(TEXT_LIMIT);
                let _ = tx.send(Batch::Text(results));
                ctx.request_repaint();
                return;
            }
            let job = cindex::SearchJob {
                root: root.unwrap_or_default(),
                files,
                re,
                lit: cindex::Lit::of(&pat),
                overrides,
                limit: TEXT_LIMIT,
            };
            let (hits_tx, hits_rx) = mpsc::channel();
            job.run(&stop, &AtomicUsize::new(0), &hits_tx);
            drop(hits_tx);
            if !stop.load(Ordering::Relaxed) {
                let mut groups: Vec<_> = hits_rx.into_iter().collect();
                groups.sort_unstable_by_key(|(i, _)| *i);
                let hits = groups.into_iter().flat_map(|(_, hits)| hits).take(TEXT_LIMIT).collect();
                let _ = tx.send(Batch::Text(hits));
                ctx.request_repaint();
            }
        });
        Task { cancel, rx }
    }

    pub(super) fn finder_ui(&mut self, ctx: &egui::Context) {
        let Some(mut finder) = self.finder.take() else { return };
        let screen = ctx.screen_rect().size();
        let now = ctx.input(|i| i.time);
        let input = egui::Id::new("code-finder-input");
        let indexing = self.root.is_some() && self.index.is_none() && self.index_rx.is_some();
        let empty = self.root.is_none() && self.tabs.iter().all(|d| d.virt);
        let mut chosen = None;
        let mut pick_folder = false;
        let mut references = false;
        let mut action = None;
        if !ctx.memory(|m| m.any_popup_open()) && ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
            self.finder_restore = finder.previous_focus;
            ctx.request_repaint();
            return;
        }
        let id = egui::Id::new("code-project-finder");
        let top = (screen.y * 0.08).clamp(8.0, 60.0);
        let area = egui::Modal::default_area(id).anchor(Align2::CENTER_TOP, vec2(0.0, top));
        let frame = egui::Frame::popup(&ctx.style()).inner_margin(egui::Margin::same(14));
        let modal = egui::Modal::new(id).area(area).frame(frame).show(ctx, |ui| {
            ui.set_width((screen.x - 48.0).clamp(80.0, 600.0));
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new(t("搜索文件和文本")).font(FontId::new(17.0, bold())).color(TEXT()));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let scoped = finder.filters.scope != Default::default();
                    let arrow = if finder.patterns { "▴" } else { "▾" };
                    if ui
                        .selectable_label(scoped || finder.patterns, format!("{}  {arrow}", t("包含 / 排除")))
                        .on_hover_text(t("设置要包含 / 排除的文件"))
                        .clicked()
                    {
                        finder.patterns = !finder.patterns;
                        finder.focus = true;
                    }
                    if screen.x >= 480.0 && ui.selectable_label(!finder.hide_preview, t("预览")).clicked() {
                        finder.hide_preview = !finder.hide_preview;
                        finder.focus = true;
                    }
                });
            });
            ui.add_space(4.0);
            // An Area's first sizing pass disables its widgets and surrenders
            // their focus during registration. Keep the request for the live pass.
            if finder.focus || (!empty && ui.memory(|m| m.focused().is_none())) {
                ui.memory_mut(|m| m.request_focus(input));
            }
            let query_focus = ui.memory(|m| m.has_focus(input)) && !ctx.memory(|m| m.any_popup_open());
            let (up, down, enter, group) = if !query_focus {
                (false, false, false, false)
            } else {
                ui.input_mut(|i| {
                    (
                        i.consume_key(Modifiers::NONE, Key::ArrowUp),
                        i.consume_key(Modifiers::NONE, Key::ArrowDown),
                        i.consume_key(Modifiers::NONE, Key::Enter),
                        (!finder.files.is_empty() && !finder.text.is_empty()) && (i.consume_key(Modifiers::NONE, Key::Tab) || i.consume_key(Modifiers::SHIFT, Key::Tab)),
                    )
                })
            };
            let field = finder_input(
                ui,
                egui::TextEdit::singleline(&mut finder.query)
                    .id(input)
                    .font(FontId::proportional(15.0))
                    .hint_text(RichText::new(format!("{}   ·   src/main.c:42", t("输入文件名、路径或文本"))).color(TEXT2()))
                    .desired_width(f32::INFINITY),
                vec2(10.0, 7.0),
            );
            if finder.focus {
                field.request_focus();
                finder.focus = ui.is_sizing_pass();
                if finder.focus {
                    ctx.request_repaint();
                }
            }
            let filters = &mut finder.filters;
            let mut changed = false;
            let mut refocus = false;
            let mut save = false;
            ui.horizontal_wrapped(|ui| {
                for (key, label) in [(Results::All, t("全部")), (Results::Files, t("文件")), (Results::Text, t("文本")), (Results::Symbols, t("符号"))] {
                    refocus |= ui.selectable_value(&mut filters.results, key, label).changed();
                }
                ui.separator();
                if let Some(w) = self.cursor_word() {
                    if ui.button(t("光标引用")).on_hover_text(format!("{} · {}", w, t("查找引用"))).clicked() {
                        references = true;
                    }
                }
                if filters.results == Results::Symbols {
                    refocus |= ui
                        .toggle_value(&mut filters.exact, t("精确同名"))
                        .on_hover_text(t("按完整名称和大小写查找，优先使用语言服务。"))
                        .changed();
                }
                if filters.results != Results::Files && !filters.exact_symbols() {
                    refocus |= ui.toggle_value(&mut filters.case, "Aa").on_hover_text(t("区分大小写")).changed();
                    refocus |= ui.toggle_value(&mut filters.word, "ab").on_hover_text(t("全字匹配")).changed();
                    refocus |= ui.toggle_value(&mut filters.regex, ".*").on_hover_text(t("正则表达式")).changed();
                    ui.separator();
                }
                refocus |= ui.toggle_value(&mut filters.scope.open_only, t("仅已打开")).on_hover_text(t("只搜编辑器里打开的文件")).changed();
                if self.root.is_some() && ui.toggle_value(&mut filters.changed_only, t("仅改动")).on_hover_text(t("搜索 Git 改动和未保存的文件")).changed() {
                    if filters.changed_only {
                        self.refresh_git();
                    }
                    refocus = true;
                }
                if (*filters != Filters::default() || finder.remember) && ui.small_button(t("重置")).clicked() {
                    *filters = Filters::default();
                    finder.remember = false;
                    save = true;
                    refocus = true;
                }
            });
            let scope = &mut filters.scope;
            if finder.patterns {
                for (name, pattern, hint) in [(t("包含"), &mut scope.include, "src/**, *.h"), (t("排除"), &mut scope.exclude, "Drivers/, *.log, **/test/**")] {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(name).color(TEXT2()));
                        let w = (ui.available_width() - 28.).max(24.);
                        let r = finder_input(
                            ui,
                            egui::TextEdit::singleline(pattern)
                                .font(FontId::new(12.5, FontFamily::Monospace))
                                .hint_text(hint)
                                .desired_width(w - 14.),
                            vec2(7., 5.),
                        );
                        changed |= r.changed();
                        if r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                            field.request_focus();
                        }
                        if !pattern.is_empty() && ui.small_button("×").on_hover_text(t("清空")).clicked() {
                            pattern.clear();
                            r.request_focus();
                            changed = true;
                        }
                    });
                }
                ui.horizontal_wrapped(|ui| {
                    refocus |= chip(ui, &mut scope.only_c, t("仅 C/H"), &cindex::C_FILES.join(", "));
                    refocus |= chip(ui, &mut scope.no_vendor, t("排除厂商库"), &cindex::VENDOR_DIRS.join(", "));
                    if self.root.is_some() {
                        refocus |= chip(ui, &mut scope.no_build, t("排除编译产物"), t("默认跳过编译产物和 .gitignore 中的文件，已打开的文件除外"));
                        refocus |= chip(ui, &mut scope.gitignore, ".gitignore", t("默认跳过编译产物和 .gitignore 中的文件，已打开的文件除外"));
                        save |= ui.checkbox(&mut finder.remember, t("记住此工程的范围")).changed();
                    }
                });
            } else {
                let mut items = vec![];
                if !scope.include.trim().is_empty() {
                    items.push(format!("{}  {}", t("包含"), scope.include));
                }
                if !scope.exclude.trim().is_empty() {
                    items.push(format!("{}  {}", t("排除"), scope.exclude));
                }
                if scope.only_c {
                    items.push(t("仅 C/H").to_string());
                }
                if scope.no_vendor {
                    items.push(t("排除厂商库").to_string());
                }
                if !scope.gitignore {
                    items.push("− .gitignore".to_string());
                }
                if !scope.no_build {
                    items.push(format!("− {}", t("排除编译产物")));
                }
                if !items.is_empty() {
                    let hint = items.join("   ·   ");
                    if ui
                        .add(egui::Label::new(RichText::new(&hint).small().color(ACCENT())).truncate().sense(Sense::click()))
                        .on_hover_text(&hint)
                        .clicked()
                    {
                        finder.patterns = true;
                    }
                }
            }
            if save || finder.remember && (refocus || changed) {
                self.save_finder_scope(&finder);
            }
            if refocus {
                field.request_focus();
            }
            if field.changed() || changed || refocus {
                finder.changed(now);
            }
            if let Some(due) = finder.due {
                if !indexing && !empty && now >= due && !(finder.filters.changed_only && self.git_rx.is_some()) {
                    finder.task = Some(self.finder_task(finder.query.clone(), finder.filters.clone(), ctx.clone()));
                    finder.due = None;
                } else if now < due {
                    ctx.request_repaint_after(Duration::from_secs_f64(due - now));
                }
            }
            finder.poll();
            if finder.filters.exact_symbols() && finder.task.is_none() && finder.due.is_none() && !finder.query.trim().is_empty() && finder.error.is_none() {
                if finder.columns.is_some() {
                    ui.colored_label(ACCENT(), t("语言服务 · 精确同名"));
                } else {
                    ui.weak(t("语言服务不可用，已按内置索引精确匹配。"));
                }
            }
            let count = finder.files.len() + finder.text.len();
            if up {
                finder.selected = finder.selected.saturating_sub(1);
            }
            if down {
                finder.selected = (finder.selected + 1).min(count.saturating_sub(1));
            }
            if group {
                finder.selected = if finder.selected < finder.files.len() { finder.files.len() } else { 0 };
                field.request_focus();
            }
            if enter && count > 0 && !field.changed() {
                chosen = Some(finder.selected);
            }
            let navigating = crate::editor::visible_focus(ui) == Some(input);
            let groups = if !finder.files.is_empty() && !finder.text.is_empty() { 2.0 } else { 1.0 };
            let budget = screen.y - ui.cursor().top() - 122.0;
            let preview_rows = if count > 0 && !finder.hide_preview { preview::rows_for(budget, groups) } else { 0 };
            let height = ((budget - preview::height(preview_rows)) / groups).clamp(22.0, 340.0 / groups);
            let mut draw = |title: &str, rows: usize, first: usize, file: bool| {
                if rows == 0 {
                    return;
                }
                let limit = if file { PATH_LIMIT } else { TEXT_LIMIT };
                let heading = if rows == limit {
                    format!("{} {}", title, tf("· 只显示前 {} 条", &[&limit]))
                } else {
                    format!("{title} · {rows}")
                };
                let head = ui.label(RichText::new(heading).small().strong().color(TEXT2()));
                let mut list = egui::ScrollArea::vertical().id_salt(("finder-rows", file, &finder.query)).max_height(height).show(ui, |ui| {
                    ui.with_layout(egui::Layout::top_down_justified(egui::Align::Min), |ui| {
                        ui.spacing_mut().item_spacing.y = 1.0;
                        ui.spacing_mut().button_padding = vec2(8.0, 5.0);
                        for row in 0..rows {
                            let idx = first + row;
                            let mut label = egui::text::LayoutJob::default();
                            let mut add = |s: &str, color| label.append(s, 0.0, egui::TextFormat::simple(FontId::proportional(13.0), color));
                            let tooltip = if file {
                                let path = &finder.files[row];
                                let name = path.file_name().unwrap_or_default().to_string_lossy();
                                add(&name, TEXT());
                                if let Some(line) = file_location(&finder.query).1 {
                                    add(&format!(":{line}"), ACCENT());
                                }
                                if let Some(parent) = path.parent() {
                                    add("    ", TEXT3());
                                    add(&parent.to_string_lossy(), TEXT3());
                                }
                                path.display().to_string()
                            } else {
                                let hit = &finder.text[row];
                                let loc = format!("{}:{}", hit.path.display(), hit.line + 1);
                                // Keep both the line number and the hit visible on narrow panes.
                                let budget = (ui.available_width() - 44.0).max(0.0);
                                let prefix = &hit.text[..hit.m.0];
                                let (loc_start, context_start) = ui.fonts(|fonts| {
                                    let font = FontId::proportional(13.0);
                                    let suffix_start = |s: &str, mut left: f32| {
                                        left -= fonts.glyph_width(&font, '…');
                                        for (byte, c) in s.char_indices().rev() {
                                            left -= fonts.glyph_width(&font, c);
                                            if left < 0.0 {
                                                return byte + c.len_utf8();
                                            }
                                        }
                                        0
                                    };
                                    (suffix_start(&loc, budget * 0.4), suffix_start(prefix, budget * 0.25))
                                });
                                if loc_start > 0 {
                                    add("…", ACCENT());
                                }
                                add(&loc[loc_start..], ACCENT());
                                add("    ", TEXT3());
                                if context_start > 0 {
                                    add("…", TEXT3());
                                }
                                add(&prefix[context_start..], TEXT2());
                                let mut mark = egui::TextFormat::simple(FontId::proportional(13.0), FIND_FG());
                                mark.background = FIND_BG();
                                label.append(&hit.text[hit.m.0..hit.m.1], 0.0, mark);
                                label.append(&hit.text[hit.m.1..], 0.0, egui::TextFormat::simple(FontId::proportional(13.0), TEXT2()));
                                if preview_rows == 0 {
                                    format!("{loc}\n{}", hit.text)
                                } else {
                                    loc
                                }
                            };
                            label.wrap = egui::text::TextWrapping::truncate_at_width(ui.available_width() - 12.0);
                            let selected = finder.selected == idx;
                            let resp = ui.add(egui::SelectableLabel::new(selected, label)).on_hover_text(tooltip);
                            if selected && navigating {
                                ui.painter().vline(resp.rect.left() + 2.0, resp.rect.y_range().shrink(4.0), st(2.0, ACCENT()));
                            }
                            if preview_rows > 0 && !selected && !up && !down && !group && !enter && resp.hovered() && ui.input(|i| i.pointer.delta() != egui::Vec2::ZERO) {
                                // A stationary pointer must not undo keyboard navigation or a new query.
                                finder.selected = idx;
                                ctx.request_repaint();
                            }
                            resp.context_menu(|ui| {
                                let path = if file { &finder.files[row] } else { &finder.text[row].path };
                                result_menu(ui, path, self.root.is_some(), &mut action);
                            });
                            if selected && (up || down || group) {
                                resp.scroll_to_me(None);
                            }
                            if resp.clicked() {
                                chosen = Some(idx);
                            }
                        }
                    });
                });
                let bottom = list.content_size.y - list.inner_rect.height();
                if bottom - list.state.offset.y > 0.5 / ui.ctx().pixels_per_point() {
                    let more = egui::Button::new(RichText::new(t("↓ 更多结果")).small().color(ACCENT())).frame(false).truncate();
                    let rect = egui::Rect::from_min_size(egui::pos2(list.inner_rect.right() - 108., head.rect.top()), vec2(108., head.rect.height()));
                    // A separate child keeps the footer after the scroll area, even when
                    // the paging button is drawn back up on the group heading.
                    let mut pager = ui.new_child(egui::UiBuilder::new().id_salt(("finder-more", file)).max_rect(rect));
                    if pager.add_sized(rect.size(), more).clicked() {
                        list.state.offset.y = (list.state.offset.y + (list.inner_rect.height() - 24.).max(24.)).min(bottom);
                        list.state.store(ui.ctx(), list.id);
                        ctx.request_repaint();
                    }
                }
            };
            draw(t("文件"), finder.files.len(), 0, true);
            draw(
                if finder.filters.results == Results::Symbols { t("符号") } else { t("文本") },
                finder.text.len(),
                finder.files.len(),
                false,
            );
            if let Some(scope_action) = action.take() {
                scope_action.apply(&mut finder.filters.scope);
                finder.patterns = true;
                finder.focus = true;
                finder.changed(now);
                if finder.remember {
                    self.save_finder_scope(&finder);
                }
                chosen = None;
                ctx.request_repaint();
            }
            if count > 0 {
                if preview_rows > 0 && finder.show_preview(ui, self, preview_rows, now) {
                    chosen = Some(finder.selected);
                }
                ui.label(RichText::new(t("↑↓ 选择 · Tab 切换分组 · Enter 打开 · Esc 关闭")).small().color(TEXT2()));
            }
            if empty {
                pick_folder = ui.button(t("打开工程文件夹")).clicked();
            } else if indexing {
                ui.weak(t("正在建立索引…"));
            } else if let Some(err) = &finder.error {
                ui.colored_label(ERR(), err);
            } else if finder.task.is_some() || finder.due.is_some() {
                ui.weak(t("正在搜索…"));
                ctx.request_repaint_after(Duration::from_millis(80));
            } else if !finder.query.trim().is_empty() && count == 0 {
                ui.weak(t("没有匹配项"));
            }
        });
        if references {
            self.semantic_keys(ctx, &[Act::FindRefs]);
        } else if let Some(idx) = chosen {
            let (rel, hit) = match finder.files.get(idx) {
                Some(path) => (path, None),
                None => {
                    let h = &finder.text[idx - finder.files.len()];
                    (&h.path, Some(h.line as usize))
                }
            };
            let path = self.root.as_deref().unwrap_or(Path::new("")).join(rel);
            if let (Some(line), Some(&col)) = (hit, finder.columns.as_ref().and_then(|cols| cols.get(idx))) {
                self.ts.focus = false;
                self.open_file(&path, None);
                if let Some(doc) = self.tabs.get_mut(self.active).filter(|d| d.path == path) {
                    doc.show_special = false;
                    doc.ed.focus_req = true;
                    self.finder_restore = Some(doc.ed.id);
                    if let Some(range) = exact::range(&doc.buf, line, col, finder.query.trim()) {
                        doc.goto = Some((line, Some(range)));
                    } else {
                        self.toast(t("符号位置已变化，请重新搜索。"), WARN());
                    }
                }
            } else {
                self.open_finder_result(&path, hit, &finder.filters.pattern(finder.query));
            }
        } else if pick_folder {
            self.pick_folder();
        } else if modal.should_close() {
            self.finder_restore = finder.previous_focus;
            ctx.request_repaint();
        } else {
            self.finder = Some(finder);
        }
    }

    fn open_finder_result(&mut self, path: &Path, line: Option<usize>, pat: &Pat) {
        self.ts.focus = false;
        self.open_file(path, None);
        let Some(doc) = self.tabs.get_mut(self.active).filter(|d| d.path == path) else { return };
        if let Some(line) = line {
            let line = line.min(doc.buf.lines() - 1);
            let start = doc.buf.start(line);
            let end = doc.buf.end(line);
            let span = pat.compile().ok().and_then(|re| {
                let text = &doc.buf.text;
                let mut at = start;
                while at <= end {
                    let m = re.find_at(text, at)?;
                    if m.start() > end {
                        return None;
                    }
                    if !m.is_empty() {
                        return Some((m.start(), m.end()));
                    }
                    at = m.start() + text[m.start()..].chars().next()?.len_utf8();
                }
                None
            });
            doc.show_special = false;
            doc.goto = Some((line, span));
        } else if let Some(number) = file_location(&pat.q).1 {
            let line = (number - 1).min(doc.buf.lines().saturating_sub(1));
            let start = doc.buf.start(line);
            doc.show_special = false;
            doc.goto = Some((line, Some((start, start))));
        }
        doc.ed.focus_req = true;
        self.finder_restore = Some(doc.ed.id);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::keymap::{Keymap, Scope};

    fn key(key: Key) -> egui::Event {
        egui::Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        }
    }

    #[test]
    fn f1_prefers_finder_only_on_code_and_respects_an_unbound_override() {
        let poll = |km: &mut Keymap, scope, terminal| {
            let ctx = egui::Context::default();
            let mut found = vec![];
            let _ = ctx.run(
                egui::RawInput {
                    events: vec![key(Key::F1)],
                    ..Default::default()
                },
                |ctx| found = km.poll(ctx, scope, terminal),
            );
            found
        };
        let mut km = Keymap::with_scheme(&Default::default(), Default::default());
        assert_eq!(poll(&mut km, Scope::Code, false), [Act::SearchFilesAndText]);
        assert_eq!(poll(&mut km, Scope::Debug, false), [Act::Palette]);
        assert_eq!(poll(&mut km, Scope::Code, true), [Act::Palette]);
        let overrides = [("code.search_files_text".to_string(), vec![])].into();
        let mut km = Keymap::with_scheme(&overrides, Default::default());
        assert_eq!(poll(&mut km, Scope::Code, false), [Act::Palette]);
    }

    #[test]
    fn project_and_standalone_results_use_the_dirty_buffer_and_select_the_actual_match() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("gpio.c");
        std::fs::write(&path, "old text\n").unwrap();
        std::fs::write(tmp.path().join(".gitignore"), "*.c\n").unwrap();
        let mut view = CodeView::new(CodeSettings::default());
        let mut doc = Doc::load(&path, tmp.path()).unwrap();
        doc.ed.replace_ranges(&mut doc.buf, vec![(0..0, "header\n  使能 GPIO();\n".into())], 0.0);
        view.tabs.push(doc);
        for workspace in [true, false] {
            if workspace {
                view.root = Some(tmp.path().to_path_buf());
                view.index = Some(Arc::new(cindex::build(tmp.path(), &cindex::shared_progress())));
            } else {
                view.root = None;
                view.index = None;
            }
            let task = view.finder_task("gpio".into(), Filters::default(), egui::Context::default());
            let Batch::Files(files) = task.rx.recv_timeout(Duration::from_secs(5)).unwrap() else {
                panic!("missing file matches")
            };
            let expected = if workspace { Path::new("gpio.c") } else { &path };
            assert_eq!(files, [expected]);
            let Batch::Text(hits) = task.rx.recv_timeout(Duration::from_secs(5)).unwrap() else {
                panic!("missing text matches")
            };
            assert_eq!(hits.len(), 1);
            assert_eq!(hits[0].path, expected);
            assert_eq!(hits[0].line, 1);
            view.open_finder_result(&path, Some(hits[0].line as usize), &Filters::default().pattern("gpio".into()));
            let (1, Some((a, b))) = view.tabs[view.active].goto.unwrap() else {
                panic!("missing match selection")
            };
            assert_eq!(&view.tabs[view.active].buf.text[a..b], "GPIO");
        }
    }

    #[test]
    fn explicit_lookup_preserves_filters_and_never_replaces_an_open_finder() {
        let temp = tempfile::tempdir().unwrap();
        let ctx = egui::Context::default();
        let mut v = CodeView::new(CodeSettings::default());
        assert!(!v.lookup_in_editor(&ctx, Lookup::Text, "AT+CSQ?"));
        v.root = Some(temp.path().to_owned());
        let mut saved = Finder { remember: true, ..Default::default() };
        saved.filters.scope.exclude = "build/**".into();
        v.save_finder_scope(&saved);
        for kind in [Lookup::Symbols, Lookup::Changed, Lookup::Text] {
            assert!(v.lookup_in_editor(&ctx, kind, "AT+CSQ?"));
            assert!(!v.lookup_in_editor(&ctx, Lookup::Text, "other"));
            let f = v.finder.as_ref().unwrap();
            assert!(f.focus && f.due.is_some() && !f.filters.regex && !f.filters.exact);
            assert_eq!(f.filters.scope.exclude, "build/**");
            assert_eq!(f.filters.results == Results::Symbols, kind == Lookup::Symbols);
            assert_eq!(f.filters.changed_only, kind == Lookup::Changed);
            assert_eq!(&f.query, "AT+CSQ?");
            v.close_finder();
        }
    }

    #[test]
    fn changing_the_query_cancels_the_previous_worker_and_discards_its_results() {
        let (tx, rx) = mpsc::channel();
        let cancel = Arc::new(AtomicBool::new(false));
        let mut finder = Finder {
            query: "updated".into(),
            task: Some(Task { rx, cancel: cancel.clone() }),
            files: vec!["old".into()],
            ..Default::default()
        };
        finder.changed(1.0);
        assert!(cancel.load(Ordering::Relaxed));
        assert!(tx.send(Batch::Files(vec!["stale".into()])).is_err());
        assert!(finder.files.is_empty());
        assert!(finder.due.unwrap() > 1.0);
    }

    #[test]
    fn first_f1_types_into_the_query_and_escape_restores_editor_focus_in_both_panes() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("code.txt");
        std::fs::write(&path, "in editor").unwrap();
        for compact in [false, true] {
            let mut view = CodeView::new(CodeSettings::default());
            view.tabs.push(Doc::load(&path, tmp.path()).unwrap());
            let editor = view.tabs[0].ed.id;
            view.tabs[0].ed.focus_req = true;
            let ctx = egui::Context::default();
            crate::theme::load_fonts(&ctx);
            let km = Keymap::with_scheme(&Default::default(), Default::default());
            let frame = |view: &mut CodeView, acts: &[Act], events| {
                let raw = egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(800.0, 600.0))),
                    events,
                    ..Default::default()
                };
                let _ = ctx.run(raw, |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| view.ui_in(ui, acts, &km, compact));
                });
            };
            frame(&mut view, &[], vec![]);
            frame(&mut view, &[Act::SearchFilesAndText], vec![]);
            frame(&mut view, &[], vec![]);
            frame(&mut view, &[], vec![egui::Event::Text("sensor".into())]);
            assert_eq!(view.finder.as_ref().unwrap().query, "sensor");
            assert_eq!(view.tabs[0].buf.text, "in editor");
            frame(&mut view, &[], vec![key(Key::Escape)]);
            frame(&mut view, &[], vec![]);
            assert!(view.finder.is_none());
            assert!(ctx.memory(|m| m.has_focus(editor)));
        }
    }

    #[test]
    fn tab_and_enter_open_the_text_group_without_modifying_the_document() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("led.c");
        std::fs::write(&path, "first\nled = 1;\n").unwrap();
        let mut view = CodeView::new(CodeSettings::default());
        view.tabs.push(Doc::load(&path, tmp.path()).unwrap());
        let ctx = egui::Context::default();
        crate::theme::load_fonts(&ctx);
        view.open_finder(&ctx);
        let finder = view.finder.as_mut().unwrap();
        finder.query = "led".into();
        finder.files.push(path.clone());
        finder.text.push(Hit {
            path: path.clone(),
            line: 1,
            text: "led = 1;".into(),
            m: (0, 3),
        });
        let mut frame = |events: Vec<egui::Event>| {
            let _ = ctx.run(egui::RawInput { events, ..Default::default() }, |ctx| view.finder_ui(ctx));
        };
        frame(vec![]);
        frame(vec![key(Key::Tab)]);
        frame(vec![key(Key::Enter)]);
        assert!(view.finder.is_none());
        assert_eq!(view.tabs[0].goto, Some((1, Some((6, 9)))));
        assert!(!view.tabs[0].dirty());
    }

    #[test]
    fn filtering_applies_to_both_groups_and_open_files_before_ranking() {
        let open = vec![PathBuf::from("src/main.c"), "build/generated.c".into()];
        let all = vec!["src/main.c".into(), "build/generated.c".into(), "lib.c".into(), "src/main.h".into()];
        let f = Filters {
            scope: cindex::Scope {
                include: "*.c".into(),
                exclude: "build/".into(),
                open_only: true,
                ..Default::default()
            },
            ..Default::default()
        };
        assert_eq!(f.candidates(None, all, &open), [PathBuf::from("src/main.c")]);
        assert_eq!(f.candidates(None, open.clone(), &open), [PathBuf::from("src/main.c")]);
    }

    #[test]
    fn pasted_tab_reference_targets_the_exact_file_and_one_based_line() {
        let q = r"src\电机.c:3";
        let paths: Vec<PathBuf> = ["other/src/电机.c", "src/电机.c"].into_iter().map(PathBuf::from).collect();
        assert_eq!(ranked_files(&paths, q, &AtomicBool::new(false))[0], paths[1]);
        assert_eq!(file_location("+CSQ:27"), ("+CSQ:27", None));
        assert_eq!(file_location("name.c:0"), ("name.c:0", None));
        let tmp = tempfile::tempdir().unwrap();
        let p = tmp.path().join("电机.c");
        std::fs::write(&p, "a\nb\nc\n").unwrap();
        let mut v = CodeView::new(CodeSettings::default());
        v.open_finder_result(&p, None, &Filters::default().pattern(q.into()));
        assert_eq!(v.tabs[0].goto, Some((2, Some((4, 4)))));
    }

    #[test]
    fn anchored_menu_rules_are_literal_and_combine_with_quick_filters() {
        let inputs: Vec<PathBuf> = ["src/电机[0].c", "src/电机0.c", "Drivers/驱动.c", "demo/src/电机[0].c", "src/note.txt", "src/skip.c"]
            .into_iter()
            .map(PathBuf::from)
            .collect();
        let mut f = Filters::default();
        f.scope.no_vendor = true;
        f.scope.only_c = true;
        f.scope.include = r"src\**， demo/**".into();
        f.scope.exclude = "skip.c".into();
        let rule = format!("/{}", literal_rule("src/电机[0].c").unwrap());
        for _ in 0..2 {
            ScopeAction::Exclude(rule.clone()).apply(&mut f.scope);
        }
        assert_eq!(cindex::split_globs(&f.scope.exclude).len(), 2);
        assert_eq!(f.candidates(None, inputs.clone(), &inputs), [PathBuf::from("src/电机0.c"), "demo/src/电机[0].c".into()]);
        ScopeAction::Only("/src/".into()).apply(&mut f.scope);
        assert_eq!(f.candidates(None, inputs.clone(), &inputs), [PathBuf::from("src/电机0.c")]);
        assert!(literal_rule("demo,1.c").is_none());
    }

    #[test]
    fn remembered_f1_scope_is_local_and_does_not_keep_transient_toggles() {
        let temp = tempfile::tempdir().unwrap();
        let mut v = CodeView::new(CodeSettings::default());
        v.root = Some(temp.path().to_owned());
        let mut f = Finder { remember: true, ..Default::default() };
        f.filters.scope.include = "src/".into();
        f.filters.scope.exclude = "*.txt".into();
        f.filters.scope.open_only = true;
        f.filters.changed_only = true;
        f.filters.regex = true;
        v.save_finder_scope(&f);
        v.snapshot();
        let mut v = CodeView::new(v.s.clone());
        let ctx = egui::Context::default();
        v.root = Some(temp.path().join("other"));
        v.open_finder(&ctx);
        assert!(v.finder.take().unwrap().filters.scope.include.is_empty());
        v.root = Some(temp.path().to_owned());
        v.open_finder(&ctx);
        let mut saved = v.finder.take().unwrap();
        assert!(saved.remember && saved.patterns);
        assert_eq!(saved.filters.scope.include, "src/");
        assert_eq!(saved.filters.scope.exclude, "*.txt");
        assert!(!saved.filters.scope.open_only && !saved.filters.changed_only && !saved.filters.regex);
        saved.remember = false;
        v.save_finder_scope(&saved);
        v.open_finder(&ctx);
        assert!(!v.finder.unwrap().remember);
    }

    #[test]
    fn changed_search_combines_git_and_dirty_buffers_and_regex_opens_the_real_word() {
        let temp = tempfile::tempdir().unwrap();
        for name in ["item1.c", "item2.c", "item3.c", "item4.c"] {
            std::fs::write(temp.path().join(name), "item12foo item24\n").unwrap();
        }
        let mut v = CodeView::new(CodeSettings::default());
        v.root = Some(temp.path().to_owned());
        v.index = Some(Arc::new(cindex::build(temp.path(), &cindex::shared_progress())));
        v.git_marks.insert("item1.c".into(), 'M');
        v.git_marks.insert("item2.c".into(), 'U');
        let mut d = Doc::load(&temp.path().join("item3.c"), temp.path()).unwrap();
        d.ed.replace_ranges(&mut d.buf, vec![(0..0, "item90\n".into())], 0.);
        v.tabs.push(d);
        let mut f = Filters {
            changed_only: true,
            ..Default::default()
        };
        f.scope.exclude = "item2.c".into();
        let task = v.finder_task("item".into(), f.clone(), egui::Context::default());
        let Batch::Files(paths) = task.rx.recv_timeout(Duration::from_secs(5)).unwrap() else { panic!() };
        assert_eq!(paths, [PathBuf::from("item1.c"), "item3.c".into()]);
        let Batch::Text(hits) = task.rx.recv_timeout(Duration::from_secs(5)).unwrap() else { panic!() };
        assert_eq!(hits.len(), 3);
        assert_eq!(hits[1].text, "item90");
        f.regex = true;
        f.word = true;
        let pat = f.pattern("item[0-9]+".into());
        v.open_finder_result(&temp.path().join("item1.c"), Some(0), &pat);
        assert_eq!(v.tabs[v.active].goto, Some((0, Some((10, 16)))));
    }
}
