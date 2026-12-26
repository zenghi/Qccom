//! 副页面的界面：右侧 / 底部的停靠区、标题栏、分隔条、独立窗口、拖动停靠、
//! 来回切页的提示条、状态栏上的格局图标和提示。

use super::toolbox::Tool;
use super::work::{DetachedGeometry, DockPos, DragPane, DropAt, Pane, Strength, DEFAULT_FRAC, MIN_SIDE};
use super::*;

const TITLE_H: f32 = 30.0;

// Reserve enough space for a connection row, a working log/editor and its
// sender. A side pane also needs a title. Only the user's drag changes frac.
const MIN_BODY: f32 = 310.;
pub(super) fn placement(size: egui::Vec2, preferred: DockPos) -> Option<DockPos> {
    let right = size.x >= MIN_SIDE * 2. && size.y >= MIN_BODY + TITLE_H;
    let bottom = size.y >= 2. * MIN_BODY + TITLE_H && size.x >= MIN_SIDE;
    match preferred {
        DockPos::Right if right => Some(DockPos::Right),
        DockPos::Bottom if bottom => Some(DockPos::Bottom),
        _ if right => Some(DockPos::Right),
        _ if bottom => Some(DockPos::Bottom),
        _ => None,
    }
}

impl App {
    // Returns true when the side occupies the entire workspace this frame.
    pub(super) fn dock_panel(&mut self, ctx: &egui::Context, acts: &[Act]) -> bool {
        self.work.tabbed = false;
        self.work.rect = None;
        let Some(p) = self.side_pane() else {
            self.work.detached_launch = None;
            return false;
        };
        if self.work.detached {
            self.detached_window(ctx, p, acts);
            return false;
        }
        self.work.detached_launch = None;
        let avail = ctx.available_rect();
        let position = placement(avail.size(), self.work.pos);
        if position.is_none() && !self.work.side_maximized {
            self.work.tabbed = true;
            self.workspace_tabs(ctx, p);
            if !self.work.focus_side || self.side_pane().is_none() {
                return false;
            }
        }
        if self.work.side_maximized || self.work.tabbed {
            egui::CentralPanel::default().frame(egui::Frame::NONE).show(ctx, |ui| {
                self.work.rect = Some(ui.max_rect());
                ui.push_id("work-side", |ui| {
                    if self.work.tabbed {
                        if let Some(page) = self.side_pane() {
                            self.render_pane(ui, page, acts);
                        }
                    } else {
                        self.side_frame(ui, acts);
                    }
                });
            });
            return true;
        }
        let right = position == Some(DockPos::Right);
        let (total, min, max) = if right {
            (avail.width(), MIN_SIDE, avail.width() - MIN_SIDE)
        } else {
            (avail.height(), MIN_BODY + TITLE_H, avail.height() - MIN_BODY)
        };
        let size = (self.work.frac * total).clamp(min, max);
        // Reserve the final size immediately. Drawing at an animated fraction
        // used to overwrite widget sizes with widths as small as zero.
        let frame = egui::Frame::new().fill(BG0());
        let mut close = false;
        let mut render = |ui: &mut egui::Ui| {
            let rect = ui.max_rect();
            self.work.rect = Some(rect);
            let mut body = rect;
            if right {
                body.min.x += 6.;
            } else {
                body.min.y += 6.;
            }
            let mut child = ui.new_child(egui::UiBuilder::new().id_salt("work-side").max_rect(body));
            child.set_clip_rect(body.intersect(ui.clip_rect()));
            self.side_frame(&mut child, acts);
            close = self.splitter(ui, rect, total, right, max / total);
        };
        if right {
            egui::SidePanel::right("work-dock-r")
                .exact_width(size)
                .resizable(false)
                .show_separator_line(false)
                .frame(frame)
                .show(ctx, &mut render);
        } else {
            egui::TopBottomPanel::bottom("work-dock-b")
                .exact_height(size)
                .resizable(false)
                .show_separator_line(false)
                .frame(frame)
                .show(ctx, &mut render);
        }
        if close {
            self.close_side();
        }
        false
    }

    fn workspace_tabs(&mut self, ctx: &egui::Context, side: Pane) {
        egui::TopBottomPanel::top("compact-workspace")
            .frame(egui::Frame::new().fill(BG1()).inner_margin(egui::Margin::symmetric(7, 4)))
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 4.;
                    let main = match self.main_pane() {
                        Some(Pane::Debug) if matches!(side, Pane::Serial(_)) => self.pane_label(Pane::Serial(self.selected_serial)),
                        Some(p) => self.pane_label(p),
                        None => t("设置").to_owned(),
                    };
                    let width = ((ui.available_width() - 106.) / 2.).clamp(70., 220.);
                    for (target, label) in [(false, main), (true, self.pane_label(side))] {
                        let active = self.work.focus_side == target;
                        let btn = egui::Button::new(RichText::new(&label).color(if active { ACCENT() } else { TEXT2() }).strong())
                            .selected(active)
                            .truncate();
                        let r = ui.add_sized(vec2(width, 27.), btn).on_hover_text(label);
                        if r.clicked() {
                            self.work.focus_side = target;
                            self.work.serial_devices_side = target && self.serial_split_active();
                            ctx.request_repaint();
                        }
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if icon_button(ui, Icon::Close, t("收起副页面"), false).clicked() {
                            self.close_side();
                        }
                        if icon_button(ui, Icon::PopOut, t("弹出成独立窗口（放到第二块屏幕）"), false).clicked() {
                            self.work.detached = true;
                            self.work.focus_side = false;
                        }
                        ui.menu_button("⋯", |ui| {
                            egui::ScrollArea::vertical().max_height(240.).show(ui, |ui| {
                                for (i, tab) in self.work.tabs.clone().into_iter().enumerate() {
                                    if ui.selectable_label(self.work.cur == i, self.pane_label(tab)).clicked() {
                                        self.select_side_tab(i);
                                        self.work.focus_side = true;
                                        self.work.serial_devices_side = self.serial_split_active();
                                        ui.close_menu();
                                    }
                                }
                                ui.separator();
                                if ui.button(t("和主页面互换")).clicked() {
                                    self.swap_side();
                                    ui.close_menu();
                                }
                            });
                        })
                        .response
                        .on_hover_text(t("选择标签"));
                    });
                });
            });
    }

    /// 主副之间的分隔条：拖动调比例，双击回到默认，拖到太窄就收起。返回是否要收起
    fn splitter(&mut self, ui: &mut egui::Ui, rect: Rect, total: f32, right: bool, max_fraction: f32) -> bool {
        let strip = if right {
            Rect::from_min_max(rect.min, pos2(rect.left() + 5.0, rect.bottom()))
        } else {
            Rect::from_min_max(rect.min, pos2(rect.right(), rect.top() + 5.0))
        };
        let r = ui.interact(strip, ui.id().with("work-split"), Sense::click_and_drag());
        let hot = r.hovered() || r.dragged();
        let p = ui.painter();
        if right {
            p.vline(rect.left() + 0.5, rect.y_range(), st(1.0, if hot { ACCENT().gamma_multiply(0.7) } else { LINE() }));
        } else {
            p.hline(rect.x_range(), rect.top() + 0.5, st(1.0, if hot { ACCENT().gamma_multiply(0.7) } else { LINE() }));
        }
        let color = if hot || self.work.focus_side { ACCENT() } else { TEXT3() };
        let half = if right { vec2(0., 16.) } else { vec2(16., 0.) };
        p.line_segment([strip.center() - half, strip.center() + half], st(2.5, color));
        if hot {
            ui.ctx().set_cursor_icon(if right { egui::CursorIcon::ResizeHorizontal } else { egui::CursorIcon::ResizeVertical });
        }
        let r = r.on_hover_text(t("拖动调整大小，双击恢复默认"));
        if r.double_clicked() {
            self.work.frac = DEFAULT_FRAC;
        }
        if r.dragged() {
            if let Some(h) = ui.input(|i| i.pointer.interact_pos()) {
                let size = if right { rect.right() - h.x } else { rect.bottom() - h.y };
                self.work.frac = (size / total).clamp(0.12, max_fraction.clamp(0.12, 1.0));
                if size < 100.0 {
                    // 拖得太窄：松手就收起，先给个暗示
                    ui.painter().rect_filled(rect, 0.0, shade(60));
                }
            }
        }
        if r.drag_stopped() {
            if let Some(h) = ui.input(|i| i.pointer.interact_pos()) {
                let size = if right { rect.right() - h.x } else { rect.bottom() - h.y };
                if size < 100.0 {
                    self.work.frac = DEFAULT_FRAC;
                    return true;
                }
            }
        }
        false
    }

    /// 副页面：标题栏 + 内容
    fn side_frame(&mut self, ui: &mut egui::Ui, acts: &[Act]) {
        egui::TopBottomPanel::top("work-title")
            .exact_height(TITLE_H)
            .show_separator_line(true)
            .frame(egui::Frame::new().fill(BG1()).inner_margin(egui::Margin { left: 8, right: 6, top: 0, bottom: 0 }))
            .show_inside(ui, |ui| self.side_title(ui, false));
        egui::CentralPanel::default().frame(egui::Frame::NONE).show_inside(ui, |ui| {
            if let Some(p) = self.side_pane() {
                self.render_pane(ui, p, acts);
            }
        });
    }

    /// 标题栏：标签（多个时）+ ⇄ ⬌ ↗ ×
    fn side_title(&mut self, ui: &mut egui::Ui, detached: bool) {
        let focus = self.work.focus_side;
        let mut pick = None;
        let mut close_tab = None;
        let mut resize = false;
        ui.horizontal_centered(|ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            let tabs = self.work.tabs.clone();
            let multi = tabs.len() > 1;
            let controls = if detached {
                3.0
            } else if self.work.side_maximized {
                2.0
            } else {
                5.0
            };
            let width = (ui.available_width() - 24.0 * controls - 4.0).max(8.0);
            ui.allocate_ui_with_layout(vec2(width, TITLE_H - 2.0), Layout::left_to_right(Align::Center), |ui| {
                if multi {
                    ui.menu_button("▾", |ui| {
                        ui.set_max_height(300.0);
                        egui::ScrollArea::vertical().show(ui, |ui| {
                            for (i, &tab) in tabs.iter().enumerate() {
                                if ui.selectable_label(i == self.work.cur, self.pane_label(tab)).clicked() {
                                    pick = Some(i);
                                    ui.close_menu();
                                }
                            }
                        });
                    })
                    .response
                    .on_hover_text(t("选择标签"));
                }
                egui::ScrollArea::horizontal()
                    .id_salt("side-tab-strip")
                    .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
                    .show(ui, |ui| {
                        ui.horizontal_centered(|ui| {
                            for (i, tab) in tabs.iter().enumerate() {
                                let on = i == self.work.cur;
                                let name = self.pane_label(*tab);
                                let font = FontId::proportional(12.5);
                                let gw = ui.painter().layout_no_wrap(name.clone(), font.clone(), TEXT()).size().x;
                                let w = gw + 34.0 + if multi { 18.0 } else { 0.0 };
                                let (r, resp) = ui.allocate_exact_size(vec2(w, TITLE_H - 6.0), Sense::click_and_drag());
                                let key = ui.id().with("visible-side-tab");
                                if on && ui.data_mut(|d| d.get_temp::<Pane>(key)) != Some(*tab) {
                                    ui.scroll_to_rect(r, None);
                                    ui.data_mut(|d| d.insert_temp(key, *tab));
                                }
                                let pt = ui.painter();
                                if on && glass_enabled() {
                                    glass_surface(pt, r, 6., BG2(), focus || multi);
                                } else if on && multi {
                                    pt.rect_filled(r, CornerRadius::same(5), BG3());
                                } else if resp.hovered() {
                                    pt.rect_filled(r, CornerRadius::same(5), tint(6));
                                }
                                let col = if on {
                                    if focus {
                                        ACCENT()
                                    } else {
                                        TEXT2()
                                    }
                                } else {
                                    TEXT3()
                                };
                                draw_icon(pt, Rect::from_center_size(pos2(r.left() + 13.0, r.center().y), vec2(14.0, 14.0)), tab.icon(), col);
                                pt.text(pos2(r.left() + 26.0, r.center().y), Align2::LEFT_CENTER, &name, font, if on { TEXT() } else { TEXT2() });
                                if multi {
                                    let xr = Rect::from_center_size(pos2(r.right() - 11.0, r.center().y), vec2(14.0, 14.0));
                                    let over = ui.input(|i| i.pointer.hover_pos()).is_some_and(|h| xr.contains(h));
                                    if resp.hovered() || on {
                                        draw_icon(ui.painter(), xr.shrink(3.0), Icon::Close, if over { TEXT() } else { TEXT3() });
                                    }
                                    if resp.clicked() && over {
                                        close_tab = Some(i);
                                    } else if resp.clicked() {
                                        pick = Some(i);
                                    }
                                } else if resp.clicked() {
                                    pick = Some(i);
                                }
                                if resp.middle_clicked() {
                                    close_tab = Some(i);
                                }
                                if resp.double_clicked() && !detached {
                                    pick = Some(i);
                                    resize = true;
                                }
                                if !detached && resp.drag_started() {
                                    if let Some(h) = ui.input(|i| i.pointer.press_origin()) {
                                        self.work.drag = Some(DragPane {
                                            pane: *tab,
                                            from: h,
                                            live: false,
                                            file: None,
                                            own: true,
                                        });
                                    }
                                }
                                if let Pane::Serial(slot) = *tab {
                                    identity::stripe(ui, r, self.s.identities.serial_color(self.serial_port_for(slot)));
                                    resp.context_menu(|ui| self.serial_pane_menu(ui, slot, detached));
                                }
                                resp.on_hover_text(name);
                            }
                        });
                    });
            });
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 0.0;
                let small = |ui: &mut egui::Ui, icon: Icon, tip: &str| {
                    let (r, resp) = ui.allocate_exact_size(vec2(24.0, 24.0), Sense::click());
                    if resp.hovered() {
                        ui.painter().rect_filled(r, CornerRadius::same(5), BG3());
                    }
                    draw_icon(ui.painter(), r.shrink(5.0), icon, if resp.hovered() { TEXT() } else { TEXT3() });
                    resp.on_hover_text(tip)
                };
                let (k_toggle, k_bottom, k_right, k_swap) = (
                    self.km.label(Act::SideToggle),
                    self.km.label(Act::SideBottom),
                    self.km.label(Act::SideRight),
                    self.km.label(Act::SideSwap),
                );
                if small(ui, Icon::Close, &format!("{}  {}", t("收起副页面"), k_toggle)).clicked() {
                    if detached {
                        self.work.detached = false;
                    }
                    self.close_side();
                }
                if !detached {
                    let (icon, tip) = if self.work.side_maximized {
                        (Icon::Restore, t("还原面板大小"))
                    } else {
                        (Icon::Maximize, t("最大化面板"))
                    };
                    if small(ui, icon, tip).clicked() {
                        resize = true;
                    }
                    if self.work.side_maximized {
                        return;
                    }
                }
                if detached {
                    if small(ui, Icon::DockRight, t("放回主窗口")).clicked() {
                        self.work.detached = false;
                    }
                } else {
                    if small(ui, Icon::PopOut, t("弹出成独立窗口（放到第二块屏幕）")).clicked() {
                        self.work.detached = true;
                    }
                    let (icon, tip, to) = match placement(ui.ctx().available_rect().size(), self.work.pos).unwrap_or(self.work.pos) {
                        DockPos::Right => (Icon::DockBottom, format!("{}  {}", t("放到下方"), k_bottom), DockPos::Bottom),
                        DockPos::Bottom => (Icon::DockRight, format!("{}  {}", t("放到右边"), k_right), DockPos::Right),
                    };
                    if placement(ui.ctx().available_rect().size(), to) == Some(to) && small(ui, icon, &tip).clicked() {
                        self.work.pos = to;
                    }
                }
                if small(ui, Icon::Swap, &format!("{}  {}", t("和主页面互换"), k_swap)).clicked() {
                    self.swap_side();
                }
            });
        });
        if let Some(i) = pick {
            self.nav_manual();
            self.select_side_tab(i);
            self.work.focus_side = true;
            self.work.serial_devices_side = self.serial_split_active();
        }
        if let Some(i) = close_tab {
            self.close_side_tab(i);
        } else if resize {
            self.toggle_side_size();
        }
    }

    /// 在一块区域里画某个页面（副页面、独立窗口）
    pub(super) fn render_pane(&mut self, ui: &mut egui::Ui, p: Pane, acts: &[Act]) {
        match p {
            Pane::Debug => self.with_slot(0, |app| app.serial_debug_in(ui, true, false)),
            Pane::Serial(slot) => {
                if self.serial_tabs.contains(&slot) {
                    self.with_session(slot, |app| app.serial_debug_in(ui, true, true));
                }
            }
            Pane::Code => {
                let km = &self.km;
                self.code.ui_in(ui, acts, km, true);
            }
            Pane::Files => {
                egui::CentralPanel::default().frame(egui::Frame::new().fill(BG1())).show_inside(ui, |ui| {
                    self.code.files_ui(ui, false);
                });
            }
            Pane::Git => {
                self.refresh_git_unsaved();
                self.gitv.sensitive.clone_from(&self.code.s.sensitive);
                self.gitv.ui_in(ui, acts, true);
            }
            Pane::Compare => self.cmpv.ui_in(ui),
            Pane::Community => self.comm.ui_in(ui, true),
            Pane::Tool(tool) => self.tool_pane(ui, tool),
        }
    }

    /// 副页面里的工具：临时把「当前工具」换成它来画，画完换回去
    fn tool_pane(&mut self, ui: &mut egui::Ui, tool: Tool) {
        let keep_tool = self.s.tb.tool;
        let keep_api = self.s.api_mode;
        let keep_page = self.page;
        self.s.tb.tool = tool;
        self.s.api_mode = tool == Tool::Api;
        let slot = Pane::Tool(tool).slot().or((tool == Tool::Api).then_some(0));
        match slot {
            Some(k) => self.with_slot(k, |app| app.toolbox_in(ui, true)),
            None => self.toolbox_in(ui, true),
        }
        let after = self.s.tb.tool;
        self.s.api_mode = keep_api;
        if after != tool || self.page != keep_page {
            // 工具里跳到了别的工具或页面（比如电路里导出 VCD）：照常切过去
            if after == tool {
                self.s.tb.tool = keep_tool;
            }
        } else {
            self.s.tb.tool = keep_tool;
        }
    }

    /// 临时换进第 k 个会话来画，画完换回去
    pub(super) fn with_slot(&mut self, k: usize, f: impl FnOnce(&mut Self)) {
        self.with_session(self.target_slot(k), f);
    }

    pub(super) fn with_session<R>(&mut self, k: usize, f: impl FnOnce(&mut Self) -> R) -> R {
        let cur = self.session_slot;
        if k == cur {
            return f(self);
        }
        self.quiet_session(k);
        self.update_view();
        let result = f(self);
        self.quiet_session(cur);
        result
    }

    /// 副页面弹出成独立窗口
    pub(super) fn detached_viewport_id() -> egui::ViewportId {
        egui::ViewportId::from_hash_of("qccom-side")
    }

    fn detached_window(&mut self, ctx: &egui::Context, p: Pane, acts: &[Act]) {
        self.work.rect = None;
        let id = Self::detached_viewport_id();
        let title = format!("QCCOM · {}", self.pane_label(p));
        let geometry = *self.work.detached_launch.get_or_insert_with(|| self.work.detached_geometry.unwrap_or_default());
        let mut builder = egui::ViewportBuilder::default().with_title(title).with_inner_size(geometry.size).with_min_inner_size([320.0, 240.0]);
        if let Some([x, y]) = geometry.position {
            builder = builder.with_position(pos2(x, y));
        }
        let ctx2 = ctx.clone();
        let mut back = false;
        ctx2.show_viewport_immediate(id, builder, |vctx, class| {
            if class != egui::ViewportClass::Embedded {
                let geometry = vctx.input(|i| {
                    let view = i.viewport();
                    if view.minimized == Some(true) {
                        return None;
                    }
                    let size = view.inner_rect?.size();
                    let position = view.outer_rect.map(|rect| [rect.min.x, rect.min.y]);
                    DetachedGeometry { position, size: [size.x, size.y] }.valid()
                });
                if let Some(geometry) = geometry {
                    self.work.detached_geometry = Some(geometry);
                }
            }
            egui::TopBottomPanel::top("work-title-x")
                .exact_height(TITLE_H)
                .frame(egui::Frame::new().fill(BG1()).inner_margin(egui::Margin { left: 8, right: 6, top: 0, bottom: 0 }))
                .show(vctx, |ui| self.side_title(ui, true));
            egui::CentralPanel::default().frame(egui::Frame::NONE).show(vctx, |ui| {
                if let Some(p) = self.side_pane() {
                    // 窗口里有焦点时键盘归它
                    let focused = vctx.input(|i| i.focused);
                    let local_actions;
                    let actions = if focused && class != egui::ViewportClass::Embedded {
                        if p.serial_slot(self.selected_serial).is_some() && vctx.input(|i| i.pointer.any_pressed()) {
                            self.work.serial_devices_side = true;
                        }
                        local_actions = self.pane_shortcuts(vctx, Some(p), vec![]);
                        &local_actions[..]
                    } else if focused {
                        acts
                    } else {
                        &[]
                    };
                    ui.push_id("work-side", |ui| self.render_pane(ui, p, actions));
                }
            });
            self.log_tag_window(vctx);
            if vctx.input(|i| i.viewport().close_requested()) {
                back = true;
            }
        });
        if back && !ctx.input(|input| input.viewport().close_requested()) {
            // 关掉独立窗口 = 放回主窗口
            self.work.detached = false;
        }
    }

    // ------------------------------------------------------------ 拖动停靠

    /// 拖动源（活动栏图标、工具标签、文件标签）每帧调用：按住拖超过 8 像素就开始
    pub(super) fn drag_source(&mut self, resp: &egui::Response, p: Pane, file: Option<PathBuf>) {
        if resp.drag_started() {
            if let Some(h) = resp.ctx.input(|i| i.pointer.press_origin()) {
                self.work.drag = Some(DragPane {
                    pane: p,
                    from: h,
                    live: false,
                    file,
                    own: false,
                });
            }
        }
    }

    /// 正在拖：判断放在哪；松手执行；Esc 取消
    pub(super) fn drag_overlay(&mut self, ctx: &egui::Context) {
        let Some(d) = &mut self.work.drag else { return };
        let (pos, down, esc) = ctx.input(|i| (i.pointer.hover_pos(), i.pointer.primary_down(), i.key_pressed(Key::Escape)));
        if esc || (pos.is_none() && !down) {
            self.work.drag = None;
            return;
        }
        let Some(pos) = pos else { return };
        if !d.live && pos.distance(d.from) > 8.0 {
            d.live = true;
        }
        let live = d.live;
        let pane = d.pane;
        let own = d.own;
        let file = d.file.clone();
        if !live {
            if !down {
                self.work.drag = None;
            }
            return;
        }
        if matches!(pane, Pane::Serial(_)) && self.work.serial_tab_rect.is_some_and(|r| r.contains(pos)) {
            if !down {
                self.work.drag = None;
            }
            return;
        }
        ctx.set_cursor_icon(egui::CursorIcon::Grabbing);
        let area = self.work.main_rect.unwrap_or_else(|| ctx.available_rect());
        let full = ctx.screen_rect();
        // 在活动栏上 = 取消
        let on_bar = pos.x < full.left() + 48.0;
        let at = if on_bar {
            None
        } else if pos.x > full.right() - 120.0 || (own && self.work.pos == DockPos::Right && self.work.rect.is_some_and(|r| r.contains(pos))) {
            Some(DropAt::Right)
        } else if pos.y > full.bottom() - 140.0 {
            Some(DropAt::Bottom)
        } else if area.contains(pos) {
            Some(DropAt::Center)
        } else {
            None
        };
        // 文件标签只能拖到右边（拆分编辑器）
        let at = if file.is_some() { at.filter(|a| *a == DropAt::Right) } else { at };
        let painter = ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, egui::Id::new("work-drag")));
        if let Some(a) = at {
            let main = self.work.main_rect.unwrap_or(full);
            // 已经有副页面在那个位置：预览就是它
            let cur_side = self.work.rect.filter(|_| !self.work.tabs.is_empty());
            let (r, text) = match a {
                DropAt::Right if file.is_none() && cur_side.is_some() && self.work.pos == DockPos::Right => (cur_side.unwrap(), t("放在右边")),
                DropAt::Bottom if cur_side.is_some() && self.work.pos == DockPos::Bottom => (cur_side.unwrap(), t("放在下方")),
                DropAt::Right => (
                    Rect::from_min_max(pos2(main.right() - main.width() * 0.38, main.top()), main.max),
                    if file.is_some() { t("在右边拆分") } else { t("放在右边") },
                ),
                DropAt::Bottom => (Rect::from_min_max(pos2(main.left(), main.bottom() - main.height() * 0.38), main.max), t("放在下方")),
                DropAt::Center => (main.shrink(24.0), t("在这里打开")),
            };
            painter.rect(
                r.shrink(4.0),
                CornerRadius::same(10),
                ACCENT().gamma_multiply(0.10),
                st(1.5, ACCENT().gamma_multiply(0.7)),
                egui::StrokeKind::Inside,
            );
            painter.text(r.center(), Align2::CENTER_CENTER, text, FontId::proportional(15.0), ACCENT());
        }
        // 指针旁边的小卡片
        let name = match &file {
            Some(f) => f.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default(),
            None => self.pane_label(pane),
        };
        let g = painter.layout_no_wrap(name, FontId::proportional(12.5), TEXT());
        let card = Rect::from_min_size(pos + vec2(14.0, 12.0), vec2(g.size().x + 36.0, 26.0));
        painter.rect(card, CornerRadius::same(6), BG2(), st(1.0, LINE_HI()), egui::StrokeKind::Inside);
        draw_icon(&painter, Rect::from_center_size(pos2(card.left() + 14.0, card.center().y), vec2(14.0, 14.0)), pane.icon(), ACCENT());
        painter.galley(pos2(card.left() + 26.0, card.center().y - g.size().y / 2.0), g, TEXT());
        ctx.request_repaint();
        if down {
            return;
        }
        // 松手
        self.work.drag = None;
        let Some(a) = at else { return };
        if let Some(f) = file {
            self.code.split_with(&f);
            return;
        }
        match a {
            DropAt::Right | DropAt::Bottom => {
                let pos = if a == DropAt::Right { DockPos::Right } else { DockPos::Bottom };
                if let Pane::Serial(slot) = pane {
                    self.open_serial_side(slot, pos, false);
                } else if self.main_pane() == Some(pane) {
                    // 把主页面拖出去：上一个页面回到主区域
                    let prev = self.work.switches.iter().rev().map(|x| x.0).find(|p| *p != pane && *p != Pane::Files);
                    match prev {
                        Some(prev) => {
                            self.goto_pane(prev);
                            self.open_side(pane, Some(pos), true);
                        }
                        None => self.toast(t("先打开另一个页面，再把这个拖到旁边"), WARN()),
                    }
                } else {
                    self.open_side(pane, Some(pos), true);
                }
            }
            DropAt::Center => {
                if own && !matches!(pane, Pane::Serial(_)) {
                    self.swap_side();
                } else {
                    self.nav_manual();
                    self.goto_pane(pane);
                }
            }
        }
    }

    /// 活动栏 / 工具标签的右键菜单：在右边打开、在下方打开
    pub(super) fn side_menu(&mut self, ui: &mut egui::Ui, p: Pane) {
        let main = self.main_pane() == Some(p);
        ui.add_enabled_ui(!main, |ui| {
            if menu_item(ui, t("在右边打开"), "") {
                self.open_side(p, Some(DockPos::Right), true);
                ui.close_menu();
            }
            if menu_item(ui, t("弹出成独立窗口（放到第二块屏幕）"), "") {
                self.open_side(p, None, true);
                if self.side_pane() == Some(p) {
                    self.work.side_maximized = false;
                    self.work.detached = true;
                }
                ui.close_menu();
            }
            if menu_item(ui, t("在下方打开"), "") {
                self.open_side(p, Some(DockPos::Bottom), true);
                ui.close_menu();
            }
        });
        if main {
            ui.label(RichText::new(t("正在主区域显示")).small().color(TEXT3()));
        }
    }

    // ------------------------------------------------------------ 状态栏

    /// 状态栏左边：「↳ 日志里有 HardFault · 在代码旁看」
    pub(super) fn work_chip(&mut self, ui: &mut egui::Ui) {
        if self.work.focus {
            ui.add_space(8.0);
            ui.label(RichText::new(t("专注")).small().color(VIOLET()))
                .on_hover_text(format!("{}  {}", t("专注模式：暂停自动弹出副页面"), self.km.label(Act::FocusMode)));
        }
        let Some(c) = &self.work.chip else { return };
        ui.add_space(10.0);
        let text = format!("↳ {}", c.text);
        let r = ui.add(
            egui::Button::new(RichText::new(text).size(11.5).color(ACCENT()))
                .fill(ACCENT().gamma_multiply(0.10))
                .corner_radius(CornerRadius::same(9))
                .min_size(vec2(0.0, 18.0)),
        );
        let r = r.on_hover_text(t("点一下在旁边打开；右键忽略"));
        if r.clicked() {
            self.take_chip();
        }
        if r.secondary_clicked() {
            self.work.chip = None;
        }
    }

    /// 状态栏右边的布局入口。
    pub(super) fn work_status(&mut self, ui: &mut egui::Ui) {
        let icon = match (self.work.tabs.is_empty(), self.work.pos) {
            (true, _) => Icon::Split,
            (false, DockPos::Right) => Icon::DockRight,
            (false, DockPos::Bottom) => Icon::DockBottom,
        };
        let (r, resp) = ui.allocate_exact_size(vec2(22.0, 18.0), Sense::click());
        if resp.hovered() {
            ui.painter().rect_filled(r, CornerRadius::same(4), BG3());
        }
        draw_icon(ui.painter(), r.shrink2(vec2(4.0, 2.0)), icon, if self.work.tabs.is_empty() { TEXT3() } else { ACCENT() });
        let pop = egui::Id::new("work-layout-pop");
        let resp = resp.on_hover_text(t("格局和布局方案"));
        if resp.clicked() {
            ui.memory_mut(|m| m.toggle_popup(pop));
        }
        egui::popup::popup_above_or_below_widget(ui, pop, &resp, egui::AboveOrBelow::Above, egui::PopupCloseBehavior::CloseOnClickOutside, |ui| {
            ui.set_min_width(250.0);
            egui::ScrollArea::vertical()
                .max_height((ui.ctx().screen_rect().height() - 76.).max(130.))
                .show(ui, |ui| self.layout_menu(ui));
        });
    }

    /// 四种格局 + 方案
    pub(super) fn layout_menu(&mut self, ui: &mut egui::Ui) {
        ui.label(RichText::new(t("格局")).size(11.5).color(TEXT3()));
        ui.add_space(4.0);
        let side = !self.work.tabs.is_empty();
        let term = self.shells.s.open;
        let cur = match (side, self.work.pos, term) {
            (false, _, _) => 0,
            (true, DockPos::Right, false) => 1,
            (true, DockPos::Bottom, _) => 2,
            (true, DockPos::Right, true) => 3,
        };
        let mut pick = None;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            for (i, name) in [t("单页"), t("左右"), t("上下"), t("三区")].iter().enumerate() {
                let (r, resp) = ui.allocate_exact_size(vec2(54.0, 54.0), Sense::click());
                let p = ui.painter();
                let on = i == cur;
                p.rect_filled(
                    r,
                    CornerRadius::same(6),
                    if on {
                        ACCENT().gamma_multiply(0.14)
                    } else if resp.hovered() {
                        BG3()
                    } else {
                        BG1()
                    },
                );
                let b = Rect::from_min_size(r.min + vec2(9.0, 7.0), vec2(36.0, 26.0));
                let c = if on { ACCENT() } else { TEXT3() };
                p.rect_stroke(b, 3.0, st(1.0, c), egui::StrokeKind::Inside);
                let fill = c.gamma_multiply(0.45);
                match i {
                    1 => {
                        p.rect_filled(Rect::from_min_max(pos2(b.right() - 13.0, b.top() + 2.0), b.max - vec2(2.0, 2.0)), 1.0, fill);
                    }
                    2 => {
                        p.rect_filled(Rect::from_min_max(pos2(b.left() + 2.0, b.bottom() - 10.0), b.max - vec2(2.0, 2.0)), 1.0, fill);
                    }
                    3 => {
                        p.rect_filled(Rect::from_min_max(pos2(b.right() - 13.0, b.top() + 2.0), pos2(b.right() - 2.0, b.bottom() - 10.0)), 1.0, fill);
                        p.rect_filled(Rect::from_min_max(pos2(b.left() + 2.0, b.bottom() - 8.0), b.max - vec2(2.0, 2.0)), 1.0, c.gamma_multiply(0.25));
                    }
                    _ => {}
                }
                p.text(
                    pos2(r.center().x, r.bottom() - 9.0),
                    Align2::CENTER_CENTER,
                    *name,
                    FontId::proportional(11.0),
                    if on { TEXT() } else { TEXT2() },
                );
                if resp.clicked() {
                    pick = Some(i);
                }
            }
        });
        if let Some(i) = pick {
            match i {
                0 => self.close_side(),
                1 | 3 => {
                    self.set_dock_pos(DockPos::Right);
                    self.shells.s.open = i == 3;
                }
                _ => self.set_dock_pos(DockPos::Bottom),
            }
        }
        ui.add_space(8.0);
        ui.separator();
        ui.label(RichText::new(t("布局方案")).size(11.5).color(TEXT3()));
        let mut apply = None;
        let mut del = None;
        let proj = self.work.proj_key.clone();
        let proj_default = self.s.work.proj_scheme.get(&proj).cloned();
        let n_builtin = super::work::builtin_schemes(self.shells.s.open).len();
        for (i, sc) in self.all_schemes().iter().enumerate() {
            ui.horizontal(|ui| {
                let star = proj_default.as_deref() == Some(sc.name.as_str());
                let label = if star { format!("{}  ★", sc.name) } else { sc.name.clone() };
                if ui.add(egui::Button::new(RichText::new(label).size(12.5)).frame(false)).clicked() {
                    apply = Some(sc.name.clone());
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if i >= n_builtin && ui.add(egui::Button::new(RichText::new("×").color(TEXT3())).frame(false)).on_hover_text(t("删除")).clicked() {
                        del = Some(sc.name.clone());
                    }
                    if !proj.is_empty() {
                        let tip = if star {
                            t("取消：打开这个工程时用这个方案")
                        } else {
                            t("打开这个工程时用这个方案")
                        };
                        if ui
                            .add(egui::Button::new(RichText::new(if star { "★" } else { "☆" }).color(if star { WARN() } else { TEXT3() })).frame(false))
                            .on_hover_text(tip)
                            .clicked()
                        {
                            if star {
                                self.s.work.proj_scheme.remove(&proj);
                            } else {
                                self.s.work.proj_scheme.insert(proj.clone(), sc.name.clone());
                            }
                        }
                    }
                });
            });
        }
        if let Some(n) = apply {
            self.apply_scheme(&n);
            ui.memory_mut(|m| m.close_popup());
        }
        if let Some(n) = del {
            self.s.work.schemes.retain(|s| s.name != n);
        }
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            let id = egui::Id::new("work-scheme-name");
            let mut name: String = ui.memory(|m| m.data.get_temp(id)).unwrap_or_default();
            let r = ui.add(egui::TextEdit::singleline(&mut name).hint_text(t("保存当前布局…")).desired_width(150.0));
            let enter = r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
            if ui.button(t("保存")).clicked() || enter {
                self.save_scheme(&name);
                name.clear();
            }
            ui.memory_mut(|m| m.data.insert_temp(id, name));
        });
        ui.add_space(4.0);
        ui.separator();
        if menu_item(ui, t("重置布局（回到单页）"), "") {
            self.reset_layout();
            ui.memory_mut(|m| m.close_popup());
        }
        let mut f = self.work.focus;
        if ui.checkbox(&mut f, t("专注模式：暂停自动弹出")).changed() {
            self.work.focus = f;
        }
    }

    // ------------------------------------------------------------ 来回切页提示

    pub(super) fn pair_toast(&mut self, ctx: &egui::Context) {
        let Some(age) = self.work.pair.as_ref().map(|h| h.at.elapsed().as_secs_f32()) else { return };
        let hover_id = egui::Id::new("work-pair-hover");
        let hovered: bool = ctx.memory(|m| m.data.get_temp(hover_id)).unwrap_or(false);
        if age > 8.0 && !hovered {
            self.work.pair = None;
            return;
        }
        if hovered {
            // 鼠标停在上面时不消失：重新计时
            if let Some(h) = &mut self.work.pair {
                h.at = Instant::now() - Duration::from_secs(2);
            }
        }
        let a = ((8.0 - age).min(1.0) * (age * 6.0).min(1.0)).clamp(0.0, 1.0);
        let a = if hovered { 1.0 } else { a };
        let Some((main, other, ask_off)) = self.work.pair.as_ref().map(|h| (h.main, h.other, h.ask_off)) else {
            return;
        };
        let screen = ctx.screen_rect();
        let mut yes = false;
        let mut no = false;
        let resp = egui::Area::new(egui::Id::new("work-pair"))
            .order(egui::Order::Foreground)
            .anchor(Align2::CENTER_BOTTOM, vec2(0.0, -64.0))
            .show(ctx, |ui| {
                ui.multiply_opacity(a);
                egui::Frame::new()
                    .fill(BG2())
                    .stroke(st(1.0, LINE_HI()))
                    .corner_radius(CornerRadius::same(10))
                    .shadow(epaint::Shadow {
                        offset: [0, 8],
                        blur: 28,
                        spread: 0,
                        color: shade(140),
                    })
                    .inner_margin(egui::Margin {
                        left: 10,
                        right: 12,
                        top: 8,
                        bottom: 8,
                    })
                    .show(ui, |ui| {
                        ui.set_max_width((screen.width() - 80.0).min(620.0));
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 8.0;
                            // 缩略图：并排后的样子
                            let (r, _) = ui.allocate_exact_size(vec2(44.0, 30.0), Sense::hover());
                            let p = ui.painter();
                            p.rect_stroke(r, 3.0, st(1.0, TEXT3()), egui::StrokeKind::Inside);
                            let split = r.left() + r.width() * 0.6;
                            p.rect_filled(Rect::from_min_max(pos2(split, r.top() + 2.0), r.max - vec2(2.0, 2.0)), 1.0, ACCENT().gamma_multiply(0.5));
                            draw_icon(p, Rect::from_center_size(pos2((r.left() + split) / 2.0, r.center().y), vec2(11.0, 11.0)), main.icon(), TEXT2());
                            if ask_off {
                                ui.label(RichText::new(t("以后都不再提示「放在一起看」？")).size(13.0).color(TEXT()));
                                if ui.add(egui::Button::new(RichText::new(t("都不提醒")).size(12.5))).clicked() {
                                    self.s.work.switch_hint = false;
                                    self.work.pair = None;
                                }
                                if ui.add(egui::Button::new(RichText::new(t("继续提醒")).size(12.5).color(TEXT2())).frame(false)).clicked() {
                                    self.work.pair = None;
                                }
                                return;
                            }
                            ui.label(RichText::new(tf("在{}和{}之间来回切？", &[&main.label(), &other.label()])).size(13.0).color(TEXT()));
                            let b = egui::Button::new(RichText::new(t("放在一起看")).size(12.5).color(BG0())).fill(ACCENT());
                            if ui.add(b).on_hover_text(self.km.label(Act::SideToggle)).clicked() {
                                yes = true;
                            }
                            if ui.add(egui::Button::new(RichText::new(t("不用")).size(12.5).color(TEXT2())).frame(false)).clicked() {
                                no = true;
                            }
                        });
                    });
            })
            .response;
        let over = ctx.input(|i| i.pointer.hover_pos()).is_some_and(|p| resp.rect.contains(p));
        ctx.memory_mut(|m| m.data.insert_temp(hover_id, over));
        ctx.request_repaint_after(Duration::from_millis(60));
        if yes {
            self.accept_pair();
        } else if no {
            self.decline_pair();
        }
    }

    /// 副页面顶栏的打开 / 关闭按钮：不用点开下拉就能开关串口
    pub(super) fn conn_toggle(&mut self, ui: &mut egui::Ui) {
        let net = self.s.transport != Transport::Serial;
        let live = self.conn.is_some();
        let waiting = !live && self.reconnect.is_some();
        let ready = match self.s.transport {
            Transport::Ble => !self.s.net.ble.id.is_empty(),
            Transport::Serial => !self.s.port.is_empty(),
            _ => true,
        };
        let enabled = self.autobaud.is_none() && (ready || live || waiting);
        let (txt, col, tip) = if live && self.connected.is_none() {
            (t("取消"), WARN(), t("正在连接…"))
        } else if live {
            (if net { t("断开") } else { t("关闭") }, ERR(), if net { t("断开连接") } else { t("关闭串口") })
        } else if waiting {
            (t("取消重连"), WARN(), t("不再等设备重新插入"))
        } else {
            (if net { t("连接") } else { t("打开") }, ACCENT(), if net { t("连接") } else { t("打开串口") })
        };
        let b = egui::Button::new(RichText::new(txt).size(12.5).strong().color(if enabled { col } else { TEXT3() }))
            .fill(col.gamma_multiply(if enabled { 0.12 } else { 0.04 }))
            .stroke(st(1.0, col.gamma_multiply(if enabled { 0.55 } else { 0.2 })))
            .min_size(vec2(52.0, 26.0))
            .corner_radius(CornerRadius::same(6));
        if ui.add_enabled(enabled, b).on_hover_text(tip).clicked() {
            self.toggle_connect();
        }
        ui.add_space(4.0);
    }

    /// 打开副页面的入口给其它地方用：自动弹出的封装（按住强度）
    pub(super) fn side_or_page(&mut self, p: Pane, trig: &str, hint: &str) {
        if !self.auto_side(p, trig, Strength::Strong, hint) {
            self.goto_pane(p);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn split_follows_available_area_in_both_directions() {
        use DockPos::*;
        assert_eq!(placement(vec2(1000., 740.), Bottom), Some(Bottom));
        assert_eq!(placement(vec2(1000., 740.), Right), Some(Right));
        assert_eq!(placement(vec2(880., 490.), Bottom), Some(Right));
        assert_eq!(placement(vec2(620., 700.), Right), Some(Bottom));
        assert_eq!(placement(vec2(418., 482.), Right), None);
        assert_eq!(placement(vec2(900., 280.), Right), None);
    }

    #[test]
    fn resizing_through_tabs_preserves_workspace_and_session_draft() {
        let ctx = egui::Context::default();
        let cc = eframe::CreationContext::_new_kittest(ctx.clone());
        let mut app = App::with_settings(
            &cc,
            Settings {
                telemetry: false,
                auto_update: false,
                ..Default::default()
            },
            vec![],
            vec![],
        );
        app.set_page(Page::Debug);
        app.work.frac = 0.42;
        let page = Pane::Tool(Tool::Mqtt);
        app.open_side(page, Some(DockPos::Right), true);
        app.with_slot(page.slot().unwrap(), |a| {
            a.s.net.mqtt.pub_topic = "desk/resizing/test".into();
        });
        let draw = |app: &mut App, size| {
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, size)),
                ..Default::default()
            };
            ctx.run(input, |ctx| {
                let full = app.dock_panel(ctx, &[]);
                app.work.main_rect = (!full).then(|| ctx.available_rect());
                if !full {
                    app.debug_page(ctx);
                }
            })
            .shapes
        };
        for _ in 0..2 {
            draw(&mut app, vec2(1200., 720.));
            assert!(!app.work.tabbed);
            assert!((app.work.rect.unwrap().width() - 504.).abs() <= 1.);
            draw(&mut app, vec2(620., 720.));
            assert!(app.work.rect.unwrap().top() >= 309.);
            app.work.focus_side = false;
            draw(&mut app, vec2(418., 482.));
            assert!(app.work.tabbed && app.work.rect.is_none());
            assert_eq!(app.active_rail_pane(), Some(Pane::Debug));
            app.work.focus_side = true;
            let shapes = draw(&mut app, vec2(418., 482.));
            assert!(app.work.tabbed && app.work.main_rect.is_none());
            assert_eq!(app.active_rail_pane(), Some(page));
            for label in [t("配置"), t("连接"), "desk/resizing/test", t("发布")] {
                assert!(
                    shapes.iter().any(|s| matches!(&s.shape, Shape::Text(text) if text.galley.text()==label)
                        && s.clip_rect.intersect(s.shape.visual_bounding_rect()).is_positive()
                        && s.shape.visual_bounding_rect().bottom() <= 482.),
                    "missing {label}"
                );
            }
            assert_eq!(app.work.pos, DockPos::Right);
            assert_eq!(app.work.frac, 0.42);
            assert_eq!(app.side_pane(), Some(page));
        }
    }
}
