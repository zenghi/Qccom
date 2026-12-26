//! Saved MQTT connections and publish presets. Only explicit saves are shared
//! across windows. Each process retains its own active session and draft.
use super::*;
use crate::net::MqttConfig;
use std::path::Path;

#[derive(Clone, Serialize, Deserialize)]
struct Profile {
    config: MqttConfig,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    password: Vec<u8>,
}

#[derive(Clone, Serialize, Deserialize)]
struct Message {
    topic: String,
    text: String,
    hex: bool,
    qos: u8,
    retain: bool,
}

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
struct Library {
    connections: BTreeMap<String, Profile>,
    messages: BTreeMap<String, Message>,
}

fn path() -> PathBuf {
    crate::shared_dir().join("mqtt-library.json")
}

impl Library {
    fn load(path: &Path) -> Result<Self, String> {
        match std::fs::read(path) {
            Ok(data) => serde_json::from_slice(&data).map_err(|e| e.to_string()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Self::default()),
            Err(e) => Err(e.to_string()),
        }
    }

    // Reload under a lock so a second process cannot lose the first one's entries.
    fn update(path: &Path, edit: impl FnOnce(&mut Self)) -> Result<Self, String> {
        let dir = path.parent().ok_or_else(|| path.display().to_string())?;
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        let lock = std::fs::OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(false)
            .open(path.with_extension("lock"))
            .map_err(|e| e.to_string())?;
        lock.try_lock().map_err(|e| e.to_string())?;
        let mut book = Self::load(path)?;
        edit(&mut book);
        let temp = tempfile::NamedTempFile::new_in(dir).map_err(|e| e.to_string())?;
        serde_json::to_writer_pretty(temp.as_file(), &book).map_err(|e| e.to_string())?;
        temp.as_file().sync_all().map_err(|e| e.to_string())?;
        temp.persist(path).map_err(|e| e.to_string())?;
        Ok(book)
    }
}

#[cfg(windows)]
pub(super) fn dpapi(data: &[u8], encrypt: bool) -> Result<Vec<u8>, String> {
    use std::ptr::{null, null_mut};
    use windows_sys::Win32::{Foundation::LocalFree, Security::Cryptography::*};
    let input = CRYPT_INTEGER_BLOB {
        cbData: data.len().try_into().map_err(|_| t("密码"))?,
        pbData: data.as_ptr().cast_mut(),
    };
    let mut output = CRYPT_INTEGER_BLOB { cbData: 0, pbData: null_mut() };
    // DPAPI allocates the returned buffer. No machine-wide or interactive fallback.
    unsafe {
        let ok = if encrypt {
            CryptProtectData(&input, null(), null(), null(), null(), CRYPTPROTECT_UI_FORBIDDEN, &mut output)
        } else {
            CryptUnprotectData(&input, null_mut(), null(), null(), null(), CRYPTPROTECT_UI_FORBIDDEN, &mut output)
        };
        if ok == 0 || output.pbData.is_null() {
            return Err(std::io::Error::last_os_error().to_string());
        }
        let bytes = std::slice::from_raw_parts(output.pbData, output.cbData as usize).to_vec();
        LocalFree(output.pbData.cast());
        Ok(bytes)
    }
}

impl Profile {
    fn from_config(m: &MqttConfig, remember: bool) -> Result<Self, String> {
        let mut config = m.clone();
        config.pass.clear();
        #[cfg(windows)]
        let password = if remember && !m.pass.is_empty() { dpapi(m.pass.as_bytes(), true)? } else { vec![] };
        #[cfg(not(windows))]
        let password = {
            let _ = remember;
            vec![]
        };
        Ok(Self { config, password })
    }
    fn read_password(&self) -> Result<String, String> {
        #[cfg(windows)]
        if !self.password.is_empty() {
            return String::from_utf8(dpapi(&self.password, false)?).map_err(|_| t("密码").to_owned());
        }
        Ok(String::new())
    }
}

#[derive(Default)]
pub(super) struct Panel {
    book: Library,
    profile: String,
    template: String,
    remember: bool,
    sub_level: u8,
    recent: VecDeque<(String, u64)>,
    // Freeze rows while the menu is open so an RX burst cannot move a topic under the pointer.
    recent_menu: Option<Vec<(String, u64)>>,
    refreshed: Option<Instant>,
    error: Option<String>,
}

impl Panel {
    pub(super) fn clear_topics(&mut self) {
        self.recent.clear();
        self.recent_menu = None;
    }
    pub(super) fn endpoint_changed(&mut self) {
        self.remember = false;
    }
    pub(super) fn received(&mut self, topic: &str) {
        if topic.len() > 1024 {
            return;
        }
        let mut entry = self
            .recent
            .iter()
            .position(|(k, _)| k == topic)
            .and_then(|i| self.recent.remove(i))
            .unwrap_or_else(|| (topic.to_owned(), 0));
        entry.1 += 1;
        self.recent.push_front(entry);
        self.recent.truncate(32);
    }
    pub(super) fn restore(&mut self, m: &mut MqttConfig, name: &str) {
        self.profile = name.into();
        self.sub_level = m.qos.min(2);
        if name.is_empty() {
            return;
        }
        self.refresh();
        if let Some(profile) = self.book.connections.get(name) {
            let saved = &profile.config;
            if (&m.host, m.port, m.tls, &m.user) == (&saved.host, saved.port, saved.tls, &saved.user) && !profile.password.is_empty() {
                match profile.read_password() {
                    Ok(pass) => {
                        m.pass = pass;
                        self.remember = !m.pass.is_empty();
                    }
                    Err(e) => self.error = Some(e),
                }
            }
        }
    }
    fn refresh(&mut self) {
        self.refreshed = Some(Instant::now());
        match Library::load(&path()) {
            Ok(book) => self.book = book,
            Err(e) => self.error = Some(e),
        }
    }
    fn update(&mut self, edit: impl FnOnce(&mut Library)) -> bool {
        match Library::update(&path(), edit) {
            Ok(book) => {
                self.book = book;
                self.error = None;
                true
            }
            Err(e) => {
                self.error = Some(e);
                false
            }
        }
    }
}

/// Keep both the root and the distinguishing tail of a long MQTT path.
fn topic_label(topic: &str, limit: usize) -> String {
    let n = limit.max(5);
    if topic.chars().nth(n).is_none() {
        return topic.to_owned();
    }
    let left = n / 3;
    let tail: String = topic.chars().rev().take(n - left - 1).collect();
    format!("{}…{}", topic.chars().take(left).collect::<String>(), tail.chars().rev().collect::<String>())
}

impl App {
    /// Route diagram for the idle pane. No extra textures, timers or background animation.
    pub(super) fn mqtt_empty(&self, p: &egui::Painter, rect: Rect) {
        if rect.height() < 72. || rect.width() < 160. {
            return;
        }
        let p = p.with_clip_rect(p.clip_rect().intersect(rect));
        let cfg = &self.s.net.mqtt;
        let tall = rect.height() > 205. && rect.width() > 285.;
        let c = rect.center() - vec2(0., if tall { 36. } else { 0. });
        if tall {
            for sign in [-1., 1.] {
                for i in -1..=1 {
                    let y = i as f32 * 24.;
                    let x = sign * (if i == 0 { 115. } else { 91. });
                    let col = if i == 0 {
                        ACCENT()
                    } else if i > 0 {
                        VIOLET()
                    } else {
                        DEBUG()
                    };
                    let edge = c + vec2(x, y);
                    let pts = [c + vec2(sign * 19., 0.), c + vec2(sign * 61., 0.), c + vec2(sign * 42., y), edge];
                    p.add(egui::epaint::CubicBezierShape::from_points_stroke(pts, false, Color32::TRANSPARENT, st(1.25, col.gamma_multiply(0.45))));
                    p.circle(edge, 4.0, BG1(), st(1.3, col));
                    p.circle_filled(edge, 1.45, col);
                    p.circle_filled(c + vec2(sign * 64., y * 0.82), 2., col);
                }
            }
            protocol_badge(&p, c, toolbox::Tool::Mqtt);
        }
        let label = if self.connected.is_some() {
            t("已连接，等待数据")
        } else if self.conn.is_some() {
            t("正在连接…")
        } else if self.reconnect.is_some() {
            t("等待自动重连…")
        } else {
            t("准备就绪")
        };
        let y = c.y + if tall { 56. } else { -11. };
        p.text(pos2(c.x, y), Align2::CENTER_CENTER, label, FontId::new(17., bold()), TEXT());
        let addr = format!("{}://{}:{}", if cfg.tls { "mqtts" } else { "mqtt" }, cfg.host.trim(), cfg.port);
        let max = ((rect.width() - 30.) / 8.).max(6.) as usize;
        p.text(pos2(c.x, y + 26.), Align2::CENTER_CENTER, truncate(&addr, max), FontId::new(12.5, FontFamily::Monospace), TEXT2());
        if tall {
            let key = self.km.label(Act::Connect);
            let action = if self.conn.is_some() || self.reconnect.is_some() {
                format!("RX {}   TX {}", self.rx_bytes, self.tx_bytes)
            } else {
                format!("{}  {}", key, t("连接"))
            };
            let label = format!("{}     ·     {}  {}", action, t("订阅主题"), cfg.subs.len());
            p.text(pos2(c.x, y + 54.), Align2::CENTER_CENTER, label, FontId::proportional(12.), TEXT3());
        }
    }

    fn mqtt_load(&mut self, name: &str) {
        if self.conn.is_some() || self.reconnect.is_some() {
            return;
        }
        let Some(profile) = self.mq.book.connections.get(name) else {
            return;
        };
        let mut m = profile.config.clone();
        m.pass = match profile.read_password() {
            Ok(pass) => pass,
            Err(e) => {
                self.toast(e, ERR());
                String::new()
            }
        };
        self.mq.remember = !m.pass.is_empty();
        self.mq.sub_level = m.qos.min(2);
        self.s.net.mqtt = m;
        self.s.mqtt_last = name.into();
        self.mq.profile = name.into();
        self.sub_input.clear();
        self.mq.clear_topics();
        self.search.clear();
        self.search_hit = None;
        self.filter_only = false;
        self.view_dirty = true;
        self.repeat = false;
    }

    fn mqtt_save_profile(&mut self) {
        let name = self.mq.profile.trim().to_string();
        let m = &self.s.net.mqtt;
        if name.is_empty() {
            return;
        }
        if !net::mqtt::valid_config(m) {
            self.toast(t("请检查 MQTT 连接参数、订阅和遗嘱主题"), WARN());
            return;
        }
        match Profile::from_config(m, self.mq.remember) {
            Ok(p) => {
                if self.mq.update(|b| {
                    b.connections.insert(name.clone(), p);
                }) {
                    self.s.mqtt_last = name.clone();
                    self.mq.profile = name;
                    self.toast(t("已保存"), OK());
                }
            }
            Err(e) => self.toast(e, ERR()),
        }
    }

    pub(super) fn mqtt_profiles(&mut self, ui: &mut egui::Ui, busy: bool) {
        if self.mq.refreshed.is_none_or(|at| at.elapsed() > Duration::from_secs(3)) && (self.mq.refreshed.is_none() || ui.input(|i| i.pointer.any_pressed())) {
            self.mq.refresh();
        }
        if let Some(err) = self.mq.error.take() {
            self.toast(err, ERR());
        }
        let mut current = if self.s.mqtt_last.is_empty() { t("连接配置").to_owned() } else { self.s.mqtt_last.clone() };
        if let Some(saved) = self.mq.book.connections.get(&self.s.mqtt_last) {
            let pass = std::mem::take(&mut self.s.net.mqtt.pass);
            let modified = saved.config != self.s.net.mqtt;
            self.s.net.mqtt.pass = pass;
            if modified {
                current.push_str("  •");
            }
        }
        let mut load = None;
        ui.horizontal(|ui| {
            let label = ui.painter().layout_no_wrap(t("保存").into(), FontId::proportional(13.), TEXT());
            let width = (ui.available_width() - label.size().x - 29.).max(75.);
            ui.add_enabled_ui(!busy, |ui| {
                let profiles = egui::ComboBox::from_id_salt("mqtt-profile").width(width).selected_text(current).truncate().show_ui(ui, |ui| {
                    ui.set_min_width(width.max(170.));
                    if self.mq.book.connections.is_empty() {
                        ui.weak(t("未保存"));
                    }
                    for (key, profile) in &self.mq.book.connections {
                        let row = ui.selectable_label(*key == self.s.mqtt_last, key);
                        if !self.s.identities.is_empty() {
                            identity::stripe(ui, row.rect, identity::mqtt(&profile.config).and_then(|k| self.s.identities.color(&k)));
                        }
                        if row.on_hover_text(format!("{}:{}", profile.config.host, profile.config.port)).clicked() {
                            load = Some(key.clone());
                        }
                    }
                });
                identity::stripe(ui, profiles.response.rect, self.s.target_color());
            })
            .response
            .on_disabled_hover_text(t("请先断开连接"));
            ui.menu_button(t("保存"), |ui| {
                ui.set_min_width(210.);
                ui.label(t("连接配置"));
                ui.add(egui::TextEdit::singleline(&mut self.mq.profile).hint_text(t("名称")).char_limit(80).desired_width(210.));
                #[cfg(windows)]
                ui.add_enabled(!self.s.net.mqtt.pass.is_empty(), egui::Checkbox::new(&mut self.mq.remember, t("使用 Windows 帐户加密保存密码")));
                #[cfg(not(windows))]
                ui.weak(t("密码仅用于当前会话"));
                let key = self.mq.profile.trim().to_owned();
                let exists = self.mq.book.connections.contains_key(&key);
                ui.horizontal(|ui| {
                    if ui.add_enabled(!key.is_empty(), egui::Button::new(if exists { t("覆盖保存") } else { t("保存") })).clicked() {
                        self.mqtt_save_profile();
                        ui.close_menu();
                    }
                    if exists {
                        ui.menu_button(t("删除"), |ui| {
                            if ui.button(t("确认删除")).clicked() {
                                if self.mq.update(|book| {
                                    book.connections.remove(&key);
                                }) {
                                    if self.s.mqtt_last == key {
                                        self.s.mqtt_last.clear();
                                    }
                                    self.mq.profile.clear();
                                    self.mq.remember = false;
                                }
                                ui.close_menu();
                            }
                        });
                    }
                });
            });
        });
        if let Some(name) = load {
            self.mqtt_load(&name);
        }
        ui.add_space(4.);
    }

    pub(super) fn mqtt_subscriptions(&mut self, ui: &mut egui::Ui) {
        eyebrow(ui, t("订阅主题"), &tf("{} 个", &[&self.s.net.mqtt.subs.len()]));
        let m = &mut self.s.net.mqtt;
        let input_id = ui.make_persistent_id("mqtt-subscription-entry");
        let hint = t("订阅主题无效，+ 匹配一层，# 只能放在末层");
        let mut submit = false;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.;
            let button = ui.painter().layout_no_wrap(t("订阅").into(), FontId::proportional(13.), TEXT());
            let w = (ui.available_width() - 76. - button.size().x).max(35.);
            let field = ui.add_sized(
                vec2(w, 26.),
                egui::TextEdit::singleline(&mut self.sub_input)
                    .id(input_id)
                    .hint_text("device/+/state")
                    .font(FontId::new(12., FontFamily::Monospace)),
            );
            submit = field.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
            ui.menu_button(format!("Q{}", self.mq.sub_level), |ui| {
                for level in 0..=2 {
                    if ui.selectable_value(&mut self.mq.sub_level, level, format!("QoS {level}")).clicked() {
                        ui.close_menu();
                    }
                }
            });
            let valid = net::mqtt::valid_topic(self.sub_input.trim(), true);
            if !valid && !self.sub_input.trim().is_empty() {
                ui.painter().rect_stroke(field.rect, R_WIDGET, st(1., WARN()), egui::StrokeKind::Inside);
                field.on_hover_text(hint);
            }
            let subscribe = egui::Button::new(RichText::new(t("订阅")).color(if valid { ON_ACCENT() } else { TEXT2() }))
                .fill(if valid { ACCENT() } else { BG3() })
                .min_size(vec2(0., 26.));
            submit |= ui.add_enabled(valid, subscribe).on_disabled_hover_text(hint).clicked();
        });
        if submit {
            let topic = self.sub_input.trim().to_string();
            if !net::mqtt::valid_topic(&topic, true) {
                ui.memory_mut(|mem| mem.request_focus(input_id));
                self.toast(hint, WARN());
                return;
            }
            if !m.subs.contains(&topic) {
                m.subs.push(topic.clone());
            }
            m.sub_qos.insert(topic.clone(), self.mq.sub_level);
            if let Some(c) = &self.conn {
                let _ = c.cmd.send(Cmd::Subscribe(topic, self.mq.sub_level));
            }
            self.sub_input.clear();
            ui.memory_mut(|mem| mem.request_focus(input_id));
        }
        let mut remove = None;
        for (i, topic) in m.subs.iter().enumerate() {
            let level = m.sub_qos.get(topic).copied().unwrap_or(m.qos).min(2);
            ui.push_id(("topic", topic), |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 4.;
                    let col = kw_colors()[i % 6];
                    let (r, _) = ui.allocate_exact_size(vec2(3., 16.), Sense::hover());
                    ui.painter().rect_filled(r, 2., col);
                    let w = (ui.available_width() - 78.).max(35.);
                    let label = topic_label(topic, ((w - 10.) / 7.5) as usize);
                    let chosen = self.sub_input == *topic;
                    let row = ui
                        .add_sized(
                            vec2(w, 26.),
                            egui::Button::new(RichText::new(label).font(FontId::new(12.5, FontFamily::Monospace)).color(if chosen { ACCENT() } else { TEXT() }))
                                .truncate()
                                .selected(chosen),
                        )
                        .on_hover_text(format!("{topic} · QoS {level}"));
                    row.context_menu(|ui| {
                        if ui.button(t("复制")).clicked() {
                            ui.ctx().copy_text(topic.clone());
                            ui.close_menu();
                        }
                    });
                    if row.clicked() {
                        self.sub_input.clone_from(topic);
                        self.mq.sub_level = level;
                        ui.memory_mut(|mem| mem.request_focus(input_id));
                    }
                    ui.menu_button(format!("Q{level}"), |ui| {
                        for q in 0..=2 {
                            if ui.selectable_label(q == level, format!("QoS {q}")).clicked() {
                                if chosen {
                                    self.mq.sub_level = q;
                                }
                                m.sub_qos.insert(topic.clone(), q);
                                if let Some(c) = &self.conn {
                                    let _ = c.cmd.send(Cmd::Subscribe(topic.clone(), q));
                                }
                                ui.close_menu();
                            }
                        }
                    });
                    if icon_button(ui, Icon::Close, t("取消订阅"), false).clicked() {
                        remove = Some(i);
                    }
                })
            });
        }
        if let Some(i) = remove {
            let topic = m.subs.remove(i);
            m.sub_qos.remove(&topic);
            if let Some(c) = &self.conn {
                let _ = c.cmd.send(Cmd::Unsubscribe(topic));
            }
        }
    }
    pub(super) fn mqtt_actions(&mut self, ui: &mut egui::Ui) {
        if self.mq.refreshed.is_none() || (ui.input(|i| i.pointer.any_pressed()) && self.mq.refreshed.is_some_and(|at| at.elapsed() > Duration::from_secs(3))) {
            self.mq.refresh();
        }
        if let Some(err) = self.mq.error.take() {
            self.toast(err, ERR());
        }
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 6.;
            let mut select = None;
            ui.menu_button(t("发布模板"), |ui| {
                ui.set_min_width(220.);
                ui.add(egui::TextEdit::singleline(&mut self.mq.template).hint_text(t("名称")).char_limit(80).desired_width(220.));
                let key = self.mq.template.trim().to_string();
                let exists = self.mq.book.messages.contains_key(&key);
                let m = &self.s.net.mqtt;
                let enabled = !key.is_empty() && net::mqtt::valid_topic(&m.pub_topic, false) && !self.send_text.is_empty() && self.send_text.len() <= 262144;
                ui.horizontal(|ui| {
                    if ui
                        .add_enabled(enabled, egui::Button::new(if exists { t("覆盖保存") } else { t("保存") }))
                        .on_disabled_hover_text(t("请填写名称、发布主题和消息，最多 256 KiB"))
                        .clicked()
                    {
                        let m = &self.s.net.mqtt;
                        let msg = Message {
                            topic: m.pub_topic.clone(),
                            text: self.send_text.clone(),
                            hex: self.s.hex_send,
                            qos: m.qos,
                            retain: m.retain,
                        };
                        if self.mq.update(|b| {
                            b.messages.insert(key.clone(), msg);
                        }) {
                            self.toast(t("已保存"), OK());
                        }
                        ui.close_menu();
                    }
                    if exists {
                        ui.menu_button(t("删除"), |ui| {
                            if ui.button(t("确认删除")).clicked() {
                                if self.mq.update(|b| {
                                    b.messages.remove(&key);
                                }) {
                                    self.mq.template.clear();
                                }
                                ui.close_menu();
                            }
                        });
                    }
                });
                if !self.mq.book.messages.is_empty() {
                    ui.separator();
                }
                egui::ScrollArea::vertical().max_height(260.).show(ui, |ui| {
                    for (name, msg) in &self.mq.book.messages {
                        if ui.selectable_label(*name == key, name).on_hover_text(format!("{} · QoS {}", msg.topic, msg.qos)).clicked() {
                            select = Some((name.clone(), msg.clone()));
                            ui.close_menu();
                        }
                    }
                });
            });
            if let Some((name, msg)) = select {
                self.mq.template = name;
                self.repeat = false;
                self.s.line_by_line = false;
                self.s.multiline = msg.text.contains('\n');
                self.s.hex_send = msg.hex;
                self.send_text = msg.text;
                let m = &mut self.s.net.mqtt;
                m.pub_topic = msg.topic;
                m.retain = msg.retain;
                m.qos = msg.qos.min(2);
                self.mqtt_sync();
            }
            if ui.add_enabled(!self.s.hex_send && !self.send_text.is_empty(), egui::Button::new(t("格式化 JSON"))).clicked() {
                match serde_json::from_str::<serde_json::Value>(&self.send_text).and_then(|value| serde_json::to_string_pretty(&value)) {
                    Ok(text) => {
                        self.repeat = false;
                        self.s.line_by_line = false;
                        self.s.multiline = true;
                        self.send_text = text;
                    }
                    Err(e) => self.toast(e.to_string(), WARN()),
                }
            }
            if !self.mq.recent.is_empty() {
                let mut chosen = None;
                let menu = ui.menu_button(t("最近主题"), |ui| {
                    let rows = self.mq.recent_menu.get_or_insert_with(|| self.mq.recent.iter().cloned().collect());
                    ui.set_width(280.);
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(t("只看匹配")).small().color(TEXT2()));
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if ui.small_button(t("重置")).clicked() {
                                chosen = Some(String::new());
                                ui.close_menu();
                            }
                        });
                    });
                    ui.separator();
                    egui::ScrollArea::vertical().max_height(260.).show(ui, |ui| {
                        for (topic, count) in rows.iter() {
                            let pattern = format!("[{topic}]");
                            let active = self.filter_only && self.search == pattern;
                            ui.horizontal(|ui| {
                                let w = (ui.available_width() - 40.).max(70.);
                                let b = egui::Button::new(RichText::new(topic_label(topic, 22)).monospace().size(12.))
                                    .shortcut_text(count.to_string())
                                    .truncate()
                                    .selected(active);
                                if ui.add_sized(vec2(w, 26.), b).on_hover_text(topic).clicked() {
                                    chosen = Some(pattern);
                                    ui.close_menu();
                                }
                                if icon_button(ui, Icon::Copy, t("复制"), false).clicked() {
                                    ui.ctx().copy_text(topic.clone());
                                    ui.close_menu();
                                }
                            });
                        }
                    });
                });
                if menu.inner.is_none() {
                    self.mq.recent_menu = None;
                }
                if let Some(pattern) = chosen {
                    self.search = pattern;
                    self.filter_only = !self.search.is_empty();
                    self.search_hit = None;
                    self.view_dirty = true;
                }
            }
            if self.filter_only && self.search.starts_with('[') && self.search.ends_with(']') {
                let label = topic_label(&self.search, 18);
                if ui
                    .add(egui::Button::new(RichText::new(format!("{label}  ×")).monospace().size(11.5).color(ACCENT())).selected(true))
                    .on_hover_text(format!("{} · {}", self.search, t("清空搜索")))
                    .clicked()
                {
                    self.search.clear();
                    self.filter_only = false;
                    self.search_hit = None;
                    self.view_dirty = true;
                }
            }
            ui.menu_button(t("更多"), |ui| self.quick_send_buttons(ui));
            if self.s.net.mqtt.retain {
                ui.colored_label(WARN(), t("保留消息"));
            }
        });
    }

    pub(super) fn mqtt_sync(&self) {
        if let Some(c) = &self.conn {
            let m = &self.s.net.mqtt;
            let _ = c.cmd.send(Cmd::PubOptions(m.pub_topic.clone(), m.qos, m.retain));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn compact_topic_keeps_the_leaf_and_wildcards() {
        assert_eq!(topic_label("a/+/b", 5), "a/+/b");
        assert_eq!(topic_label("楼层/控制器/设备/#", 7), "楼层…设备/#");
        assert!(topic_label("site/sensors/room/temperature", 16).ends_with("emperature"));
    }

    #[test]
    fn saved_profiles_and_templates_survive_restart_without_plaintext_passwords() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("book.json");
        let mut m = MqttConfig {
            pass: "private-example".into(),
            user: "tester".into(),
            ..Default::default()
        };
        m.sub_qos.insert("qccom/#".into(), 2);
        let profile = Profile::from_config(&m, false).unwrap();
        Library::update(&path, |b| {
            b.connections.insert("lab".into(), profile);
        })
        .unwrap();
        Library::update(&path, |b| {
            b.messages.insert(
                "status".into(),
                Message {
                    topic: "lab/out".into(),
                    text: "01 FE".into(),
                    qos: 1,
                    hex: true,
                    retain: true,
                },
            );
        })
        .unwrap();
        let book = Library::load(&path).unwrap();
        assert_eq!(book.connections["lab"].config.sub_qos["qccom/#"], 2);
        assert!(book.messages["status"].hex && book.messages["status"].retain);
        assert!(!std::fs::read_to_string(path).unwrap().contains("private-example"));
        assert!(!serde_json::to_string(&m).unwrap().contains("private-example"));
    }
    #[test]
    fn unreadable_library_is_never_replaced() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("library.json");
        std::fs::write(&path, "{").unwrap();
        assert!(Library::update(&path, |_| {}).is_err());
        assert_eq!(std::fs::read_to_string(path).unwrap(), "{");
    }
    #[cfg(windows)]
    #[test]
    fn windows_remember_password_round_trip() {
        let m = MqttConfig {
            pass: "private-example".into(),
            ..Default::default()
        };
        let saved = Profile::from_config(&m, true).unwrap();
        assert_ne!(saved.password, m.pass.as_bytes());
        assert_eq!(saved.read_password().unwrap(), m.pass);
    }
}
