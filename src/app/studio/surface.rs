//! The three placements host the same conversation and grants. The project
//! gets the remaining egui panel rectangle, including during a live resize.
use super::*;

#[derive(Clone, Copy, PartialEq, Eq, Default)]
enum Place {
    #[default]
    Dock,
    Wide,
    Window,
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum LayoutKind {
    Right(f32),
    Bottom(f32),
    Full,
}

fn layout_for(size: egui::Vec2, expand: bool) -> LayoutKind {
    if !expand && size.x >= 780. {
        LayoutKind::Right((size.x - 420.).min(780.))
    } else if !expand && size.y >= 680. {
        LayoutKind::Bottom(size.y - 328.)
    } else {
        LayoutKind::Full
    }
}

#[derive(Default)]
pub(super) struct Surface {
    place: Place,
    pinned: bool,
    full: bool,
    dock_covers_project: bool,
    last_chat: Tab,
    focus: Option<(egui::ViewportId, egui::LayerId, Rect)>,
}
impl Surface {
    pub(super) fn begin_frame(&mut self, available: egui::Vec2) {
        self.full = false;
        self.dock_covers_project = layout_for(available, false) == LayoutKind::Full;
        self.focus = None;
    }
    pub(super) fn editing(&self, ctx: &egui::Context) -> bool {
        let Some((viewport, layer, bounds)) = self.focus else { return false };
        // The project and the assistant can share egui's background layer.
        ctx.viewport_id() == viewport
            && ctx
                .memory(|m| m.focused())
                .and_then(|id| ctx.read_response(id))
                .is_some_and(|r| r.layer_id == layer && bounds.intersects(r.rect))
    }
}

impl App {
    pub(in crate::app) fn studio_full(&self) -> bool {
        self.studio.surface.full
    }
    pub(in crate::app) fn toggle_studio(&mut self) {
        self.studio.open = !self.studio.open;
        if self.studio.open && self.studio.tab == Tab::Ask {
            self.studio.ask.focus_input();
        }
        self.ctx.request_repaint();
    }
    pub(in crate::app) fn studio_keyboard(&mut self, ctx: &egui::Context) {
        let shortcuts = self.km.bindings(Act::ToggleStudio);
        let mut toggle = false;
        ctx.input_mut(|i| {
            i.events.retain(|event| {
                if let egui::Event::Key {
                    key,
                    modifiers,
                    pressed: true,
                    repeat: false,
                    ..
                } = event
                {
                    let pressed = keymap::Combo::from_event(*key, *modifiers);
                    if shortcuts.iter().any(|c| c.as_slice() == [pressed]) {
                        toggle = true;
                        return false;
                    }
                }
                true
            })
        });
        if toggle {
            self.toggle_studio();
        }
    }
    fn place_chat(&mut self, place: Place, pinned: bool) {
        self.studio.surface.place = place;
        self.studio.surface.pinned = place == Place::Window && pinned;
        self.studio.open = true;
        self.ctx.request_repaint();
    }
    pub(in crate::app) fn studio_launch_menu(&mut self, ui: &mut egui::Ui) {
        for (name, place, pin) in [
            (t("停靠到主窗口"), Place::Dock, false),
            (t("弹出独立窗口"), Place::Window, false),
            (t("窗口置顶"), Place::Window, true),
            (t("展开对话"), Place::Wide, false),
        ] {
            if ui.button(name).clicked() {
                self.place_chat(place, pin);
                ui.close_menu();
            }
        }
    }
    pub(in crate::app) fn studio_reveal_project(&mut self) {
        // Polling runs before the first panel of the frame. At that point
        // begin_frame has cleared "full", so use the available root size too.
        if self.studio.surface.place == Place::Window && !self.ctx.embed_viewports() {
            self.ctx.send_viewport_cmd_to(egui::ViewportId::ROOT, egui::ViewportCommand::Focus);
        } else {
            if self.studio.surface.dock_covers_project {
                self.studio.open = false;
            } else if self.studio.surface.place == Place::Wide {
                self.place_chat(Place::Dock, false);
            }
        }
        self.ctx.request_repaint();
    }
    fn chat_panel(&mut self, ui: &mut egui::Ui) {
        let rect = ui.max_rect();
        // Children paint inside fixed rectangles. Occupy the entire panel so
        // egui persists the dragged width/height instead of its minimum.
        ui.set_min_size(rect.size());
        ui.set_clip_rect(ui.clip_rect().intersect(rect));
        self.studio.surface.focus = Some((ui.ctx().viewport_id(), ui.layer_id(), rect));
        self.studio_content(ui);
    }
    pub(super) fn show_studio_surface(&mut self, ctx: &egui::Context) {
        let frame = egui::Frame::new().fill(BG1());
        let place = self.studio.surface.place;
        if place == Place::Window && !ctx.embed_viewports() {
            let level = if self.studio.surface.pinned { egui::WindowLevel::AlwaysOnTop } else { egui::WindowLevel::Normal };
            let builder = egui::ViewportBuilder::default()
                .with_title("QCCOM · AI")
                .with_inner_size([490., 720.])
                .with_min_inner_size([340., 370.])
                .with_window_level(level);
            ctx.show_viewport_immediate(egui::ViewportId::from_hash_of("qccom-chat"), builder, |vctx, _| {
                if vctx.input(|i| i.viewport().close_requested()) {
                    self.studio.open = false;
                } else {
                    self.studio_keyboard(vctx);
                    egui::CentralPanel::default().frame(frame).show(vctx, |ui| self.chat_panel(ui));
                }
            });
            return;
        }
        let size = ctx.available_rect().size();
        match layout_for(size, place == Place::Wide) {
            LayoutKind::Right(max) => {
                egui::SidePanel::right("studio-right")
                    .resizable(true)
                    .default_width((size.x * 0.34).clamp(380., 540.).min(max))
                    .width_range(360.0..=max)
                    .frame(frame)
                    .show_separator_line(true)
                    .show(ctx, |ui| self.chat_panel(ui));
            }
            LayoutKind::Bottom(max) => {
                egui::TopBottomPanel::bottom("studio-bottom")
                    .resizable(true)
                    .default_height(372.0_f32.min(max))
                    .height_range(344.0..=max)
                    .frame(frame)
                    .show_separator_line(true)
                    .show(ctx, |ui| self.chat_panel(ui));
            }
            LayoutKind::Full => {
                self.studio.surface.full = true;
                egui::CentralPanel::default().frame(frame).show(ctx, |ui| self.chat_panel(ui));
            }
        }
    }
    pub(super) fn studio_header(&mut self, ui: &mut egui::Ui) {
        let page = self.studio.tab;
        let place = self.studio.surface.place;
        let pinned = self.studio.surface.pinned;
        let chat = matches!(page, Tab::Agent | Tab::Ask);
        if chat {
            self.studio.surface.last_chat = page;
        }
        ui.spacing_mut().item_spacing.x = 3.;
        if !chat {
            if icon_button(ui, Icon::Back, t("返回对话"), false).clicked() {
                if page == Tab::Pilot && self.studio.pilot.completed() {
                    self.deliver_pilot();
                } else if page == Tab::Models {
                    self.exit_connection();
                } else {
                    self.studio.tab = self.studio.surface.last_chat;
                    self.studio.pending = None;
                }
            }
        } else if page == Tab::Agent {
            if icon_button(ui, Icon::Back, t("返回对话"), false).clicked() {
                self.studio.tab = Tab::Ask;
            }
        } else if self.studio.agent.has_task() {
            if icon_button(ui, Icon::History, t("继续上次对话"), false).clicked() {
                self.studio.tab = Tab::Agent;
            }
        }
        ui.label(RichText::new("AI").strong().size(17.).color(ACCENT()));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if icon_button(ui, Icon::Close, t("关闭"), false).clicked() {
                self.studio.open = false;
                self.ctx.request_repaint();
            }
            let tip = if pinned { t("取消置顶") } else { t("窗口置顶") };
            if icon_button(ui, Icon::Pin, tip, pinned).clicked() {
                self.place_chat(Place::Window, !pinned);
            }
            if place == Place::Dock {
                if icon_button(ui, Icon::PopOut, t("弹出独立窗口"), false).clicked() {
                    self.place_chat(Place::Window, false);
                }
                if !self.studio_full() && icon_button(ui, Icon::Maximize, t("展开对话"), false).clicked() {
                    self.place_chat(Place::Wide, false);
                }
            } else if icon_button(ui, Icon::DockRight, t("停靠到主窗口"), false).clicked() {
                self.place_chat(Place::Dock, false);
            }
            let space = ui.available_size();
            ui.allocate_ui_with_layout(space, Layout::left_to_right(Align::Center), |ui| {
                if page == Tab::Models {
                    ui.add(egui::Label::new(t("模型设置")).truncate());
                } else {
                    let model = self.studio.profile.model.trim();
                    let name = if model.is_empty() { t("模型设置") } else { model };
                    if ui
                        .add(egui::Button::new(RichText::new(format!(" {name}  ▾")).size(13.)).frame(false).truncate())
                        .on_hover_text(t("模型设置"))
                        .clicked()
                    {
                        self.open_connection();
                    }
                }
            });
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn navigation_reveals_the_project_even_before_the_first_chat_panel_is_drawn() {
        let mut app = crate::app::studio::tests::fixture();
        for (space, visible) in [(vec2(625., 480.), false), (vec2(902., 620.), true), (vec2(610., 772.), true)] {
            for place in [Place::Wide, Place::Dock] {
                app.studio.open = true;
                app.studio.surface.place = place;
                app.studio.surface.begin_frame(space);
                assert!(!app.studio_full());
                app.studio_reveal_project();
                assert_eq!(app.studio.open, visible);
                if visible {
                    assert!(app.studio.surface.place == Place::Dock);
                }
            }
        }
    }
    #[test]
    fn reserve_room_for_the_project_on_each_axis() {
        for x in [430., 750., 780., 860., 1280., 1920.] {
            for y in [540., 680., 870.] {
                match layout_for(vec2(x, y), false) {
                    LayoutKind::Right(w) => assert!(w >= 360. && x - w >= 420.),
                    LayoutKind::Bottom(h) => assert!(h >= 344. && y - h >= 328.),
                    LayoutKind::Full => assert!(x < 780. && y < 680.),
                }
                assert_eq!(layout_for(vec2(x, y), true), LayoutKind::Full);
            }
        }
    }
}
