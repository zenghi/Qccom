//! A searchable, offline tour. Drawings, topic selection and step changes
//! never use the live session. Only the explicit Open action navigates.
mod demo;
mod movie;
mod steps;

use super::*;
use toolbox::Tool;

#[derive(Copy, Clone, PartialEq, Eq, Debug)]
enum Topic {
    Serial,
    Recording,
    Syntax,
    Identity,
    Wave,
    Snapshot,
    Mqtt,
    Ble,
    Network,
    Ssh,
    Code,
    Git,
    Compare,
    Circuit,
    Layout,
    Look,
    Tools,
}

use Topic::*;
const TOPICS: [Topic; 17] = [
    Serial, Recording, Identity, Snapshot, Wave, Mqtt, Ble, Network, Ssh, Code, Syntax, Git, Compare, Circuit, Layout, Look, Tools,
];

impl Topic {
    fn title(self) -> &'static str {
        match self {
            Serial => t("串口调试"),
            Recording => t("串口自动录制"),
            Syntax => t("代码配色"),
            Identity => t("设备身份色"),
            Wave => t("波形图"),
            Snapshot => t("终端快照对比"),
            Mqtt => "MQTT",
            Ble => "BLE",
            Network => "TCP",
            Ssh => "SSH / SFTP",
            Code => t("代码编辑器"),
            Git => "Git",
            Compare => t("文件比较"),
            Circuit => t("电路仿真"),
            Layout => t("布局"),
            Look => t("外观"),
            Tools => t("工具箱"),
        }
    }
    fn icon(self) -> Icon {
        match self {
            Serial => Icon::Pulse,
            Recording => Icon::Record,
            Syntax => Icon::Palette,
            Identity => Icon::Palette,
            Wave => Icon::Chart,
            Snapshot => Icon::Terminal,
            Mqtt => Icon::Relations,
            Ble => Icon::Plug,
            Network => Icon::Swap,
            Ssh => Icon::Terminal,
            Code => Icon::Code,
            Git => Icon::Branch,
            Compare => Icon::Compare,
            Circuit => Icon::Chart,
            Layout => Icon::Split,
            Look => Icon::Palette,
            Tools => Icon::Toolbox,
        }
    }
    fn tool(self) -> Option<Tool> {
        match self {
            Mqtt => Some(Tool::Mqtt),
            Ble => Some(Tool::Ble),
            Ssh => Some(Tool::Ssh),
            Network => Some(Tool::Tcp),
            Circuit => Some(Tool::Circuit),
            _ => None,
        }
    }
    fn matches(self, query: &str) -> bool {
        let aliases = match self {
            Serial => "uart serial com at 115200",
            Recording => "auto capture log record 保存路径 自动保存",
            Syntax => "变量 函数 函数定义 函数调用 方法 参数 成员字段 语法高亮 color syntax variable function method field parameter",
            Identity => "color colour device",
            Snapshot => "terminal diff a/b snapshot ctrl+`",
            Wave => "plot csv waveform",
            Code => "f1 sdk json rust c++",
            Git => "blame diff commit",
            Compare => "diff merge",
            Layout => "layout",
            Look => "theme ui",
            _ => "",
        };
        let text = format!(
            "{} {} {} {} {}",
            self.title(),
            aliases,
            crate::i18n::py_initials(self.title()),
            steps::steps(self).join(" "),
            steps::tips(self).join(" ")
        )
        .to_lowercase();
        query.split_whitespace().all(|q| text.contains(q))
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum PageRef {
    Demo(Topic),
    Tool(Tool),
}

impl PageRef {
    fn title(self) -> &'static str {
        match self {
            Self::Demo(topic) => topic.title(),
            Self::Tool(tool) => toolbox::tool_text(tool).0,
        }
    }
    fn icon(self) -> Icon {
        match self {
            Self::Demo(topic) => topic.icon(),
            Self::Tool(tool) => Pane::Tool(tool).icon(),
        }
    }
    fn count(self) -> usize {
        if matches!(self, Self::Tool(_)) {
            1
        } else {
            3
        }
    }
}

fn pages(query: &str) -> Vec<PageRef> {
    let q = query.trim().to_lowercase();
    // Search the real launcher catalogue so new tools appear here automatically.
    let tools = if q.is_empty() {
        toolbox::groups().iter().flat_map(|(_, group)| group.iter().copied()).collect()
    } else {
        toolbox::matching_tools(&q)
    };
    let mut result = Vec::with_capacity(TOPICS.len() + tools.len());
    for topic in TOPICS {
        if q.is_empty() || topic.matches(&q) || topic.tool().is_some_and(|t| tools.contains(&t)) {
            result.push(PageRef::Demo(topic));
        }
    }
    for tool in tools {
        if !TOPICS.iter().any(|t| t.tool() == Some(tool)) {
            result.push(PageRef::Tool(tool));
        }
    }
    if !q.is_empty() {
        result.sort_by_key(|p| {
            let name = p.title().to_lowercase();
            if name == q || matches!(p, PageRef::Tool(tool) if toolbox::tool_mark(*tool).eq_ignore_ascii_case(&q)) {
                0
            } else if name.contains(&q) {
                1
            } else {
                2
            }
        });
    }
    result
}

pub(super) struct Guide {
    first: bool,
    player: movie::Player,
    query: String,
    results: Vec<PageRef>,
    current: usize,
    step: usize,
    reveal: bool,
    reveal_step: bool,
}

#[derive(Clone, Copy, PartialEq)]
enum Action {
    Stay,
    Dismiss,
    Open(PageRef),
}

impl Guide {
    pub(super) fn new(first: bool) -> Self {
        Self {
            first,
            player: movie::Player::default(),
            query: String::new(),
            results: pages(""),
            current: 0,
            step: 0,
            reveal: false,
            reveal_step: false,
        }
    }

    fn select(&mut self, index: usize) {
        self.player = Default::default();
        self.current = index.min(self.results.len().saturating_sub(1));
        self.step = 0;
        self.reveal = true;
        self.reveal_step = true;
    }

    fn search(&mut self) {
        self.results = pages(&self.query);
        self.select(0);
    }

    fn advance(&mut self, forward: bool) -> Action {
        let Some(&page) = self.results.get(self.current) else { return Action::Stay };
        self.player = Default::default();
        self.reveal_step = true;
        if forward {
            if self.step + 1 < page.count() {
                self.step += 1;
            } else if self.last() {
                return Action::Dismiss;
            } else {
                self.select(self.current + 1);
            }
        } else if self.step > 0 {
            self.step -= 1;
        } else if self.current > 0 {
            self.select(self.current - 1);
            self.step = self.results[self.current].count() - 1;
        }
        Action::Stay
    }

    fn last(&self) -> bool {
        self.current + 1 >= self.results.len() || (self.query.trim().is_empty() && self.current + 1 == TOPICS.len())
    }

    fn list(&mut self, ui: &mut egui::Ui, height: f32) {
        egui::ScrollArea::vertical().id_salt("tour-pages").max_height(height).auto_shrink([false, false]).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 3.;
            for i in 0..self.results.len() {
                let page = self.results[i];
                if i == TOPICS.len() && self.query.is_empty() {
                    ui.add_space(6.);
                    ui.label(RichText::new(t("工具箱")).size(12.).color(TEXT3()));
                }
                let selected = self.current == i;
                let (r, resp) = ui.allocate_exact_size(vec2((ui.available_width() - 6.).max(30.), 29.), Sense::click());
                if selected && std::mem::take(&mut self.reveal) {
                    ui.scroll_to_rect(r, None);
                }
                if ui.is_rect_visible(r) {
                    let p = ui.painter_at(r);
                    if selected {
                        glass_surface(&p, r, 6., BG2().lerp_to_gamma(ACCENT(), 0.08), true);
                    } else if resp.hovered() {
                        p.rect_filled(r, 6., BG3());
                    }
                    draw_icon(
                        &p,
                        Rect::from_center_size(pos2(r.left() + 16., r.center().y), vec2(14., 14.)),
                        page.icon(),
                        if selected { ACCENT() } else { TEXT3() },
                    );
                    let g = crate::termview::session_label(ui, page.title().into(), FontId::proportional(13.), if selected { TEXT() } else { TEXT2() }, r.width() - 39.);
                    p.galley(pos2(r.left() + 31., r.center().y - g.size().y / 2.), g, TEXT());
                }
                if resp.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(page.title()).clicked() {
                    self.select(i);
                }
            }
        });
    }

    fn article(&mut self, ui: &mut egui::Ui, page: PageRef, height: f32) {
        egui::ScrollArea::vertical()
            .id_salt(("tour-body", page.title()))
            .max_height(height)
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.set_width((ui.available_width() - 6.).max(50.));
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new(page.title()).font(FontId::new(19., bold())).color(TEXT()));
                    if let PageRef::Demo(topic) = page {
                        let index = TOPICS.iter().position(|&t| t == topic).unwrap_or(0);
                        ui.label(RichText::new(format!("{:02} / {}", index + 1, TOPICS.len())).font(FontId::monospace(11.5)).color(TEXT3()));
                        self.player.controls(ui, topic);
                    }
                });
                ui.add_space(4.);
                match page {
                    PageRef::Demo(topic) => {
                        self.player.draw(ui, topic, &mut self.step);
                        let tip = steps::tips(topic)[self.step];
                        let width = ui.available_width();
                        let galley = ui.painter().layout(tip.into(), FontId::proportional(12.5), TEXT2(), (width - 39.).max(30.));
                        let (tip_rect, _) = ui.allocate_exact_size(vec2(width, (galley.size().y + 10.).max(44.)), Sense::hover());
                        let p = ui.painter_at(tip_rect);
                        draw_icon(&p, Rect::from_center_size(pos2(tip_rect.left() + 14., tip_rect.center().y), vec2(15., 15.)), Icon::Info, ACCENT());
                        p.galley(pos2(tip_rect.left() + 30., tip_rect.center().y - galley.size().y * 0.5), galley, TEXT2());
                        ui.add_space(5.);
                        for (i, text) in steps::steps(topic).into_iter().enumerate() {
                            let active = i == self.step;
                            let width = ui.available_width();
                            let galley = ui
                                .painter()
                                .layout(text.into(), FontId::proportional(13.5), if active { TEXT() } else { TEXT2() }, (width - 53.).max(24.));
                            let (rect, r) = ui.allocate_exact_size(vec2(width, (galley.size().y + 18.).max(38.)), Sense::click());
                            if active && std::mem::take(&mut self.reveal_step) {
                                ui.scroll_to_rect(rect, None);
                            }
                            let p = ui.painter_at(rect);
                            if active || r.hovered() {
                                p.rect_filled(rect, 6., if active { BG2().lerp_to_gamma(ACCENT(), 0.065) } else { BG2() });
                            }
                            let center = pos2(rect.left() + 18., rect.center().y);
                            p.circle_filled(center, 10., if active { ACCENT() } else { BG3() });
                            p.text(
                                center,
                                Align2::CENTER_CENTER,
                                (i + 1).to_string(),
                                FontId::new(11.5, mono_bold()),
                                if active { ON_ACCENT() } else { TEXT2() },
                            );
                            p.galley(pos2(rect.left() + 38., center.y - galley.size().y / 2.), galley, TEXT());
                            if r.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                                self.player = Default::default();
                                self.step = i;
                                self.reveal_step = true;
                            }
                        }
                    }
                    PageRef::Tool(tool) => {
                        let (group, _) = toolbox::groups()[toolbox::group_of(tool)];
                        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 108.), Sense::hover());
                        glass_surface(ui.painter(), r, 9., BG2(), true);
                        ui.painter().text(r.center(), Align2::CENTER_CENTER, toolbox::tool_mark(tool), FontId::new(25., mono_bold()), ACCENT());
                        ui.add_space(6.);
                        ui.label(RichText::new(format!("{}  /  {group}", t("工具箱"))).size(12.).color(TEXT3()));
                        ui.label(RichText::new(toolbox::tool_text(tool).1).color(TEXT()).size(14.));
                        ui.add_space(6.);
                        ui.label(RichText::new(steps::steps(Tools)[2]).color(TEXT2()));
                    }
                }
            });
    }

    fn content(&mut self, ui: &mut egui::Ui, size: egui::Vec2) -> Action {
        ui.set_width(size.x);
        let wide = size.x >= 604.;
        let mut action = Action::Stay;
        ui.horizontal(|ui| {
            let (icon, _) = ui.allocate_exact_size(vec2(21., 21.), Sense::hover());
            draw_icon(ui.painter(), icon, Icon::Play, ACCENT());
            ui.label(RichText::new(t("功能导览")).font(FontId::new(17., bold())).color(TEXT()));
            ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                if icon_button(ui, Icon::Close, t("关闭  Esc"), false).clicked() {
                    action = Action::Dismiss;
                }
                if size.x > 438. {
                    ui.add(egui::Label::new(RichText::new(t("示例演示，不会向设备发送指令")).size(12.).color(TEXT3())).truncate());
                }
            });
        });
        ui.add_space(3.);
        ui.horizontal(|ui| {
            let field = egui::Frame::new()
                .inner_margin(egui::Margin::symmetric(9, 5))
                .fill(BG0())
                .corner_radius(5.)
                .stroke(st(1., LINE()))
                .show(ui, |ui| {
                    ui.add(
                        egui::TextEdit::singleline(&mut self.query)
                            .hint_text(t("搜索功能、工具或快捷键"))
                            .desired_width((size.x - 58.).max(60.))
                            .frame(false)
                            .margin(egui::Margin::ZERO),
                    )
                });
            let edit = field.inner;
            if edit.has_focus() {
                focus_ring(ui, field.response.rect, 5., ACCENT());
            }
            let clear = !self.query.is_empty() && icon_button(ui, Icon::Close, t("清空搜索"), false).clicked();
            if clear {
                self.query.clear();
                edit.request_focus();
            }
            if edit.changed() || clear {
                self.search();
            }
            if ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::ArrowDown)) {
                self.select(self.current + 1);
            }
            if ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::ArrowUp)) {
                self.select(self.current.saturating_sub(1));
            }
            if !edit.has_focus() {
                if ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::ArrowRight)) {
                    action = self.advance(true);
                }
                if ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::ArrowLeft)) {
                    action = self.advance(false);
                }
            }
        });
        ui.add_space(2.);
        let page = self.results.get(self.current).copied();
        let h = (size.y - if wide { 124. } else { 156. }).max(82.);
        if page.is_none() {
            let (rect, _) = ui.allocate_exact_size(vec2(size.x, h), Sense::hover());
            ui.painter().text(rect.center(), Align2::CENTER_CENTER, t("无结果"), FontId::proportional(14.), TEXT3());
        } else if wide {
            ui.horizontal_top(|ui| {
                let left = (size.x * 0.255).clamp(153., 200.);
                ui.allocate_ui_with_layout(vec2(left, h), egui::Layout::top_down(Align::Min), |ui| self.list(ui, h));
                let (bar, _) = ui.allocate_exact_size(vec2(1., h), Sense::hover());
                ui.painter().vline(bar.center().x, bar.y_range(), st(1., LINE()));
                ui.add_space(2.);
                ui.allocate_ui_with_layout(vec2(ui.available_width(), h), egui::Layout::top_down(Align::Min), |ui| self.article(ui, self.results[self.current], h));
            });
        } else {
            egui::ComboBox::from_id_salt("tour-list")
                .width(size.x)
                .truncate()
                .selected_text(self.results[self.current].title())
                .show_ui(ui, |ui| {
                    for i in 0..self.results.len() {
                        if ui.selectable_label(i == self.current, self.results[i].title()).clicked() {
                            self.select(i);
                        }
                    }
                });
            self.article(ui, self.results[self.current], h);
        }
        ui.separator();
        ui.horizontal(|ui| {
            if ui.button(if self.first { t("跳过") } else { t("关闭") }).clicked() {
                action = Action::Dismiss;
            }
            if let Some(page) = self.results.get(self.current).copied() {
                let destination = match page {
                    PageRef::Demo(Snapshot | Identity | Wave) => t("串口调试"),
                    _ => page.title(),
                };
                if ui.button(t("打开")).on_hover_text(destination).clicked() {
                    action = Action::Open(page);
                }
                ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                    let last = self.last() && self.step + 1 == page.count();
                    let name = if last {
                        t("完成")
                    } else if self.step + 1 < page.count() {
                        t("下一步")
                    } else {
                        t("下一个")
                    };
                    let next = egui::Button::new(RichText::new(name).strong().color(ON_ACCENT())).fill(ACCENT()).min_size(vec2(72., 28.));
                    if ui.add(next).clicked() {
                        action = self.advance(true);
                    }
                    if ui
                        .add_enabled(self.current > 0 || self.step > 0, egui::Button::new("←").min_size(vec2(30., 28.)))
                        .on_hover_text(t("上一个"))
                        .clicked()
                    {
                        action = self.advance(false);
                    }
                });
            }
        });
        action
    }

    fn show(&mut self, ctx: &egui::Context) -> Action {
        let size = ctx.screen_rect().size();
        let inner = vec2((size.x - 74.).clamp(240., 826.), (size.y - 74.).clamp(235., 602.));
        let frame = egui::Frame::new()
            .fill(BG1())
            .inner_margin(17)
            .corner_radius(15)
            .stroke(st(1., LINE_HI()))
            .shadow(ctx.style().visuals.window_shadow);
        let modal = egui::Modal::new(egui::Id::new("qccom-tour"))
            .frame(frame)
            .backdrop_color(Color32::from_black_alpha(if is_light() { 100 } else { 155 }))
            .show(ctx, |ui| self.content(ui, inner));
        let close = modal.should_close();
        // The raw VT reader and application shortcuts also read egui events
        // outside normal widgets. The guide owns the entire input batch,
        // including the key/click that closed it. Background receive continues.
        ctx.input_mut(|i| {
            i.events.clear();
            i.raw.events.clear();
            i.raw.dropped_files.clear();
            i.raw.hovered_files.clear();
        });
        if close {
            Action::Dismiss
        } else {
            modal.inner
        }
    }
}

impl App {
    pub(super) fn open_tour(&mut self) {
        self.tour = Some(Box::new(Guide::new(false)));
        self.ctx.request_repaint();
    }

    pub(super) fn show_tour(&mut self, ctx: &egui::Context) {
        let Some(guide) = self.tour.as_mut() else { return };
        let action = guide.show(ctx);
        if action == Action::Stay {
            return;
        }
        if guide.first && self.s.telemetry && !self.s.telemetry_noticed {
            crate::hub::set_enabled(true);
            crate::hub::start_telemetry();
        }
        self.s.tour_seen = true;
        self.tour = None;
        ctx.request_repaint();
        match action {
            Action::Open(PageRef::Tool(tool)) => self.goto_pane(Pane::Tool(tool)),
            Action::Open(PageRef::Demo(topic)) => match topic {
                Recording | Syntax => {
                    let (cat, key) = if topic == Recording {
                        (prefs::Cat::Log, t("连接串口时自动录制"))
                    } else {
                        (prefs::Cat::Editor, t("代码配色"))
                    };
                    self.open_settings(cat);
                    self.prefs.search = key.to_owned();
                }
                Look => self.open_settings(prefs::Cat::Appearance),
                Layout => ctx.memory_mut(|m| m.open_popup(egui::Id::new("work-layout-pop"))),
                Tools => {
                    self.tb.catalog_open = true;
                    self.tb.catalog_focus = true;
                }
                Code => self.goto_pane(Pane::Code),
                Git => self.goto_pane(Pane::Git),
                Compare => self.goto_pane(Pane::Compare),
                _ => {
                    if let Some(tool) = topic.tool() {
                        self.goto_pane(Pane::Tool(tool));
                    } else {
                        self.goto_pane(Pane::Debug);
                    }
                }
            },
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn guide_covers_each_tool_once_and_matches_shortcuts_and_marks() {
        let all = pages("");
        for (_, group) in toolbox::groups() {
            for &tool in group.iter() {
                let n = all
                    .iter()
                    .filter(|page| match page {
                        PageRef::Demo(topic) => topic.tool() == Some(tool),
                        PageRef::Tool(t) => *t == tool,
                    })
                    .count();
                assert_eq!(n, 1, "{tool:?}");
            }
        }
        assert!(pages(" F1 ").contains(&PageRef::Demo(Code)));
        assert_eq!(pages("crc").first(), Some(&PageRef::Tool(Tool::Checksum)));
        assert_eq!(pages("mqtt").first(), Some(&PageRef::Demo(Mqtt)));
        assert!(pages("terminal snapshot").contains(&PageRef::Demo(Snapshot)));
    }

    #[test]
    fn guide_has_a_short_main_path_and_handles_empty_search() {
        let mut tour = Guide::new(true);
        for i in 0..TOPICS.len() * 3 {
            assert_eq!(tour.results[tour.current], PageRef::Demo(TOPICS[i / 3]));
            assert_eq!(tour.step, i % 3);
            assert_eq!(tour.advance(true) == Action::Dismiss, i + 1 == TOPICS.len() * 3);
        }
        tour.query = "qccom-no-such-feature-219".into();
        tour.search();
        assert!(tour.results.is_empty());
        assert!(tour.advance(false) == Action::Stay);
        assert!(tour.advance(true) == Action::Stay);
        tour.query = "mqtt".into();
        tour.search();
        assert_eq!((tour.current, tour.step), (0, 0));
        tour.query.clear();
        tour.search();
        tour.select(1);
        tour.advance(false);
        assert_eq!((tour.current, tour.step), (0, 2));
    }

    #[test]
    fn guide_keeps_directory_and_buttons_inside_the_window() {
        let ctx = egui::Context::default();
        crate::theme::load_fonts(&ctx);
        let mut guide = Guide::new(true);
        for size in [vec2(1240., 754.), vec2(680., 525.), vec2(565., 480.)] {
            let screen = Rect::from_min_size(egui::Pos2::ZERO, size);
            for _ in 0..3 {
                let input = egui::RawInput {
                    screen_rect: Some(screen),
                    ..Default::default()
                };
                let _ = ctx.run(input, |ctx| {
                    guide.show(ctx);
                });
            }
            let rect = ctx.memory(|m| m.area_rect(egui::Id::new("qccom-tour"))).unwrap();
            assert!(screen.contains_rect(rect), "{screen:?} / {rect:?}");
        }
    }

    #[test]
    fn guide_owns_input_before_background_terminal() {
        let ctx = egui::Context::default();
        crate::theme::load_fonts(&ctx);
        let mut guide = Guide::new(false);
        let mut input = egui::RawInput::default();
        input.events.push(egui::Event::Text("AT+CSQ".into()));
        input.events.push(egui::Event::Paste("AT".into()));
        input.dropped_files.push(Default::default());
        let _ = ctx.run(input, |ctx| {
            assert!(guide.show(ctx) == Action::Stay);
            ctx.input(|i| {
                assert!(i.events.is_empty());
                assert!(i.raw.events.is_empty());
                assert!(i.raw.dropped_files.is_empty());
            });
        });
    }
}
