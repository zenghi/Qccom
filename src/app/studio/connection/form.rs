use super::*;

fn pane(ui: &mut egui::Ui, rect: Rect, id: &str) -> egui::Ui {
    let mut child = ui.new_child(egui::UiBuilder::new().id_salt(id).max_rect(rect).layout(Layout::top_down(Align::Min)));
    child.spacing_mut().item_spacing.y = 8.;
    child.set_clip_rect(ui.clip_rect().intersect(rect.expand(1.)));
    child
}
fn card(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui)) {
    egui::Frame::new().fill(BG1()).stroke(st(1., LINE())).corner_radius(12.).inner_margin(14).show(ui, |ui| {
        ui.set_width(ui.available_width());
        add(ui);
    });
}
pub(super) fn field(text: &mut String) -> egui::TextEdit<'_> {
    egui::TextEdit::singleline(text).desired_width(f32::INFINITY).margin(egui::Margin::symmetric(9, 7))
}
fn protocol(w: Wire) -> &'static str {
    match w {
        Wire::Chat => "Chat Completions",
        Wire::Responses => "Responses",
        Wire::Messages => "Messages",
    }
}
fn section(ui: &mut egui::Ui, icon: Icon, title: &str) {
    let (r, _) = ui.allocate_exact_size(vec2(19., 19.), Sense::hover());
    draw_icon(ui.painter(), r, icon, ACCENT());
    ui.label(RichText::new(title).size(15.).strong());
}
impl Browser {
    pub(super) fn filtered(&self, saved: &provider::Accounts) -> Vec<usize> {
        let q = self.query.trim().to_lowercase();
        let mut matches: Vec<_> = PROVIDERS
            .iter()
            .enumerate()
            .filter(|(_, p)| {
                let group = if p.1.is_empty() {
                    Group::Custom
                } else if p.1.starts_with("http://") {
                    Group::Local
                } else {
                    Group::Cloud
                };
                let alias = match p.0 {
                    "阿里云 · 千问" => "qwen aliyun 通义 百炼",
                    "智谱 GLM" => "zhipu bigmodel",
                    "豆包 · 火山方舟" => "doubao ark 火山引擎",
                    "腾讯混元" => "tencent hunyuan",
                    "百度千帆" => "baidu ernie",
                    "讯飞星火" => "xfyun spark",
                    "Kimi · 月之暗面" => "moonshot",
                    _ => "",
                };
                (self.group == Group::All || group == self.group)
                    && (q.is_empty()
                        || catalog::items(p.0).any(|entry| catalog::matches(entry, &q))
                        || saved.has_model(p.0, &q)
                        || [p.0, t(p.0), alias, p.1, p.2, protocol(p.3)].iter().any(|v| v.to_lowercase().contains(&q)))
            })
            .map(|(i, _)| i)
            .collect();
        matches.sort_by_key(|&i| saved.names().position(|n| n == PROVIDERS[i].0).unwrap_or(usize::MAX));
        matches
    }
    fn show(&mut self, ui: &mut egui::Ui, selected: &str, saved: &provider::Accounts) -> Option<usize> {
        let mut choice = None;
        ui.horizontal(|ui| {
            section(ui, Icon::Search, t("选择服务"));
            if self.open {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui.button(t("返回")).clicked() {
                        self.open = false;
                    }
                });
            }
        });
        let search = ui.add(field(&mut self.query).char_limit(80).hint_text(t("搜索服务商或模型")));
        let enter = search.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 2.;
            for (g, label) in [(Group::All, "全部"), (Group::Cloud, "云端"), (Group::Local, "本机"), (Group::Custom, "自定义")] {
                ui.selectable_value(&mut self.group, g, t(label));
            }
        });
        let filtered = self.filtered(saved);
        if enter {
            choice = filtered.first().copied();
        }
        egui::ScrollArea::vertical()
            .id_salt(("providers", self.group as u8, self.query.is_empty()))
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 3.;
                if filtered.is_empty() {
                    ui.weak(t("未找到匹配的服务"));
                    if ui.link(t("清除筛选")).clicked() {
                        self.group = Group::All;
                        self.query.clear();
                    }
                }
                for i in filtered {
                    let name = PROVIDERS[i].0;
                    let active = name == selected;
                    let configured = saved.names().any(|n| n == name);
                    let (r, response) = ui.allocate_exact_size(vec2(ui.available_width(), 35.), Sense::click());
                    let paint = ui.painter().with_clip_rect(r.intersect(ui.clip_rect()));
                    if active || response.hovered() {
                        paint.rect_filled(r, 8., if active { ACCENT().gamma_multiply(0.14) } else { BG2() });
                    }
                    let c = if active { ACCENT() } else { TEXT() };
                    let mark = r.left_center() + vec2(18., 0.);
                    let side = Rect::from_center_size(mark, vec2(24., 24.));
                    let is_local = PROVIDERS[i].1.starts_with("http://");
                    paint.rect_filled(side, 7., if active { ACCENT().gamma_multiply(0.16) } else { BG2() });
                    if is_local || PROVIDERS[i].1.is_empty() {
                        draw_icon(&paint, side.shrink(4.), if is_local { Icon::Terminal } else { Icon::Plug }, if active { c } else { TEXT2() });
                    } else {
                        paint.text(
                            mark,
                            Align2::CENTER_CENTER,
                            name.chars().next().unwrap_or('·'),
                            FontId::proportional(13.),
                            if active { c } else { TEXT2() },
                        );
                    }
                    let mut crop = r;
                    crop.max.x -= 22.;
                    paint
                        .with_clip_rect(crop.intersect(ui.clip_rect()))
                        .text(r.left_center() + vec2(39., 0.), Align2::LEFT_CENTER, t(name), FontId::proportional(13.5), c);
                    if configured {
                        paint.circle_filled(r.right_center() - vec2(12., 0.), 3., OK());
                    }
                    let hint = if configured { format!("{} · {}", t(name), t("已保存配置")) } else { t(name).to_owned() };
                    if response.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(hint).clicked() {
                        choice = Some(i);
                    }
                }
            });
        choice
    }
}

impl Setup {
    fn credentials(&mut self, ui: &mut egui::Ui, saved: &provider::Accounts) {
        let custom = self.draft.provider().1.is_empty();
        if custom {
            ui.label(t("API 根地址"));
            if ui.add(field(&mut self.draft.base).id_salt("api-address").char_limit(1024).hint_text("https://…/v1")).changed() {
                self.change_address();
            }
        }
        let local = self.draft.validate_address() == Ok(true);
        let label = if self.draft.name == "讯飞星火" { "APIPassword" } else { "API Key" };
        if local && self.draft.key.is_empty() {
            ui.weak(t("本机服务通常无需密钥，启动服务后读取模型即可。"));
        }
        ui.horizontal_wrapped(|ui| {
            section(ui, Icon::Keyboard, label);
            if local {
                ui.weak(t("可选"));
            }
            if key_portals::key_link(ui, &self.draft.base) {
                self.focus_key = true;
                self.feedback = Some((true, t("在官网创建密钥后，回到此处粘贴。").into()));
            }
        });
        let salt = self.generation;
        ui.horizontal(|ui| {
            let reveal = t("按住查看");
            let button_width = (ui.painter().layout_no_wrap(reveal.to_owned(), egui::TextStyle::Button.resolve(ui.style()), TEXT()).size().x + 22.).max(76.);
            let width = (ui.available_width() - button_width - ui.spacing().item_spacing.x - 19.).max(55.);
            let editor = ui.add(
                field(&mut self.draft.key)
                    .id_salt(("secret", salt))
                    .desired_width(width)
                    .password(!self.reveal)
                    .char_limit(2048)
                    .hint_text(if local { t("服务要求鉴权时填写") } else { t("粘贴密钥") }),
            );
            if editor.changed() {
                if self.draft.key.trim().len() != self.draft.key.len() {
                    self.draft.key = self.draft.key.trim().to_owned();
                }
                self.invalidate(true);
            }
            if self.focus_key {
                editor.request_focus();
                self.focus_key = false;
            }
            let hold = ui
                .add_enabled(!self.draft.key.is_empty(), egui::Button::new(reveal).min_size(vec2(button_width, 29.)))
                .on_hover_text(t("按住查看密钥"));
            self.reveal = hold.is_pointer_button_down_on() && ui.input(|i| i.focused);
        });
        ui.horizontal_wrapped(|ui| {
            if cfg!(windows) {
                ui.checkbox(&mut self.remember, t("使用 Windows 帐户加密保存密钥"));
            } else {
                ui.weak(t("密钥仅本次会话有效"));
            }
            if (!self.draft.key.is_empty() || saved.has_credential(&self.draft.name)) && !self.confirm_clear && ui.small_button(t("清除密钥")).clicked() {
                self.confirm_clear = true;
            }
        });
    }

    fn model(&mut self, ui: &mut egui::Ui, private: bool) {
        ui.horizontal_wrapped(|ui| {
            section(ui, Icon::Outline, t("模型名称 / 部署 ID"));
            ui.weak(t("可直接填写"));
            if catalog::items(&self.draft.name).next().is_some() && ui.selectable_label(self.catalog, t("模型库")).clicked() {
                self.catalog = !self.catalog;
                self.picking = false;
                self.search.clear();
            }
            if ui
                .add_enabled(self.job.is_none(), egui::Button::new(t("读取模型")))
                .on_hover_text(t("模型列表只发送鉴权请求。"))
                .clicked()
            {
                self.start(ui.ctx(), Test::List, private);
            }
            if !self.models.is_empty() && ui.link(format!("{}  {} ▾", t("可选模型"), self.models.len())).clicked() {
                self.picking = !self.picking;
                self.catalog = false;
                self.search.clear();
            }
        });
        let default = self.draft.provider().2;
        let editor = ui.add(
            field(&mut self.draft.model)
                .id_salt(("model-name", self.generation))
                .char_limit(256)
                .hint_text(t("输入模型名，或从服务读取")),
        );
        if editor.changed() {
            self.picking = false;
            self.catalog = false;
            self.invalidate(false);
        }
        if editor.lost_focus() {
            self.draft.model = self.draft.model.trim().to_owned();
        }
        if !self.draft.recent.is_empty() || (!default.is_empty() && self.draft.model != default) {
            let mut chosen = None;
            ui.horizontal_wrapped(|ui| {
                if !default.is_empty() && self.draft.model != default && ui.small_button(t("恢复默认")).on_hover_text(default).clicked() {
                    chosen = Some(default.to_owned());
                }
                if !self.draft.recent.is_empty() {
                    ui.menu_button(t("最近使用的模型"), |ui| {
                        ui.set_max_width(280.);
                        for m in &self.draft.recent {
                            if ui.selectable_label(self.draft.model == *m, m).clicked() {
                                chosen = Some(m.clone());
                                ui.close_menu();
                            }
                        }
                    });
                }
            });
            if let Some(m) = chosen {
                self.draft.model = m;
                self.picking = false;
                self.invalidate(false);
            }
        }
        if self.catalog {
            self.show_catalog(ui);
        }
        if self.picking {
            let text = ui.add(field(&mut self.search).char_limit(128).hint_text(t("筛选模型")));
            let q = self.search.trim().to_lowercase();
            let mut choose = None;
            let mut first = None;
            egui::ScrollArea::vertical().id_salt("model-picker").max_height(146.).auto_shrink([false, true]).show(ui, |ui| {
                for m in &self.models {
                    if !q.is_empty() && !m.to_lowercase().contains(&q) {
                        continue;
                    }
                    first.get_or_insert(m);
                    if ui.selectable_label(*m == self.draft.model, m).clicked() {
                        choose = Some(m);
                    }
                }
                if first.is_none() {
                    ui.weak(t("没有匹配的模型，可手动输入 ID。"));
                }
            });
            if text.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                choose = first;
            }
            if let Some(m) = choose {
                self.draft.model = m.clone();
                self.picking = false;
                self.invalidate(false);
            }
        }
        if self.draft.name == "豆包 · 火山方舟" {
            ui.weak(t("火山方舟可填写已开通的模型 ID 或接入点 ID。"));
        }
    }

    fn checks(&mut self, ui: &mut egui::Ui, private: bool) {
        ui.weak(t("每次点击仅发送一个固定测试请求。工具探测使用空操作，不发送工程内容。"));
        for (kind, label) in [(Probe::Text, "文本对话"), (Probe::Tool, "工具调用"), (Probe::Stream, "流式输出")] {
            ui.horizontal_wrapped(|ui| {
                if ui.add_enabled(self.job.is_none(), egui::Button::new(t(label))).clicked() {
                    self.start(ui.ctx(), Test::Check(kind), private);
                }
                match &self.probes.result[kind as usize] {
                    None => ui.weak(t("未检测")),
                    Some(Ok(())) => ui.colored_label(OK(), t("已通过")),
                    Some(Err(e)) => ui.colored_label(WARN(), e),
                };
            });
        }
    }
}

impl App {
    pub(in crate::app::studio) fn models_ui(&mut self, ui: &mut egui::Ui) {
        let mut setup = self.studio.setup.take().unwrap_or_else(|| Setup::new(&self.studio, Tab::Agent));
        setup.poll(ui.ctx());
        let mut main = ui.available_rect_before_wrap();
        let side = main.width() >= 794.;
        let wide = main.width() >= 1120.;
        let narrow = main.width() < 590.;
        let pad = if narrow { 10. } else { 18. };
        ui.painter().rect_filled(main, 9., BG0());
        if side || setup.browser.open {
            let mut bounds = main;
            if side {
                bounds.max.x = bounds.min.x + if wide { 267. } else { 235. };
                main.min.x = bounds.max.x;
                setup.browser.open = false;
            }
            ui.painter().rect_filled(bounds, 8., BG1());
            let mut left = pane(ui, bounds.shrink2(vec2(13., 16.)), "model-nav");
            if let Some(i) = setup.browser.show(&mut left, &setup.draft.name, &self.studio.saved) {
                setup.select(&self.studio, i);
            }
            if !side {
                self.studio.setup = Some(setup);
                return;
            }
        }
        main = main.shrink2(vec2(((main.width() - 686.) / 2.).max(pad), pad));
        if main.width() < 90. || main.height() < 70. {
            self.studio.setup = Some(setup);
            return;
        }
        let mut body = main;
        let mut bottom = main;
        let height = if main.height() < 290. {
            72.
        } else if main.width() < 345. {
            118.
        } else {
            99.
        };
        bottom.min.y = main.bottom() - height;
        body.max.y = bottom.min.y - 8.;
        let mut fields = pane(ui, body, "form");
        let private = self.local_project();
        let mut cancel = false;
        let mut save = false;
        let form = egui::ScrollArea::vertical()
            .id_salt(("profile", setup.draft.name.as_str().to_owned()))
            .auto_shrink([false, false])
            .show(&mut fields, |ui| {
                if body.height() > 645. {
                    ui.add_space(20.);
                }
                let (name, base, _, wire) = setup.draft.provider();
                ui.horizontal_wrapped(|ui| {
                    if side {
                        ui.label(RichText::new(t(name)).size(22.).strong());
                    } else if ui.button(RichText::new(format!("{}   ▾", t(name))).size(16.).strong()).on_hover_text(t("选择服务")).clicked() {
                        setup.browser.open = true;
                    }
                    pill(ui, protocol(wire), VIOLET());
                    if self.studio.profile.name == name && self.studio.profile.validate(false).is_ok() {
                        pill(ui, t("当前服务"), OK());
                    }
                });
                if !base.is_empty() {
                    ui.add(egui::Label::new(RichText::new(base).size(12.).color(TEXT2())).wrap().selectable(true));
                }
                ui.add_space(3.);
                card(ui, |ui| {
                    setup.credentials(ui, &self.studio.saved);
                    if setup.confirm_clear {
                        ui.colored_label(WARN(), t("立即清除此服务的会话密钥和已保存密钥？"));
                        ui.horizontal_wrapped(|ui| {
                            if ui.button(t("确认清除")).clicked() {
                                if let Err(e) = setup.clear_key(&mut self.studio) {
                                    setup.fail(e);
                                }
                            }
                            if ui.button(t("取消")).clicked() {
                                setup.confirm_clear = false;
                            }
                        });
                    }
                    ui.add_space(2.);
                    ui.separator();
                    setup.model(ui, private);
                });
                card(ui, |ui| {
                    egui::CollapsingHeader::new(t("高级连接设置")).id_salt("advanced").show(ui, |ui| {
                        if setup.probes.unsupported(&setup.draft, Probe::Stream) {
                            setup.draft.stream = false;
                            ui.weak(t("流式检测未通过，使用普通回复"));
                        } else {
                            ui.checkbox(&mut setup.draft.stream, t("流式输出"));
                        }
                        ui.collapsing(t("自动分配模型"), |ui| {
                            ui.weak(t("选填。同一服务内按任务选用模型，留空使用主模型。不同模型可能采用不同计费标准。"));
                            for (field_name, model) in [(t("简短问答"), &mut setup.draft.quick_model), (t("协作中的风险审查"), &mut setup.draft.review_model)] {
                                ui.label(field_name);
                                ui.add(field(model).id_salt((setup.generation, field_name)).char_limit(256).hint_text(t("模型名称 / 部署 ID")));
                            }
                            ui.weak(t("分析日志、附带代码、操作建议和工程主任务使用主模型。风险审查模型需支持工具调用。"));
                        });
                        ui.weak(t("切换自定义地址后需要重新输入密钥。"));
                        if ui.small_button(t("导入电路助手的地址与模型")).clicked() {
                            match crate::circuitview::saved_model() {
                                Some((wire, base, model)) => {
                                    setup.replace(Profile::custom(wire, base, model, String::new()), false);
                                    setup.feedback = Some((true, t("已载入地址与模型，未复制密钥。请检查地址后再填写密钥。").into()));
                                }
                                None => setup.fail(t("未找到已保存的电路助手连接")),
                            }
                        }
                        ui.separator();
                        ui.strong(t("能力检测 · 可能产生费用"));
                        setup.checks(ui, private);
                    });
                    if self.studio_root().is_some() {
                        ui.separator();
                        egui::CollapsingHeader::new(t("工程隐私 · 即时生效")).id_salt("policy").show(ui, |ui| self.connection_policy(ui));
                    }
                });
                if private && setup.draft.validate_address() != Ok(true) {
                    ui.colored_label(WARN(), t("此工程只允许本机请求"));
                }
                if setup.reload && ui.button(t("重新载入")).clicked() {
                    let (p, remember) = self.studio.saved.reload();
                    if p.key != self.studio.profile.key {
                        self.studio.retire_active_key();
                    }
                    self.studio.remember = remember;
                    self.studio.profile = p;
                    self.studio.probes = Default::default();
                    self.studio.safety.preview = None;
                    self.studio.safety.approval = false;
                    setup = Setup::new(&self.studio, setup.back);
                }
            });
        let space = (bottom.top() - body.top() - form.content_size.y - 12.).max(0.);
        bottom = bottom.translate(vec2(0., -space));
        let mut footer = pane(ui, bottom, "connection-actions");
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(&mut footer, |ui| {
            ui.separator();
            let ready = setup.job.is_none() && self.studio.in_flight.is_none();
            ui.horizontal_wrapped(|ui| {
                ui.add_enabled_ui(ready, |ui| {
                    if primary_button(ui, t("保存并返回")).clicked() {
                        save = true;
                    }
                });
                if setup.job.is_some() {
                    ui.spinner();
                    if ui.button(t("停止检测")).clicked() {
                        setup.job = None;
                        setup.feedback = Some((false, t("已停止接收，服务端可能仍在处理").into()));
                    }
                } else {
                    let label = t("测试连接");
                    if ui.add_enabled(ready, egui::Button::new(label)).on_hover_text(t("只发送简短测试消息，可能计费。")).clicked() {
                        setup.start(ui.ctx(), Test::Check(Probe::Text), self.local_project());
                    }
                }
                if ui.button(t("取消")).clicked() {
                    cancel = true;
                }
            });
            if self.studio.in_flight.is_some() {
                ui.weak(t("请先结束当前请求"));
            } else if let Some(job) = &setup.job {
                ui.weak(if job.test == Test::List { t("正在读取模型列表…") } else { t("正在测试连接…") });
            } else if let Some((ok, msg)) = &setup.feedback {
                ui.colored_label(if *ok { OK() } else { WARN() }, msg);
            } else {
                ui.weak(t("测试只发送简短消息，不含工程内容，可能计费。"));
            }
        });
        if cancel {
            self.studio.tab = setup.back;
        } else {
            if save {
                match setup.commit(&mut self.studio) {
                    Ok(()) => return,
                    Err(e) => {
                        setup.reload = e == t("连接已在其他窗口更改，请重新载入");
                        setup.focus_key = setup.draft.key.is_empty() && setup.draft.validate_address() == Ok(false);
                        setup.fail(e);
                    }
                }
            }
            self.studio.setup = Some(setup);
        }
    }

    fn connection_policy(&mut self, ui: &mut egui::Ui) {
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
    }
}
