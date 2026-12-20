//! 发送预览和命令栏共用组包逻辑。预览只在打开时生成，不入队、不写历史。

use super::*;
use std::fmt::Write;

pub(super) enum Packets {
    Single(Vec<u8>),
    Lines(VecDeque<Vec<u8>>),
}

impl App {
    pub(super) fn prepare_input(&self, text: &str) -> Result<Packets, String> {
        let multiline = self.s.multiline && text.contains('\n');
        if multiline && self.s.line_by_line {
            let lines = text.lines().filter(|line| !line.trim().is_empty()).map(|line| self.encode_input(line)).collect::<Result<_, _>>()?;
            return Ok(Packets::Lines(lines));
        }
        if multiline && !self.s.hex_send {
            let separator = match self.line_ending() {
                LineEnding::None | LineEnding::Lf => "\n",
                LineEnding::Cr => "\r",
                LineEnding::CrLf => "\r\n",
            };
            let joined = text.lines().collect::<Vec<_>>().join(separator);
            return self.encode_input(&joined).map(Packets::Single);
        }
        self.encode_input(text).map(Packets::Single)
    }

    fn send_preview_text(&self) -> Result<String, String> {
        let mut target = if let Some(active) = &self.connected {
            active.clone()
        } else if self.s.transport == Transport::Serial {
            if self.s.port.is_empty() {
                t("未选择串口").to_owned()
            } else {
                self.s.port.clone()
            }
        } else {
            self.s.net.label(self.s.transport)
        };
        if self.s.transport == Transport::Mqtt {
            let _ = write!(target, " → {}", self.s.net.mqtt.pub_topic.trim());
        }
        let mut summary = format!("{}  {}\n", t("目标"), target);
        if self.s.hex_send {
            let _ = writeln!(summary, "HEX · {}", self.s.send_check.name());
        } else {
            // 兼容旧配置：ASCII 模式按 UTF-8 发送，Latin-1 模式采用 Windows-1252。
            let encoding = match self.s.encoding {
                Encoding::Ascii => "ASCII (TX: UTF-8)",
                Encoding::Latin1 => "Latin-1 (TX: Windows-1252)",
                encoding => encoding.name(),
            };
            let _ = writeln!(summary, "{} · {}", encoding, self.line_ending().name());
        }
        let packets = self.prepare_input(&self.send_text)?;
        let mut count = 0;
        let mut total = 0;
        let mut sample = String::new();
        let mut inspect = |packet: &[u8]| {
            if packet.is_empty() {
                return;
            }
            count += 1;
            total += packet.len();
            if count <= 4 {
                let _ = write!(sample, "\n#{count}  ");
                for (index, byte) in packet.iter().take(24).enumerate() {
                    if index > 0 && index % 8 == 0 {
                        sample.push_str("\n    ");
                    }
                    let _ = write!(sample, "{byte:02X} ");
                }
                if packet.len() > 24 {
                    sample.push('…');
                }
            }
        };
        match &packets {
            Packets::Single(packet) => inspect(packet),
            Packets::Lines(lines) => lines.iter().for_each(|packet| inspect(packet)),
        }
        summary.push_str(&tf("{} 包 · {} 字节", &[&count, &total]));
        summary.push_str(sample.trim_end());
        if count > 4 {
            summary.push_str("\n…");
        }
        Ok(summary)
    }

    pub(super) fn send_preview_menu(&self, ui: &mut egui::Ui) {
        let key = ui.make_persistent_id(("send-preview", self.session_slot));
        let menu = ui.menu_button(t("预览"), |ui| {
            ui.small(t("打开预览时的目标和数据"));
            let summary = ui.data_mut(|data| data.get_temp_mut_or_insert_with(key, || self.send_preview_text()).clone());
            match summary {
                Ok(text) => ui.monospace(text),
                Err(error) => ui.colored_label(ERR(), error),
            }
        });
        if menu.inner.is_none() {
            ui.data_mut(|data| data.remove::<Result<String, String>>(key));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn background_repeat_and_targeted_commands_keep_their_send_settings() {
        let settings = Settings {
            telemetry: false,
            auto_update: false,
            hex_send: true,
            send_check: crate::checksum::Check::Sum8,
            line_ending: LineEnding::Cr,
            repeat_ms: 10,
            multiline: true,
            line_by_line: true,
            line_gap_ms: 750,
            ..Default::default()
        };
        let cc = eframe::CreationContext::_new_kittest(egui::Context::default());
        let mut app = App::with_settings(&cc, settings, vec![], vec![]);
        let (uart_cmd, uart) = std::sync::mpsc::channel();
        app.conn = Some(Connection { cmd: uart_cmd });
        app.connected = Some("serial fixture".into());
        app.send_text = "01 02".into();
        app.repeat = true;
        app.last_repeat = Instant::now() - Duration::from_secs(1);

        app.use_slot(1);
        assert!(!app.s.hex_send && !app.s.multiline && !app.s.line_by_line && !app.repeat);
        assert_eq!(app.s.send_check, crate::checksum::Check::None);
        let (tcp_cmd, tcp) = std::sync::mpsc::channel();
        app.conn = Some(Connection { cmd: tcp_cmd });
        app.connected = Some("tcp fixture".into());
        app.s.line_ending = LineEnding::Lf;
        app.s.repeat_ms = 60000;
        app.s.line_gap_ms = 2000;
        app.send_text = "tcp".into();
        app.tick_background();
        assert!(matches!(uart.try_recv(), Ok(Cmd::Send(bytes)) if bytes == [1, 2, 3]));
        assert!(tcp.try_recv().is_err());
        assert!(app.send_preview_text().unwrap().contains("#1  74 63 70 0A"));

        let command = |slot| QuickCmd {
            payload: "AT".into(),
            target: Some(slot),
            ..Default::default()
        };
        app.send_quick(&command(0));
        assert!(matches!(uart.try_recv(), Ok(Cmd::Send(bytes)) if bytes == b"AT\r"));
        app.use_slot(0);
        assert!(app.s.hex_send && app.s.multiline && app.s.line_by_line && app.repeat);
        assert_eq!(app.s.line_gap_ms, 750);
        assert_eq!(app.s.repeat_ms, 10);
        app.send_quick(&command(1));
        assert!(matches!(tcp.try_recv(), Ok(Cmd::SendObserved(bytes)) if bytes == b"AT\n"));
    }

    #[test]
    fn preview_and_send_share_packet_boundaries_and_encoding() {
        let cc = eframe::CreationContext::_new_kittest(egui::Context::default());
        let settings = Settings {
            telemetry: false,
            auto_update: false,
            ..Default::default()
        };
        let mut app = App::with_settings(&cc, settings, vec![], vec![]);
        app.s.transport = Transport::Serial;
        app.s.port = "test-uart".into();
        app.s.line_ending = LineEnding::CrLf;
        app.s.multiline = true;
        app.s.line_by_line = true;
        app.s.encoding = Encoding::Ascii;
        app.send_text = "é\n\nAT".into();
        let preview = app.send_preview_text().unwrap();
        assert!(preview.contains("test-uart") && preview.contains("TX: UTF-8"));
        assert!(preview.contains("#1  C3 A9 0D 0A") && preview.contains("#2  41 54 0D 0A"));
        assert!(app.s.history.is_empty() && app.seq.is_none());
        app.connected = Some("actual-uart".into());
        let preview = app.send_preview_text().unwrap();
        assert!(preview.contains("actual-uart") && !preview.contains("test-uart"));
        app.connected = None;
        app.s.line_by_line = false;
        app.s.transport = Transport::Mqtt;
        let Packets::Single(bytes) = app.prepare_input("a\nb\n").unwrap() else { panic!() };
        assert_eq!(bytes, b"a\nb");
        app.s.encoding = Encoding::Latin1;
        app.send_text = "€".into();
        assert!(app.send_preview_text().unwrap().contains("#1  80"));
        app.s.hex_send = true;
        app.s.send_check = crate::checksum::Check::Sum8;
        app.send_text = "01 02".into();
        assert!(app.send_preview_text().unwrap().contains("#1  01 02 03"));
        let (cmd, sent) = std::sync::mpsc::channel();
        app.conn = Some(crate::serial::Connection { cmd });
        assert!(sent.try_recv().is_err());
        app.send_input(false);
        assert!(matches!(sent.try_recv(), Ok(Cmd::Send(bytes)) if bytes == [1, 2, 3]));
        assert_eq!(app.s.history, ["01 02"]);
        app.send_text = "ZZ".into();
        assert!(app.send_preview_text().is_err());
        app.repeat = true;
        app.send_input(true);
        assert!(!app.repeat && sent.try_recv().is_err());
        assert_eq!(app.s.history, ["01 02"]);
    }
}
