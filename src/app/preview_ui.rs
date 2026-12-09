use super::*;
use crate::preview::{self, Mode};

impl App {
    pub(super) fn preview_serial_visible(&self) -> bool {
        match preview::mode() {
            Some(Mode::Serial) => true,
            Some(Mode::Compare) => false,
            _ => self.s.preview_simple_serial && self.page == Page::Debug,
        }
    }

    pub(super) fn preview_serial_mode_item(&mut self, ui: &mut egui::Ui, simple: bool) {
        if !preview::is_workbench() {
            return;
        }
        if menu_item(ui, t(if simple { "完整工作台" } else { "简洁串口" }), "") {
            self.s.preview_simple_serial = !simple;
            self.work.layout_changed_at = Some(Instant::now());
            ui.close_menu();
            ui.ctx().request_repaint();
        }
    }

    pub(super) fn preview_independent_menu(&mut self, ui: &mut egui::Ui) {
        ui.menu_button(t("独立运行"), |ui| {
            for (label, mode) in [(t("串口调试"), Mode::Serial), (t("文件比较"), Mode::Compare)] {
                if ui.button(label).clicked() {
                    if let Err(err) = preview::spawn(mode) {
                        self.toast(err.to_string(), ERR());
                    }
                    ui.close_menu();
                }
            }
        });
    }

    pub(super) fn update_preview_serial(&mut self, ctx: &egui::Context, frame: &mut eframe::Frame) {
        self.use_slot(0);
        self.update_connections();
        self.follow_system_theme(ctx);
        if preview::is_workbench() {
            self.poll_update(ctx);
            self.shell_menu_notice(ctx);
            self.telemetry_notice(ctx);
            self.shells.poll(ctx.input(|i| i.focused));
        }

        if !self.run_command_shortcut(ctx) {
            let mut acts = self.km.poll(ctx, Scope::Debug, false);
            acts.retain(|act| matches!(act, Act::Connect | Act::LogFind | Act::LogClear | Act::LogSave | Act::LogSelectAll | Act::FocusCmdBar | Act::Quick(_)));
            self.shortcuts(ctx, &acts, false);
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
        egui::TopBottomPanel::top("preview-connection")
            .frame(egui::Frame::new().fill(BG1()).inner_margin(egui::Margin::symmetric(16, 6)))
            .show(ctx, |ui| {
                let title = if preview::mode() == Some(Mode::Serial) { t("独立串口调试") } else { t("串口调试") };
                ui.label(RichText::new(title).font(FontId::new(17.0, bold())).color(TEXT()));
                ui.add_space(4.0);
                self.preview_connection_bar(ui);
            });
        egui::TopBottomPanel::bottom("preview-command")
            .frame(egui::Frame::new().fill(BG1()).inner_margin(egui::Margin::symmetric(16, 8)))
            .show(ctx, |ui| {
                let target = if self.s.port.is_empty() {
                    t("未选择串口").to_owned()
                } else {
                    tf("发送到 {}", &[&self.s.port])
                };
                ui.label(RichText::new(target).small().color(TEXT2()));
                ui.add_space(3.0);
                ui.push_id(self.session_slot, |ui| self.command_bar(ui, true));
            });
        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(BG1()).inner_margin(egui::Margin::symmetric(16, 0)))
            .show(ctx, |ui| {
                self.serial_tab_bar(ui);
                let mut child = ui.new_child(egui::UiBuilder::new().max_rect(ui.available_rect_before_wrap()).id_salt(("preview-log", self.session_slot)));
                self.log_view(&mut child);
            });
        self.send_button_dialog(ctx);
        self.update_card(ctx);
        self.paint_toast(ctx);
        if frame.storage().is_some() {
            self.track_work_layout(ctx);
        }
    }

    fn preview_connection_bar(&mut self, ui: &mut egui::Ui) {
        let ports = self.serial_device_entries();
        let connected = self.can_send();
        let waiting = self.reconnect.is_some();
        let blocked = connected || waiting || self.autobaud.is_some();
        let mut selected_port = None;
        ui.horizontal_wrapped(|ui| {
            let selected = if self.s.port.is_empty() { t("选择串口") } else { &self.s.port };
            egui::ComboBox::from_id_salt("preview-port").width(120.0).selected_text(selected).show_ui(ui, |ui| {
                if ports.is_empty() {
                    ui.label(t("没有可用的串口"));
                }
                for port in &ports {
                    if ui
                        .selectable_label(sess::serial_name_eq(&self.s.port, &port.name), self.serial_choice_label(&port.name, port.name.clone()))
                        .on_hover_text(&port.desc)
                        .clicked()
                    {
                        selected_port = Some(&port.name);
                    }
                }
            });
            ui.add_enabled_ui(!blocked, |ui| {
                let baud = self.s.cfg.baud;
                egui::ComboBox::from_id_salt("preview-baud").width(78.0).selected_text(baud.to_string()).show_ui(ui, |ui| {
                    for &rate in crate::serial::COMMON_BAUDS {
                        ui.selectable_value(&mut self.s.cfg.baud, rate, rate.to_string());
                    }
                });
                if self.s.cfg.baud != baud {
                    self.baud_text = self.s.cfg.baud.to_string();
                }
            });
            let label = if connected {
                t("断开连接")
            } else if waiting {
                t("取消重连")
            } else {
                t("连接")
            };
            let button = egui::Button::new(RichText::new(label).strong().color(if !blocked && !self.s.port.is_empty() { ON_ACCENT() } else { TEXT() }))
                .fill(if !blocked && !self.s.port.is_empty() { ACCENT() } else { BG2() })
                .min_size(vec2(86.0, 27.0));
            if ui.add_enabled(self.autobaud.is_none() && (!self.s.port.is_empty() || blocked), button).clicked() {
                self.toggle_connect();
            }
            let (state, color) = if connected {
                (t("已连接"), OK())
            } else if waiting {
                (t("等待设备重新插入…"), WARN())
            } else {
                (t("未连接"), TEXT3())
            };
            ui.label(RichText::new(state).color(color).small());
            ui.menu_button(t("更多"), |ui| {
                if preview::is_workbench() {
                    self.preview_serial_mode_item(ui, true);
                    self.preview_independent_menu(ui);
                    ui.separator();
                }
                ui.add_enabled_ui(!blocked, |ui| {
                    ui.label(t("波特率"));
                    if ui.add(egui::DragValue::new(&mut self.s.cfg.baud).range(1..=u32::MAX)).changed() {
                        self.baud_text = self.s.cfg.baud.to_string();
                    }
                });
                if ui.checkbox(&mut self.s.auto_reconnect, t("自动重连")).changed() {
                    self.auto_reconnect_changed();
                }
                ui.checkbox(&mut self.s.show_ts, t("时间戳"));
                ui.checkbox(&mut self.s.multiline, t("多行输入"));
                if self.repeat && ui.button(t("停止定时发送")).clicked() {
                    self.repeat = false;
                    ui.close_menu();
                }
                egui::ComboBox::from_id_salt("preview-encoding").selected_text(self.s.encoding.name()).show_ui(ui, |ui| {
                    for encoding in Encoding::ALL {
                        ui.selectable_value(&mut self.s.encoding, encoding, encoding.name());
                    }
                });
            });
        });
        if let Some(port) = selected_port {
            self.choose_serial_port(port, false);
        }
        ui.add_space(5.0);
        ui.horizontal_wrapped(|ui| {
            let search = ui.add(
                egui::TextEdit::singleline(&mut self.search)
                    .hint_text(t("搜索日志"))
                    .desired_width((ui.available_width() * 0.48).clamp(145.0, 290.0)),
            );
            if std::mem::take(&mut self.focus_search) {
                search.request_focus();
            }
            if search.changed() {
                self.view_dirty = true;
                self.search_hit = None;
                ui.ctx().request_repaint();
            }
            ui.checkbox(&mut self.filter_only, t("只看匹配"));
            ui.checkbox(&mut self.auto_scroll, t("自动滚动"));
            if ui.button(t("保存日志")).clicked() {
                self.save();
            }
            if ui.button(t("清空")).clicked() {
                self.clear();
            }
        });
    }
}
