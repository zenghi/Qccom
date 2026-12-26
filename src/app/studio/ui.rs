use super::*;
impl App {
    pub(in crate::app) fn studio_ui(&mut self, ctx: &egui::Context) {
        self.studio.poll(ctx);
        self.poll_agent(ctx);
        self.poll_capture();
        self.studio.probes.poll(ctx);
        self.studio.patch.poll(ctx);
        if !self.studio.open {
            self.poll_retest(ctx);
            self.studio.pending = None;
            return;
        }
        if !self.studio.loaded {
            self.studio.profile = Profile::load();
            self.studio.remember = !self.studio.profile.key.is_empty();
            self.studio.loaded = true;
            if self.studio.tab != Tab::Trace {
                self.studio.trace_slot = self.session_slot;
            }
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
            .id(egui::Id::new("studio-32"))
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
                head.spacing_mut().item_spacing.x = 6.;
                let narrow = rect.width() < 710.;
                if !narrow {
                    let (r, _) = head.allocate_exact_size(vec2(26., 30.), Sense::hover());
                    draw_icon(head.painter(), r.shrink(2.), Icon::Relations, ACCENT());
                    head.label(RichText::new(t("研发助手")).strong().size(16.));
                    head.add_space(8.);
                    head.separator();
                }
                let mut page = self.studio.tab;
                for (tab, label) in [(Tab::Agent, "工程智能体"), (Tab::Ask, "普通问答"), (Tab::Retest, "自动复测")] {
                    if rect.width() < 510. && tab != Tab::Agent {
                        continue;
                    }
                    head.selectable_value(&mut page, tab, t(label));
                }
                let links = [
                    (Tab::Ask, "普通问答"),
                    (Tab::Review, "代码审阅"),
                    (Tab::Trace, "故障追溯"),
                    (Tab::Retest, "自动复测"),
                    (Tab::Scene, "现场快照"),
                    (Tab::Desktop, "电脑操作"),
                    (Tab::Models, "模型 API"),
                ];
                let more = links
                    .iter()
                    .find(|(tab, _)| *tab == page && (rect.width() < 510. || !matches!(tab, Tab::Ask | Tab::Retest)))
                    .map(|v| v.1)
                    .unwrap_or("更多");
                head.menu_button(format!("{} ▾", t(more)), |ui| {
                    for (tab, name) in links {
                        if ui.selectable_value(&mut page, tab, t(name)).clicked() {
                            ui.close_menu();
                        }
                    }
                });
                head.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if icon_button(ui, Icon::Close, t("关闭"), false).clicked() {
                        self.studio.open = false;
                    }
                    if viewport.width() > 690. && icon_button(ui, if self.studio.docked { Icon::Maximize } else { Icon::DockRight }, t("切换全屏与右侧停靠"), self.studio.docked).clicked() {
                        self.studio.docked = !self.studio.docked;
                    }
                    if icon_button(ui, Icon::Gear, t("模型 API"), page == Tab::Models).clicked() {
                        page = Tab::Models;
                    }
                    if ui.available_width() > 192. {
                        let p = &self.studio.profile;
                        let name = if p.model.is_empty() {
                            t("配置 API Key").to_string()
                        } else {
                            p.model.chars().take(22).collect()
                        };
                        if ui.add(egui::Button::new(RichText::new(name).color(TEXT2())).frame(false)).on_hover_text(&p.base).clicked() {
                            page = Tab::Models;
                        }
                    }
                });
                if page != self.studio.tab {
                    self.studio.agent.return_to_task = page == Tab::Models && self.studio.tab == Tab::Agent;
                    self.studio.tab = page;
                    self.studio.note.clear();
                    self.studio.pending = None;
                    if page == Tab::Trace && self.studio.origin.is_empty() {
                        self.studio.trace_slot = self.session_slot;
                    }
                }
                let mut area = rect.shrink(1.);
                area.min.y += 48.;
                ui.painter().hline(area.x_range(), area.top(), st(1., LINE()));
                let mut content = ui.new_child(egui::UiBuilder::new().id_salt(("studio", page as u8)).max_rect(area));
                content.set_clip_rect(area.intersect(ui.clip_rect()));
                if page == Tab::Agent {
                    self.agent_ui(&mut content);
                } else {
                    egui::Frame::new().inner_margin(14).show(&mut content, |ui| {
                        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                            ui.set_min_width(ui.available_width());
                            ui.spacing_mut().item_spacing.y = 8.;
                            if !self.studio.note.is_empty() {
                                ui.colored_label(ACCENT(), &self.studio.note);
                            }
                            match page {
                                Tab::Agent => unreachable!(),
                                Tab::Ask => self.workbench_ai(ui),
                                Tab::Review => self.review_ui(ui),
                                Tab::Retest => self.retest_ui(ui),
                                Tab::Trace => self.trace_ui(ui),
                                Tab::Scene => {
                                    self.capture_ui(ui);
                                    ui.separator();
                                    self.scenes_ui(ui)
                                }
                                Tab::Desktop => self.control_ui(ui),
                                Tab::Models => self.models_ui(ui),
                            }
                        });
                    });
                }
            });
        if !self.studio.open {
            self.studio.pending = None;
            self.poll_agent(ctx);
        }
        self.poll_retest(ctx);
    }
    fn models_ui(&mut self, ui: &mut egui::Ui) {
        eyebrow(ui, t("模型服务"), t("仅在点击请求时联网"));
        let mut private = self.local_project();
        if let Some(root) = self.studio_root() {
            let project = self.studio.project_paths.project(&root);
            if ui.checkbox(&mut private, t("此工程的研发助手仅使用本机模型")).on_hover_text(root.display().to_string()).changed() {
                project.set(&mut self.s.local_ai_projects, private);
                if private {
                    self.studio.private_draft |= !self.studio.input.is_empty();
                }
            }
            ui.collapsing(t("工程外发限制"), |ui| {
                ui.weak(t("勾选的内容只可发往本机模型。手动粘贴的内容请自行核对。"));
                ui.horizontal_wrapped(|ui| {
                    for (paths, name) in [
                        (&mut self.s.ai_code_local, "代码与提交"),
                        (&mut self.s.ai_logs_local, "日志与事件"),
                        (&mut self.s.ai_ids_local, "可识别的设备标识"),
                        (&mut self.s.ai_attachments_local, "所有附加内容"),
                    ] {
                        let mut enabled = project.in_list(paths);
                        if ui.checkbox(&mut enabled, t(name)).changed() {
                            project.set(paths, enabled);
                        }
                    }
                });
            });
            self.enforce_draft_policy();
        }
        let st = &mut self.studio;
        if st.in_flight.is_none() && ui.small_button(t("导入电路助手的地址与模型")).clicked() {
            match crate::circuitview::saved_model() {
                Some((wire, base, model)) => {
                    st.profile = Profile::custom(wire, base, model, String::new());
                    st.remember = false;
                    st.models.clear();
                    st.probes = Default::default();
                    st.safety.preview = None;
                    st.note = "已载入地址与模型，未复制密钥。请检查地址后再填写密钥。".into();
                }
                None => st.note = "未找到已保存的电路助手连接".into(),
            }
        }
        let mut select = None;
        ui.add_enabled_ui(st.in_flight.is_none(), |ui| {
            ui.horizontal_wrapped(|ui| {
                egui::ComboBox::from_id_salt("provider")
                    .selected_text(&st.profile.name)
                    .width(ui.available_width().min(310.))
                    .show_ui(ui, |ui| {
                        for (i, p) in PROVIDERS.iter().enumerate() {
                            if ui.selectable_label(p.0 == st.profile.name, t(p.0)).clicked() {
                                select = Some(i)
                            }
                        }
                    });
                if let Some(i) = select.filter(|i| PROVIDERS[*i].0 != st.profile.name) {
                    st.profile = Profile::preset(i);
                    st.remember = false;
                    st.models.clear();
                    st.note.clear()
                }
                pill(
                    ui,
                    match st.profile.provider().3 {
                        provider::Wire::Chat => "Chat Completions",
                        provider::Wire::Messages => "Messages",
                        provider::Wire::Responses => "Responses",
                    },
                    VIOLET(),
                );
            });
            let custom = st.profile.provider().1.is_empty();
            if custom {
                if ui
                    .add(egui::TextEdit::singleline(&mut st.profile.base).desired_width(f32::INFINITY).hint_text("https://…/v1"))
                    .changed()
                {
                    st.profile.change_host();
                    st.models.clear();
                    st.remember = false;
                }
            } else {
                ui.monospace(&st.profile.base);
            }
            if ui
                .add(
                    egui::TextEdit::singleline(&mut st.profile.key)
                        .id_salt(("api-key", &st.profile.name, &st.profile.base))
                        .desired_width(f32::INFINITY)
                        .hint_text("API Key")
                        .password(true),
                )
                .changed()
            {
                st.probes = Default::default();
                st.safety.preview = None;
                st.safety.approval = false;
            }
            ui.horizontal_wrapped(|ui| {
                ui.add(
                    egui::TextEdit::singleline(&mut st.profile.model)
                        .desired_width((ui.available_width() - 110.).clamp(144., 340.))
                        .hint_text(t("模型或部署 ID")),
                );
                if ui.button(t("读取模型")).clicked() {
                    st.send(ui.ctx(), None, true, private)
                }
            });
            if !st.models.is_empty() {
                egui::ComboBox::from_id_salt("choose-model")
                    .selected_text(t("从可用模型中选择"))
                    .width(ui.available_width().min(350.))
                    .show_ui(ui, |ui| {
                        for model in &st.models {
                            if ui.selectable_label(*model == st.profile.model, model).clicked() {
                                st.profile.model = model.clone()
                            }
                        }
                    });
            }
            st.probes.ui(ui, &st.profile, private);
            ui.horizontal_wrapped(|ui| {
                if st.probes.unsupported(&st.profile, provider::Probe::Stream) {
                    st.profile.stream = false;
                    ui.weak(t("流式检测未通过，使用普通回复"));
                } else {
                    ui.checkbox(&mut st.profile.stream, t("流式输出"));
                }
                if cfg!(windows) {
                    ui.checkbox(&mut st.remember, t("使用 Windows 帐户加密保存密钥"));
                } else {
                    ui.weak(t("密钥仅本次会话有效"));
                }
            });
            ui.horizontal_wrapped(|ui| {
                if primary_button(ui, t("保存并返回")).clicked() {
                    match st.profile.save(st.remember) {
                        Ok(()) => {
                            st.tab = if st.agent.return_to_task { Tab::Agent } else { Tab::Ask };
                            st.agent.return_to_task = false;
                            st.note = "已保存服务配置".into()
                        }
                        Err(e) => st.note = e,
                    }
                }
                if ui.button(t("清除密钥")).clicked() {
                    st.remember = false;
                    st.note = st.profile.forget().map_or_else(|e| e, |_| "密钥已清除".into());
                }
            });
        });
        ui.weak(t("预设模型可手动更改。部分账户需要部署 ID。切换服务或修改地址后需重新填写密钥。模型列表只发送鉴权请求。"));
        if st.in_flight.is_some() && ui.button(t("停止接收")).clicked() {
            st.in_flight = None;
            st.note = "已停止接收".into()
        }
    }
    fn workbench_ai(&mut self, ui: &mut egui::Ui) {
        let root = self.studio_root();
        let private = self.local_project();
        let pending = self.studio.safety.preview.is_some();
        let wide = ui.available_width() >= 846.;
        let name = root.as_ref().and_then(|r| r.file_name()).unwrap_or_default().to_string_lossy();
        ui.horizontal_wrapped(|ui| {
            pill(ui, "QCCOM  /  AI", ACCENT());
            if !name.is_empty() {
                ui.strong(name);
            }
            if let Some(hash) = self.gitv.selected_hash() {
                ui.monospace(hash.chars().take(9).collect::<String>());
            }
            if private {
                pill(ui, t("仅限本机模型"), OK());
            }
        });
        if wide {
            let w = (ui.available_width() * 0.36).clamp(310., 380.);
            egui::SidePanel::right("ai-inspector")
                .resizable(false)
                .exact_width(w)
                .frame(egui::Frame::new().fill(BG2()).inner_margin(14).corner_radius(9.))
                .show_inside(ui, |ui| {
                    if pending {
                        eyebrow(ui, t("请求预览"), "");
                        self.studio.request_ui(ui, root, private);
                    } else {
                        eyebrow(ui, t("模型与权限"), "");
                        if ui.selectable_label(self.studio.safety.inspector, t("连接设置")).clicked() {
                            self.studio.safety.inspector = !self.studio.safety.inspector;
                        }
                        if self.studio.safety.inspector {
                            self.models_ui(ui);
                        } else {
                            self.scope_ui(ui);
                        }
                    }
                });
            ui.add_enabled_ui(!pending, |ui| {
                self.evidence_ui(ui);
                self.studio_ask(ui);
            });
        } else if pending {
            eyebrow(ui, t("请求预览"), "");
            self.studio.request_ui(ui, root, private);
        } else {
            self.evidence_ui(ui);
            self.studio_ask(ui);
            ui.collapsing(t("模型与权限"), |ui| self.scope_ui(ui));
        }
    }
    fn scope_ui(&mut self, ui: &mut egui::Ui) {
        let st = &mut self.studio;
        ui.strong(&st.profile.name);
        ui.monospace(&st.profile.model);
        ui.add(egui::Label::new(RichText::new(&st.profile.base).small().color(TEXT2())).wrap());
        ui.separator();
        ui.strong(if st.allow_plan {
            t("操作建议 · 逐项确认")
        } else if st.allow_edits {
            t("改码 · 先审阅差异")
        } else {
            t("只读分析")
        });
        ui.weak(t("当前窗口未授权模型直接写入设备或运行电脑命令。"));
        ui.separator();
        ui.strong(t("附件范围"));
        if st.safety.attached.is_empty() {
            ui.weak(t("仅编辑框内的内容"));
        } else {
            for entry in st.safety.attached.iter().rev().take(6) {
                ui.small(entry);
            }
        }
        ui.strong(t("额外脱敏词"));
        ui.add(
            egui::TextEdit::multiline(&mut st.safety.extra)
                .hint_text(t("例如客户名称，每行一个，仅本次会话有效"))
                .desired_rows(2)
                .desired_width(f32::INFINITY)
                .char_limit(1024),
        );
        ui.weak(t("自动遮盖常见令牌、认证头、设备长号码和证书，请在发送前核对。"));
        if ui.button(t("本次操作记录")).clicked() {
            st.tab = Tab::Desktop;
        }
    }
    fn studio_ask(&mut self, ui: &mut egui::Ui) {
        if self.studio.inline {
            pill(ui, t("行内改码 · 选区限定"), VIOLET());
        }
        let root = self.studio_root();
        let private = self.local_project();
        ui.horizontal_wrapped(|ui| {
            if ui
                .button(RichText::new(format!("{}  /  {}", self.studio.profile.name, self.studio.profile.model)).color(ACCENT()))
                .clicked()
            {
                self.studio.tab = Tab::Models
            }
            if ui.button(t("配置 API Key")).clicked() {
                self.studio.tab = Tab::Models
            }
            if ui.button("MCP").on_hover_text(t("共享调试会话")).clicked() {
                self.ai.open_for(self.session_slot);
            }
        });
        let scope = if private || self.studio.private_draft {
            t("仅限本机模型")
        } else {
            t("先检查敏感信息")
        };
        eyebrow(ui, t("发送内容"), scope);
        ui.horizontal_wrapped(|ui| {
            if !self.studio.patch.running() && self.studio.in_flight.is_none() && self.studio.last_draft.is_some() && ui.button(t("取回上一份草稿")).clicked() {
                if let Some((text, private, safety)) = self.studio.last_draft.take() {
                    self.studio.input = text;
                    self.studio.private_draft = private;
                    self.studio.safety = safety;
                    self.studio.patch = Default::default();
                    self.studio.actions.clear();
                    self.studio.allow_edits = false;
                    self.studio.inline = false;
                    self.studio.allow_plan = false;
                }
            }
            if ui.button(t("近期日志")).clicked() {
                self.studio.safety.log = true;
                self.studio.safety.attached.push(format!("日志 · {}", self.s.port));
                let start = self.buf.lines.len().saturating_sub(18);
                for row in self.buf.lines.iter().skip(start) {
                    self.studio.input.push('\n');
                    self.studio.input.extend(row.plain.chars().take(360));
                }
            }
            if ui.button(t("函数或选区")).clicked() {
                if let Some((path, a, b, text)) = self.code.evolution_range() {
                    self.studio.safety.source = true;
                    self.studio.safety.attached.push(format!("{}  L{a}–{b}", path.file_name().unwrap_or_default().to_string_lossy()));
                    self.studio.input.push_str(&format!("\n{}  L{a}–{b}\n", path.file_name().unwrap_or_default().to_string_lossy()));
                    self.studio
                        .input
                        .extend(text.lines().skip(a - 1).take(b - a + 1).take(200).flat_map(|s| s.chars().chain(['\n'])).take(24000));
                } else {
                    self.studio.note = "请先选中一个代码文件".into()
                }
            }
            if ui.button(t("选中提交")).clicked() {
                if let Some(hash) = self.gitv.selected_hash() {
                    self.studio.private_draft |= self.restricted_at(&PathBuf::from(&self.gitv.s.root), true, false);
                    self.studio.safety.source = true;
                    self.studio.safety.attached.push(format!("Git {hash}"));
                    self.studio.input.push_str(&format!("\nGit {hash}"))
                } else {
                    self.studio.note = "请先选中 Git 提交".into()
                }
            }
            if ui.add_enabled(!self.studio.patch.running(), egui::Button::new(t("清空"))).clicked() {
                self.studio.input.clear();
                self.studio.safety = Default::default();
                self.studio.allow_plan = false;
                self.studio.allow_edits = false;
                self.studio.inline = false;
                self.studio.patch = Default::default();
                self.studio.private_draft = false;
                self.studio.output.clear();
                self.studio.pending = None;
                self.studio.actions.clear();
                self.studio.in_flight = None;
                self.studio.note.clear()
            }
        });
        self.enforce_draft_policy();
        let ids_limited = root.as_ref().is_some_and(|p| self.ids_local_at(p));
        let st = &mut self.studio;
        if ui
            .add(
                egui::TextEdit::multiline(&mut st.input)
                    .desired_width(f32::INFINITY)
                    .desired_rows(6)
                    .char_limit(65536)
                    .hint_text(t("描述故障或粘贴代码。只会发送此处的内容和已勾选的操作说明。")),
            )
            .changed()
            && ids_limited
            && guard::device_data(&st.input)
        {
            st.private_draft = true;
        }
        ui.horizontal_wrapped(|ui| {
            if st.in_flight.is_some() {
                ui.spinner();
                if ui.button(t("停止接收")).clicked() {
                    st.in_flight = None;
                    st.note = "已停止接收，服务端可能仍在处理".into()
                }
            } else {
                if primary_button(ui, t("预览请求")).clicked() {
                    if let Err(e) = st.preview_question(root, private) {
                        st.note = e;
                    }
                }
                if ui.checkbox(&mut st.allow_edits, t("仅建议改码")).changed() && st.allow_edits {
                    st.allow_plan = false;
                }
                if st.probes.unsupported(&st.profile, provider::Probe::Tool) {
                    st.allow_plan = false;
                    ui.weak(t("工具检测未通过，仅可问答或审阅代码"));
                } else if ui.checkbox(&mut st.allow_plan, t("允许提出电脑操作")).changed() && st.allow_plan {
                    st.allow_edits = false;
                }
            }
            ui.weak(format!("{} B", st.input.len()));
        });
        if st.allow_plan {
            ui.collapsing(t("附加操作说明 · 每步都需本地确认"), |ui| {
                ui.small(desktop::INSTRUCTION);
            });
        }
        if !st.output.is_empty() {
            if st.usage != provider::Usage::default() {
                ui.small(st.usage.label());
            }
            ui.separator();
            ui.horizontal_wrapped(|ui| {
                ui.strong(t("模型回复"));
                if ui.button(t("复制")).clicked() {
                    ui.ctx().copy_text(st.output.clone())
                }
                if !st.actions.is_empty() && ui.button(t("预览操作")).clicked() {
                    st.tab = if st.actions.iter().any(|x| matches!(x, Action::Replace { .. })) {
                        Tab::Review
                    } else {
                        Tab::Desktop
                    };
                }
            });
            if let Some((message, block)) = st.output.split_once("```qccom").filter(|_| !st.actions.is_empty()) {
                ui.add(egui::Label::new(message.trim_end()).wrap().selectable(true));
                ui.collapsing(t("查看操作原文"), |ui| {
                    ui.monospace(block.trim_end().trim_end_matches("```").trim());
                });
            } else {
                ui.add(egui::Label::new(&st.output).wrap().selectable(true));
            }
        }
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
