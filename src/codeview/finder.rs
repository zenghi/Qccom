//! F1 searches indexed paths and the latest editor text from one input.
use super::*;
use std::sync::atomic::{AtomicBool, AtomicUsize};
use std::time::Duration;

const PATH_LIMIT: usize = 20;
const TEXT_LIMIT: usize = 80;

enum Batch {
    Files(Vec<PathBuf>),
    Text(Vec<Hit>),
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
}

#[derive(Clone, Default, PartialEq)]
struct Filters {
    results: Results,
    open_only: bool,
    include: String,
    exclude: String,
    case: bool,
}

impl Filters {
    fn candidates(&self, files: Vec<PathBuf>, open: &[PathBuf]) -> Vec<PathBuf> {
        if !self.open_only && self.include.trim().is_empty() && self.exclude.trim().is_empty() {
            return files;
        }
        // Explicit filters also apply to unsaved files. The implicit project
        // exclusions for text search are applied separately below.
        cindex::Scope {
            include: self.include.clone(),
            exclude: self.exclude.clone(),
            open_only: self.open_only,
            gitignore: false,
            no_build: false,
            ..Default::default()
        }
        .filter(Path::new(""), &files, open)
    }
}

#[derive(Default)]
pub(super) struct Finder {
    filters: Filters,
    patterns: bool,
    query: String,
    selected: usize,
    previous_focus: Option<egui::Id>,
    focus: bool,
    due: Option<f64>,
    task: Option<Task>,
    files: Vec<PathBuf>,
    text: Vec<Hit>,
    error: Option<String>,
}

impl Finder {
    fn changed(&mut self, now: f64) {
        self.task = None;
        self.selected = 0;
        self.files.clear();
        self.text.clear();
        self.error = None;
        self.due = (!self.query.trim().is_empty()).then_some(now + 0.18);
    }

    fn poll(&mut self) {
        let Some(task) = &self.task else { return };
        loop {
            match task.rx.try_recv() {
                Ok(Batch::Files(files)) => self.files = files,
                Ok(Batch::Text(text)) => self.text = text,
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

fn ranked_files(files: &[PathBuf], query: &str, cancel: &AtomicBool) -> Vec<PathBuf> {
    let q = query.to_lowercase().replace('\\', "/");
    let mut ranked = Vec::new();
    for file in files {
        if cancel.load(Ordering::Relaxed) {
            return vec![];
        }
        let path = file.to_string_lossy().replace('\\', "/");
        let Some(score) = cindex::fuzzy(&path, &q) else { continue };
        let name = path.rsplit('/').next().unwrap_or(&path).to_lowercase();
        // Prefer the file itself over a fuzzy match in a parent directory.
        let rank = if name == q {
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
        let finder = self.finder.get_or_insert_with(|| Finder {
            previous_focus: ctx.memory(|m| m.focused()),
            ..Default::default()
        });
        finder.focus = true;
        self.quick = None;
        self.pick = None;
        self.focus_search = false;
    }

    pub(crate) fn close_finder(&mut self) {
        self.finder = None;
        self.finder_restore = None;
    }

    fn finder_task(&self, query: String, filters: Filters, ctx: egui::Context) -> Task {
        let index = self.index.clone();
        let root = self.root.clone();
        let mut open = Vec::new();
        let mut overrides = HashMap::new();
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
            open.push(path);
        }
        let (tx, rx) = mpsc::channel();
        let cancel = Arc::new(AtomicBool::new(false));
        let stop = cancel.clone();
        std::thread::spawn(move || {
            let mut files = index.as_ref().map_or_else(Vec::new, |idx| idx.files.clone());
            files.extend(open.iter().cloned());
            files.sort_unstable();
            files.dedup();
            let mut files = filters.candidates(files, &open);
            if stop.load(Ordering::Relaxed) {
                return;
            }
            let paths = if filters.results == Results::Text { vec![] } else { ranked_files(&files, query.trim(), &stop) };
            if stop.load(Ordering::Relaxed) || tx.send(Batch::Files(paths)).is_err() {
                return;
            }
            ctx.request_repaint();
            if filters.results == Results::Files {
                return;
            }
            let pat = Pat {
                q: query,
                case: filters.case,
                ..Default::default()
            };
            let re = match pat.compile() {
                Ok(re) => re,
                Err(err) => {
                    let _ = tx.send(Batch::Error(err));
                    ctx.request_repaint();
                    return;
                }
            };
            if let Some(root) = &root {
                files = cindex::Scope::default().filter(root, &files, &[]);
                // Opening a normally excluded file explicitly makes its buffer searchable.
                files.extend(filters.candidates(open.clone(), &open));
                files.sort_unstable();
                files.dedup();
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
        if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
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
            ui.label(RichText::new(t("搜索文件和文本")).font(FontId::new(17.0, bold())).color(TEXT()));
            ui.add_space(4.0);
            // An Area's first sizing pass disables its widgets and surrenders
            // their focus during registration. Keep the request for the live pass.
            if finder.focus || (!empty && ui.memory(|m| m.focused().is_none())) {
                ui.memory_mut(|m| m.request_focus(input));
            }
            let (up, down, enter, group) = ui.input_mut(|i| {
                (
                    i.consume_key(Modifiers::NONE, Key::ArrowUp),
                    i.consume_key(Modifiers::NONE, Key::ArrowDown),
                    i.consume_key(Modifiers::NONE, Key::Enter),
                    (!finder.files.is_empty() && !finder.text.is_empty()) && (i.consume_key(Modifiers::NONE, Key::Tab) || i.consume_key(Modifiers::SHIFT, Key::Tab)),
                )
            });
            let field = ui.add(
                egui::TextEdit::singleline(&mut finder.query)
                    .id(input)
                    .margin(vec2(10.0, 7.0))
                    .font(FontId::proportional(15.0))
                    .hint_text(RichText::new(t("输入文件名、路径或文本")).color(TEXT2()))
                    .desired_width(f32::INFINITY),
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
            ui.horizontal_wrapped(|ui| {
                for (key, label) in [(Results::All, t("全部")), (Results::Files, t("文件")), (Results::Text, t("文本"))] {
                    refocus |= ui.selectable_value(&mut filters.results, key, label).changed();
                }
                ui.separator();
                refocus |= ui.checkbox(&mut filters.open_only, t("仅已打开")).changed();
                if filters.results != Results::Files {
                    refocus |= ui.toggle_value(&mut filters.case, "Aa").on_hover_text(t("区分大小写")).changed();
                }
                if ui.selectable_label(finder.patterns, t("筛选")).clicked() {
                    finder.patterns = !finder.patterns;
                }
                if *filters != Filters::default() && ui.small_button(t("重置")).clicked() {
                    *filters = Filters::default();
                    refocus = true;
                }
            });
            if finder.patterns {
                for (name, pattern, hint) in [(t("包含"), &mut filters.include, "src/**, *.h"), (t("排除"), &mut filters.exclude, "build/, *.log")] {
                    ui.horizontal(|ui| {
                        ui.label(name);
                        let r = ui.add(egui::TextEdit::singleline(pattern).hint_text(hint).desired_width(f32::INFINITY));
                        changed |= r.changed();
                    });
                }
            } else if !filters.include.is_empty() || !filters.exclude.is_empty() {
                ui.add(
                    egui::Label::new(
                        RichText::new(format!("{}  {}    {}  {}", t("包含"), filters.include, t("排除"), filters.exclude))
                            .small()
                            .color(ACCENT()),
                    )
                    .truncate(),
                );
            }
            if refocus {
                field.request_focus();
            }
            if field.changed() || changed || refocus {
                finder.changed(now);
            }
            if let Some(due) = finder.due {
                if !indexing && !empty && now >= due {
                    finder.task = Some(self.finder_task(finder.query.clone(), finder.filters.clone(), ctx.clone()));
                    finder.due = None;
                } else if now < due {
                    ctx.request_repaint_after(Duration::from_secs_f64(due - now));
                }
            }
            finder.poll();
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
            let groups = if !finder.files.is_empty() && !finder.text.is_empty() { 2.0 } else { 1.0 };
            let height = ((screen.y - ui.cursor().top() - 122.0) / groups).clamp(22.0, 340.0 / groups);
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
                                format!("{loc}\n{}", hit.text)
                            };
                            label.wrap = egui::text::TextWrapping::truncate_at_width(ui.available_width() - 12.0);
                            let selected = finder.selected == idx;
                            let resp = ui.add(egui::SelectableLabel::new(selected, label)).on_hover_text(tooltip);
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
            draw(t("文本"), finder.text.len(), finder.files.len(), false);
            if count > 0 {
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
        if let Some(idx) = chosen {
            let (rel, hit) = match finder.files.get(idx) {
                Some(path) => (path, None),
                None => {
                    let h = &finder.text[idx - finder.files.len()];
                    (&h.path, Some(h.line as usize))
                }
            };
            let path = self.root.as_deref().unwrap_or(Path::new("")).join(rel);
            self.open_finder_result(&path, hit, &finder.query, finder.filters.case);
        } else if pick_folder {
            self.pick_folder();
        } else if modal.should_close() {
            self.finder_restore = finder.previous_focus;
            ctx.request_repaint();
        } else {
            self.finder = Some(finder);
        }
    }

    fn open_finder_result(&mut self, path: &Path, line: Option<usize>, query: &str, case: bool) {
        self.ts.focus = false;
        self.open_file(path, None);
        let Some(doc) = self.tabs.get_mut(self.active).filter(|d| d.path == path) else { return };
        if let Some(line) = line {
            let line = line.min(doc.buf.lines() - 1);
            let start = doc.buf.start(line);
            let pat = Pat {
                q: query.into(),
                case,
                ..Default::default()
            };
            let span = pat.compile().ok().and_then(|re| re.find(doc.buf.line(line)).map(|m| (start + m.start(), start + m.end())));
            doc.show_special = false;
            doc.goto = Some((line, span));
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
            view.open_finder_result(&path, Some(hits[0].line as usize), "gpio", false);
            let (1, Some((a, b))) = view.tabs[view.active].goto.unwrap() else {
                panic!("missing match selection")
            };
            assert_eq!(&view.tabs[view.active].buf.text[a..b], "GPIO");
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
            include: "*.c".into(),
            exclude: "build/".into(),
            open_only: true,
            ..Default::default()
        };
        assert_eq!(f.candidates(all, &open), [PathBuf::from("src/main.c")]);
        assert_eq!(f.candidates(open.clone(), &open), [PathBuf::from("src/main.c")]);
    }
}
