use super::*;
impl App {
    pub(in crate::app) fn studio_ui(&mut self, ctx: &egui::Context) {
        self.studio.surface.begin_frame(ctx.available_rect().size());
        self.stop_inactive_computer();
        if let Some(port) = self.studio.poll(ctx) {
            self.show_studio_port(port);
        }
        self.poll_agent(ctx);
        self.poll_capture();
        self.studio.patch.poll(ctx);
        if !self.studio.open {
            self.exit_connection();
            self.poll_retest(ctx);
            self.studio.pending = None;
            return;
        }
        if !self.studio.loaded {
            (self.studio.profile, self.studio.saved) = provider::Accounts::load();
            self.studio.remember = !self.studio.profile.key.is_empty();
            self.studio.loaded = true;
            if self.studio.tab != Tab::Trace {
                self.studio.trace_slot = self.session_slot;
            }
        }
        if self.studio.tab != Tab::Models {
            self.studio.setup = None;
        }
        self.enforce_draft_policy();
        self.show_studio_surface(ctx);
        self.stop_inactive_computer();
        if !self.studio.open {
            self.exit_connection();
            self.studio.pending = None;
            self.poll_agent(ctx);
        }
        self.poll_retest(ctx);
    }
    fn trace_ui(&mut self, ui: &mut egui::Ui) {
        if !self.studio.origin.is_empty() {
            ui.collapsing(t("原始选区"), |ui| {
                ui.monospace(&self.studio.origin);
            });
            ui.horizontal_wrapped(|ui| {
                for term in trace::terms(&self.studio.origin) {
                    if ui.selectable_label(self.studio.query == term, &term).clicked() {
                        self.studio.query = term;
                        self.start_trace()
                    }
                }
            });
            if let Some((_, _, file, line)) = work::src_ref(&self.studio.origin) {
                if ui.link(format!("{file}:{line}")).clicked() {
                    self.open_src_ref(&file, line)
                }
            }
        }
        ui.horizontal_wrapped(|ui| {
            let entry = ui.add(
                egui::TextEdit::singleline(&mut self.studio.query)
                    .desired_width((ui.available_width() - 90.).max(140.))
                    .hint_text(t("错误码、关键字、函数、Topic")),
            );
            if primary_button(ui, t("追溯")).clicked() || entry.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                self.start_trace()
            }
        });
        if self.studio.tracing.is_some() {
            ui.spinner();
        }
        ui.weak(t("只在本机查找近期日志和已跟踪代码。相关提交按首条命中的归属及文本增减查找，包含标签不代表故障起点。"));
        if self.studio.trace_root.is_none() && self.studio.trace_log.is_empty() && self.studio.query.is_empty() {
            return;
        }
        if self.studio_root() != self.studio.trace_root {
            ui.weak(t("工程已变更，请重新查找"));
            return;
        }
        let mut file = None;
        let mut commit = None;
        let mut log = None;
        let h = &self.studio.hits;
        if !h.files.is_empty() {
            eyebrow(ui, t("代码位置"), "");
            for (name, line, s) in &h.files {
                if ui.link(format!("{name}:{line}   {s}")).clicked() {
                    file = Some((name.clone(), *line))
                }
            }
        }
        if !h.changes.is_empty() {
            eyebrow(ui, t("关联提交"), "Git");
            for (sha, s, v) in &h.changes {
                ui.horizontal_wrapped(|ui| {
                    if ui.link(&sha[..8]).clicked() {
                        commit = Some(sha.clone())
                    }
                    if !v.is_empty() {
                        pill(ui, v, WARN())
                    }
                    ui.label(s);
                });
            }
        }
        if !self.studio.trace_log.is_empty() {
            eyebrow(ui, t("近期日志"), "");
            for (id, ts, msg) in &self.studio.trace_log {
                if ui.link(format!("{}  {msg}", id + 1)).clicked() {
                    log = Some((*id, *ts))
                }
            }
        }
        if ui.button(t("加入 AI 草稿")).clicked() {
            let mut s = format!("{}\n搜索词 {}\n", self.studio.origin, self.studio.query);
            for (name, line, text) in h.files.iter().take(8) {
                s += &format!("{name}:{line} {text}\n")
            }
            for (sha, text, ver) in &h.changes {
                s += &format!("{sha} {text} {ver}\n")
            }
            self.studio_log_review(s, self.studio.trace_private || self.studio.trace_root != self.studio_root())
        }
        if (file.is_some() || commit.is_some()) && self.studio.trace_root != self.studio_root() {
            self.studio.note = "工程已切换，请重新追溯".into();
            return;
        }
        if let (Some(root), Some((path, n))) = (&self.studio.trace_root, file) {
            match desktop::project_file(root, &path).and_then(|f| self.open_studio_file(&f, n)) {
                Ok(()) => {
                    self.goto_pane(Pane::Code);
                    self.studio_reveal_project()
                }
                Err(e) => self.studio.note = e,
            }
        }
        if let Some(hash) = commit {
            self.goto_pane(Pane::Git);
            self.gitv.reveal_commit(&hash);
            self.studio_reveal_project()
        }
        if let Some((id, ts)) = log {
            let slot = self.studio.trace_slot;
            if slot < self.sessions.len() && (slot == self.session_slot || self.sessions[slot].is_some()) && self.with_session(slot, |a| a.buf.get(id).is_some_and(|l| l.ts.timestamp_micros() == ts)) {
                let pane = toolbox::tool_of_slot(slot).map(Pane::Tool).unwrap_or(Pane::Serial(slot));
                self.goto_pane(pane);
                self.with_session(slot, |a| {
                    a.scroll_to = Some(id);
                    a.auto_scroll = false;
                    a.sel = Some((id, id))
                });
                self.studio_reveal_project();
            } else {
                self.studio.note = "日志已过期，请重新查找".into()
            }
        }
    }
    fn control_ui(&mut self, ui: &mut egui::Ui) {
        if cfg!(windows) && self.studio.pending.is_none() && ui.button(t("桌面任务")).clicked() {
            self.open_pilot(false);
        }
        let mut plan = None;
        if let Some(p) = self.studio.pending.clone() {
            egui::Frame::group(ui.style()).fill(BG2()).show(ui, |ui| {
                ui.colored_label(WARN(), t("等待本次授权"));
                ui.strong(p.action.title());
                if let Some(root) = &p.root {
                    ui.monospace(root.display().to_string());
                }
                if let Some(t) = &p.target {
                    ui.label(format!("PID {}   {}", t.pid, t.title));
                }
                if let Some(path) = p.action.file() {
                    ui.monospace(path);
                }
                if let Action::Open { line, .. } = &p.action {
                    ui.label(format!("L{line}"));
                }
                if let Action::Replace { before, after, .. } = &p.action {
                    ui.colored_label(ERR(), format!("− {before}"));
                    ui.colored_label(OK(), format!("+ {after}"));
                    ui.weak(t("应用到当前编辑器，可撤销。若已开启自动保存，将遵循原有设置。"));
                }
                if p.action.executable() {
                    ui.colored_label(WARN(), t("构建和测试会运行工程中的程序，可能写入文件。仅对可信工程执行。"));
                }
                ui.horizontal_wrapped(|ui| {
                    if primary_button(ui, t("确认执行一次")).clicked() {
                        self.studio.pending = None;
                        let title = p.action.title();
                        self.studio.note = self.apply_action(p.clone()).unwrap_or_else(|e| e);
                        self.studio.audit(format!("{title} · {}", self.studio.note));
                    }
                    if ui.button(t("取消")).clicked() {
                        self.studio.pending = None;
                        self.studio.audit("已取消本次操作".into());
                    }
                });
            });
            return;
        }
        if self.studio.job.is_some() {
            ui.horizontal(|ui| {
                ui.spinner();
                if ui.button(t("停止任务")).clicked() {
                    if let Some(job) = &self.studio.job {
                        job.cancel.store(true, std::sync::atomic::Ordering::Release)
                    }
                }
            });
        }
        if !self.studio.actions.is_empty() {
            eyebrow(ui, t("模型建议"), t("逐项确认"));
            for (i, a) in self.studio.actions.iter().enumerate() {
                if matches!(a, Action::Replace { .. }) {
                    if ui.button(t("逐块查看代码建议")).clicked() {
                        self.studio.tab = Tab::Review;
                    }
                    continue;
                }
                ui.horizontal_wrapped(|ui| {
                    ui.label(format!("{}  {}", i + 1, a.title()));
                    if let Some(p) = a.file() {
                        ui.monospace(p);
                    }
                    if ui.button(t("预览")).clicked() {
                        plan = Some((a.clone(), true))
                    }
                });
            }
            if ui.button(t("丢弃计划")).clicked() {
                self.studio.actions.clear()
            }
        }
        eyebrow(ui, t("本机工程"), t("本地运行"));
        if let Some(root) = self.studio_root() {
            ui.monospace(root.display().to_string());
            ui.horizontal_wrapped(|ui| {
                for a in [Action::Folder, Action::Status, Action::Check, Action::Test, Action::Build] {
                    if ui.button(a.title()).clicked() {
                        plan = Some((a, false))
                    }
                }
            });
        } else if ui.button(t("打开工程")).clicked() {
            self.code.pick_project()
        }
        if cfg!(windows) {
            ui.separator();
            eyebrow(ui, t("外部窗口"), "Windows");
            ui.weak(t("窗口标题仅在本地显示。切换窗口后需再次预览。"));
            if ui.button(t("列出窗口")).clicked() {
                self.studio.windows = desktop::windows();
                self.studio.target = None;
            }
            if !self.studio.windows.is_empty() {
                egui::ComboBox::from_id_salt("window-choice")
                    .width(ui.available_width() - 15.)
                    .truncate()
                    .selected_text(self.studio.target.as_ref().map_or(t("选择目标窗口"), |w| w.title.as_str()))
                    .show_ui(ui, |ui| {
                        for w in &self.studio.windows {
                            ui.selectable_value(&mut self.studio.target, Some(w.clone()), format!("{} · {}", w.pid, w.title));
                        }
                    });
            }
            if self.studio.target.is_some() {
                ui.horizontal_wrapped(|ui| {
                    for a in [Action::Focus, Action::SnapLeft, Action::SnapRight, Action::Maximize, Action::Restore, Action::Minimize] {
                        if ui.button(a.title()).clicked() {
                            plan = Some((a, false))
                        }
                    }
                });
            }
        }
        if let Some((a, model)) = plan {
            if let Err(e) = self.prepare_action(a, model) {
                self.studio.note = e
            }
        }
        if !self.studio.result.is_empty() {
            eyebrow(ui, t("任务输出"), t("仅限本地"));
            if ui.button(t("加入 AI 草稿")).clicked() {
                self.studio_log_review(self.studio.result.clone(), self.studio.result_private || self.studio.result_root != self.studio_root())
            }
            ui.add(egui::Label::new(RichText::new(&self.studio.result).monospace()).wrap().selectable(true));
        }
        if !self.studio.events.is_empty() {
            ui.collapsing(t("本次操作记录"), |ui| {
                for event in &self.studio.events {
                    ui.small(event);
                }
            });
        }
    }
}

impl App {
    pub(super) fn studio_content(&mut self, ui: &mut egui::Ui) {
        let rect = ui.max_rect();
        if rect.width() < 140. || rect.height() < 80. {
            return;
        }
        let mut head = ui.new_child(
            egui::UiBuilder::new()
                .id_salt("chat-head")
                .max_rect(Rect::from_min_max(rect.min + vec2(10., 0.), pos2(rect.right() - 8., rect.top() + 44.)))
                .layout(Layout::left_to_right(Align::Center)),
        );
        self.studio_header(&mut head);
        let page = self.studio.tab;
        let mut area = rect.shrink(1.);
        area.min.y += 44.;
        ui.painter().hline(area.x_range(), area.top(), st(1., LINE()));
        let mut content = ui.new_child(egui::UiBuilder::new().id_salt(("studio", page as u8)).max_rect(area));
        content.set_clip_rect(area.intersect(ui.clip_rect()));
        if page == Tab::Agent {
            self.agent_ui(&mut content);
        } else if page == Tab::Pilot {
            self.pilot_ui(&mut content);
        } else if page == Tab::Models {
            self.models_ui(&mut content);
        } else if page == Tab::Ask {
            self.workbench_ai(&mut content);
        } else {
            egui::Frame::new().inner_margin(14).show(&mut content, |ui| {
                egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                    ui.set_min_width(ui.available_width());
                    ui.spacing_mut().item_spacing.y = 8.;
                    if !self.studio.note.is_empty() {
                        ui.colored_label(ACCENT(), &self.studio.note);
                    }
                    match page {
                        Tab::Agent | Tab::Ask | Tab::Pilot | Tab::Models => unreachable!(),
                        Tab::Review => self.review_ui(ui),
                        Tab::Retest => self.retest_ui(ui),
                        Tab::Trace => self.trace_ui(ui),
                        Tab::Scene => {
                            self.capture_ui(ui);
                            ui.separator();
                            self.scenes_ui(ui)
                        }
                        Tab::Desktop => self.control_ui(ui),
                    }
                });
            });
        }
    }
}

impl App {
    fn stop_inactive_computer(&mut self) {
        self.guard_pilot();
        if self.studio.computer_job.is_none() {
            return;
        }
        if !self.studio.open {
            self.studio.stop_receiving();
        } else if self.studio.context != self.studio_root() {
            self.studio.stop_receiving();
            self.studio.note = t("工程已切换，已停止后续操作").into();
        }
    }
    /// Select a tab only. Never pass a connection request through the serial
    /// picker, change an existing port assignment, or replace a pending send.
    fn show_studio_port(&mut self, port: crate::serial::PortEntry) {
        if !self.studio.open || self.studio.context != self.studio_root() {
            return;
        }
        let mut matches = self.ports.iter().filter(|p| p.name.eq_ignore_ascii_case(&port.name));
        if !self.ports_seen || matches.next() != Some(&port) || matches.next().is_some() {
            self.studio.output = t("串口列表正在变化，未切换。请重新查询后再试。").into();
            return;
        }
        let slot = self.serial_tabs.iter().copied().find(|&slot| sess::serial_name_eq(self.serial_port_for(slot), &port.name));
        let slot = slot.unwrap_or_else(|| {
            let slot = self.new_serial_log_slot();
            self.with_session(slot, |app| app.s.port.clone_from(&port.name));
            slot
        });
        self.nav_manual();
        if self.side_pane().is_none() || !self.focus_docked_serial(slot) {
            self.goto_pane(Pane::Serial(slot));
        }
        let status = self.with_session(slot, |app| {
            if app.conn.is_some() {
                t("已切换到现有会话，保持原连接。")
            } else if app.autobaud.is_some() || app.reconnect.is_some() {
                t("已选中端口，原有自动检测或重连仍在进行。")
            } else {
                t("已选中调试端口，未发起连接。")
            }
        });
        self.studio.output = format!("**{}** · {status}", port.name);
        self.studio_reveal_project();
    }
}

#[cfg(test)]
mod serial_navigation_tests {
    use crate::serial::PortEntry;
    #[test]
    fn closing_the_window_revokes_pending_local_computer_actions_before_delivery() {
        let mut app = super::super::tests::fixture();
        app.studio.open = true;
        app.studio.context = app.studio_root();
        let job = super::computer::Job::new(false);
        let cancel = job.cancellation();
        app.studio.computer_job = Some(job);
        let (tx, rx) = std::sync::mpsc::sync_channel(1);
        app.studio.in_flight = Some(rx);
        app.stop_inactive_computer();
        assert!(!cancel.load(std::sync::atomic::Ordering::Acquire));
        app.studio.open = false;
        app.stop_inactive_computer();
        assert!(cancel.load(std::sync::atomic::Ordering::Acquire));
        assert!(app.studio.computer_job.is_none() && app.studio.in_flight.is_none());
        assert!(tx.send(super::Answer::Delta("late".into())).is_err());
    }
    #[test]
    fn selecting_a_com_preserves_prior_tabs_and_never_opens_a_port() {
        let mut app = super::super::tests::fixture();
        app.studio.open = true;
        app.studio.context = app.studio_root();
        let port = PortEntry {
            name: "COM37".into(),
            desc: "USB 37".into(),
        };
        app.ports_seen = true;
        app.ports = vec![port.clone()];
        app.s.port = "COM11".into();
        app.on_rx(b"kept\r\n".to_vec());
        let old = app.session_slot;
        let count = app.serial_tabs.len();
        let total = app.buf.total();
        app.show_studio_port(port.clone());
        let selected = app.session_slot;
        assert_ne!(selected, old);
        assert_eq!(app.serial_tabs.len(), count + 1);
        assert_eq!(app.serial_port_for(old), "COM11");
        assert_eq!(app.serial_port_for(selected), "COM37");
        assert!(app.conn.is_none() && app.autobaud.is_none() && app.reconnect.is_none() && !app.serial_opened);
        app.use_session(old);
        assert_eq!(app.buf.total(), total);
        app.show_studio_port(port.clone());
        assert_eq!(app.session_slot, selected);
        assert_eq!(app.serial_tabs.len(), count + 1);
        assert!(app.conn.is_none() && app.reconnect.is_none());
        app.use_session(old);
        app.ports[0].desc = "identity changed".into();
        app.show_studio_port(port.clone());
        assert_eq!(app.session_slot, old);
        app.ports = vec![port.clone(), port.clone()];
        app.show_studio_port(port.clone());
        assert_eq!(app.session_slot, old);
        app.ports = vec![port.clone()];
        app.studio.open = false;
        app.show_studio_port(port);
        assert_eq!(app.session_slot, old);
    }
}
