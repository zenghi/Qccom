//! An explicit visual grouping of endpoints. It never selects a session or
//! changes a command destination. Slots, aliases and connectivity can all change.
use super::*;
use crate::net::MqttConfig;

const HUES: usize = 8;
// Paired inks for dark and light backgrounds. The same index survives a theme change.
const PALETTE: [([u8; 3], [u8; 3]); HUES] = [
    ([103, 189, 255], [10, 95, 180]),
    ([70, 218, 207], [0, 117, 115]),
    ([150, 213, 114], [66, 113, 21]),
    ([248, 201, 89], [140, 91, 0]),
    ([255, 152, 105], [179, 70, 21]),
    ([255, 133, 161], [183, 41, 83]),
    ([219, 147, 255], [136, 56, 171]),
    ([159, 166, 255], [86, 78, 196]),
];

fn hue(n: usize, light: bool) -> Color32 {
    let (dark, day) = PALETTE[n];
    let [r, g, b] = if light { day } else { dark };
    Color32::from_rgb(r, g, b)
}

#[derive(Serialize, Deserialize, Default)]
#[serde(default)]
pub(super) struct Identities {
    endpoints: BTreeMap<String, u8>,
    labels: [String; HUES],
}

pub(super) fn serial(port: &str) -> Option<String> {
    let port = if cfg!(windows) { port.trim_start_matches(r"\\.\") } else { port };
    (!port.is_empty()).then(|| {
        let mut key = format!("serial:{port}");
        if cfg!(windows) {
            key.make_ascii_uppercase();
        }
        key
    })
}

pub(super) fn ble(id: &str) -> Option<String> {
    (!id.is_empty()).then(|| format!("ble:{id}"))
}

// Only identify the endpoint. Never keep a connection string, password, SSH
// command, WebSocket path/token, MQTT topic, or payload in the visual settings.
fn address(host: &str) -> &str {
    host.trim().split(['?', '#', '/']).next().unwrap_or_default().rsplit('@').next().unwrap_or_default()
}

fn network(proto: &str, host: &str, port: u16, client: &str) -> Option<String> {
    let host = address(host).trim_matches(['[', ']']);
    (!host.is_empty()).then(|| format!("{proto}:[{}]:{port}/{client}", host.to_ascii_lowercase()))
}

pub(super) fn ssh(host: &crate::remote::Host) -> Option<String> {
    network(host.proto.name(), &host.host, host.port, "")
}

pub(super) fn mqtt(m: &MqttConfig) -> Option<String> {
    network(if m.tls { "mqtts" } else { "mqtt" }, &m.host, m.port, &m.client_id)
}

impl Settings {
    pub(super) fn identity_key(&self) -> Option<String> {
        let n = &self.net;
        match self.transport {
            Transport::Serial => serial(&self.port),
            Transport::Ble => ble(&n.ble.id),
            Transport::Mqtt => mqtt(&n.mqtt),
            Transport::TcpClient => network("tcp", &n.tcp_host, n.tcp_port, ""),
            Transport::TcpServer => Some(format!("listen:{}", n.server_port)),
            Transport::Udp => network("udp", &n.udp_host, n.udp_port, &n.udp_local.to_string()),
            Transport::Ws => {
                let url = crate::ws::parse_url(&n.ws.url).ok()?;
                network(if url.tls { "wss" } else { "ws" }, &url.host, url.port, "")
            }
        }
    }

    pub(super) fn target_color(&self) -> Option<Color32> {
        if self.identities.is_empty() {
            return None;
        }
        self.identities.color(&self.identity_key()?)
    }

    /// Human-readable description for the snapshot, captured once and never
    /// used as the routing address. Avoid exposing any URL query or credentials.
    pub(super) fn snapshot_source(&self) -> String {
        let host = match self.transport {
            Transport::Serial => self.port.strip_prefix("/dev/").unwrap_or(&self.port).to_owned(),
            Transport::Ws => crate::ws::parse_url(&self.net.ws.url)
                .map(|url| format!("WS · {}:{}", address(&url.host), url.port))
                .unwrap_or_else(|_| "WS".into()),
            Transport::Mqtt => format!("MQTT · {}:{}", address(&self.net.mqtt.host), self.net.mqtt.port),
            Transport::Ble => self.net.ble.label(),
            Transport::TcpClient => format!("TCP · {}:{}", address(&self.net.tcp_host), self.net.tcp_port),
            Transport::TcpServer => format!("TCP · :{}", self.net.server_port),
            Transport::Udp => format!("UDP · {}:{}", address(&self.net.udp_host), self.net.udp_port),
        };
        let group = self.identity_key().and_then(|key| self.identities.label(&key));
        match group {
            Some(name) => format!("{name} · {host}"),
            None => host,
        }
    }
}

impl Identities {
    pub(super) fn is_empty(&self) -> bool {
        self.endpoints.is_empty()
    }

    fn index(&self, key: &str) -> Option<usize> {
        self.endpoints.get(key).map(|&n| n as usize).filter(|&n| n < HUES)
    }

    pub(super) fn color(&self, key: &str) -> Option<Color32> {
        Some(hue(self.index(key)?, is_light()))
    }

    fn label(&self, key: &str) -> Option<&str> {
        let name = self.labels[self.index(key)?].trim();
        (!name.is_empty()).then_some(name)
    }

    pub(super) fn serial_color(&self, port: &str) -> Option<Color32> {
        if self.is_empty() {
            return None;
        }
        self.color(&serial(port)?)
    }

    pub(super) fn menu(&mut self, ui: &mut egui::Ui, key: &str) {
        ui.push_id(("identity-menu", key), |ui| {
            let active = self.index(key);
            ui.horizontal(|ui| {
                ui.label(RichText::new(t("设备身份色")).strong().color(TEXT()));
                if active.is_some() && ui.small_button(t("移除")).clicked() {
                    self.endpoints.remove(key);
                    ui.close_menu();
                }
            });
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 2.;
                for n in 0..HUES {
                    let color = hue(n, is_light());
                    let (rect, response) = ui.allocate_exact_size(vec2(23., 26.), Sense::click());
                    let p = ui.painter();
                    let center = rect.center();
                    p.circle_filled(center, 7., color);
                    if active == Some(n) || response.hovered() || response.has_focus() {
                        p.circle_stroke(center, 10., st(1.5, if active == Some(n) { color } else { TEXT2() }));
                    }
                    if active == Some(n) {
                        p.circle_filled(center, 2.5, BG1());
                    }
                    let tip = if self.labels[n].trim().is_empty() {
                        format!("{} · {}", t("设备身份色"), n + 1)
                    } else {
                        self.labels[n].clone()
                    };
                    if response.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(tip).clicked() {
                        self.endpoints.insert(key.to_owned(), n as u8);
                    }
                }
            });
            if let Some(n) = self.index(key) {
                let r = ui.add(
                    egui::TextEdit::singleline(&mut self.labels[n])
                        .id_salt(n)
                        .desired_width(186.)
                        .char_limit(16)
                        .hint_text(t("同色分组名（选填）")),
                );
                if r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                    ui.close_menu();
                }
            }
        });
    }
}

impl App {
    /// A compact picker that remains available even without a sidebar or open connection.
    pub(super) fn identity_picker(&mut self, ui: &mut egui::Ui) {
        let Some(key) = self.s.identity_key() else { return };
        let color = self.s.identities.color(&key);
        let name = self.s.identities.label(&key).unwrap_or_default();
        let tip = if name.is_empty() {
            t("设备身份色").to_owned()
        } else {
            format!("{} · {name}", t("设备身份色"))
        };
        let text = if !name.is_empty() && ui.available_width() >= 550. {
            format!("     {}", truncate(name, 9))
        } else {
            "    ".to_string()
        };
        let button = ui.menu_button(RichText::new(text).size(12.).color(TEXT()), |ui| self.s.identities.menu(ui, &key)).response;
        let pos = pos2((button.rect.left() + 12.).min(button.rect.center().x), button.rect.center().y);
        let chip = Rect::from_center_size(pos, vec2(12., 12.));
        if let Some(c) = color {
            ui.painter().rect_filled(chip, 3., c);
        } else {
            draw_icon(ui.painter(), chip.expand(1.5), Icon::Palette, if button.hovered() { ACCENT() } else { TEXT3() });
        }
        button.on_hover_text(tip);
    }
}

pub(super) fn stripe(ui: &egui::Ui, rect: Rect, color: Option<Color32>) {
    if let Some(c) = color.filter(|_| rect.height() >= 9. && rect.width() >= 10.) {
        let mark = Rect::from_center_size(pos2(rect.left() + 3.5, rect.center().y), vec2(3., (rect.height() - 8.).min(20.)));
        ui.painter().rect_filled(mark, 1.5, c);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn endpoint_color_survives_restart_and_serial_alias_changes() {
        let mut s = Settings {
            port: "COM7".into(),
            ..Default::default()
        };
        let key = s.identity_key().unwrap();
        s.identities.endpoints.insert(key, 2);
        s.identities.labels[2] = "Bench B".into();
        s.aliases.insert("COM7".into(), "Debug".into());
        let mut restored: Settings = serde_json::from_value(serde_json::to_value(s).unwrap()).unwrap();
        assert_eq!(restored.identities.serial_color("COM7"), restored.target_color());
        assert_eq!(restored.snapshot_source(), "Bench B · COM7");
        restored.port = "COM8".into();
        assert_eq!(restored.target_color(), None);
        assert!(serial("").is_none() && ble("").is_none());
        if cfg!(windows) {
            assert_eq!(serial("COM7"), serial(r"\\.\com7"));
        }
    }

    #[test]
    fn grouping_does_not_depend_on_credentials_payloads_or_topics() {
        let mut m = MqttConfig {
            client_id: "rigA".into(),
            ..Default::default()
        };
        let key = mqtt(&m).unwrap();
        m.pass = "private".into();
        m.pub_topic = "/cmd".into();
        m.host.make_ascii_uppercase();
        assert_eq!(mqtt(&m).unwrap(), key);
        m.client_id = "rigB".into();
        assert_ne!(mqtt(&m).unwrap(), key);
        let mut s = Settings {
            transport: Transport::Ws,
            ..Default::default()
        };
        s.net.ws.url = "wss://user:private@host.local/path?auth=secret".into();
        for value in [s.identity_key().unwrap_or_default(), s.snapshot_source()] {
            assert!(!value.contains("private") && !value.contains("secret"));
        }
    }

    #[test]
    fn unrecognized_color_index_is_ignored() {
        let mut set = Identities::default();
        set.endpoints.insert("invalid".into(), 255);
        assert!(set.color("invalid").is_none());
        assert!(set.label("invalid").is_none());
    }
}
