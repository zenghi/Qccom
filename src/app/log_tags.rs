//! Shared log filter definitions with per-session selection and live counters.
//! Only completed RX lines contribute to counters, including logs read from disk.
use super::*;
use logx::Matcher;

const LIMIT: usize = u16::BITS as usize;
const LEVELS: [(Level, &str); 5] = [(Level::Error, "ERR"), (Level::Warn, "WRN"), (Level::Info, "INF"), (Level::Debug, "DBG"), (Level::Trace, "TRC")];

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
enum Source {
    All,
    Severity(Level),
    Keyword,
    Regex,
}

impl Source {
    fn label(self) -> &'static str {
        match self {
            Self::All => t("全部"),
            Self::Severity(level) => LEVELS.iter().find(|entry| entry.0 == level).map_or("—", |entry| entry.1),
            Self::Keyword => t("关键字"),
            Self::Regex => t("正则表达式"),
        }
    }
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
struct Tag {
    label: String,
    source: Source,
    pattern: String,
    exact: bool,
    hidden: bool,
    rgb: Option<[u8; 3]>,
}

impl Tag {
    fn new(source: Source) -> Self {
        Self {
            label: String::new(),
            source,
            pattern: String::new(),
            exact: false,
            hidden: false,
            rgb: None,
        }
    }
    fn name(&self) -> &str {
        if self.label.trim().is_empty() {
            self.source.label()
        } else {
            self.label.trim()
        }
    }
    fn color(&self) -> Color32 {
        if let Some([r, g, b]) = self.rgb {
            return logx::readable_highlight(Color32::from_rgb(r, g, b), BG0());
        }
        match self.source {
            Source::All => TEXT2(),
            Source::Severity(l) => level_color(l).unwrap_or_else(TEXT2),
            Source::Keyword => ACCENT(),
            Source::Regex => VIOLET(),
        }
    }
    fn compile(&self) -> Result<Option<Matcher>, String> {
        if !matches!(self.source, Source::Keyword | Source::Regex) {
            return Ok(None);
        }
        if self.pattern.trim().is_empty() {
            return Err(t("请输入匹配内容").into());
        }
        Matcher::new(&self.pattern, self.source == Source::Regex).map(Some).map_err(|_| t("正则有误").into())
    }
    fn tip(&self) -> String {
        match self.source {
            Source::All => t("显示全部").to_owned(),
            Source::Severity(_) if !self.exact => tf("只看 {} 及更严重的级别", &[&self.source.label()]),
            Source::Severity(_) => format!("{} · {}", self.source.label(), t("仅此级别")),
            _ => format!("{} · {}", self.source.label(), self.pattern),
        }
    }
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(default)]
pub(super) struct Config {
    items: Vec<Tag>,
    counts: bool,
    classic: bool,
}

impl Default for Config {
    fn default() -> Self {
        let mut items = vec![Tag::new(Source::All)];
        items.extend(LEVELS[..4].iter().map(|&(level, _)| Tag::new(Source::Severity(level))));
        Self { items, counts: true, classic: false }
    }
}

// The default severity buttons use LogBuf's existing counters. For user
// patterns retain only one bit mask per finished line so trimming the buffer
// never has to match the evicted text again.
#[derive(Default)]
pub(super) struct TagState {
    pub(super) selected: usize,
    first: u64,
    masks: VecDeque<u16>,
    counts: [u64; LIMIT],
}

impl TagState {
    pub(super) fn invalidate(&mut self) {
        self.masks.clear();
        self.counts.fill(0);
    }

    fn update(&mut self, buf: &LogBuf, patterns: &[(usize, Matcher)]) -> bool {
        if self.first > buf.dropped || self.first + self.masks.len() as u64 <= buf.dropped {
            self.invalidate();
            self.first = buf.dropped;
        }
        while self.first < buf.dropped {
            let mask = self.masks.pop_front().unwrap();
            for &(i, _) in patterns {
                if mask & (1 << i) != 0 {
                    self.counts[i] -= 1;
                }
            }
            self.first += 1;
        }
        let end = buf.completed_end();
        let next = self.first + self.masks.len() as u64;
        if next >= end {
            return true;
        }
        let started = Instant::now();
        for id in next..end {
            let line = &buf.lines[(id - buf.dropped) as usize];
            let mut mask = 0u16;
            if line.dir == Dir::Rx {
                for (i, matcher) in patterns {
                    if matcher.is_match(&line.plain) {
                        mask |= 1 << i;
                        self.counts[*i] += 1;
                    }
                }
            }
            self.masks.push_back(mask);
            if id % 256 == 255 && started.elapsed() >= Duration::from_millis(3) {
                return false;
            }
        }
        true
    }
}

pub(super) struct Editor {
    config: Config,
    origins: Vec<Option<usize>>,
    validated: Vec<Tag>,
    validation_error: Option<(usize, String)>,
    index: usize,
    viewport: egui::ViewportId,
}

impl Editor {
    fn new(config: Config, index: usize, viewport: egui::ViewportId) -> Self {
        let origins = (0..config.items.len()).map(Some).collect();
        Self {
            config,
            origins,
            index,
            viewport,
            validated: Vec::new(),
            validation_error: None,
        }
    }
    fn reorder(&mut self, to: usize) {
        self.origins.swap(self.index, to);
        self.config.items.swap(self.index, to);
        self.index = to;
    }
    fn remove(&mut self) {
        self.config.items.remove(self.index);
        self.origins.remove(self.index);
        self.index = self.index.min(self.origins.len() - 1);
    }
    fn remap(&self, selected: usize) -> usize {
        self.origins.iter().enumerate().position(|(i, old)| *old == Some(selected) && !self.config.items[i].hidden).unwrap_or(0)
    }
    fn error(&mut self) -> Option<(usize, String)> {
        if self.validated != self.config.items {
            self.validation_error = self.validate();
            self.validated.clone_from(&self.config.items);
        }
        self.validation_error.clone()
    }

    fn validate(&self) -> Option<(usize, String)> {
        for (i, tag) in self.config.items.iter().enumerate() {
            if let Err(reason) = tag.compile() {
                return Some((i, reason));
            }
            if self.config.items[..i].iter().any(|other| tag.name().eq_ignore_ascii_case(other.name())) {
                return Some((i, t("标签名称重复").into()));
            }
        }
        None
    }
}

impl App {
    pub(super) fn init_log_tags(&mut self) {
        let items = &mut self.s.log_tags.items;
        items.truncate(LIMIT);
        items.retain(|tag| tag.source != Source::Severity(Level::None) && tag.compile().is_ok());
        if items.first().is_none_or(|t| t.source != Source::All) || items.iter().skip(1).any(|t| t.source == Source::All) {
            self.s.log_tags = Config::default();
        }
        self.s.log_tags.items[0].hidden = false;
        // A previous release stored a single global minimum. Migrate its
        // current serial session only. New sessions always start unfiltered.
        if self.s.min_level != Level::None {
            self.tag_state.selected = self
                .s
                .log_tags
                .items
                .iter()
                .position(|tag| !tag.hidden && tag.source == Source::Severity(self.s.min_level))
                .unwrap_or(0);
            self.s.min_level = Level::None;
        }
        self.tag_patterns = self
            .s
            .log_tags
            .items
            .iter()
            .enumerate()
            .filter(|(_, tag)| !tag.hidden)
            .filter_map(|(i, tag)| tag.compile().ok().flatten().map(|matcher| (i, matcher)))
            .collect();
    }

    pub(super) fn update_tag_counts(&mut self) {
        if !self.tag_patterns.is_empty() && self.s.log_tags.counts && !self.tag_state.update(&self.buf, &self.tag_patterns) {
            self.ctx.request_repaint();
        }
    }

    pub(super) fn passes_tag(&self, l: &Line) -> bool {
        let i = self.tag_state.selected;
        if i == 0 || l.dir != Dir::Rx {
            return true;
        }
        let tag = &self.s.log_tags.items[i];
        match tag.source {
            Source::All => true,
            Source::Severity(level) => l.level == level || (!tag.exact && l.level > level),
            _ => self.tag_patterns.iter().any(|(idx, m)| *idx == i && m.is_match(&l.plain)),
        }
    }

    fn select_log_tag(&mut self, index: usize) {
        self.tag_state.selected = if self.tag_state.selected == index { 0 } else { index };
        self.view_dirty = true;
        self.ov.2.clear();
        self.search_hit = None;
        self.update_view();
        self.ctx.request_repaint();
    }

    fn save_log_tags(&mut self, editor: Editor) {
        let reset = |state: &mut TagState| {
            *state = TagState {
                selected: editor.remap(state.selected),
                ..Default::default()
            };
        };
        reset(&mut self.tag_state);
        for session in self.sessions.iter_mut().flatten() {
            reset(&mut session.tag_state);
        }
        self.s.log_tags = editor.config;
        self.init_log_tags();
        self.invalidate_log_views();
        self.repaint_log_windows(&self.ctx);
    }

    pub(super) fn edit_log_tags(&mut self, ctx: &egui::Context, index: usize) {
        self.tag_editor = Some(Editor::new(self.s.log_tags.clone(), index, ctx.viewport_id()));
        ctx.memory_mut(|m| m.close_popup());
        ctx.request_repaint();
    }

    fn tag_count(&self, i: usize) -> String {
        if !self.s.log_tags.counts {
            return String::new();
        }
        match self.s.log_tags.items[i].source {
            Source::All => compact(self.buf.counts.iter().sum()),
            // As before, the badge is the number at this particular level.
            Source::Severity(l) => compact(self.buf.counts[l as usize]),
            _ if self.tag_state.first + (self.tag_state.masks.len() as u64) < self.buf.completed_end() => "…".into(),
            _ => compact(self.tag_state.counts[i]),
        }
    }

    fn tag_button(&mut self, ui: &mut egui::Ui, i: usize, max_width: f32) -> egui::Response {
        let tag = &self.s.log_tags.items[i];
        let on = self.tag_state.selected == i;
        let resp = level_pill(ui, tag.name(), &self.tag_count(i), tag.color(), on, max_width).on_hover_text(format!("{} · {}\n{}", tag.name(), tag.tip(), t("右键编辑")));
        if resp.secondary_clicked() {
            self.edit_log_tags(ui.ctx(), i);
        }
        resp
    }

    pub(super) fn tag_menu(&mut self, ui: &mut egui::Ui) {
        ui.set_min_width(160.);
        egui::ScrollArea::vertical().max_height((ui.ctx().screen_rect().height() - 110.).clamp(90., 360.)).show(ui, |ui| {
            for i in 0..self.s.log_tags.items.len() {
                if !self.s.log_tags.items[i].hidden && self.tag_button(ui, i, 220.).clicked() {
                    self.select_log_tag(i);
                    ui.memory_mut(|m| m.close_popup());
                }
            }
        });
        ui.separator();
        if ui.button(t("自定义日志标签")).clicked() {
            self.edit_log_tags(ui.ctx(), self.tag_state.selected);
        }
    }

    pub(super) fn tag_width(&self, ui: &egui::Ui, i: usize) -> f32 {
        pill_width(ui, self.s.log_tags.items[i].name(), &self.tag_count(i)) + 4.
    }

    pub(super) fn tag_strip_width(&self, ui: &egui::Ui) -> f32 {
        let visible = self.s.log_tags.items.iter().enumerate().filter(|(_, tag)| !tag.hidden);
        32. + visible.map(|(i, _)| self.tag_width(ui, i)).sum::<f32>()
    }

    pub(super) fn tag_strip(&mut self, ui: &mut egui::Ui) {
        ui.spacing_mut().item_spacing.x = 4.;
        let available = ui.available_width();
        let active = self.tag_state.selected;
        let overflow = self.tag_strip_width(ui) > available;
        let remaining = available - 36. - self.tag_width(ui, active);
        let compact = overflow && remaining < 68.;
        let mut menu_anchor = None;
        if !compact {
            let mut room = remaining;
            let mut picked = None;
            for i in 0..self.s.log_tags.items.len() {
                if self.s.log_tags.items[i].hidden {
                    continue;
                }
                if overflow && i != active {
                    let width = self.tag_width(ui, i);
                    if width > room {
                        continue;
                    }
                    room -= width;
                }
                if self.tag_button(ui, i, 200.).clicked() {
                    picked = Some(i);
                }
            }
            if let Some(i) = picked {
                self.select_log_tag(i);
            }
            if overflow {
                menu_anchor = Some(icon_button(ui, Icon::More, t("按级别筛选"), false));
            } else if icon_button(ui, Icon::Edit, t("自定义日志标签"), false).clicked() {
                self.edit_log_tags(ui.ctx(), active);
            }
        } else if available >= 68. {
            let r = self.tag_button(ui, active, available - 15.);
            let (cr, arrow) = ui.allocate_exact_size(vec2(10., 26.), Sense::click());
            let c = cr.center();
            ui.painter().add(Shape::line(vec![c + vec2(-3., -1.5), c + vec2(0., 1.5), c + vec2(3., -1.5)], st(1.3, TEXT3())));
            menu_anchor = Some(r.union(arrow));
        } else {
            menu_anchor = Some(icon_button(ui, Icon::Filter, t("按级别筛选"), active != 0));
        }
        if let Some(anchor) = menu_anchor {
            let pop = ui.make_persistent_id("log-tag-popup");
            if anchor.clicked() {
                ui.memory_mut(|m| m.toggle_popup(pop));
            }
            egui::popup::popup_below_widget(ui, pop, &anchor, egui::PopupCloseBehavior::CloseOnClickOutside, |ui| self.tag_menu(ui));
        }
    }

    pub(super) fn classic_tags_visible(&self) -> bool {
        self.s.log_tags.classic || self.tag_state.selected != 0
    }

    pub(super) fn log_tag_window(&mut self, ctx: &egui::Context) {
        let Some(mut editor) = self.tag_editor.take() else { return };
        if editor.viewport != ctx.viewport_id() && self.work.detached {
            self.tag_editor = Some(editor);
            return;
        }
        let mut apply = false;
        let mut cancel = false;
        let dialog = egui::Modal::new(egui::Id::new("log-tag-editor")).show(ctx, |ui| {
            ui.set_width((ctx.screen_rect().width() - 54.).clamp(220., 510.));
            ui.spacing_mut().item_spacing = vec2(7., 7.);
            ui.heading(t("自定义日志标签"));
            ui.label(RichText::new(t("标签配置共用，筛选只影响当前会话。")).small().color(TEXT2()));
            ui.separator();
            egui::ScrollArea::vertical()
                .id_salt("log-tag-options")
                .max_height((ctx.screen_rect().height() - 182.).clamp(72., 440.))
                .min_scrolled_height(1.)
                .show(ui, |ui| editor.controls(ui));
            let error = editor.error();
            if let Some((index, reason)) = &error {
                let label = editor.config.items.get(*index).map_or("", Tag::name);
                ui.label(RichText::new(format!("{label} · {reason}")).small().color(ERR()));
            } else {
                ui.label(RichText::new(t("关键字忽略英文大小写，正则表达式可加 (?i)。")).small().color(TEXT3()));
            }
            ui.separator();
            ui.horizontal_wrapped(|ui| {
                if ui.button(t("恢复默认")).clicked() {
                    editor = Editor::new(Config::default(), 0, ctx.viewport_id());
                    editor.origins.fill(None);
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    apply = ui
                        .add_enabled(
                            error.is_none(),
                            egui::Button::new(RichText::new(t("应用")).strong().color(ON_ACCENT())).fill(ACCENT()).min_size(vec2(72., 29.)),
                        )
                        .clicked();
                    cancel = ui.button(t("取消")).clicked();
                });
            });
        });
        if apply {
            self.save_log_tags(editor);
        } else if !cancel && !dialog.should_close() {
            self.tag_editor = Some(editor);
        }
    }
}

impl Editor {
    fn controls(&mut self, ui: &mut egui::Ui) {
        ui.horizontal_wrapped(|ui| {
            for (i, tag) in self.config.items.iter().enumerate() {
                let mut text = RichText::new(tag.name()).strong().color(tag.color());
                if tag.hidden {
                    text = text.strikethrough().color(TEXT3());
                }
                if ui.selectable_label(i == self.index, text).clicked() {
                    self.index = i;
                }
            }
            if ui.add_enabled(self.config.items.len() < LIMIT, egui::Button::new(format!("+ {}", t("添加")))).clicked() {
                let mut tag = Tag::new(Source::Keyword);
                let id = (1..=LIMIT)
                    .find(|n| !self.config.items.iter().any(|t| t.name().eq_ignore_ascii_case(&format!("TAG {n}"))))
                    .unwrap_or(LIMIT);
                tag.label = format!("TAG {id}");
                self.index = self.config.items.len();
                self.origins.push(None);
                self.config.items.push(tag);
            }
        });
        ui.add_space(4.);
        egui::Frame::new().inner_margin(10).corner_radius(R_CARD).fill(BG0()).stroke(st(1., LINE())).show(ui, |ui| {
            let i = self.index;
            let tag = &mut self.config.items[i];
            ui.horizontal_wrapped(|ui| {
                ui.label(t("名称"));
                ui.add(
                    egui::TextEdit::singleline(&mut tag.label)
                        .id_salt(("tag-name", i))
                        .hint_text(tag.source.label())
                        .char_limit(12)
                        .desired_width((ui.available_width() - 119.).clamp(76., 213.)),
                );
                let color = tag.color();
                let mut rgb = tag.rgb.unwrap_or([color.r(), color.g(), color.b()]);
                if ui.color_edit_button_srgb(&mut rgb).on_hover_text(t("自定义颜色")).changed() {
                    tag.rgb = Some(rgb);
                }
                if ui.selectable_label(tag.rgb.is_none(), t("自动")).clicked() {
                    tag.rgb = None;
                }
            });
            if i == 0 {
                ui.label(RichText::new(t("首个标签始终保留，用于清除标签筛选。")).small().color(TEXT3()));
            } else {
                ui.horizontal_wrapped(|ui| {
                    ui.label(t("匹配"));
                    egui::ComboBox::from_id_salt(("source", i)).selected_text(tag.source.label()).width(126.).show_ui(ui, |ui| {
                        for source in [Source::Keyword, Source::Regex] {
                            ui.selectable_value(&mut tag.source, source, source.label());
                        }
                        ui.separator();
                        for (level, label) in LEVELS {
                            ui.selectable_value(&mut tag.source, Source::Severity(level), label);
                        }
                    });
                    if matches!(tag.source, Source::Severity(_)) {
                        ui.checkbox(&mut tag.exact, t("仅此级别"));
                    }
                });
                if matches!(tag.source, Source::Keyword | Source::Regex) {
                    let hint = if tag.source == Source::Keyword { "timeout" } else { r"(?i)timeout|retry|fail" };
                    ui.add(
                        egui::TextEdit::singleline(&mut tag.pattern)
                            .id_salt(("pattern", i))
                            .hint_text(hint)
                            .char_limit(192)
                            .desired_width(f32::INFINITY),
                    );
                } else {
                    ui.label(RichText::new(tag.tip()).small().color(TEXT3()));
                }
                ui.separator();
                ui.horizontal_wrapped(|ui| {
                    let mut visible = !self.config.items[i].hidden;
                    if ui.checkbox(&mut visible, t("显示")).changed() {
                        self.config.items[i].hidden = !visible;
                    }
                    if ui.add_enabled(i > 1, egui::Button::new(t("上移"))).clicked() {
                        self.reorder(i - 1);
                    }
                    if ui.add_enabled(i + 1 < self.config.items.len(), egui::Button::new(t("下移"))).clicked() {
                        self.reorder(i + 1);
                    }
                    if ui.button(RichText::new(t("删除")).color(ERR())).clicked() {
                        self.remove();
                    }
                });
            }
        });
        ui.horizontal_wrapped(|ui| {
            ui.checkbox(&mut self.config.counts, t("显示计数"));
            ui.checkbox(&mut self.config.classic, t("简洁模式显示标签栏"));
        });
    }
}

fn pill_width(ui: &egui::Ui, name: &str, count: &str) -> f32 {
    ui.fonts(|f| {
        let n = f.layout_no_wrap(name.into(), FontId::new(11., mono_bold()), TEXT()).size().x;
        let c = f.layout_no_wrap(count.into(), FontId::monospace(11.), TEXT()).size().x;
        (n + c + if count.is_empty() { 26. } else { 32. }).min(200.)
    })
}

fn level_pill(ui: &mut egui::Ui, name: &str, count: &str, col: Color32, on: bool, max_width: f32) -> egui::Response {
    let w = pill_width(ui, name, count).min(max_width);
    let (rect, resp) = ui.allocate_exact_size(vec2(w, 26.), Sense::click());
    let p = ui.painter();
    let fill = if on {
        col.gamma_multiply(0.14)
    } else if resp.hovered() {
        BG3()
    } else {
        BG2()
    };
    p.rect(rect, CornerRadius::same(5), fill, st(1., if on { col.gamma_multiply(0.5) } else { LINE() }), egui::StrokeKind::Inside);
    let y = rect.center().y;
    p.circle_filled(pos2(rect.left() + 10., y), 3., col);
    let mut end = rect.right() - 8.;
    if !count.is_empty() {
        let n = p.text(pos2(end, y), Align2::RIGHT_CENTER, count, FontId::monospace(11.), if count == "0" { TEXT3() } else { TEXT() });
        end = n.left() - 5.;
    }
    let start = rect.left() + 18.;
    let mut label = LayoutJob::simple(name.to_owned(), FontId::new(11., mono_bold()), if on { col } else { TEXT2() }, (end - start).max(1.));
    label.wrap.max_rows = 1;
    label.wrap.break_anywhere = true;
    let text = p.layout_job(label);
    p.with_clip_rect(rect).galley(pos2(start, y - text.size().y * 0.5), text, TEXT2());
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compact_and_wide_bars_keep_the_active_tag_and_single_digit_counts() {
        let mut app = test_app();
        let ctx = app.ctx.clone();
        app.buf.push_rx(b"[ERR] TIMEOUT\n[INFO] Ready\n", Encoding::Utf8);
        app.select_log_tag(5);
        for w in [720., 335., 108.] {
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(w, 60.))),
                ..Default::default()
            };
            let output = ctx.run(input, |ctx| {
                egui::CentralPanel::default().frame(egui::Frame::NONE).show(ctx, |ui| {
                    ui.horizontal(|ui| app.tag_strip(ui));
                });
            });
            let texts = output
                .shapes
                .iter()
                .filter_map(|s| match &s.shape {
                    Shape::Text(t) if s.clip_rect.intersect(s.shape.visual_bounding_rect()).is_positive() => Some(t.galley.text()),
                    _ => None,
                })
                .collect::<Vec<_>>();
            assert!(texts.contains(&"超时") && texts.contains(&"1"), "{w}: {texts:?}");
            if w > 700. {
                assert!(texts.contains(&"ERR") && texts.iter().filter(|&&t| t == "1").count() == 3);
            }
        }
    }

    fn filters() -> Config {
        let mut config = Config::default();
        for (name, source, pattern) in [("超时", Source::Keyword, "timeout"), ("信号", Source::Regex, r"^\+CSQ: \d+,\d+$")] {
            let mut tag = Tag::new(source);
            tag.label = name.into();
            tag.pattern = pattern.into();
            config.items.push(tag);
        }
        config
    }

    fn test_app() -> App {
        let cc = eframe::CreationContext::_new_kittest(egui::Context::default());
        App::with_settings(
            &cc,
            Settings {
                telemetry: false,
                auto_update: false,
                log_tags: filters(),
                ..Default::default()
            },
            vec![],
            vec![],
        )
    }

    #[test]
    fn counts_follow_completed_rx_lines_on_append_evict_load_and_clear() {
        let mut app = test_app();
        app.buf = LogBuf::new(3);
        app.buf.push_rx(b"TIMEOUT\n+CSQ: 27,99\r\npart", Encoding::Utf8);
        app.update_view();
        assert_eq!(app.tag_count(0), "2");
        assert_eq!(app.tag_count(5), "1");
        assert_eq!(app.tag_count(6), "1");
        app.buf.push_rx(b" timeout\n", Encoding::Utf8);
        app.update_view();
        assert_eq!(app.tag_count(5), "2");
        app.buf.push_line(Dir::Tx, b"timeout".to_vec(), Encoding::Utf8);
        app.update_view();
        assert_eq!(app.tag_count(5), "1");
        app.buf.push_loaded(Dir::Rx, b"timeout timeout".to_vec(), Encoding::Utf8, None);
        app.update_view();
        assert_eq!(app.tag_count(5), "2");
        assert_eq!(app.tag_count(6), "0");
        app.clear();
        app.update_view();
        assert_eq!(app.tag_count(5), "0");
        app.buf.push_rx(b"timeout\n", Encoding::Utf8);
        app.update_view();
        assert_eq!(app.tag_count(5), "1");
    }

    #[test]
    fn tags_affect_only_the_target_view_and_preserve_raw_at_lines() {
        let mut app = test_app();
        app.buf.push_rx(b"[ERR] TIMEOUT\n[WRN] retry\n+CSQ: 27,99\r\nOK\n", Encoding::Utf8);
        let raw = app.buf.lines.iter().map(|l| l.raw.clone()).collect::<Vec<_>>();
        app.select_log_tag(2);
        assert_eq!(app.rows().0, 2);
        app.s.log_tags.items[2].exact = true;
        app.view_dirty = true;
        app.update_view();
        assert_eq!(app.rows().0, 1);
        assert_eq!(app.row_id(0, None), 1);
        app.select_log_tag(6);
        assert_eq!(app.rows().0, 1);
        assert_eq!(app.row_id(0, None), 2);
        app.with_slot(3, |a| {
            assert_eq!(a.tag_state.selected, 0);
            a.buf.push_rx(b"TIMEOUT\nOK\n", Encoding::Utf8);
            a.select_log_tag(5);
            assert_eq!(a.rows().0, 1);
        });
        assert_eq!(app.tag_state.selected, 6);
        let mut draft = Editor::new(app.s.log_tags.clone(), 6, egui::ViewportId::ROOT);
        draft.reorder(5);
        app.save_log_tags(draft);
        app.update_view();
        assert_eq!(app.tag_state.selected, 5);
        assert_eq!(app.row_id(0, None), 2);
        app.with_slot(3, |a| assert_eq!(a.tag_state.selected, 6));
        let mut draft = Editor::new(app.s.log_tags.clone(), 5, egui::ViewportId::ROOT);
        draft.remove();
        app.save_log_tags(draft);
        app.update_view();
        assert_eq!(app.tag_state.selected, 0);
        assert_eq!(app.rows().0, 4);
        assert_eq!(app.buf.committed.len(), 4);
        assert_eq!(app.buf.lines.iter().map(|l| l.raw.clone()).collect::<Vec<_>>(), raw);
        app.with_slot(3, |a| assert_eq!(a.tag_state.selected, 5));
    }

    #[test]
    fn definitions_roundtrip_and_invalid_filters_are_rejected() {
        let old: Settings = serde_json::from_str(r#"{"min_level":"Warn"}"#).unwrap();
        assert_eq!(old.log_tags.items.len(), 5);
        let cc = eframe::CreationContext::_new_kittest(egui::Context::default());
        let mut app = App::with_settings(
            &cc,
            Settings {
                auto_update: false,
                telemetry: false,
                ..old
            },
            vec![],
            vec![],
        );
        assert_eq!(app.tag_state.selected, 2);
        let mut draft = Editor::new(filters(), 2, egui::ViewportId::ROOT);
        draft.config.items[6].pattern = "[".into();
        assert_eq!(draft.error().unwrap().0, 6);
        draft.config.items[6].pattern = " ".into();
        assert!(draft.error().is_some());
        draft.config.items[6].pattern = "NET".into();
        draft.config.items[6].label = "err".into();
        assert_eq!(draft.error().unwrap().0, 6);
        draft.config.items[6].label = "网络".into();
        draft.config.items[6].rgb = Some([128, 20, 250]);
        draft.config.items[2].hidden = true;
        draft.config.classic = true;
        assert!(draft.error().is_none());
        app.save_log_tags(draft);
        assert_eq!(app.tag_state.selected, 0);
        let serialized = serde_json::to_string(&app.s).unwrap();
        let saved: Settings = serde_json::from_str(&serialized).unwrap();
        assert!(saved.log_tags.classic && saved.log_tags.items[2].hidden);
        assert_eq!(saved.log_tags.items[6].name(), "网络");
        assert_eq!(saved.log_tags.items[6].rgb, Some([128, 20, 250]));
    }
}
