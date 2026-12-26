use super::*;
impl App {
    pub(in crate::app) fn studio_ui(&mut self, ctx: &egui::Context) {
        self.studio.poll(ctx);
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
        let viewport = ctx.screen_rect();
        let inset = if viewport.width() > 900. { 16.0 } else { 3.0 };
        let mut bounds = viewport.shrink(inset);
        if self.studio.docked && bounds.width() > 660. {
            bounds.min.x = bounds.max.x - (bounds.width() * 0.43).clamp(480., 720.);
        } else if !self.studio.docked && bounds.width() > 860. {
            bounds.min.x += 56.;
        }
        let frame = egui::Frame::new().fill(BG1()).stroke(st(1.0, LINE_HI())).corner_radius(12.).shadow(epaint::Shadow {
            offset: [0, 6],
            blur: 24,
            spread: 0,
            color: shade(72),
        });
        egui::Window::new(t("研发助手"))
            .id(egui::Id::new("studio-33"))
            .title_bar(false)
            .fixed_pos(bounds.min)
            .fixed_size(bounds.size() - vec2(2., 2.))
            .resizable(false)
            .frame(frame)
            .collapsible(false)
            .show(ctx, |ui| {
                self.studio.focus_layer = Some(ui.layer_id());
                ui.set_min_size(bounds.size() - vec2(2., 2.));
                let rect = ui.max_rect();
                let mut head = ui.new_child(
                    egui::UiBuilder::new()
                        .id_salt("head")
                        .max_rect(Rect::from_min_max(rect.min + vec2(12., 0.), pos2(rect.right() - 10., rect.top() + 48.)))
                        .layout(Layout::left_to_right(Align::Center)),
                );
                self.studio_header(&mut head, viewport.width());
                let page = self.studio.tab;
                let mut area = rect.shrink(1.);
                area.min.y += 48.;
                ui.painter().hline(area.x_range(), area.top(), st(1., LINE()));
                let mut content = ui.new_child(egui::UiBuilder::new().id_salt(("studio", page as u8)).max_rect(area));
                content.set_clip_rect(area.intersect(ui.clip_rect()));
                if page == Tab::Agent {
                    self.agent_ui(&mut content);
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
                                Tab::Agent | Tab::Ask | Tab::Models => unreachable!(),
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
            });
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
                    self.studio.open = false
                }
                Err(e) => self.studio.note = e,
            }
        }
        if let Some(hash) = commit {
            self.goto_pane(Pane::Git);
            self.gitv.reveal_commit(&hash);
            self.studio.open = false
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
                self.studio.open = false;
            } else {
                self.studio.note = "日志已过期，请重新查找".into()
            }
        }
    }
    fn control_ui(&mut self, ui: &mut egui::Ui) {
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
    fn studio_header(&mut self, ui: &mut egui::Ui, screen_width: f32) {
        let width = ui.available_width();
        let original = self.studio.tab;
        let mut next = original;
        let mut back = false;
        ui.spacing_mut().item_spacing.x = 5.;
        if original == Tab::Models {
            if ui.button(format!("‹  {}", t("返回"))).clicked() {
                back = true;
            }
            ui.add_space(6.);
            ui.label(RichText::new(t("模型连接")).size(16.).strong());
        } else {
            if width > 800. {
                let (r, _) = ui.allocate_exact_size(vec2(24., 28.), Sense::hover());
                draw_icon(ui.painter(), r.shrink(2.), Icon::Relations, ACCENT());
                ui.label(RichText::new(t("研发助手")).strong().size(16.));
                ui.add_space(6.);
                ui.separator();
            }
            let shortcuts = [
                (Tab::Agent, "工程智能体"),
                (Tab::Ask, "普通问答"),
                (Tab::Retest, "自动复测"),
                (Tab::Review, "代码审阅"),
                (Tab::Trace, "故障追溯"),
                (Tab::Scene, "现场快照"),
                (Tab::Desktop, "电脑操作"),
            ];
            let count = if width > 665. {
                3
            } else if width > 435. {
                2
            } else {
                0
            };
            for &(page, name) in &shortcuts[..count] {
                ui.selectable_value(&mut next, page, t(name));
            }
            let more = shortcuts[count..].iter().find(|(page, _)| page == &original).map_or("更多", |row| row.1);
            ui.menu_button(format!("{}  ▾", t(more)), |ui| {
                for &(page, name) in &shortcuts[count..] {
                    if ui.selectable_value(&mut next, page, t(name)).clicked() {
                        ui.close_menu();
                    }
                }
                ui.separator();
                if ui.button(t("模型连接")).clicked() {
                    next = Tab::Models;
                    ui.close_menu();
                }
            });
        }
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if icon_button(ui, Icon::Close, t("关闭"), false).clicked() {
                self.studio.open = false;
            }
            if screen_width > 690. && icon_button(ui, if self.studio.docked { Icon::Maximize } else { Icon::DockRight }, t("切换全屏与右侧停靠"), self.studio.docked).clicked() {
                self.studio.docked = !self.studio.docked;
            }
            if original == Tab::Models {
                return;
            }
            let p = &self.studio.profile;
            let ready = p.validate(false).is_ok();
            let width = ui.available_width();
            if width < 115. {
                if icon_button(ui, Icon::Gear, t("模型连接"), !ready).clicked() {
                    next = Tab::Models;
                }
                return;
            }
            let label = if ready { p.model.as_str() } else { t("配置模型") };
            let max = (width - 34.).max(36.);
            let shortened = ui.painter().layout_no_wrap(label.to_owned(), FontId::proportional(13.), TEXT()).size().x > max;
            let button = if ready && shortened { t("模型连接") } else { label };
            let text = RichText::new(format!("{button}  ▾")).size(13.).color(if ready { TEXT() } else { ACCENT() });
            if ui
                .add(
                    egui::Button::new(text)
                        .min_size(vec2(0., 28.))
                        .corner_radius(7.)
                        .fill(if ready { BG2() } else { ACCENT().gamma_multiply(0.12) }),
                )
                .on_hover_text(format!("{}  ·  {}\n{}", t("模型连接"), p.name, p.model))
                .clicked()
            {
                next = Tab::Models;
            }
        });
        if back {
            self.exit_connection();
        } else if next == Tab::Models {
            self.open_connection();
        } else if next != original {
            self.studio.tab = next;
            self.studio.pending = None;
            self.studio.note.clear();
            if next == Tab::Trace && self.studio.origin.is_empty() {
                self.studio.trace_slot = self.session_slot;
            }
        }
    }
}
