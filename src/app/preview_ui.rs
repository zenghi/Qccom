use super::*;
use crate::preview::{self, Mode};

pub(super) fn launch_menu(ui: &mut egui::Ui) -> Option<Mode> {
    let mut choice = None;
    for mode in Mode::shortcuts() {
        if ui.button(mode.label()).clicked() {
            choice = Some(mode);
            ui.close_menu();
        }
    }
    ui.separator();
    for (name, tools) in toolbox::groups() {
        ui.menu_button(name, |ui| {
            for &tool in tools {
                let mode = Mode::Tool(tool);
                if ui.button(mode.label()).clicked() {
                    choice = Some(mode);
                    ui.close_menu();
                }
            }
        });
    }
    choice
}

// Draw only on a vacant receive pane. All colours come from the current palette.
// The shore is the origin, so each mountain can fade into the paper independently.
fn signal_landscape(p: &egui::Painter, shore: egui::Pos2) {
    let sun = shore + vec2(31., -42.);
    let gold = WARN().lerp_to_gamma(ACCENT(), 0.12);
    for (radius, alpha) in [(32., 0.045), (25., 0.08), (18., 0.88)] {
        p.circle_filled(sun, radius, gold.gamma_multiply(alpha));
    }
    for (x, y, span) in [(-57., -45., 47.), (-88., -39., 32.), (49., -37., 38.), (67., -41., 17.)] {
        hgrad_line(p, shore.y + y, (shore.x + x - span - 20. ..=shore.x + x + span + 20.).into(), gold.gamma_multiply(0.44));
    }
    // Hand-drawn ridges; the lower edge of each strip is flat, never a convex hull.
    let ridge = |points: &[(f32, f32)], color: Color32, strength: f32| {
        let mut mesh = epaint::Mesh::default();
        let mut outline = Vec::with_capacity(points.len());
        for &(x, height) in points {
            let i = mesh.vertices.len() as u32;
            let top = shore + vec2(x, -height);
            mesh.colored_vertex(top, BG0().lerp_to_gamma(color, strength));
            mesh.colored_vertex(shore + vec2(x, 0.), BG0());
            if i >= 2 {
                mesh.add_triangle(i - 2, i - 1, i);
                mesh.add_triangle(i, i - 1, i + 1);
            }
            outline.push(top);
        }
        p.add(Shape::mesh(mesh));
        p.add(Shape::line(outline, st(1., color.gamma_multiply(strength + 0.12))));
    };
    ridge(
        &[
            (-141., 0.),
            (-91., 18.),
            (-72., 21.),
            (-47., 31.),
            (-36., 29.),
            (-12., 46.),
            (-5., 41.),
            (0., 42.),
            (22., 25.),
            (38., 20.),
            (53., 26.),
            (60., 24.),
            (85., 32.),
            (116., 14.),
            (154., 0.),
        ],
        VIOLET(),
        0.3,
    );
    ridge(
        &[
            (-164., 0.),
            (-136., 8.),
            (-119., 9.),
            (-99., 22.),
            (-89., 20.),
            (-69., 36.),
            (-60., 32.),
            (-56., 33.),
            (-36., 21.),
            (-26., 20.),
            (8., 6.),
            (29., 0.),
        ],
        DEBUG(),
        0.48,
    );
    ridge(
        &[
            (-48., 0.),
            (-16., 8.),
            (-2., 9.),
            (16., 17.),
            (27., 14.),
            (65., 30.),
            (70., 27.),
            (76., 28.),
            (105., 12.),
            (114., 13.),
            (136., 6.),
            (164., 0.),
        ],
        ACCENT(),
        0.55,
    );
    for (x, y, w) in [(-22., -58., 4.), (-36., -54., 3.), (-45., -60., 2.)] {
        let c = shore + vec2(x, y);
        p.add(Shape::line(vec![c - vec2(w, w * 0.5), c, c + vec2(w, -w * 0.65)], st(1., TEXT2())));
    }
    hgrad_line(p, shore.y, (shore.x - 213. ..=shore.x + 213.).into(), ACCENT().gamma_multiply(0.64));
    for (i, width) in [22., 16., 20., 11., 14., 6.].into_iter().enumerate() {
        let center = sun.x + if i % 2 == 0 { -3. } else { 3. };
        hgrad_line(
            p,
            shore.y + 3. + i as f32 * 3.,
            (center - width - 20. ..=center + width + 20.).into(),
            gold.gamma_multiply(0.72 - i as f32 * 0.1),
        );
    }
}

// Flat actions keep file operations visually separate from port and send controls.
pub(super) fn toolbar_action(ui: &mut egui::Ui, icon: Icon, text: &str, active: bool, accent: Color32) -> egui::Response {
    let font = FontId::proportional(12.5);
    let label = ui.painter().layout_no_wrap(text.into(), font, TEXT());
    let (rect, response) = ui.allocate_exact_size(vec2(label.size().x + 34., 26.), Sense::click());
    let p = ui.painter();
    let hot = response.hovered() || response.has_focus();
    if active || hot {
        let fill = if active { accent.gamma_multiply(0.13) } else { BG3() };
        p.rect_filled(rect, R_WIDGET, fill);
    }
    if response.has_focus() {
        p.rect_stroke(rect, R_WIDGET, st(1., accent), egui::StrokeKind::Inside);
    }
    let center = rect.left_center() + vec2(0., if response.is_pointer_button_down_on() { 1. } else { 0. });
    draw_icon(p, Rect::from_center_size(center + vec2(14., 0.), vec2(15., 15.)), icon, if hot || active { accent } else { TEXT3() });
    p.galley_with_override_text_color(
        center + vec2(27., -label.size().y * 0.5),
        label,
        if active {
            accent
        } else if hot {
            TEXT()
        } else {
            TEXT2()
        },
    );
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, response.enabled(), text));
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

impl App {
    pub(super) fn serial_idle(&mut self, ui: &egui::Ui, rect: Rect) {
        if rect.width() < 180. || rect.height() < 66. || self.filtering() {
            return;
        }
        let p = ui.painter().with_clip_rect(rect.intersect(ui.clip_rect()));
        let port = &self.s.port;
        let can_open = !port.is_empty() && self.serial_port_present(port) && self.conn.is_none() && self.autobaud.is_none() && self.reconnect.is_none() && self.lent.is_none();
        let label = if self.serial_open_pending() {
            t("正在连接…")
        } else if self.conn.is_some() {
            t("已连接，等待数据")
        } else if self.autobaud.is_some() {
            t("正在识别波特率")
        } else if self.reconnect.is_some() {
            t("等待设备重新插入…")
        } else if !self.serial_port_present(port) {
            t("设备丢失")
        } else if port.is_empty() {
            if self.ports_seen && self.ports.is_empty() {
                t("未发现串口")
            } else {
                t("选择串口")
            }
        } else {
            t("打开串口")
        };
        let mut center = rect.center();
        if rect.width() >= 400. && rect.height() >= 205. {
            signal_landscape(&p, center + vec2(0., -10.));
            center.y += 47.;
        }
        if !port.is_empty() {
            center.y -= 12.;
            let port = truncate(port.strip_prefix("/dev/").unwrap_or(port), 18);
            let detail = format!("{port}  ·  {}", self.s.cfg.baud);
            let mut job = LayoutJob::simple_singleline(detail, FontId::monospace(12.), TEXT3());
            job.wrap = egui::text::TextWrapping::truncate_at_width(rect.width() - 24.);
            let g = p.layout_job(job);
            p.galley(center + vec2(-g.size().x / 2., 18.), g, TEXT3());
        }
        let mut job = LayoutJob::simple_singleline(label.to_owned(), FontId::new(15., bold()), TEXT2());
        job.wrap = egui::text::TextWrapping::truncate_at_width(rect.width() - 24.);
        let g = p.layout_job(job);
        if can_open && rect.height() >= 110. && rect.width() >= 250. {
            let shortcut = self.km.label(Act::Connect);
            let key = p.layout_no_wrap(shortcut.clone(), FontId::monospace(11.), ACCENT());
            let show_key = !shortcut.is_empty() && g.size().x + key.size().x + 72. < rect.width();
            let key_width = if show_key { key.size().x + 22. } else { 0. };
            let button = Rect::from_center_size(center - vec2(0., 2.), vec2(g.size().x + key_width + 28., 30.));
            let r = ui.interact(button, ui.id().with("idle-open"), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
            r.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, r.enabled(), label));
            let hot = r.hovered() || r.has_focus();
            p.rect(
                button,
                7.,
                ACCENT().gamma_multiply(if hot { 0.19 } else { 0.09 }),
                st(1., ACCENT().gamma_multiply(if hot { 0.8 } else { 0.32 })),
                egui::StrokeKind::Inside,
            );
            p.galley_with_override_text_color(button.left_center() + vec2(14., -g.size().y / 2.), g, ACCENT());
            if show_key {
                let badge = Rect::from_center_size(button.right_center() - vec2(12. + (key.size().x + 10.) / 2., 0.), key.size() + vec2(10., 4.));
                p.rect(badge, 4., BG1(), st(1., LINE_HI()), egui::StrokeKind::Inside);
                p.galley(badge.min + vec2(5., 2.), key, ACCENT());
            }
            if r.clicked() {
                self.toggle_connect();
            }
        } else {
            p.galley(center - g.size() * 0.5, g, TEXT2());
        }
    }

    pub(super) fn serial_layout_button(&mut self, ui: &mut egui::Ui) {
        if preview::is_workbench() && ui.button(if self.s.simple_serial { t("完整工作台") } else { t("简洁串口") }).clicked() {
            self.s.simple_serial = !self.s.simple_serial;
            self.work.layout_changed_at = Some(Instant::now());
            ui.ctx().request_repaint();
        }
    }

    pub(super) fn preview_independent_menu(&mut self, ui: &mut egui::Ui) {
        ui.menu_button(t("独立运行"), |ui| self.independent_items(ui));
    }

    pub(super) fn independent_items(&mut self, ui: &mut egui::Ui) {
        if let Some(mode) = launch_menu(ui) {
            self.launch_independent(mode);
        }
    }

    pub(super) fn launch_independent(&mut self, mode: Mode) {
        if let Err(err) = preview::spawn(mode) {
            self.toast(err.to_string(), ERR());
        }
    }

    pub(super) fn independent_action(&mut self, ui: &mut egui::Ui, mode: Mode) {
        if ui.button(t("独立运行")).clicked() {
            self.launch_independent(mode);
            ui.close_menu();
        }
    }

    pub(super) fn update_preview_serial(&mut self, ctx: &egui::Context) {
        self.use_slot(0);
        self.update_connections();
        self.follow_system_theme(ctx);
        if self.studio.editing(ctx) {
            self.studio_keyboard(ctx);
        } else if !self.run_command_shortcut(ctx) {
            let terminal = self.s.terminal && ctx.memory(|m| m.has_focus(self.tv.id()));
            let acts = self.km.poll(ctx, Scope::Debug, terminal);
            if acts.contains(&Act::ToggleStudio) {
                self.toggle_studio();
            }
            self.shortcuts(ctx, &acts, terminal);
        }
        if let Some((path, replay)) = self.open_log.take() {
            self.load_log_path(&path, replay);
        }
        for path in ctx.input(|i| i.raw.dropped_files.iter().filter_map(|file| file.path.clone()).collect::<Vec<_>>()) {
            if path.is_file() {
                self.load_log_path(&path, false);
            }
        }
        self.update_view();
        self.studio_ui(ctx);
        if !self.studio_full() {
            self.debug_page(ctx);
        }
        self.send_button_dialog(ctx);
        self.log_windows(ctx);
        self.tool_windows(ctx);
        self.paint_toast(ctx);
    }

    pub(super) fn classic_serial_ui(&mut self, ui: &mut egui::Ui, target: SerialTarget, fixed: bool) {
        let id = ui.id().with(self.session_slot);
        let area = ui.available_rect_before_wrap();
        let narrow = area.width() < 720.;
        let short = ui.available_height() < 490.;
        let small = narrow || short;
        let mut show_search = ui.data(|d| d.get_temp::<bool>(id.with("search"))).unwrap_or(false) || self.focus_search || (self.filter_only && !self.search.is_empty());
        if !fixed {
            self.serial_tab_bar(ui);
        }
        let snapshot = self.s.terminal && self.tv.snapshot_open();
        let mut hint_area = ui.available_rect_before_wrap();
        egui::TopBottomPanel::bottom(id.with("controls"))
            .frame(egui::Frame::new().fill(BG1()).inner_margin(egui::Margin::symmetric(8, 4)))
            .show_inside(ui, |ui| {
                hint_area.max.y = ui.max_rect().top() - 8.;
                ui.spacing_mut().item_spacing = vec2(6.0, 3.0);
                if !self.s.terminal && self.classic_tags_visible() {
                    ui.horizontal(|ui| self.tag_strip(ui));
                }
                if !small && !snapshot {
                    ui.horizontal_wrapped(|ui| {
                        self.classic_file_controls(ui);
                        if !self.s.terminal {
                            ui.separator();
                            self.classic_display_controls(ui, &mut show_search);
                        }
                    });
                }
                ui.horizontal_wrapped(|ui| {
                    if !narrow {
                        ui.label(t("串口号"));
                    }
                    self.serial_device_choice(ui, target);
                    let label = if self.serial_open_pending() {
                        t("取消")
                    } else if self.conn.is_some() {
                        t("关闭串口")
                    } else if self.reconnect.is_some() {
                        t("取消重连")
                    } else {
                        t("打开串口")
                    };
                    let enabled = self.autobaud.is_none() && (self.conn.is_some() || self.reconnect.is_some() || !self.s.port.is_empty());
                    let button = if self.conn.is_some() || self.reconnect.is_some() {
                        egui::Button::new(RichText::new(label).strong().color(TEXT())).fill(BG2()).stroke(st(1., LINE_HI()))
                    } else {
                        egui::Button::new(RichText::new(label).strong().color(ON_ACCENT())).fill(ACCENT())
                    };
                    if ui.add_enabled(enabled, button).on_hover_text(self.km.label(Act::Connect)).clicked() {
                        self.toggle_connect();
                    }
                    if snapshot {
                        self.tv.snapshot_button(ui);
                        pill(ui, t("只读"), VIOLET());
                        self.classic_counts(ui);
                        return;
                    }
                    if !narrow {
                        self.identity_picker(ui);
                    }
                    if small {
                        ui.menu_button(t("串口参数"), |ui| self.classic_parameters(ui));
                    }
                    let commands = if narrow {
                        icon_button(ui, Icon::Commands, t("快捷命令面板  Ctrl+J"), self.classic_commands)
                    } else {
                        ui.selectable_label(self.classic_commands, t("多条字符串"))
                    };
                    if commands.clicked() {
                        self.classic_commands = !self.classic_commands;
                    }
                    ui.menu_button(t("更多"), |ui| {
                        if small {
                            ui.menu_button(t("文件"), |ui| self.classic_file_controls(ui));
                            if !self.s.terminal {
                                ui.menu_button(t("显示"), |ui| self.classic_display_controls(ui, &mut show_search));
                            }
                            self.serial_layout_button(ui);
                            ui.separator();
                        }
                        self.classic_more(ui);
                    });
                    if small && !self.s.terminal {
                        for (icon, tip) in [
                            (Icon::Search, t("搜索日志")),
                            (if self.paused { Icon::Play } else { Icon::Pause }, if self.paused { t("继续") } else { t("暂停") }),
                            (Icon::Trash, t("清屏")),
                        ] {
                            if icon_button(
                                ui,
                                icon,
                                tip,
                                match icon {
                                    Icon::Search => show_search,
                                    Icon::Play => true,
                                    _ => false,
                                },
                            )
                            .clicked()
                            {
                                match icon {
                                    Icon::Search => {
                                        show_search = !show_search;
                                        self.focus_search = show_search;
                                        if !show_search {
                                            self.clear_classic_search();
                                        }
                                    }
                                    Icon::Trash => self.clear(),
                                    _ => self.toggle_pause(),
                                }
                            }
                        }
                    } else if !small {
                        self.serial_layout_button(ui);
                    }
                });
                if snapshot {
                    return;
                }
                if show_search && !self.s.terminal {
                    self.classic_search(ui, &mut show_search);
                }
                if !self.s.terminal {
                    if small {
                        self.classic_sender(ui, true, hint_area);
                    } else {
                        ui.separator();
                        // Measure both columns from their controls. A vertical separator that
                        // consumes the previous panel height makes the bottom panel grow each frame.
                        ui.allocate_ui_with_layout(vec2(ui.available_width(), 0.0), Layout::left_to_right(Align::Min), |ui| {
                            let parameters = ui.vertical(|ui| self.classic_parameters(ui)).response.rect;
                            ui.add_space(8.0);
                            ui.painter().vline(parameters.right() + 4.0, parameters.y_range(), st(1.0, LINE()));
                            ui.vertical(|ui| self.classic_sender(ui, false, hint_area));
                        });
                    }
                }
                ui.horizontal_wrapped(|ui| self.classic_counts(ui));
            });
        ui.data_mut(|d| d.insert_temp(id.with("search"), show_search));

        if self.classic_commands && !snapshot {
            if narrow {
                let mut open = true;
                let mut action = None;
                egui::Window::new(t("多条字符串"))
                    .id(id.with("command-window"))
                    .open(&mut open)
                    .default_pos(area.min + vec2(8., 8.))
                    .constrain_to(area)
                    .default_width(275.0)
                    .max_width((area.width() - 20.).max(120.0))
                    .max_height((area.height() - 50.0).max(80.0))
                    .show(ui.ctx(), |ui| action = self.dock_ui(ui));
                self.classic_commands = open;
                self.handle_dock_action(action);
            } else {
                let result = egui::SidePanel::right(id.with("commands"))
                    .resizable(true)
                    .default_width(252.0)
                    .width_range(218.0..=(ui.available_width() * 0.45).max(218.0))
                    .frame(egui::Frame::new().fill(BG1()).inner_margin(7))
                    .show_inside(ui, |ui| self.dock_ui(ui));
                self.handle_dock_action(result.inner);
            }
        }
        egui::CentralPanel::default().frame(egui::Frame::new().fill(BG1()).inner_margin(3)).show_inside(ui, |ui| {
            if self.s.terminal {
                self.term_view(ui);
            } else if self.plot.lab.visible {
                self.instrument_pane(ui);
            } else {
                self.serial_notice(ui);
                let rect = if self.s.plot.on { self.plot_split(ui) } else { ui.available_rect_before_wrap() };
                let mut log = ui.new_child(egui::UiBuilder::new().max_rect(rect).id_salt(("classic-log", self.session_slot)));
                self.log_view(&mut log);
            }
        });
    }

    fn classic_file_controls(&mut self, ui: &mut egui::Ui) {
        if ui
            .add_enabled_ui(self.xf.run.is_none(), |ui| toolbar_action(ui, Icon::Folder, t("打开文件"), false, ACCENT()))
            .inner
            .clicked()
        {
            if let Some(path) = crate::diagnostics::file_dialog().pick_file() {
                self.xf.path = Some(path);
            }
        }
        if let Some(path) = &self.xf.path {
            let name = path.file_name().unwrap_or_default().to_string_lossy();
            ui.label(RichText::new(truncate(&name, 22)).small()).on_hover_text(path.display().to_string());
        }
        ui.menu_button(t("发送文件"), |ui| {
            ui.set_width((ui.ctx().screen_rect().width() - 32.0).clamp(160.0, 390.0));
            ui.label(RichText::new(&self.s.port).strong().color(TEXT()));
            self.file_send_controls(ui);
        });
        if toolbar_action(ui, Icon::Save, t("保存日志"), false, ACCENT()).on_hover_text(self.km.label(Act::LogSave)).clicked() {
            self.save();
        }
        if self.s.terminal {
            self.tv.snapshot_button(ui);
            if self.tv.snapshot_open() {
                return;
            }
            if toolbar_action(ui, Icon::Copy, t("复制整屏"), false, ACCENT()).clicked() {
                ui.ctx().copy_text(self.tv.screen_text());
                self.toast(t("已复制整屏"), OK());
                self.tv.focus_req = true;
            }
            if toolbar_action(ui, Icon::Trash, t("清屏"), false, ERR()).on_hover_text(t("清屏并重置终端（不影响设备）")).clicked() {
                self.tv.reset();
                self.tv.focus_req = true;
            }
        } else if toolbar_action(ui, Icon::Trash, t("清除窗口"), false, ERR()).on_hover_text(self.km.label(Act::LogClear)).clicked() {
            self.clear();
        }
    }

    fn classic_display_controls(&mut self, ui: &mut egui::Ui, show_search: &mut bool) {
        if !crate::preview::is_workbench()
            && toolbar_action(ui, Icon::Relations, "AI", self.studio.open, ACCENT())
                .on_hover_text(self.km.label(Act::ToggleStudio))
                .clicked()
        {
            self.toggle_studio();
        }
        let mut hex = self.s.view == ViewMode::Hex;
        if ui.checkbox(&mut hex, t("HEX 显示")).changed() {
            self.s.view = if hex { ViewMode::Hex } else { ViewMode::Text };
            self.view_dirty = true;
        }
        ui.checkbox(&mut self.s.wrap_log, t("自动换行"));
        if toolbar_action(ui, Icon::Chart, t("波形"), self.s.plot.on, VIOLET()).clicked() {
            self.s.plot.on = !self.s.plot.on;
        }
        if !self.s.plot.on && self.plot.recording() {
            self.wave_menu(ui);
        }
        let (icon, label) = if self.paused { (Icon::Play, t("继续")) } else { (Icon::Pause, t("暂停")) };
        if toolbar_action(ui, icon, label, self.paused, WARN()).on_hover_text(self.km.label(Act::LogPause)).clicked() {
            self.toggle_pause();
        }
        if toolbar_action(ui, Icon::Search, t("搜索日志"), *show_search, ACCENT())
            .on_hover_text(self.km.label(Act::LogFind))
            .clicked()
        {
            *show_search = !*show_search;
            self.focus_search = *show_search;
            if !*show_search {
                self.clear_classic_search();
            }
        }
    }

    fn clear_classic_search(&mut self) {
        self.search.clear();
        self.search_hit = None;
        self.view_dirty = true;
    }

    fn classic_search(&mut self, ui: &mut egui::Ui, show: &mut bool) {
        ui.horizontal_wrapped(|ui| {
            let search = ui.add(
                egui::TextEdit::singleline(&mut self.search)
                    .hint_text(t("搜索日志"))
                    .desired_width((ui.available_width() - 218.).clamp(64., 300.)),
            );
            if std::mem::take(&mut self.focus_search) {
                search.request_focus();
            }
            if search.has_focus() {
                focus_ring(ui, search.rect, R_WIDGET.nw as f32, ACCENT());
            }
            if search.changed() {
                self.search_hit = None;
                self.view_dirty = true;
            }
            if search.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                self.find_next(ui.input(|i| i.modifiers.shift));
                search.request_focus();
            } else if search.lost_focus() && ui.input(|i| i.key_pressed(Key::Escape)) {
                self.clear_classic_search();
                *show = false;
            }
            search.clone().on_hover_text(t("回车：下一个    Shift+回车：上一个"));
            for (back, arrow, tip) in [(true, "↑", t("上一个  Shift+Enter")), (false, "↓", t("下一个  Enter"))] {
                if ui.add_enabled(!self.search.is_empty(), egui::Button::new(arrow)).on_hover_text(tip).clicked() {
                    self.find_next(back);
                    search.request_focus();
                }
            }
            if ui.checkbox(&mut self.filter_only, t("只看匹配")).changed() {
                self.view_dirty = true;
                self.search_hit = None;
            }
            if icon_button(ui, Icon::Close, t("清空搜索"), false).clicked() {
                if self.search.is_empty() {
                    *show = false;
                } else {
                    self.clear_classic_search();
                    search.request_focus();
                }
            }
            if !self.search.is_empty() && ui.available_width() >= 100. {
                if self.filter_only && !self.view_dirty {
                    ui.label(RichText::new(tf("{} 行", &[&self.rows().0])).small().color(ACCENT()));
                } else if let Some(id) = self.search_hit.filter(|&id| id >= self.buf.dropped) {
                    ui.label(RichText::new(tf("第 {} 行", &[&(id + 1)])).small().color(TEXT2()));
                }
            }
        });
    }

    pub(super) fn classic_parameters(&mut self, ui: &mut egui::Ui) {
        let locked = self.conn.is_some() || self.autobaud.is_some() || self.reconnect.is_some();
        let read_only = |ui: &mut egui::Ui, text: &str| {
            ui.add_sized(vec2(96.0, ui.spacing().interact_size.y), egui::Label::new(RichText::new(text).color(TEXT())).halign(Align::Min))
                .on_hover_text(t("断开后可修改串口参数"));
        };
        egui::Grid::new(ui.id().with("parameters")).spacing([10.0, 3.0]).show(ui, |ui| {
            ui.label(t("波特率"));
            if locked {
                read_only(ui, &self.s.cfg.baud.to_string());
            } else {
                egui::ComboBox::from_id_salt("baud").width(96.0).selected_text(self.s.cfg.baud.to_string()).show_ui(ui, |ui| {
                    for &rate in COMMON_BAUDS {
                        if ui.selectable_value(&mut self.s.cfg.baud, rate, rate.to_string()).changed() {
                            self.baud_text = rate.to_string();
                        }
                    }
                    if ui.add(egui::DragValue::new(&mut self.s.cfg.baud).range(1..=u32::MAX)).changed() {
                        self.baud_text = self.s.cfg.baud.to_string();
                    }
                    if ui.add_enabled(!self.s.port.is_empty(), egui::Button::new(t("⚡ 自动"))).clicked() {
                        self.start_autobaud();
                        ui.close_menu();
                    }
                });
            }
            ui.end_row();
            for (label, value, options) in [
                (t("数据位"), &mut self.s.cfg.data_bits, &[(5, "5"), (6, "6"), (7, "7"), (8, "8")][..]),
                (t("停止位"), &mut self.s.cfg.stop_bits, &[(1, "1"), (2, "2")][..]),
                (t("校验"), &mut self.s.cfg.parity, &[(0, t("无")), (1, t("奇 Odd")), (2, t("偶 Even"))][..]),
                (t("流控"), &mut self.s.cfg.flow, &[(0, t("无")), (1, t("软件")), (2, t("硬件"))][..]),
            ] {
                ui.label(label);
                let current = options.iter().find(|(n, _)| n == value).map_or("?", |(_, name)| *name);
                if locked {
                    read_only(ui, current);
                } else {
                    egui::ComboBox::from_id_salt(label).width(96.0).selected_text(current).show_ui(ui, |ui| {
                        for &(n, text) in options {
                            ui.selectable_value(value, n, text);
                        }
                    });
                }
                ui.end_row();
            }
        });
    }

    fn classic_sender(&mut self, ui: &mut egui::Ui, small: bool, hint_area: Rect) {
        if !small {
            ui.spacing_mut().item_spacing = vec2(9.0, 7.0);
            ui.horizontal_wrapped(|ui| {
                self.classic_signals(ui);
                ui.add_space(4.0);
                self.send_preview_menu(ui);
                self.command_strip(ui);
            });
        }
        ui.horizontal_wrapped(|ui| {
            if ui.add_enabled(self.can_send() || self.repeat, egui::Checkbox::new(&mut self.repeat, t("定时发送"))).changed() {
                self.last_repeat = Instant::now() - Duration::from_secs(3600);
            }
            ui.add(egui::DragValue::new(&mut self.s.repeat_ms).range(10..=3_600_000).suffix(" ms"));
            ui.checkbox(&mut self.s.hex_send, t("HEX 发送"));
            ui.add_enabled_ui(!self.s.hex_send, |ui| {
                egui::ComboBox::from_id_salt("line-ending").width(60.0).selected_text(self.line_ending().name()).show_ui(ui, |ui| {
                    for ending in [LineEnding::None, LineEnding::Lf, LineEnding::Cr, LineEnding::CrLf] {
                        ui.selectable_value(&mut self.s.line_ending, ending, ending.name());
                    }
                });
            });
        });
        let send_id = ui.make_persistent_id("send");
        let focused = ui.memory(|m| m.has_focus(send_id));
        ui.horizontal(|ui| {
            let send_width = (ui.painter().layout_no_wrap(t("发送").into(), FontId::new(13., bold()), TEXT()).size().x + 24.).max(if small { 54. } else { 74. });
            let w = (ui.available_width() - send_width - 14. - ui.spacing().item_spacing.x).max(24.0);
            let field = egui::Frame::new()
                .fill(BG0())
                .stroke(st(1.0, LINE_HI()))
                .corner_radius(R_WIDGET)
                .inner_margin(egui::Margin::symmetric(4, if small { 4 } else { 9 }))
                .show(ui, |ui| {
                    self.command_editor(ui, send_id, focused, w, hint_area);
                });
            self.sender_outline(ui, field.response.rect, send_id, R_WIDGET, self.s.target_color());
            let send = egui::Button::new(RichText::new(t("发送")).strong().color(ON_ACCENT()))
                .fill(ACCENT())
                .min_size(vec2(send_width, if small { 26.0 } else { 36.0 }));
            if ui.add_enabled(self.can_send(), send).clicked() {
                self.send_input(false);
            }
        });
    }

    fn classic_signals(&mut self, ui: &mut egui::Ui) {
        if ui.checkbox(&mut self.s.dtr, "DTR").changed() {
            if let Some(c) = &self.conn {
                let _ = c.cmd.send(Cmd::SetDtr(self.s.dtr));
            }
        }
        if ui.checkbox(&mut self.s.rts, "RTS").changed() {
            if let Some(c) = &self.conn {
                let _ = c.cmd.send(Cmd::SetRts(self.s.rts));
            }
        }
    }

    fn classic_more(&mut self, ui: &mut egui::Ui) {
        ui.menu_button(t("按级别筛选"), |ui| self.tag_menu(ui));
        ui.menu_button(t("串口自动录制"), |ui| self.record_menu(ui));
        if let Some(key) = self.s.identity_key() {
            ui.menu_button(t("设备身份色"), |ui| self.s.identities.menu(ui, &key));
        }
        self.serial_recovery_buttons(ui, true);
        if ui.checkbox(&mut self.s.terminal, t("终端")).changed() {
            self.tv.focus_req = self.s.terminal;
            ui.close_menu();
        }
        if ui.checkbox(&mut self.s.auto_reconnect, t("自动重连")).changed() {
            self.auto_reconnect_changed();
        }
        if self.s.terminal && self.repeat && ui.button(t("停止定时发送")).clicked() {
            self.repeat = false;
        }
        ui.checkbox(&mut self.auto_scroll, t("自动滚动"));
        ui.checkbox(&mut self.s.show_ts, t("时间戳"));
        ui.checkbox(&mut self.s.multiline, t("多行输入"));
        if self.s.hex_send {
            check_combo(ui, &mut self.s.send_check);
        }
        ui.menu_button(t("信号线"), |ui| self.classic_signals(ui));
        ui.menu_button(t("常用命令"), |ui| {
            ui.set_min_width(220.);
            self.quick_send_buttons(ui);
            self.send_preview_menu(ui);
        });
        ui.menu_button(t("编码"), |ui| {
            for encoding in Encoding::ALL {
                if ui.selectable_value(&mut self.s.encoding, encoding, encoding.name()).changed() {
                    self.tag_state.invalidate();
                    self.buf.rerender(encoding);
                    self.view_dirty = true;
                }
            }
        });
        if preview::is_workbench() {
            self.preview_independent_menu(ui);
        }
    }

    fn classic_counts(&mut self, ui: &mut egui::Ui) {
        if self.s.terminal && !self.tv.snapshot_open() {
            self.serial_backspace_ui(ui);
        }
        for (label, count, color) in [("TX", self.tx_bytes, VIOLET()), ("RX", self.rx_bytes, ACCENT())] {
            ui.label(
                RichText::new(format!("{label} {count}"))
                    .font(FontId::new(11.5, mono_bold()))
                    .color(if count > 0 { color } else { TEXT3() }),
            );
        }
        let (state, color) = if !self.serial_port_present(&self.s.port) && self.reconnect.is_some() {
            (t("设备丢失，等待重连"), TEXT3())
        } else if !self.serial_port_present(&self.s.port) && self.conn.is_none() {
            (t("设备丢失"), TEXT3())
        } else if self.reconnect.is_some() {
            (t("等待设备重新插入…"), TEXT3())
        } else if self.autobaud.is_some() {
            (t("正在识别波特率"), WARN())
        } else if self.serial_open_pending() {
            (t("正在连接…"), WARN())
        } else if self.conn.is_some() {
            (t("已连接"), OK())
        } else {
            (t("未连接"), TEXT3())
        };
        let (dot, _) = ui.allocate_exact_size(vec2(8., 12.), Sense::hover());
        ui.painter().circle_filled(dot.center(), 3., color);
        ui.colored_label(color, state);
        if self.paused && !self.s.terminal {
            if ui
                .small_button(RichText::new(tf("已暂停，缓冲 {}", &[&human_bytes(self.pause_buf.len() as u64)])).color(WARN()))
                .clicked()
            {
                self.toggle_pause();
            }
        }
        if self.s.terminal && !self.tv.snapshot_open() && self.can_send() && !ui.memory(|m| m.has_focus(self.tv.id())) {
            if ui.link(t("点击这里，键盘输入会直接发给设备")).clicked() {
                self.tv.focus_req = true;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classic_layout_is_the_upgrade_default_and_remembers_full_mode() {
        let mut settings: Settings = serde_json::from_str(r#"{"preview_simple_serial":false}"#).unwrap();
        assert!(settings.simple_serial);
        settings.simple_serial = false;
        let restored: Settings = serde_json::from_value(serde_json::to_value(settings).unwrap()).unwrap();
        assert!(!restored.simple_serial);
    }

    #[test]
    fn classic_find_wraps_after_history_eviction_and_clear_restores_rx() {
        let cc = eframe::CreationContext::_new_kittest(egui::Context::default());
        let settings = Settings {
            auto_update: false,
            telemetry: false,
            ..Default::default()
        };
        let mut app = App::with_settings(&cc, settings, vec![], vec![]);
        app.buf = LogBuf::new(3);
        app.search = "csq".into();
        app.filter_only = true;
        app.view_dirty = true;
        for line in ["+CSQ: 18,99", "OK", "+CSQ: 27,99"] {
            app.buf.push_line(Dir::Rx, line.as_bytes().to_vec(), Encoding::Utf8);
        }
        app.update_view();
        assert_eq!(app.rows().0, 2);
        app.find_next(false);
        assert_eq!(app.search_hit, Some(0));
        for line in ["OK", "+CSQ: 29,99"] {
            app.buf.push_line(Dir::Rx, line.as_bytes().to_vec(), Encoding::Utf8);
        }
        app.update_view();
        app.find_next(true);
        assert_eq!(app.search_hit, Some(4));
        app.find_next(false);
        assert_eq!(app.search_hit, Some(2));
        app.clear_classic_search();
        app.update_view();
        assert_eq!(app.rows().0, 3);
        assert_eq!(app.buf.get(3).unwrap().plain, "OK");
        assert!(app.search_hit.is_none());
    }

    #[test]
    fn serial_completions_fit_above_the_controls_in_a_short_pane() {
        let ctx = egui::Context::default();
        let cc = eframe::CreationContext::_new_kittest(ctx.clone());
        let mut app = App::with_settings(
            &cc,
            Settings {
                port: "COM17".into(),
                auto_update: false,
                telemetry: false,
                ..Default::default()
            },
            vec![],
            vec![],
        );
        app.send_text = "AT+C".into();
        app.focus_send = true;
        let mut shapes = vec![];
        for _ in 0..8 {
            let raw = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(410., 365.))),
                ..Default::default()
            };
            shapes = ctx.run(raw, |ctx| app.debug_page(ctx)).shapes;
        }
        let locate = |needle: &str| {
            shapes
                .iter()
                .find_map(|s| match &s.shape {
                    Shape::Text(text) if text.galley.text().contains(needle) => Some(s.clip_rect.intersect(s.shape.visual_bounding_rect())),
                    _ => None,
                })
                .unwrap_or_else(|| panic!("missing {needle}"))
        };
        let suggestion = locate("AT+CSQ");
        assert!(suggestion.is_positive() && suggestion.bottom() < locate("COM17").top());
        assert!(locate(t("↑↓ 选择    Tab 补全")).bottom() < locate("COM17").top());
    }

    #[test]
    fn classic_log_stays_above_port_and_send_controls_when_resized() {
        let ctx = egui::Context::default();
        let cc = eframe::CreationContext::_new_kittest(ctx.clone());
        let settings = Settings {
            port: "COM17".into(),
            auto_update: false,
            telemetry: false,
            ..Default::default()
        };
        let mut app = App::with_settings(&cc, settings, vec![], vec![]);
        app.buf.push_line(Dir::Rx, b"test-receive-data".to_vec(), app.s.encoding);
        app.send_text = "AT+TEST".into();
        for (width, height) in [(1100.0, 680.0), (480.0, 370.0), (325.0, 270.0)] {
            let raw = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(width, height))),
                ..Default::default()
            };
            let mut shapes = Vec::new();
            for _ in 0..60 {
                shapes = ctx.run(raw.clone(), |ctx| app.debug_page(ctx)).shapes;
            }
            let locate = |needle: &str| {
                shapes
                    .iter()
                    .find_map(|entry| match &entry.shape {
                        Shape::Text(text) if text.galley.job.text.contains(needle) => {
                            let rect = Rect::from_min_size(text.pos, text.galley.size());
                            assert!(entry.clip_rect.contains(rect.center()), "{needle} clipped at {width}×{height}: {rect:?}, {:?}", entry.clip_rect);
                            Some(rect)
                        }
                        _ => None,
                    })
                    .unwrap_or_else(|| panic!("{needle} missing at {width}×{height}"))
            };
            let receive = locate("test-receive-data");
            let port = locate("COM17");
            let input = locate("AT+TEST");
            assert!(receive.bottom() < port.top() && port.bottom() < input.top(), "{receive:?} {port:?} {input:?}");
            assert!(port.top() > height * 0.35, "receive pane collapsed at {width}×{height}: {port:?}");
            assert!(receive.top() >= 0.0 && input.right() <= width && input.bottom() <= height);
        }
    }
}
