use super::*;
/// An allow-list of workspace state; never serialize an entire connection,
/// output buffer, command history, login, model key or device payload here.
#[derive(Clone, Serialize, Deserialize)]
pub(crate) struct Scene {
    pub name: String,
    pub at: String,
    pub project: Option<PathBuf>,
    pub layout: work::Layout,
    pub port: String,
    pub serial: PortConfig,
    pub anchor: Option<(u64, i64)>,
    pub recording: Option<PathBuf>,
    pub host: String,
    pub mqtt_port: u16,
    pub tls: bool,
    pub subs: Vec<String>,
    pub qos: BTreeMap<String, u8>,
    pub files: Vec<PathBuf>,
    pub cursor: Option<(PathBuf, usize)>,
    #[serde(default)]
    pub repository: Option<String>,
    pub hash: Option<String>,
}
impl App {
    pub(super) fn capture_scene(&mut self, name: String) -> Scene {
        let (port, serial, anchor, recording) = self.with_session(self.selected_serial, |app| {
            let id = app.sel.map(|s| s.0).or_else(|| app.log_top.map(|t| t.0)).or_else(|| app.buf.total().checked_sub(1));
            let anchor = id.and_then(|id| app.buf.get(id).map(|l| (id, l.ts.timestamp_micros())));
            (app.s.port.clone(), app.s.cfg, anchor, app.buf.recording_path().map(PathBuf::from))
        });
        let m = &self.s.net.mqtt;
        let at = chrono::Local::now().format("%Y-%m-%d %H:%M:%S").to_string();
        let name = if name.trim().is_empty() {
            format!("{}  {}", port, at)
        } else {
            name.trim().chars().take(80).collect()
        };
        Scene {
            name,
            at,
            project: self.studio_root(),
            layout: self.current_layout(),
            port,
            serial,
            anchor,
            recording,
            host: m.host.clone(),
            mqtt_port: m.port,
            tls: m.tls,
            subs: m.subs.clone(),
            qos: m.sub_qos.clone(),
            files: self.code.open_files(),
            cursor: self.code.here(),
            repository: (!self.gitv.s.root.is_empty()).then(|| self.gitv.s.root.clone()),
            hash: self.gitv.selected_hash().map(str::to_owned),
        }
    }
    pub(super) fn restore_scene(&mut self, scene: &Scene) -> Result<String, String> {
        if self.studio_root() != scene.project {
            return Err("请先打开此快照对应的工程，避免关闭其他工程草稿".into());
        }
        let mut notes = vec!["已恢复布局"];
        self.apply_layout(&scene.layout);
        if !scene.port.is_empty() {
            let slot = self.serial_tabs.iter().copied().find(|&s| sess::serial_name_eq(self.serial_port_for(s), &scene.port));
            if let Some(slot) = slot {
                self.with_session(slot, |app| {
                    if app.conn.is_none() && app.reconnect.is_none() && app.autobaud.is_none() {
                        app.s.cfg = scene.serial;
                        app.baud_text = scene.serial.baud.to_string();
                    } else {
                        notes.push("串口忙，保留当前参数")
                    }
                    if let Some((id, time)) = scene.anchor {
                        if app.buf.get(id).is_some_and(|l| l.ts.timestamp_micros() == time) {
                            app.auto_scroll = false;
                            app.scroll_to = Some(id);
                            app.sel = Some((id, id));
                            notes.push("已定位日志");
                        } else {
                            notes.push("原始日志已不在缓冲区")
                        }
                    }
                })
            } else {
                notes.push("原串口未找到")
            }
        }
        let match_broker = {
            let m = &self.s.net.mqtt;
            (m.host.as_str(), m.port, m.tls) == (scene.host.as_str(), scene.mqtt_port, scene.tls)
        };
        if !scene.subs.is_empty() || match_broker {
            let mqtt_busy = self.with_session(sess::slot_of(Transport::Mqtt), |app| app.conn.is_some() || app.reconnect.is_some());
            if match_broker && !mqtt_busy {
                self.s.net.mqtt.subs.clone_from(&scene.subs);
                self.s.net.mqtt.sub_qos.clone_from(&scene.qos);
                notes.push("已恢复 MQTT 订阅配置");
            } else {
                notes.push("MQTT 在线或服务端不同，保留当前配置")
            }
        }
        let mut missing = 0;
        for file in scene.files.iter().take(64) {
            if file.is_file() {
                self.code.open_file(file, None)
            } else {
                missing += 1
            }
        }
        if missing > 0 || scene.files.len() > 64 {
            notes.push("部分文件缺失或超出 64 个上限")
        }
        if let Some((path, line)) = &scene.cursor {
            if path.is_file() {
                self.code.goto_loc(path, *line)
            }
        }
        if let Some(hash) = &scene.hash {
            self.gitv.activate(scene.project.as_deref());
            if scene.repository.as_deref() == Some(self.gitv.s.root.as_str()) {
                self.gitv.reveal_commit(hash);
                notes.push("已请求定位提交，分支保持不变")
            } else {
                notes.push("仓库已改变，保留当前 Git 选择")
            }
        }
        Ok(notes.join(" · "))
    }
    pub(super) fn scenes_ui(&mut self, ui: &mut egui::Ui) {
        ui.heading(t("现场快照"));
        ui.label(t("保留布局、串口参数、日志位置、MQTT 订阅、已打开文件和 Git 选中提交。不会主动连接设备、切换分支或保存密码。"));
        ui.horizontal_wrapped(|ui| {
            ui.add(
                egui::TextEdit::singleline(&mut self.studio.name)
                    .hint_text(t("快照名称"))
                    .char_limit(80)
                    .desired_width((ui.available_width() - 116.).max(86.)),
            );
            if ui.button(t("保存现场")).clicked() {
                let name = std::mem::take(&mut self.studio.name);
                let scene = self.capture_scene(name);
                self.s.scenes.insert(0, scene);
                self.s.scenes.truncate(20);
                self.studio.remove_idx = None;
                self.studio.note = "已保存到当前窗口，保留最近 20 份".into();
            }
        });
        ui.weak(t("本机恢复仅定位仍在缓冲区中的日志。导出前请确认文件路径和主题可以分享。"));
        let mut restore = None;
        let mut remove = None;
        for (i, scene) in self.s.scenes.iter().enumerate() {
            ui.separator();
            ui.horizontal_wrapped(|ui| {
                ui.strong(&scene.name);
                ui.weak(&scene.at);
            });
            if let Some(root) = scene.project.as_ref() {
                ui.weak(root.display().to_string());
            }
            ui.horizontal_wrapped(|ui| {
                ui.monospace(format!(
                    "{}  {} {} · {} 个文件 · MQTT ×{}",
                    scene.port,
                    scene.serial.baud,
                    scene.serial.short(),
                    scene.files.len(),
                    scene.subs.len()
                ));
                if let Some(h) = &scene.hash {
                    ui.label(RichText::new(h.get(..8).unwrap_or(h)).monospace().color(ACCENT()));
                }
            });
            ui.horizontal_wrapped(|ui| {
                if ui.button(t("恢复现场")).clicked() {
                    restore = Some(i)
                }
                if ui.button(t("导出 JSON")).clicked() {
                    if let Some(p) = rfd::FileDialog::new().set_file_name("qccom-scene.json").save_file() {
                        self.studio.note = serde_json::to_vec_pretty(scene)
                            .map_err(|e| e.to_string())
                            .and_then(|bytes| crate::history::save_file(&p, &bytes))
                            .map_or_else(|e| e, |()| "已导出，请核对路径和主题后再分享".into());
                    }
                }
                if let Some(file) = &scene.recording {
                    if ui.button(t("录制位置")).clicked() {
                        crate::codeview::reveal(file)
                    }
                }
                if self.studio.remove_idx == Some(i) {
                    if ui.button(RichText::new(t("确认删除")).color(ERR())).clicked() {
                        remove = Some(i)
                    }
                    if ui.button(t("取消")).clicked() {
                        self.studio.remove_idx = None
                    }
                } else if ui.button(t("删除")).clicked() {
                    self.studio.remove_idx = Some(i)
                }
            });
        }
        if let Some(i) = restore {
            let scene = self.s.scenes[i].clone();
            self.studio.note = self.restore_scene(&scene).unwrap_or_else(|e| e);
        }
        if let Some(i) = remove {
            self.s.scenes.remove(i);
            self.studio.remove_idx = None;
        }
    }
}
