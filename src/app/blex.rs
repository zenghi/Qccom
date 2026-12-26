//! 侧边栏「BLE」标签：扫描附近的低功耗蓝牙设备，连上后列出服务和特征（订阅通知、读取、选写入目标）。

use crate::ble::{self, Chr, HubCmd};

use std::sync::{Arc, Mutex};

use super::*;

fn ble_color(id: &str, identities: &identity::Identities) -> Option<Color32> {
    if identities.is_empty() {
        return None;
    }
    identities.color(&identity::ble(id)?)
}

fn adapter_hint() -> &'static str {
    if cfg!(windows) {
        t("请在 Windows 设置里打开蓝牙")
    } else if cfg!(target_os = "macos") {
        t("请在系统设置里打开蓝牙，并允许 QCCOM 使用蓝牙")
    } else {
        t("需要 BlueZ：确认 bluetooth 服务在运行（systemctl status bluetooth）")
    }
}

impl App {
    pub(super) fn ble_empty_hint(&self) -> (&'static str, String) {
        let device = &self.s.net.ble;
        let name = if device.name.is_empty() { &device.id } else { &device.name };
        if self.connected.is_some() {
            return (t("已连接，等待数据"), t("设备有输出时会实时显示在这里").into());
        }
        let state = self.ble.as_ref().map(|hub| hub.st.lock().unwrap());
        if self.conn.is_some() {
            let progress = state.as_ref().and_then(|s| s.busy.clone()).unwrap_or_else(|| t("正在连接…").into());
            return (t("低功耗蓝牙"), progress);
        }
        if state.as_ref().is_some_and(|s| s.err.is_some()) {
            return (t("蓝牙不可用"), adapter_hint().into());
        }
        if self.reconnect.is_some() {
            return (t("等待自动重连…"), name.clone());
        }
        if !device.id.is_empty() {
            return (t("低功耗蓝牙"), tf("点「连接」连接到 {}", &[name]));
        }
        if let Some(s) = state {
            if !s.devices.is_empty() {
                let filter = self.ble_filter.trim().to_lowercase();
                if ble::visible_devices(&s.devices, &filter, device.named_only, device.min_rssi).next().is_none() {
                    return (t("没有符合条件的设备"), t("调整设备过滤条件").into());
                }
                return (t("附近设备"), t("双击连接").into());
            }
            if s.scanning {
                return (t("附近设备"), t("正在扫描…").into());
            }
        }
        (t("附近设备"), t("点「扫描」查找附近的蓝牙设备").into())
    }

    fn ble_hub(&mut self) -> &ble::Hub {
        let ctx = self.ctx.clone();
        self.ble.get_or_insert_with(|| ble::Hub::start(ctx))
    }

    pub(super) fn ble_scan_shortcut(&mut self, ui: &mut egui::Ui) {
        let scanning = self.ble.as_ref().is_some_and(|hub| hub.st.lock().unwrap().scanning);
        let (label, color) = if scanning { (t("停止"), WARN()) } else { (t("扫描"), ACCENT()) };
        let button = egui::Button::new(RichText::new(label).strong().color(color)).min_size(vec2(52., 26.));
        if ui.add(button).clicked() {
            self.debug_drawer = Some(DebugDrawer::Devices);
            self.ble_hub().send(HubCmd::Scan(!scanning));
        }
    }

    pub(super) fn ble_connect(&mut self) -> Option<Connection> {
        if self.s.net.ble.id.is_empty() {
            self.toast(t("先在列表里选一个设备"), WARN());
            return None;
        }
        let (gen, cfg, tx) = (self.conn_gen, self.s.net.ble.clone(), self.evt_tx.clone());
        Some(self.ble_hub().open(gen, &cfg, tx))
    }

    /// BLE 标签下的侧边栏：没连接时是设备列表，连上后是特征表
    pub(super) fn ble_sidebar(&mut self, ui: &mut egui::Ui) {
        let shared = self.ble_hub().st.clone();
        let device = &self.s.net.ble;
        if !device.id.is_empty() {
            let name = if device.name.is_empty() { &device.id } else { &device.name };
            let color = ble_color(&device.id, &self.s.identities);
            let header = egui::Frame::NONE
                .inner_margin(egui::Margin {
                    left: if color.is_some() { 10 } else { 0 },
                    ..Default::default()
                })
                .show(ui, |ui| {
                    ui.add(egui::Label::new(RichText::new(name).strong()).truncate().sense(Sense::hover()));
                })
                .response
                .interact(Sense::click())
                .on_hover_text(&device.id);
            identity::stripe(ui, header.rect, color);
            header.context_menu(|ui| {
                if let Some(key) = identity::ble(&device.id) {
                    self.s.identities.menu(ui, &key);
                }
            });
        }
        self.connect_button(ui);
        ui.add_space(6.0);
        if self.connected.is_some() {
            self.ble_chars(ui, &shared);
        } else if self.conn.is_none() {
            self.ble_devices(ui, &shared);
        } else {
            let progress = shared.lock().unwrap().busy.clone().unwrap_or_else(|| t("正在连接…").into());
            ui.horizontal(|ui| {
                ui.add(egui::Spinner::new().size(12.).color(ACCENT()));
                ui.add(egui::Label::new(RichText::new(progress).small().color(TEXT2())).truncate());
            });
        }
        ui.add_space(8.0);
    }

    fn ble_devices(&mut self, ui: &mut egui::Ui, shared: &Arc<Mutex<ble::Shared>>) {
        let (scanning, err) = {
            let s = shared.lock().unwrap();
            (s.scanning, s.err.clone())
        };
        ui.horizontal(|ui| {
            ui.label(RichText::new(t("附近设备")).font(FontId::new(11.0, bold())).color(TEXT3()).extra_letter_spacing(1.5));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let (label, col) = if scanning { (t("停止"), WARN()) } else { (t("扫描"), ACCENT()) };
                let b = egui::Button::new(RichText::new(label).size(12.0).color(col))
                    .fill(col.gamma_multiply(0.08))
                    .stroke(st(1.0, col.gamma_multiply(0.35)))
                    .min_size(vec2(52.0, 22.0));
                if ui.add_enabled(err.is_none() || !scanning, b).clicked() {
                    self.ble_hub().send(HubCmd::Scan(!scanning));
                }
                if scanning {
                    ui.add(egui::Spinner::new().size(12.0).color(ACCENT()));
                }
            });
        });
        ui.add_space(4.0);
        if let Some(e) = &err {
            card(ui, |ui| {
                ui.label(RichText::new(t("蓝牙不可用")).small().color(ERR()));
                ui.label(RichText::new(adapter_hint()).small().color(TEXT2()));
                egui::CollapsingHeader::new(t("详情")).id_salt("ble_error").show(ui, |ui| {
                    ui.label(RichText::new(e).small().color(TEXT3()));
                });
            });
            ui.add_space(6.0);
        }
        // 过滤
        ui.horizontal(|ui| {
            let w = (ui.available_width() - 30.0 - ui.spacing().item_spacing.x).max(36.0);
            ui.add_sized(vec2(w, 26.0), egui::TextEdit::singleline(&mut self.ble_filter).hint_text(t("按名字 / 地址过滤")));
            let mut named = self.s.net.ble.named_only;
            let r = icon_button(ui, Icon::Filter, t("只显示有名字的设备"), named);
            if r.clicked() {
                named = !named;
            }
            self.s.net.ble.named_only = named;
        });
        ui.add_space(6.0);

        let threshold = &mut self.s.net.ble.min_rssi;
        ui.horizontal_wrapped(|ui| {
            let mut enabled = threshold.is_some();
            if ui.checkbox(&mut enabled, t("最低信号强度")).changed() {
                *threshold = enabled.then_some(-70);
            }
            if let Some(value) = threshold {
                ui.add(egui::DragValue::new(value).range(-127..=20).suffix(" dBm"));
            } else {
                ui.weak("RSSI");
            }
        })
        .response
        .on_hover_text(t("仅显示 RSSI 大于或等于设定值的设备，数值越大信号越强"));
        if let Some(value) = threshold {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = 4.;
                for dbm in [-80, -70, -60] {
                    ui.selectable_value(value, dbm, RichText::new(format!("≥ {dbm}")).monospace().size(11.5))
                        .on_hover_text(format!("{dbm} dBm"));
                }
            });
        }
        let q = self.ble_filter.trim().to_lowercase();
        let cfg = &self.s.net.ble;
        let filtered = !q.is_empty() || cfg.named_only || cfg.min_rssi.is_some();
        let limit_id = ui.make_persistent_id("ble-device-limit");
        let limit = ui.data(|d| d.get_temp::<usize>(limit_id)).unwrap_or(80);
        // Take a bounded snapshot, then let the worker update RSSI while egui lays out the list.
        let (devices, matches, total) = {
            let s = shared.lock().unwrap();
            let mut list = ble::visible_devices(&s.devices, &q, cfg.named_only, cfg.min_rssi);
            let rows: Vec<_> = list.by_ref().take(limit).cloned().collect();
            let count = rows.len() + list.count();
            (rows, count, s.devices.len())
        };
        if total > 0 || filtered {
            ui.horizontal(|ui| {
                let count = if filtered { format!("{matches} / {total}") } else { tf("{} 个", &[&total]) };
                pill(ui, &count, if filtered { ACCENT() } else { TEXT2() });
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if filtered {
                        if ui.small_button(t("重置")).clicked() {
                            self.ble_filter.clear();
                            self.s.net.ble.min_rssi = None;
                            self.s.net.ble.named_only = false;
                        }
                    } else {
                        ui.add(egui::Label::new(RichText::new(t("双击连接")).small().color(TEXT3())).truncate());
                    }
                });
            });
        }
        if matches == 0 && err.is_none() {
            let msg = if total > 0 {
                t("没有符合条件的设备")
            } else if scanning {
                t("正在扫描…")
            } else {
                t("点「扫描」查找附近的蓝牙设备")
            };
            ui.label(RichText::new(msg).small().color(TEXT3()));
        }
        let mut pick = None;
        let mut connect = false;
        for d in &devices {
            let selected = d.id == self.s.net.ble.id;
            let r = ui.push_id(&d.id, |ui| ble_card(ui, d, selected, &mut self.s.identities)).inner;
            if r.clicked() || r.double_clicked() {
                pick = Some((d.id.clone(), d.name.clone()));
                connect = r.double_clicked();
            }
        }
        if matches > devices.len() && ui.button(format!("{}  {}/{}", t("加载更多"), devices.len(), matches)).clicked() {
            ui.data_mut(|d| d.insert_temp(limit_id, limit + 80));
        }
        if let Some((id, name)) = pick {
            self.s.net.ble.id = id;
            self.s.net.ble.name = name;
        }
        if connect {
            self.connect();
        }
        if scanning {
            ui.ctx().request_repaint_after(Duration::from_millis(500));
        }
    }

    fn ble_chars(&mut self, ui: &mut egui::Ui, shared: &Arc<Mutex<ble::Shared>>) {
        let gen = self.conn_gen;
        let (chars, target, mtu) = {
            let s = shared.lock().unwrap();
            (s.chars.clone(), s.target, s.mtu)
        };
        eyebrow(ui, t("服务与特征"), &format!("MTU {mtu}"));
        let selected = chars.iter().find(|c| Some(c.id()) == target);
        let mut cmds = Vec::new();
        ui.horizontal(|ui| {
            ui.label(RichText::new(t("写入目标")).small().color(TEXT2()));
            let label = selected.map(|c| ble::char_name(&c.uuid)).unwrap_or_else(|| t("无").into());
            let width = ui.available_width();
            egui::ComboBox::from_id_salt("ble_write_target").width(width).truncate().selected_text(label).show_ui(ui, |ui| {
                for c in chars.iter().filter(|c| c.can_write()) {
                    let label = format!("{} · {}", ble::char_name(&c.uuid), ble::uuid_short_str(&c.service));
                    if ui.selectable_label(Some(c.id()) == target, label).on_hover_text(format!("{}\n{}", c.service, c.uuid)).clicked() {
                        cmds.push(HubCmd::Target(gen, c.id()));
                    }
                }
                if !chars.iter().any(Chr::can_write) {
                    ui.label(t("没有可写特征"));
                }
            });
        });
        let mut with_resp = self.s.net.ble.with_resp;
        if switch_row(ui, &mut with_resp, t("写入要求应答"), t("Write Request：设备确认收到才算成功，慢但可靠；关闭时用 Write Command")) {
            self.s.net.ble.with_resp = with_resp;
            self.ble_hub().send(HubCmd::WithResp(gen, with_resp));
        }
        ui.add_space(6.0);
        let mut filter = String::new();
        if chars.len() > 8 {
            let id = ui.make_persistent_id(("ble-characteristic-filter", gen));
            filter = ui.data(|d| d.get_temp::<String>(id)).unwrap_or_default();
            if ui
                .add_sized(vec2(ui.available_width(), 26.), egui::TextEdit::singleline(&mut filter).hint_text(format!("{} / UUID", t("名称"))))
                .changed()
            {
                ui.data_mut(|d| d.insert_temp(id, filter.clone()));
            }
        }
        let filter = filter.trim().to_lowercase();
        let mut svc = None;
        for c in &chars {
            if !filter.is_empty()
                && !c.service.to_string().contains(&filter)
                && !c.uuid.to_string().contains(&filter)
                && !ble::char_name(&c.uuid).to_lowercase().contains(&filter)
                && !ble::service_name(&c.service).is_some_and(|name| name.to_lowercase().contains(&filter))
            {
                continue;
            }
            if svc != Some(c.service) {
                svc = Some(c.service);
                ui.add_space(6.0);
                let name = ble::service_name(&c.service).map(str::to_string).unwrap_or_else(|| tf("服务 {}", &[&ble::uuid_short_str(&c.service)]));
                ui.label(RichText::new(name).font(FontId::new(11.5, bold())).color(TEXT2())).on_hover_text(c.service.to_string());
                ui.add_space(2.0);
            }
            ui.push_id((c.service, c.uuid), |ui| char_row(ui, gen, c, target == Some(c.id()), &mut cmds));
        }
        if svc.is_none() && !filter.is_empty() {
            ui.weak(t("没有匹配项"));
        }
        for c in cmds {
            self.ble_hub().send(c);
        }
    }
}

/// 一行设备：名字、地址、信号格
fn ble_card(ui: &mut egui::Ui, d: &ble::Dev, selected: bool, identities: &mut identity::Identities) -> egui::Response {
    let w = ui.available_width();
    let (rect, resp) = ui.allocate_exact_size(vec2(w, 44.0), Sense::click());
    if !ui.is_rect_visible(rect) {
        ui.add_space(2.);
        return resp;
    }
    let p = ui.painter();
    let hov = resp.hovered() || resp.has_focus();
    let fill = if selected {
        ACCENT().gamma_multiply(0.10)
    } else if hov {
        BG2()
    } else {
        BG1()
    };
    let stroke = if selected {
        ACCENT().gamma_multiply(0.45)
    } else if hov {
        LINE_HI()
    } else {
        LINE().gamma_multiply(0.55)
    };
    p.rect(rect, CornerRadius::same(7), fill, st(1.0, stroke), egui::StrokeKind::Inside);
    let color = ble_color(&d.id, identities);
    if selected && color.is_none() {
        p.rect_filled(Rect::from_min_size(rect.min + vec2(0.0, 10.0), vec2(2.5, rect.height() - 20.0)), 1.5, ACCENT());
    }
    identity::stripe(ui, rect, color);
    // 30 秒没再看到的设备变暗
    let stale = d.seen.elapsed() > Duration::from_secs(30);
    let dim = |c: Color32| if stale { c.gamma_multiply(0.68) } else { c };
    let x = rect.left() + 12.0;
    let name = if d.name.is_empty() { t("（未命名）") } else { d.name.as_str() };
    let signal_column = Rect::from_min_max(pos2(rect.right() - 65.0, rect.top() + 4.0), rect.right_bottom() - vec2(4.0, 4.0));
    p.rect_filled(signal_column, 5., BG0().gamma_multiply(0.50));
    let line = |text: &str, y: f32, font: FontId, color: Color32| {
        let mut job = LayoutJob::simple_singleline(text.to_owned(), font, color);
        job.wrap = egui::text::TextWrapping::truncate_at_width((signal_column.left() - x - 4.).max(1.));
        let galley = p.layout_job(job);
        p.galley(pos2(x, rect.top() + y - galley.size().y * 0.5), galley, color);
    };
    let font = FontId::new(13.0, if d.name.is_empty() { FontFamily::Proportional } else { bold() });
    line(
        name,
        14.,
        font,
        dim(if d.name.is_empty() {
            TEXT3()
        } else if selected {
            TEXT()
        } else {
            TEXT2()
        }),
    );
    let mut sub = d.addr.clone();
    if let Some(n) = d.services.iter().find_map(ble::service_name) {
        sub = format!("{sub} · {n}");
    } else if let Some(c) = d.company.and_then(ble::company) {
        sub = format!("{sub} · {c}");
    }
    line(&sub, 31., FontId::monospace(10.5), dim(TEXT3()));
    // 信号格
    let b = ble::bars(d.rssi);
    let col = match b {
        4 | 3 => OK(),
        2 => WARN(),
        _ => ERR(),
    };
    let base = pos2(signal_column.center().x - 9.0, rect.top() + 21.0);
    for i in 0..4u8 {
        let h = 4.0 + i as f32 * 3.0;
        let r = Rect::from_min_size(pos2(base.x + i as f32 * 5.0, base.y - h), vec2(3.0, h));
        p.rect_filled(r, 1.0, dim(if i < b { col } else { LINE_HI() }));
    }
    if let Some(r) = d.rssi {
        p.text(
            pos2(signal_column.center().x, rect.top() + 31.0),
            Align2::CENTER_CENTER,
            format!("{r} dBm"),
            FontId::new(10.0, FontFamily::Monospace),
            dim(col),
        );
    } else {
        p.text(pos2(signal_column.center().x, rect.top() + 31.), Align2::CENTER_CENTER, "—", FontId::monospace(10.), dim(TEXT3()));
    }
    if hov {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    ui.add_space(2.0);
    resp.context_menu(|ui| {
        if ui.button(t("复制地址")).clicked() {
            ui.ctx().copy_text(if d.addr.is_empty() { d.id.clone() } else { d.addr.clone() });
            ui.close_menu();
        }
        if !d.name.is_empty() && ui.button(t("复制名称")).clicked() {
            ui.ctx().copy_text(d.name.clone());
            ui.close_menu();
        }
        if let Some(key) = identity::ble(&d.id) {
            ui.separator();
            identities.menu(ui, &key);
        }
    });
    resp.on_hover_ui(|ui| {
        ui.label(name);
        ui.monospace(&sub);
        if d.id != d.addr {
            ui.monospace(&d.id);
        }
        ui.weak(t("双击连接"));
    })
}

/// 一行特征：名字 / UUID、属性标记，右边是通知开关和读取按钮；点一下设为写入目标
fn char_row(ui: &mut egui::Ui, gen: u64, c: &Chr, target: bool, cmds: &mut Vec<HubCmd>) {
    let w = ui.available_width();
    // 通知到达时不要把下面正在点击的开关挤到别处。
    let h = if c.can_notify() || c.can_read() { 46.0 } else { 32.0 };
    let (rect, resp) = ui.allocate_exact_size(vec2(w, h), Sense::click());
    let p = ui.painter();
    let hov = resp.hovered() && c.can_write();
    p.rect(
        rect,
        CornerRadius::same(6),
        if target {
            ACCENT().gamma_multiply(0.08)
        } else if hov {
            BG2()
        } else {
            Color32::TRANSPARENT
        },
        st(1.0, if target { ACCENT().gamma_multiply(0.4) } else { Color32::TRANSPARENT }),
        egui::StrokeKind::Inside,
    );
    let x = rect.left() + 8.0;
    let name = ble::char_name(&c.uuid);
    if let Some(v) = &c.last {
        let hex: String = v.iter().take(12).map(|b| format!("{b:02X} ")).collect();
        let txt = if v.len() > 12 { format!("{hex}…") } else { hex };
        p.with_clip_rect(rect.shrink(3.))
            .text(pos2(x, rect.top() + 34.0), Align2::LEFT_CENTER, txt, FontId::new(10.5, FontFamily::Monospace), TEXT2());
    }
    // 右侧按钮
    let mut right = rect.right() - 6.0;
    let row = rect.top() + 16.0;
    if c.can_notify() {
        let r = Rect::from_min_size(pos2(right - 30.0, row - 8.5), vec2(30.0, 17.0));
        if c.notify_pending.is_some() {
            ui.put(r, egui::Spinner::new().size(14.0).color(ACCENT())).on_hover_text(t("请稍候…"));
        } else {
            let mut on = c.on;
            let tip = if on { t("点击取消订阅") } else { t("订阅通知") };
            if ui.put(r, |ui: &mut egui::Ui| switch(ui, &mut on)).on_hover_text(tip).changed() {
                cmds.push(HubCmd::Notify(gen, c.id(), on));
            }
        }
        right -= 38.0;
    }
    if c.can_read() {
        let bw = (text_w(ui, t("读"), FontId::proportional(11.5)) + 14.0).max(36.0);
        let r = Rect::from_min_size(pos2(right - bw, row - 10.0), vec2(bw, 20.0));
        let b = ui.put(r, egui::Button::new(RichText::new(t("读")).size(11.5)).wrap_mode(egui::TextWrapMode::Extend).min_size(vec2(bw, 20.0)));
        if b.on_hover_text(t("读取一次，结果显示在日志里")).clicked() {
            cmds.push(HubCmd::Read(gen, c.id()));
        }
        right -= bw + 8.0;
    }
    let write_area_right = right;
    // 可写的特征：右边一个小标记（读 / 通知已经由按钮和开关表示）
    if c.can_write() {
        let label = if target { t("写入") } else { "W" };
        let font = FontId::new(9.5, mono_bold());
        let w = text_w(ui, label, font.clone()) + 8.0;
        let r = Rect::from_min_size(pos2(right - w, row - 8.0), vec2(w, 16.0));
        let col = VIOLET();
        let fill = if target { col.gamma_multiply(0.18) } else { col.gamma_multiply(0.08) };
        let p = ui.painter();
        p.rect(r, 3.0, fill, st(1.0, col.gamma_multiply(0.4)), egui::StrokeKind::Inside);
        p.text(r.center(), Align2::CENTER_CENTER, label, font, col);
        right = r.left() - 3.0;
    }
    let label_rect = Rect::from_min_max(rect.min, pos2(right.max(rect.left()), rect.bottom()));
    ui.painter().with_clip_rect(label_rect).text(
        pos2(x, rect.top() + 16.0),
        Align2::LEFT_CENTER,
        truncate(&name, 16),
        FontId::new(12.0, FontFamily::Monospace),
        if target { ACCENT() } else { TEXT() },
    );
    if c.can_write() && resp.clicked() && !target && resp.interact_pointer_pos().is_none_or(|pos| pos.x < write_area_right) {
        cmds.push(HubCmd::Target(gen, c.id()));
    }
    if hov {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    let tip = if c.can_write() {
        format!("{}\n{}", c.uuid, if target { t("发送区的数据写到这里") } else { t("点击设为写入目标") })
    } else {
        c.uuid.to_string()
    };
    resp.context_menu(|ui| {
        if ui.button(format!("{} UUID", t("复制"))).clicked() {
            ui.ctx().copy_text(c.uuid.to_string());
            ui.close_menu();
        }
        if let Some(bytes) = &c.last {
            if ui.button(t("复制 HEX")).clicked() {
                ui.ctx().copy_text(bytes.iter().map(|b| format!("{b:02X}")).collect::<Vec<_>>().join(" "));
                ui.close_menu();
            }
        }
    });
    resp.on_hover_text(tip);
    ui.add_space(2.0);
}

fn text_w(ui: &egui::Ui, s: &str, font: FontId) -> f32 {
    ui.fonts(|f| f.layout_no_wrap(s.to_string(), font, Color32::WHITE).size().x)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn device_context_menu_does_not_select_or_connect() {
        let ctx = egui::Context::default();
        crate::theme::load_fonts(&ctx);
        let device = ble::Dev {
            id: "sensor-a".into(),
            name: "Sensor".into(),
            addr: "01:02:03:04:05:06".into(),
            rssi: Some(-65),
            services: vec![],
            company: None,
            seen: Instant::now(),
        };
        let mut identities = identity::Identities::default();
        let mut frame = |events| {
            let mut card = None;
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(300., 400.))),
                events,
                ..Default::default()
            };
            let _ = ctx.run(input, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    card = Some(ble_card(ui, &device, false, &mut identities));
                });
            });
            let card = card.unwrap();
            assert!(!card.clicked() && !card.double_clicked());
            card
        };
        let pos = frame(vec![]).rect.center();
        frame(vec![egui::Event::PointerMoved(pos)]);
        for pressed in [true, false] {
            frame(vec![egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Secondary,
                pressed,
                modifiers: Modifiers::NONE,
            }]);
        }
        assert!(frame(vec![]).context_menu_opened());
    }
}
