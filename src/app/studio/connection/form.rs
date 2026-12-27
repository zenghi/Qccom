use super::*;

fn pane(ui: &mut egui::Ui, rect: Rect, id: &str) -> egui::Ui {
    let mut child = ui.new_child(egui::UiBuilder::new().id_salt(id).max_rect(rect).layout(Layout::top_down(Align::Min)));
    child.spacing_mut().item_spacing.y = 8.;
    child.set_clip_rect(ui.clip_rect().intersect(rect.expand(1.)));
    child
}
fn card(ui: &mut egui::Ui, width: f32, add: impl FnOnce(&mut egui::Ui)) {
    ui.scope(|ui| {
        // A wrapping header or long service address must not enlarge later fields.
        ui.set_width(width);
        egui::Frame::new().fill(BG1()).stroke(st(1., LINE())).corner_radius(12.).inner_margin(14).show(ui, |ui| {
            ui.set_width(ui.available_width());
            add(ui);
        });
    });
}

fn service_header(ui: &mut egui::Ui, name: &'static str, wire: Wire, active: bool, side: bool) -> bool {
    let name = t(name);
    let mut choose = false;
    ui.horizontal_wrapped(|ui| {
        if side {
            ui.label(RichText::new(name).size(22.).strong());
        } else {
            choose = ui
                .add(egui::Button::new(RichText::new(format!("{name}   ▾")).size(16.).strong()).truncate())
                .on_hover_text(t("选择服务"))
                .clicked();
        }
        // Wrap badges as units. A Frame starting at the end of an egui row
        // can otherwise lay out a Chinese caption as a one-character column.
        let mut badge = |text: &str, color: Color32| {
            let font = FontId::new(10.5, FontFamily::Monospace);
            let galley = ui.painter().layout_no_wrap(text.to_owned(), font, color);
            let (rect, _) = ui.allocate_exact_size(galley.size() + vec2(12., 8.), Sense::hover());
            ui.painter().rect_filled(rect, 5., color.gamma_multiply(0.12));
            ui.painter().galley(rect.min + vec2(6., 4.), galley, color);
        };
        if !name.contains(protocol(wire)) {
            badge(protocol(wire), VIOLET());
        }
        if active {
            badge(t("当前服务"), OK());
        }
    });
    choose
}

pub(super) fn field(text: &mut String) -> egui::TextEdit<'_> {
    egui::TextEdit::singleline(text).desired_width(f32::INFINITY).margin(egui::Margin::symmetric(9, 7))
}
pub(super) fn model_filter(ui: &mut egui::Ui, text: &mut String, salt: impl std::hash::Hash) -> bool {
    ui.horizontal(|ui| {
        let width = (ui.available_width() - density().icon_size().x - ui.spacing().item_spacing.x - 18.).max(36.);
        let edit = ui.add(field(text).desired_width(width).id_salt(salt).char_limit(128).hint_text(t("筛选模型")));
        if !text.is_empty() && icon_button(ui, Icon::Close, t("清除筛选"), false).clicked() {
            text.clear();
            edit.request_focus();
            return false;
        }
        edit.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter))
    })
    .inner
}

// A shared alias can refer to several providers or several deployments.
// Enter is a shortcut only when the user's target is unambiguous.
pub(super) fn entered<T: Copy>(enter: bool, hits: &[T]) -> Option<T> {
    match hits {
        [only] if enter => Some(*only),
        _ => None,
    }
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
fn matched_model<'a>(saved: &'a provider::Accounts, name: &str, q: &str) -> Option<&'a str> {
    if q.is_empty() {
        return None;
    }
    saved
        .models(name)
        .find(|id| catalog::matches((id, catalog::deployment_alias(id)), q))
        .or_else(|| catalog::items(name).find(|&entry| catalog::matches(entry, q)).map(|(id, _)| id))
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
                    && (q.is_empty() || matched_model(saved, p.0, &q).is_some() || [p.0, t(p.0), alias, p.1, p.2, protocol(p.3)].iter().any(|v| v.to_lowercase().contains(&q)))
            })
            .map(|(i, _)| i)
            .collect();
        matches.sort_by_key(|&i| saved.names().position(|n| n == PROVIDERS[i].0).unwrap_or(usize::MAX));
        matches
    }
    fn show(&mut self, ui: &mut egui::Ui, selected: &str, saved: &provider::Accounts) -> Option<usize> {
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
        let q = self.query.trim().to_lowercase();
        let mut choice = entered(enter, &filtered);
        egui::ScrollArea::vertical().id_salt(("providers", self.group as u8, &q)).auto_shrink([false, false]).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 3.;
            if filtered.is_empty() {
                ui.weak(t("未找到匹配的服务"));
                if matches!(self.group, Group::Cloud | Group::Custom) && catalog::ling_match(&q) {
                    if ui.link(format!("{}  ·  Ling 3.3", t("本机"))).clicked() {
                        self.group = Group::Local;
                    }
                } else if ui.link(t("清除筛选")).clicked() {
                    self.group = Group::All;
                    self.query.clear();
                }
            }
            for i in filtered {
                let name = PROVIDERS[i].0;
                let active = name == selected;
                let configured = saved.names().any(|n| n == name);
                // A search for Ling 3.3 should visibly return that model,
                // even though the service itself is called vLLM / llama.cpp.
                let model = matched_model(saved, name, &q);
                let (r, response) = ui.allocate_exact_size(vec2(ui.available_width(), if model.is_some() { 51. } else { 35. }), Sense::click());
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
                paint.with_clip_rect(crop.intersect(ui.clip_rect())).text(
                    r.left_center() + vec2(39., if model.is_some() { -9. } else { 0. }),
                    Align2::LEFT_CENTER,
                    t(name),
                    FontId::proportional(13.5),
                    c,
                );
                if let Some(id) = model {
                    paint.with_clip_rect(crop.intersect(ui.clip_rect())).text(
                        r.left_center() + vec2(39., 10.),
                        Align2::LEFT_CENTER,
                        id.rsplit('/').next().unwrap_or(id),
                        FontId::proportional(12.),
                        TEXT2(),
                    );
                }
                if configured {
                    paint.circle_filled(r.right_center() - vec2(12., 0.), 3., OK());
                }
                let mut hint = if configured { format!("{} · {}", t(name), t("已保存配置")) } else { t(name).to_owned() };
                if let Some(id) = model {
                    hint.push('\n');
                    hint.push_str(id);
                }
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

    fn show_saved_hits(&mut self, ui: &mut egui::Ui) {
        if self.saved_hits.is_empty() {
            return;
        }
        let mut dismiss = false;
        ui.horizontal(|ui| {
            dismiss = icon_button(ui, Icon::Close, t("关闭"), false).clicked();
            ui.add(egui::Label::new(RichText::new(t("已保存的匹配项 · 选择用途")).color(TEXT2())).truncate());
        });
        let mut choice = None;
        egui::ScrollArea::vertical()
            .max_height(175.)
            .auto_shrink([false, true])
            .id_salt(("saved-hits", self.generation))
            .show(ui, |ui| {
                for (index, id) in self.saved_hits.iter().enumerate() {
                    ui.push_id(index, |ui| {
                        ui.add(egui::Label::new(RichText::new(id).monospace().size(12.5)).wrap().selectable(true));
                        ui.horizontal_wrapped(|ui| {
                            for role in [Role::Main, Role::Quick, Role::Review] {
                                if ui
                                    .add_enabled(self.job.is_none(), egui::Button::new(role.label()).small().selected(role.current(&self.draft) == id))
                                    .clicked()
                                {
                                    choice = Some((role, id.clone()));
                                }
                            }
                        });
                    });
                }
            });
        if let Some((role, id)) = choice {
            self.assign_saved(role, &id);
        }
        if dismiss {
            self.saved_hits.clear();
        }
    }

    fn model(&mut self, ui: &mut egui::Ui, private: bool) {
        let wide = ui.available_width() >= 430.;
        ui.horizontal_wrapped(|ui| {
            section(ui, Icon::Outline, t("模型名称 / 部署 ID"));
            if wide {
                ui.weak(t("可直接填写"));
            }
            if catalog::items(&self.draft.name).next().is_some() && ui.selectable_label(self.catalog, t("模型库")).clicked() {
                self.catalog = !self.catalog;
                self.saved_hits.clear();
                self.picking = false;
                self.search.clear();
            }
            let reload = if self.models.is_empty() {
                ui.add_enabled(self.job.is_none(), egui::Button::new(t("读取模型")))
                    .on_hover_text(t("模型列表只发送鉴权请求。"))
                    .clicked()
            } else {
                let label = format!("{} · {}", t("可选模型"), self.models.len());
                if ui.add(egui::Button::new(label).selected(self.picking).wrap_mode(egui::TextWrapMode::Extend)).clicked() {
                    self.picking = !self.picking;
                    self.saved_hits.clear();
                    self.catalog = false;
                    self.search.clear();
                }
                ui.add_enabled_ui(self.job.is_none(), |ui| {
                    icon_button(ui, Icon::Refresh, t("重新读取模型"), false).on_hover_text(t("模型列表只发送鉴权请求。")).clicked()
                })
                .inner
            };
            if reload {
                self.start(ui.ctx(), Test::List, private);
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
            self.saved_hits.clear();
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
        self.show_saved_hits(ui);
        if self.catalog {
            self.show_catalog(ui);
        }
        if self.picking {
            ui.push_id("served-models", |ui| self.show_served(ui));
        }
        if self.draft.name == "豆包 · 火山方舟" {
            ui.weak(t("火山方舟可填写已开通的模型 ID 或接入点 ID。"));
        }
        self.recommendations(ui);
    }

    fn checks(&mut self, ui: &mut egui::Ui, private: bool) {
        ui.weak(t("每次点击仅发送一个固定测试请求。工具探测使用空操作，不发送工程内容。"));
        ui.add_enabled_ui(self.job.is_none(), |ui| {
            ui.horizontal_wrapped(|ui| {
                for role in [Role::Main, Role::Quick, Role::Review] {
                    if ui.selectable_value(&mut self.check_role, role, role.label()).changed() {
                        self.feedback = None;
                    }
                }
            });
        });
        let profile = self.check_profile(self.check_role);
        let id = profile.model.trim();
        let id = if provider::valid_deployment(id, &profile.key) { id } else { "—" };
        let display = if self.check_role != Role::Main && self.check_role.current(&self.draft).trim().is_empty() {
            format!("{} · {id}", t("跟随主模型"))
        } else {
            id.to_owned()
        };
        ui.add(egui::Label::new(RichText::new(&display).color(ACCENT()).monospace()).truncate()).on_hover_text(&display);
        for (kind, label) in [(Probe::Text, "文本对话"), (Probe::Tool, "工具调用"), (Probe::Stream, "流式输出")] {
            ui.horizontal_wrapped(|ui| {
                if ui.add_enabled(self.job.is_none(), egui::Button::new(t(label))).clicked() {
                    self.start_for(ui.ctx(), Test::Check(kind), private, self.check_role);
                }
                match self.probes.status(&profile, kind) {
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
            .id_salt(("profile", setup.draft.name.as_str().to_owned(), !setup.saved_hits.is_empty()))
            .auto_shrink([false, false])
            .show(&mut fields, |ui| {
                if body.height() > 645. {
                    ui.add_space(20.);
                }
                let card_width = ui.available_width();
                let (name, base, _, wire) = setup.draft.provider();
                let active = self.studio.profile.name == name && self.studio.profile.validate(false).is_ok();
                if service_header(ui, name, wire, active, side) {
                    setup.browser.open = true;
                }
                if !base.is_empty() {
                    ui.add(egui::Label::new(RichText::new(base).size(12.).color(TEXT2())).wrap().selectable(true));
                }
                ui.add_space(3.);
                card(ui, card_width, |ui| {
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
                card(ui, card_width, |ui| {
                    egui::CollapsingHeader::new(t("高级连接设置")).id_salt("advanced").show(ui, |ui| {
                        if setup.probes.unsupported(&setup.draft, Probe::Stream) {
                            setup.draft.stream = false;
                            ui.weak(t("流式检测未通过，使用普通回复"));
                        } else {
                            ui.checkbox(&mut setup.draft.stream, t("流式输出"));
                        }
                        ui.collapsing(t("自动分配模型"), |ui| {
                            ui.weak(t("选填。同一服务内按任务选用模型，留空使用主模型。不同模型可能采用不同计费标准。"));
                            let mut changed = false;
                            for (field_name, model) in [(t("简短问答"), &mut setup.draft.quick_model), (t("协作中的风险审查"), &mut setup.draft.review_model)] {
                                ui.label(field_name);
                                changed |= ui
                                    .add(field(model).id_salt((setup.generation, field_name)).char_limit(256).hint_text(t("模型名称 / 部署 ID")))
                                    .changed();
                            }
                            if changed {
                                setup.invalidate(false);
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
                    let label = if setup.check_role == Role::Main { t("测试连接") } else { t("测试主模型") };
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
                let root = self.studio_root();
                match setup.commit(&mut self.studio, root.as_deref()) {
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

#[cfg(test)]
mod responsive_tests {
    use super::*;
    #[test]
    fn saved_deployment_aliases_keep_the_real_service_and_disable_ambiguous_enter() {
        let mut p = Profile::custom(Wire::Chat, "http://127.0.0.1:19090/v1".into(), "main-local".into(), String::new());
        p.quick_model = "local/Ling-3.3-flash:Q4".into();
        p.review_model = "lab/Ling_3.2_flash:Q8".into();
        p.recent = vec!["legacy-engine".into(), "invalid\u{202e}id".into()];
        let saved = provider::Accounts::fixture(vec![p.clone()]);
        let mut browser = Browser::default();
        for q in ["Ling 3.3", "百灵3.3", "百靈-3.3", "蚂蚁 3.3"] {
            browser.query = q.into();
            let entries = browser.filtered(&saved);
            assert_eq!(entries.iter().map(|&index| PROVIDERS[index].0).collect::<Vec<_>>(), [p.name.as_str(), "vLLM / llama.cpp"]);
            assert!(entered(true, &entries).is_none());
            assert_eq!(matched_model(&saved, &p.name, &q.to_lowercase()), Some(p.quick_model.as_str()));
        }
        browser.group = Group::Custom;
        for (query, expected) in [
            ("百灵3.2", p.review_model.as_str()),
            ("q4", p.quick_model.as_str()),
            ("legacy", "legacy-engine"),
            ("main-local", "main-local"),
        ] {
            browser.query = query.into();
            let entries = browser.filtered(&saved);
            assert_eq!(entered(true, &entries).map(|i| PROVIDERS[i].0), Some(p.name.as_str()));
            assert_eq!(matched_model(&saved, &p.name, query), Some(expected));
        }
        let mut st = Studio::default();

        st.saved = provider::Accounts::fixture(vec![p.clone()]);
        st.profile = p.clone();
        let mut setup = Setup::new(&st, Tab::Ask);
        setup.browser.query = "百灵".into();
        setup.select(&st, PROVIDERS.iter().position(|e| e.0 == p.name).unwrap());
        assert!(setup.saved_hits.contains(&p.quick_model));
        assert!(setup.saved_hits.contains(&p.review_model));
        assert_eq!(setup.draft.model, "main-local");
        setup.assign_saved(Role::Main, "imaginary-id");
        assert_eq!(setup.draft.model, "main-local");
        setup.assign_saved(Role::Review, &p.quick_model);
        assert_eq!(setup.draft.review_model, p.quick_model);
        assert_eq!(setup.draft.model, "main-local");
        assert!(setup.job.is_none() && setup.saved_hits.is_empty());
        setup.browser.query = "百灵3.3".into();
        setup.select(&st, PROVIDERS.iter().position(|e| e.0 == p.name).unwrap());
        assert_eq!(setup.saved_hits, [p.quick_model.clone()]);
        setup.draft.base = "http://localhost:10033".into();
        setup.change_address();
        setup.select(&st, PROVIDERS.iter().position(|e| e.0 == p.name).unwrap());
        setup.assign_saved(Role::Main, &p.quick_model);
        assert_eq!(setup.draft.model, "main-local");
        assert!(setup.saved_hits.is_empty());
        browser.query = "invalid".into();
        assert!(browser.filtered(&saved).is_empty());
    }
    #[test]
    fn service_badges_wrap_as_whole_items_without_widening_half_screen_fields() {
        for width in [265., 305., 340., 360., 380.] {
            for name in ["自定义 · Chat Completions", "An unusually long local provider name", "OpenRouter"] {
                let ctx = egui::Context::default();
                let _ = ctx.run(egui::RawInput::default(), |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        let mut input = String::new();
                        let response = ui.scope(|ui| {
                            ui.set_width(width);
                            service_header(ui, name, Wire::Chat, true, false);
                            card(ui, width, |ui| {
                                ui.add(field(&mut input));
                            });
                        });
                        assert!(response.response.rect.width() <= width + 1., "{name} at {width} {:?}", response.response.rect);
                    });
                });
            }
        }
    }
}
