//! Shared history navigation. All three layouts point at the same immutable
//! commit IDs. Worker responses are fenced by repository and request generation.
use super::*;
use std::collections::HashMap;

#[derive(Serialize, Deserialize, Default, Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Layout {
    #[default]
    History,
    Panorama,
    Firmware,
}

pub(super) struct Prepared {
    pub has_more: bool,
    pub commits: Vec<Commit>,
    pub rows: Vec<GraphRow>,
    pub width: usize,
    decorated_head: Option<usize>,
    pub index: HashMap<String, usize>,
}

impl Prepared {
    // Probe one extra commit to avoid fetching an entire duplicate prefix when
    // the last page contains exactly PAGE commits. Do not draw the probe.
    pub fn page(mut commits: Vec<Commit>, limit: usize) -> Self {
        let has_more = commits.len() > limit;
        commits.truncate(limit);
        Self { has_more, ..Self::from(commits) }
    }
}

impl From<Vec<Commit>> for Prepared {
    fn from(commits: Vec<Commit>) -> Self {
        let rows = git::graph(&commits);
        let width = rows.iter().map(|r| r.width).max().unwrap_or(1);
        let index = commits.iter().enumerate().map(|(i, c)| (c.hash.clone(), i)).collect();
        let decorated_head = commits.iter().position(|c| c.refs.iter().any(|r| history_ui::is_head(r)));
        Self {
            commits,
            rows,
            width,
            index,
            decorated_head,
            has_more: false,
        }
    }
}

#[derive(Default)]
pub(super) struct State {
    pub has_more: bool,
    pub sidebar: bool,
    pub narrow: bool,
    pub lane_start: usize,
    pub external: Option<Commit>,
    pub index: HashMap<String, usize>,
    selection_gen: u64,
    pub revealing: bool,
    pub decorated_head: Option<usize>,
    pub evidence_filter: firmware::HistoryFilter,
    merge_gen: u64,
    preview: Option<MergePreview>,
    pub main_only: bool,
}

impl State {
    pub fn install(&mut self, index: HashMap<String, usize>, width: usize) {
        self.index = index;
        self.lane_start = self.lane_start.min(width.saturating_sub(1));
    }
    pub fn cancel_reveal(&mut self) {
        self.selection_gen += 1;
        self.revealing = false;
    }
    pub fn on_select(&mut self, hash: &str) {
        self.cancel_reveal();
        if self.external.as_ref().is_some_and(|c| c.hash != hash) {
            self.external = None;
        }
    }
    fn resize(&mut self, width: f32, compact: bool) {
        let cut = if compact { 1110. } else { 1040. };
        self.sidebar = width >= if self.sidebar { cut - 24. } else { cut };
        self.narrow = width < if self.narrow { 916. } else { 890. };
    }
}

pub(super) enum Reply {
    Patch(String, String, Result<String, String>),
    Reveal(u64, Result<Commit, String>),
    Merge(u64, Result<Merge, String>),
}

fn valid_hash(hash: &str) -> bool {
    matches!(hash.len(), 40 | 64) && hash.bytes().all(|b| b.is_ascii_hexdigit())
}

fn short(hash: &str) -> &str {
    hash.get(..8).unwrap_or(hash)
}

impl GitView {
    /// Swap the visible graph in constant time. A long history can own several
    /// hundred thousand short allocations. Reclaim those off the paint thread.
    pub(super) fn install_history(&mut self, c: Prepared) {
        self.panorama.refresh(&self.commits, &c.commits, &c.index);
        self.atlas.decorated_head = c.decorated_head;
        self.atlas.has_more = c.has_more;
        self.history_refs.head = match self.branches.iter().find(|b| b.head && !b.hash.is_empty()) {
            Some(b) => c.index.get(&b.hash).copied(),
            None => c.decorated_head,
        };
        let previous = (
            std::mem::replace(&mut self.commits, c.commits),
            std::mem::replace(&mut self.rows, c.rows),
            std::mem::take(&mut self.atlas.index),
        );
        self.graph_w = c.width;
        self.atlas.install(c.index, c.width);
        Self::retire_history(previous.0.len(), previous);
    }

    // Superseded refreshes and repo changes can also carry an entire graph.
    pub(super) fn retire_history<T: Send + 'static>(count: usize, previous: T) {
        if count >= 4096 {
            let _ = std::thread::Builder::new().name("qccom-history-drop".into()).spawn(move || drop(previous));
        }
    }

    pub(super) fn clear_history(&mut self) {
        self.install_history(Vec::new().into());
    }

    pub(super) fn commit_index(&self, hash: &str) -> Option<usize> {
        if self.atlas.index.len() == self.commits.len() {
            self.atlas.index.get(hash).copied().filter(|&i| self.commits.get(i).is_some_and(|c| c.hash == hash))
        } else {
            self.commits.iter().position(|c| c.hash == hash)
        }
    }

    pub(crate) fn selected_hash(&self) -> Option<&str> {
        match &self.sel {
            Sel::Commit(h) => Some(h),
            Sel::Compare(pair) if valid_hash(&pair.target) => Some(&pair.target),
            _ => None,
        }
    }

    /// Snapshot restoration must not change branches, overwrite files, or
    /// interpret a saved string as an arbitrary Git revision or option.
    pub(crate) fn reveal_commit(&mut self, hash: &str) {
        if !valid_hash(hash) || self.root.is_none() || self.svn.is_some() {
            self.toast(t("无法定位提交"), WARN());
            return;
        }
        if self.busy.is_some() || self.ops.checking || self.confirm.is_some() {
            self.toast(t("请等待当前 Git 操作结束"), WARN());
            return;
        }
        self.atlas.cancel_reveal();
        self.history_refs.follow = false;
        let token = self.atlas.selection_gen;
        if self.visible_commit(hash).is_some() {
            self.classic_detail(hash);
        } else {
            self.atlas.revealing = true;
            let h = hash.to_owned();
            self.spawn(move |r| {
                let commit = git::log(&r, Some(&h), 1, "").and_then(|mut items| items.pop().filter(|c| c.hash == h).ok_or_else(|| t("无法定位提交")));
                Msg::Atlas(Reply::Reveal(token, commit))
            });
        }
    }

    pub(super) fn classic_detail(&mut self, hash: &str) {
        if self.visible_commit(hash).is_none() {
            self.reveal_commit(hash);
            return;
        }
        self.s.layout = Layout::History;
        self.show_narrow_commit = true;
        self.history_click = None;
        self.diff = None;
        self.file_sel = None;
        self.select_commit(hash);
        self.scroll_to_sel = true;
    }

    pub(super) fn atlas_reply(&mut self, reply: Reply) {
        match reply {
            Reply::Patch(hash, path, text) => self.panorama.receive(hash, path, text),
            Reply::Reveal(g, result) if g == self.atlas.selection_gen && self.atlas.revealing => {
                self.atlas.revealing = false;
                match result {
                    Ok(c) => {
                        let h = c.hash.clone();
                        self.atlas.external = Some(c);
                        self.classic_detail(&h);
                    }
                    Err(e) => self.toast(e, WARN()),
                }
            }
            Reply::Merge(g, result) if g == self.atlas.merge_gen => {
                if let Some(preview) = &mut self.atlas.preview {
                    preview.result = Some(result);
                }
            }
            _ => {}
        }
    }

    pub(super) fn review_selected(&mut self) {
        let Some(c) = self.selected_hash().and_then(|h| self.visible_commit(h)) else { return };
        let mut note = format!("Git {}\n{}\n", c.hash, c.subject);
        if let Some(detail) = &self.info {
            for f in detail.info.files.iter().take(40) {
                note.push_str(&format!(
                    "{} {}  +{} -{}\n",
                    f.status,
                    f.path,
                    f.adds.map_or("?".into(), |n| n.to_string()),
                    f.dels.map_or("?".into(), |n| n.to_string())
                ));
            }
        }
        if let Some(d) = self.diff.as_ref().filter(|d| !d.loading && d.work.is_none() && d.err.is_none()) {
            note.push_str(&d.raw.chars().take(6000).collect::<String>());
        } else if let Some(patch) = self.panorama.snippet(&c.hash) {
            note.push_str(patch);
        }
        self.events.push(GitEvt::ReleaseReview(note.chars().take(9000).collect()));
    }

    pub(super) fn change_layout(&mut self, mode: Layout) {
        self.atlas.cancel_reveal();
        let current = self.s.layout;
        self.s.layout = mode;
        self.show_narrow_commit = false;
        self.history_click = None;
        self.diff = None;
        self.file_sel = None;
        if mode == Layout::Firmware {
            match &self.sel {
                Sel::Compare(pair) if valid_hash(&pair.target) => self.firmware.pair(pair.base.clone(), pair.target.clone()),
                Sel::Commit(hash) if valid_hash(hash) => {
                    if let Some(anchor) = self.compare_anchor.as_ref().filter(|a| valid_hash(a) && *a != hash) {
                        self.firmware.pair(anchor.clone(), hash.clone());
                    }
                }
                _ => {}
            }
        }
        if matches!(self.sel, Sel::Compare(_)) {
            self.finish_comparison();
        } else if matches!(self.sel, Sel::Work | Sel::Sizes) {
            if let Some(c) = self.commits.first() {
                self.select_commit(&c.hash.clone());
            } else {
                self.sel = Sel::None;
            }
        }
        if current != mode {
            self.scroll_to_sel = true;
        }
    }

    pub(super) fn track_main(&self) -> bool {
        self.atlas.main_only && self.history_refs.head.and_then(|i| self.rows.get(i)).is_some_and(|r| r.first_parent)
    }

    fn main_toggle(&mut self, ui: &mut Ui) {
        let available = self.history_refs.head.and_then(|i| self.rows.get(i)).is_some_and(|r| r.first_parent);
        ui.add_enabled_ui(available, |ui| {
            if ui.selectable_label(self.track_main(), t("追踪主线")).on_hover_text(t("突出显示 HEAD 的第一父提交路径")).clicked() {
                self.atlas.main_only = !self.atlas.main_only;
            }
        });
    }

    pub(super) fn history_search(&mut self, ui: &mut Ui, width: f32) {
        let mut changed = false;
        let hint = t("提交说明、author: 或 path:");
        ui.allocate_ui_with_layout(vec2(width, 28.), egui::Layout::left_to_right(egui::Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 4.;
            ui.spacing_mut().button_padding = vec2(5., 4.);
            let narrow = width < 148.;
            let id = ui.make_persistent_id("git-combined-filter");
            let title = if narrow { "⋯".to_owned() } else { t("筛选") };
            let filter = git::HistoryFilter::parse(&self.query);
            let active = self.atlas.evidence_filter.active() || !filter.author.is_empty() || !filter.path.is_empty() || !filter.since.is_empty() || !filter.until.is_empty();
            let menu = ui.menu_button(RichText::new(title).color(if active { ACCENT() } else { TEXT2() }), |ui| {
                ui.set_width((ui.ctx().screen_rect().width() - 44.).clamp(203., 310.));
                let mut draft = ui.data(|d| d.get_temp::<git::HistoryFilter>(id)).unwrap_or(filter);
                ui.strong(t("组合筛选"));
                ui.weak(t("所有条件同时生效。日期按本地提交时间，含首尾两天。"));
                for (label, hint, field) in [
                    (t("提交说明"), "msg:", &mut draft.message),
                    (t("作者"), "author:", &mut draft.author),
                    (t("路径"), "path:", &mut draft.path),
                    (t("开始日期"), "since: YYYY-MM-DD", &mut draft.since),
                    (t("结束日期"), "until: YYYY-MM-DD", &mut draft.until),
                ] {
                    ui.horizontal(|ui| {
                        ui.add_sized(vec2(78., 24.), egui::Label::new(label).truncate());
                        ui.add(egui::TextEdit::singleline(field).desired_width(ui.available_width()).hint_text(hint));
                    });
                }
                self.atlas.evidence_filter.controls(ui);
                let err = draft.dates().err();
                if let Some(e) = &err {
                    ui.colored_label(WARN(), e);
                }
                ui.horizontal_wrapped(|ui| {
                    if ui.add_enabled(err.is_none(), egui::Button::new(t("应用"))).clicked() {
                        self.query = draft.query();
                        changed = true;
                        ui.close_menu();
                    }
                    if ui.button(t("清空")).clicked() {
                        self.query.clear();
                        self.atlas.evidence_filter = Default::default();
                        changed = true;
                        ui.close_menu();
                    }
                });
                ui.data_mut(|d| d.insert_temp(id, draft));
            });
            if menu.inner.is_none() {
                ui.data_mut(|d| d.remove::<git::HistoryFilter>(id));
            }
            menu.response.on_hover_text(t("组合筛选"));
            changed |= search_box(ui, &mut self.query, &hint, ui.available_width().max(39.));
        });
        if changed {
            self.query_at = Some(Instant::now());
        }
    }

    pub(super) fn atlas_toolbar(&mut self, ui: &mut Ui, compact: bool) {
        let width = ui.available_width();
        self.atlas.resize(width, compact);
        let wide = width > 670.;
        let minimal = width < 385.;
        let mut action = None;
        let bar = egui::Frame::new().fill(BG1()).inner_margin(egui::Margin::symmetric(8, 5)).show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = if wide { 6. } else { 3. };
                ui.spacing_mut().button_padding = vec2(if wide { 8. } else { 5. }, 5.);
                if !minimal {
                    self.compact_branch_picker(ui);
                    if width > 935. {
                        let current = self.head_name();
                        let w = (width * 0.15).min(200.);
                        let (r, hover) = ui.allocate_exact_size(vec2(w, 28.), Sense::hover());
                        draw_icon(ui.painter(), Rect::from_center_size(r.left_center() + vec2(12., 0.), vec2(15., 15.)), Icon::Branch, ACCENT());
                        draw_ref_name(
                            ui.painter(),
                            Rect::from_min_max(r.min + vec2(26., 0.), r.max),
                            if current.is_empty() { "HEAD" } else { &current },
                            FontId::new(12.5, mono_bold()),
                            TEXT(),
                        );
                        hover.on_hover_text(current);
                    }
                    ui.add_space(if wide { 9. } else { 2. });
                }
                let choices = [
                    (Layout::History, Icon::History, t("经典历史"), t("历史")),
                    (Layout::Panorama, Icon::Relations, t("分支全景"), t("全景")),
                    (Layout::Firmware, Icon::Chart, t("固件发布"), t("发布")),
                ];
                egui::Frame::new().fill(BG0()).stroke(st(1., LINE())).corner_radius(9.).inner_margin(3.).show(ui, |ui| {
                    ui.spacing_mut().item_spacing.x = 2.;
                    for (key, icon, long, short) in choices {
                        let selected = key == self.s.layout;
                        let w = if wide {
                            104.
                        } else if minimal {
                            40.
                        } else {
                            53.
                        };
                        let (r, resp) = ui.allocate_exact_size(vec2(w, 29.), Sense::click());
                        let p = ui.painter_at(r);
                        let color = if selected {
                            ACCENT()
                        } else if resp.hovered() {
                            TEXT()
                        } else {
                            TEXT2()
                        };
                        if selected {
                            p.rect(r, 6., color.gamma_multiply(0.14), st(1., color.gamma_multiply(0.39)), egui::StrokeKind::Inside);
                            p.hline(r.left() + 6. ..=r.right() - 6., r.top() + 1., st(1., tint(26)));
                        } else if resp.hovered() {
                            p.rect_filled(r, 6., BG2());
                        }
                        if resp.has_focus() {
                            focus_ring(ui, r, 6., color);
                        }
                        if wide {
                            draw_icon(&p, Rect::from_center_size(r.left_center() + vec2(17., 0.), vec2(15., 15.)), icon, color);
                        }
                        let text = if wide { &long } else { &short };
                        let font = FontId::proportional(if minimal { 11. } else { 12.5 });
                        let inset = if wide {
                            31.
                        } else {
                            ((w - p.layout_no_wrap(text.clone(), font.clone(), color).size().x) * 0.5).max(1.)
                        };
                        draw_ref_name(&p, Rect::from_min_max(r.min + vec2(inset, 0.), r.max), text, font, color);
                        if resp.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(long).clicked() {
                            action = Some(key);
                        }
                    }
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.menu_button("⋯", |ui| {
                        ui.set_width(270.);
                        ui.set_max_height((ui.ctx().screen_rect().height() - 70.).clamp(140., 440.));
                        if minimal {
                            self.compact_branch_picker(ui);
                        }
                        if self.s.layout != Layout::Firmware && matches!(self.sel, Sel::Commit(_)) {
                            ui.horizontal_wrapped(|ui| {
                                self.main_toggle(ui);
                                if ui.button(RichText::new(t("AI 评审")).color(VIOLET())).clicked() {
                                    self.review_selected();
                                    ui.close_menu();
                                }
                                if self.s.layout == Layout::Panorama
                                    && self.atlas.has_more
                                    && self.commits.len() >= self.limit
                                    && ui.add_enabled(!self.loading_log, egui::Button::new(t("加载更多"))).clicked()
                                {
                                    self.limit += PAGE;
                                    self.load_log();
                                    ui.close_menu();
                                }
                            });
                        }
                        let showing_detail = self.diff.is_some() || !matches!(self.sel, Sel::None | Sel::Commit(_));
                        if (self.s.layout == Layout::History || showing_detail) && self.atlas.sidebar {
                            let hb = self.branches.iter().find(|b| b.head).cloned();
                            self.more_items(ui, self.busy.is_some(), hb.as_ref());
                        } else {
                            self.side_panel(ui);
                        }
                    })
                    .response
                    .on_hover_text(t("更多 Git 操作"));
                    if ui.available_width() >= 34. && icon_button(ui, Icon::Toolbox, tr("Git 工具"), self.inspector.is_some()).clicked() {
                        self.open_tool(Tool::Home, None);
                    }
                    if ui.available_width() >= 34. && icon_button(ui, Icon::Refresh, &t("刷新"), false).clicked() {
                        self.refresh();
                    }
                    if ui.available_width() >= 90. && self.s.layout != Layout::Firmware && matches!(self.sel, Sel::Commit(_)) && ui.button(RichText::new(t("AI 评审")).color(VIOLET())).clicked() {
                        self.review_selected();
                    }
                    if ui.available_width() >= 98. && matches!(self.sel, Sel::Commit(_)) && self.s.layout != Layout::Firmware {
                        self.main_toggle(ui);
                    }
                });
            });
        });
        ui.painter().hline(bar.response.rect.x_range(), bar.response.rect.bottom(), st(1., LINE()));
        if let Some(mode) = action {
            self.change_layout(mode);
        }
    }
}

struct MergePreview {
    target: String,
    result: Option<Result<Merge, String>>,
}

pub(super) struct Merge {
    head: String,
    base: String,
    overlap: Vec<String>,
    added: usize,
}

impl Merge {
    // Conservative, read-only preflight. Do not invoke merge drivers, create
    // Git objects, or assume identical path names imply a conflict.
    fn inspect(root: &Path, target: &str) -> Result<Self, String> {
        if !valid_hash(target) {
            return Err(t("无法定位提交"));
        }
        let head = git::git(root, &["rev-parse", "--verify", "HEAD^{commit}"])?.trim().to_owned();
        let base = git::git(root, &["merge-base", &head, target])?.trim().to_owned();
        if !valid_hash(&base) || !valid_hash(&head) {
            return Err(t("无法定位提交"));
        }
        let changed = |tip: &str| -> Result<std::collections::BTreeSet<String>, String> {
            let raw = git::git(root, &["diff", "--name-only", "--no-renames", "--no-ext-diff", "--no-textconv", "-z", &base, tip, "--"])?;
            Ok(raw.split_terminator('\0').map(str::to_owned).collect())
        };
        let (local, theirs) = (changed(&head)?, changed(target)?);
        let overlap = theirs.intersection(&local).cloned().collect();
        Ok(Self {
            head,
            base,
            overlap,
            added: theirs.len(),
        })
    }
}

impl GitView {
    pub(super) fn start_merge_preview(&mut self, target: String) {
        self.atlas.merge_gen += 1;
        let generation = self.atlas.merge_gen;
        self.atlas.preview = Some(MergePreview { target: target.clone(), result: None });
        self.spawn(move |root| Msg::Atlas(Reply::Merge(generation, Merge::inspect(&root, &target))));
    }

    pub(super) fn merge_preview_ui(&mut self, ctx: &egui::Context) -> bool {
        let Some(preview) = &self.atlas.preview else {
            return false;
        };
        let mut open = true;
        let mut compare = None;
        egui::Window::new(t("合并预览"))
            .id(egui::Id::new("git-merge-preview"))
            .collapsible(false)
            .resizable(false)
            .open(&mut open)
            .show(ctx, |ui| {
                ui.set_width((ui.ctx().screen_rect().width() - 52.).clamp(220., 490.));
                match &preview.result {
                    None => {
                        ui.spinner();
                    }
                    Some(Err(e)) => {
                        ui.colored_label(ERR(), e);
                    }
                    Some(Ok(m)) => {
                        ui.strong(format!("{}  →  HEAD  {}", short(&preview.target), short(&m.head)));
                        ui.label(format!("{} {}  ·  {} {}", t("共同祖先"), short(&m.base), m.added, t("个文件")));
                        let (tone, note) = if preview.target == m.base {
                            (OK(), t("当前分支已包含此提交"))
                        } else if m.head == m.base {
                            (OK(), t("可以快进合并"))
                        } else if m.overlap.is_empty() {
                            (TEXT2(), t("未发现两边同时修改的路径"))
                        } else {
                            (WARN(), tf("双方均修改了 {} 个路径", &[&m.overlap.len()]))
                        };
                        ui.colored_label(tone, note);
                        if !m.overlap.is_empty() {
                            egui::ScrollArea::vertical().max_height(220.).show_rows(ui, 20., m.overlap.len(), |ui, range| {
                                for path in &m.overlap[range] {
                                    ui.add(egui::Label::new(RichText::new(path).monospace()).truncate()).on_hover_text(path);
                                }
                            });
                        }
                        ui.weak(t("只对比两个已提交版本的路径，不执行合并。重叠仅提示风险，实际冲突还取决于内容。"));
                        if ui.button(t("文件差异")).clicked() {
                            compare = Some((m.head.clone(), preview.target.clone()));
                        }
                    }
                }
            });
        if !open || compare.is_some() || ctx.input(|i| i.key_pressed(Key::Escape)) {
            self.atlas.preview = None;
        }
        if let Some((a, b)) = compare {
            self.start_comparison(a, b);
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn page_probe_never_materializes_an_invisible_parent() {
        let commits = vec![
            Commit {
                hash: "a".into(),
                parents: vec!["b".into()],
                ..Default::default()
            },
            Commit {
                hash: "b".into(),
                ..Default::default()
            },
        ];
        let first = Prepared::page(commits.clone(), 1);
        assert!(first.has_more);
        assert_eq!(first.rows[0].missing, 1);
        assert!(!first.index.contains_key("b"));
        let last = Prepared::page(commits, 2);
        assert!(!last.has_more);
        assert_eq!(last.rows[0].missing, 0);
    }

    #[test]
    fn merge_preflight_keeps_worktree_index_and_head_unchanged() {
        let temp = tempfile::tempdir().unwrap();
        let r = temp.path();
        let run = |args: &[&str]| git::git(r, args).unwrap();
        run(&["init", "-q", "-b", "main"]);
        run(&["config", "user.name", "Tester"]);
        run(&["config", "user.email", "test@example.invalid"]);
        let file = r.join("driver.c");
        let save = |text: &str| {
            std::fs::write(&file, text).unwrap();
            run(&["add", "driver.c"]);
            run(&["commit", "-qm", text]);
        };
        save("base");
        run(&["checkout", "-qb", "serial"]);
        save("serial");
        let target = run(&["rev-parse", "HEAD"]);
        run(&["checkout", "-q", "main"]);
        assert_eq!(Merge::inspect(r, target.trim()).unwrap().base, run(&["rev-parse", "HEAD"]).trim());
        save("main");
        std::fs::write(&file, "staged").unwrap();
        run(&["add", "driver.c"]);
        std::fs::write(&file, "draft").unwrap();
        let snapshot = || (run(&["rev-parse", "HEAD"]), run(&["diff", "--cached"]), run(&["diff"]));
        let before = snapshot();
        let preview = Merge::inspect(r, target.trim()).unwrap();
        assert_eq!(preview.overlap, vec!["driver.c"]);
        assert_eq!(snapshot(), before);
        assert!(Merge::inspect(r, "--all").is_err());
    }

    #[test]
    fn layout_switches_preserve_selection_query_and_pending_comparison() {
        let mut git = GitView::new(serde_json::from_str(r#"{"root":"old"}"#).unwrap(), egui::Context::default());
        assert_eq!(git.s.layout, Layout::History);
        git.sel = Sel::Commit("target".into());
        git.query = "author:Tester".into();
        git.compare_anchor = Some("base".into());
        for layout in [Layout::Panorama, Layout::Firmware, Layout::History] {
            git.change_layout(layout);
            assert_eq!(git.selected_hash(), Some("target"));
            assert_eq!(git.compare_anchor.as_deref(), Some("base"));
            assert_eq!(git.query, "author:Tester");
            assert!(git.history_click.is_none() && git.confirm.is_none());
        }
    }

    #[test]
    fn snapshot_restore_survives_initial_history_and_yields_to_user_navigation() {
        let mut git = GitView::new(GitSettings::default(), egui::Context::default());
        git.atlas.revealing = true;
        let h = "a".repeat(40);
        let log = vec![Commit {
            hash: "b".repeat(40),
            ..Default::default()
        }];
        git.tx.send((git.repo_gen, Msg::Log(git.log_gen, Ok(log.into()), None))).unwrap();
        git.poll();
        assert_eq!(git.selected_hash(), None);
        git.atlas_reply(Reply::Reveal(
            0,
            Ok(Commit {
                hash: h.clone(),
                ..Default::default()
            }),
        ));
        assert_eq!(git.selected_hash(), Some(h.as_str()));
        assert!(git.show_narrow_commit);
        assert!(git.visible_commit(&h).is_some());
        let token = git.atlas.selection_gen;
        git.atlas.revealing = true;
        git.show_work();
        git.atlas_reply(Reply::Reveal(
            token,
            Ok(Commit {
                hash: h.clone(),
                ..Default::default()
            }),
        ));
        assert!(matches!(git.sel, Sel::Work));
        assert!(git.confirm.is_none() && git.history_click.is_none());
    }

    #[test]
    fn half_screen_toolbar_has_three_clickable_modes_and_a_branch_picker() {
        let ctx = egui::Context::default();
        crate::theme::load_fonts(&ctx);
        let mut git = GitView::new(GitSettings::default(), ctx.clone());
        git.sel = Sel::Commit("selected".into());
        git.compare_anchor = Some("base".into());
        let mut frame = |events| {
            let input = egui::RawInput {
                events,
                screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(480., 434.))),
                ..Default::default()
            };
            let result = ctx.run(input, |ctx| {
                egui::CentralPanel::default().frame(egui::Frame::NONE).show(ctx, |ui| {
                    git.atlas_toolbar(ui, true);
                    assert!(ui.min_rect().width() <= 482.);
                });
            });
            let labels = result
                .shapes
                .into_iter()
                .filter_map(|shape| {
                    let egui::Shape::Text(text) = shape.shape else { return None };
                    let center = text.visual_bounding_rect().center();
                    shape.clip_rect.contains(center).then(|| (text.galley.text().to_owned(), center))
                })
                .collect::<HashMap<_, _>>();
            (git.s.layout, labels)
        };
        for (mode, title) in [(Layout::Panorama, t("全景")), (Layout::Firmware, t("发布")), (Layout::History, t("历史"))] {
            let (_, labels) = frame(vec![]);
            assert!(labels.contains_key(&t("切换分支")), "{labels:?}");
            assert!(labels.contains_key("⋯"), "{labels:?}");
            let pos = *labels.get(&title).unwrap_or_else(|| panic!("{title} hidden: {labels:?}"));
            frame(vec![egui::Event::PointerMoved(pos)]);
            for pressed in [true, false] {
                frame(vec![egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: egui::Modifiers::NONE,
                }]);
            }
            assert_eq!(frame(vec![]).0, mode);
        }
        assert_eq!(git.selected_hash(), Some("selected"));
        assert_eq!(git.compare_anchor.as_deref(), Some("base"));
        assert!(git.confirm.is_none() && git.history_click.is_none());
    }

    #[test]
    fn resize_hysteresis_avoids_oscillation_and_does_not_mask_compact_actions() {
        let mut st = State::default();
        st.resize(480., false);
        assert!(st.narrow && !st.sidebar);
        st.resize(902., false);
        assert!(st.narrow);
        st.resize(928., false);
        assert!(!st.narrow);
        st.resize(902., false);
        assert!(!st.narrow);
        st.resize(1140., true);
        assert!(st.sidebar);
        st.resize(1096., true);
        assert!(st.sidebar);
        st.resize(1010., true);
        assert!(!st.sidebar);
    }
}
