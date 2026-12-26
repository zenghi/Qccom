use super::*;

impl Task {
    pub(super) fn approval(&mut self, ui: &mut egui::Ui, click: &mut Click) {
        let Some(b) = &self.binding else { return };
        let team = self.phase == Phase::Team;
        if team && self.team.busy() {
            ui.spinner();
            ui.weak(t("正在并行调查，完成后可选择要汇总的报告。"));
            return;
        }
        if team && !self.team.waiting() {
            let n = self.team.members.iter().filter(|m| m.selected && m.report().is_some()).count();
            ui.horizontal_wrapped(|ui| {
                if primary_button(ui, if n == 0 { t("仅主智能体继续") } else { t("汇总并预览") }).clicked() {
                    *click = Click::Combine;
                }
                ui.label(format!("{}  {n} / 3", t("选用报告")));
            });
            return;
        }
        let (n, bytes) = if team {
            self.team
                .members
                .iter()
                .filter(|m| m.task.phase == Phase::Preview)
                .fold((0, 0), |(n, len), m| (n + 1, len + m.task.preview_text.len()))
        } else {
            (1, self.preview_text.len())
        };
        ui.horizontal_wrapped(|ui| {
            pill(ui, if b.local { t("本机模式") } else { t("云端模型") }, if b.local { OK() } else { WARN() });
            ui.label(format!("{}  ·  {n} × API  ·  {:.1} KiB", b.model, bytes as f32 / 1024.));
            ui.checkbox(&mut self.show_json, t("检查完整请求 JSON"));
        });
        ui.add(egui::Label::new(RichText::new(format!("{}  ·  {}", b.root.display(), b.endpoint)).color(TEXT2()).size(12.)).wrap());
        if !b.local {
            ui.colored_label(WARN(), t("请求可能计费。后续源码、差异和工具结果会发送到此端点，请核对脱敏内容。"));
        }
        ui.horizontal_wrapped(|ui| {
            if !b.local {
                ui.checkbox(&mut self.grant, t("已核对外发范围和本轮内容"));
            }
            let remaining = if team {
                self.team
                    .members
                    .iter()
                    .filter(|m| m.task.phase == Phase::Preview)
                    .map(|m| m.task.budget.saturating_sub(m.task.turns))
                    .sum()
            } else {
                self.budget.saturating_sub(self.turns)
            };
            ui.checkbox(&mut self.auto, format!("{}  ≤ {remaining}", t("本次任务允许连续请求")))
                .on_hover_text(t("后续读取、搜索和草稿结果自动发送到同一模型。关闭后逐轮预览。"));
        });
        let allowed = b.local || self.grant;
        ui.horizontal_wrapped(|ui| {
            ui.add_enabled_ui(allowed, |ui| {
                if primary_button(
                    ui,
                    if team {
                        t("并行调查")
                    } else if self.turns == 0 {
                        t("开始任务")
                    } else {
                        t("发送本轮")
                    },
                )
                .clicked()
                {
                    *click = if team { Click::FanOut } else { Click::Send };
                }
            });
            if self.turns == 0 && self.team.members.iter().all(|m| m.task.turns == 0) && ui.button(t("返回编辑")).clicked() {
                *self = Task {
                    goal: self.history.first().map(|e| e.body.clone()).unwrap_or_default(),
                    cap: self.cap,
                    plan_only: self.plan_only,
                    team: team::Team {
                        enabled: self.team.enabled,
                        ..Default::default()
                    },
                    attached_root: self.attached_root.clone(),
                    has_ids: self.has_ids,
                    local_only: self.local_only,
                    has_logs: self.has_logs,
                    ..Default::default()
                };
            }
        });
    }
    pub(super) fn compose(&mut self, ui: &mut egui::Ui, click: &mut Click, has_draft: bool, desk: &mut Desk) {
        let idle = self.phase == Phase::Idle;
        ui.horizontal_wrapped(|ui| {
            if idle {
                ui.selectable_value(&mut self.plan_only, false, t("编码与验证"));
                ui.selectable_value(&mut self.plan_only, true, t("只读规划"));
                ui.checkbox(&mut self.team.enabled, t("多智能体")).on_hover_text(t("三名只读成员分别查证，选用报告后由主智能体继续。"));
            } else if self.plan_only {
                if ui.button(t("继续编码")).clicked() {
                    self.plan_only = false;
                    if self.goal.is_empty() {
                        self.goal = t("按照这份计划开始编码，完成后验证修改。").into();
                    }
                }
            } else {
                pill(ui, t("编码与验证"), ACCENT());
            }
            if self.local_only {
                pill(ui, t("仅本机"), WARN());
            }
        });
        let id = self.input_id();
        let response = egui::ScrollArea::vertical()
            .max_height(58.)
            .id_salt(("goal", id))
            .show(ui, |ui| {
                ui.add(
                    egui::TextEdit::multiline(&mut self.goal)
                        .id_salt(("agent-goal", id))
                        .frame(false)
                        .desired_width(f32::INFINITY)
                        .desired_rows(3)
                        .hint_text(if idle {
                            t("描述问题、期望结果和验证方法…")
                        } else {
                            t("继续追问，保留上下文和未写入的草稿…")
                        })
                        .char_limit(48000),
                )
            })
            .inner;
        if std::mem::take(&mut desk.focus) {
            response.request_focus();
        }
        ui.horizontal_wrapped(|ui| {
            if primary_button(ui, t("预览任务")).on_hover_text("Ctrl + Enter").clicked() || response.has_focus() && ui.input_mut(|i| i.consume_key(Modifiers::CTRL, Key::Enter)) {
                *click = Click::Begin;
            }
            ui.menu_button(format!("＋ {}", t("上下文")), |ui| {
                if ui.button(t("函数或选区")).clicked() {
                    *click = Click::Selection;
                    ui.close_menu();
                }
                if ui.button(t("最近日志")).clicked() {
                    *click = Click::Logs;
                    ui.close_menu();
                }
                if ui.button(t("项目记忆")).clicked() {
                    desk.page = Page::Memory;
                    ui.close_menu();
                }
                if has_draft && ui.button(t("引用问答草稿")).clicked() {
                    *click = Click::Import;
                    ui.close_menu();
                }
            });
            let mut n = self.cap();
            if ui.add(egui::DragValue::new(&mut n).range(2..=24).suffix(t("轮"))).on_hover_text(t("最多")).changed() {
                self.cap = n;
            }
            if !self.goal.is_empty() && icon_button(ui, Icon::Trash, t("清空输入"), false).clicked() {
                self.goal.clear();
                self.draft_id = None;
                if self.binding.is_none() {
                    self.attached_root = None;
                    self.local_only = false;
                    self.has_ids = false;
                    self.has_logs = false;
                }
            }
            if ui.available_width() > 110. {
                ui.weak("Ctrl + Enter");
            }
        });
    }

    pub(super) fn timeline(&self, ui: &mut egui::Ui) {
        for (idx, e) in self.history.iter().enumerate() {
            ui.push_id(idx, |ui| {
                let user = e.kind == Kind::User;
                match e.kind {
                    Kind::User | Kind::Assistant => {
                        egui::Frame::new()
                            .fill(if user { BG2() } else { Color32::TRANSPARENT })
                            .corner_radius(12.)
                            .inner_margin(12)
                            .show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                ui.horizontal(|ui| {
                                    let (r, _) = ui.allocate_exact_size(vec2(18., 18.), Sense::hover());
                                    let col = if user { TEXT2() } else { ACCENT() };
                                    draw_icon(ui.painter(), r, if user { Icon::Chat } else { Icon::Relations }, col);
                                    ui.label(RichText::new(if user { t("你") } else { "QCCOM" }).color(col).strong());
                                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                        if icon_button(ui, Icon::Copy, t("复制"), false).clicked() {
                                            ui.ctx().copy_text(e.body.clone());
                                        }
                                    });
                                });
                                if user {
                                    ui.add(egui::Label::new(&e.body).wrap().selectable(true));
                                } else {
                                    for (i, s) in e.body.split("```").enumerate() {
                                        if s.trim().is_empty() {
                                            continue;
                                        }
                                        if i % 2 == 1 {
                                            egui::Frame::new().fill(BG0()).corner_radius(8.).inner_margin(8).show(ui, |ui| text_block(ui, s.trim_end()));
                                        } else {
                                            ui.add(egui::Label::new(s.trim()).wrap().selectable(true));
                                        }
                                    }
                                }
                            });
                    }
                    _ => {
                        let (glyph, color) = match e.kind {
                            Kind::Success => ("✓", OK()),
                            Kind::Error => ("!", ERR()),
                            _ => ("·", TEXT2()),
                        };
                        egui::CollapsingHeader::new(RichText::new(format!("{}   {}", glyph, e.title)).color(color))
                            .id_salt("result")
                            .default_open(e.kind == Kind::Error)
                            .show(ui, |ui| text_block(ui, &e.body));
                    }
                }
            });
        }
    }
    pub(super) fn collaborators(&mut self, ui: &mut egui::Ui) {
        let choosing = self.phase == Phase::Team;
        if let Some(goal) = self.history.first() {
            ui.add(egui::Label::new(RichText::new(&goal.body).strong()).truncate()).on_hover_text(&goal.body);
            let completed = self.team.members.iter().filter(|m| m.report().is_some()).count();
            let cost: u64 = self.team.members.iter().map(|m| m.task.tokens).sum();
            ui.horizontal_wrapped(|ui| {
                ui.weak(format!("{}    {completed}/3", t("协作调查")));
                let calls: usize = self.team.members.iter().map(|m| m.task.turns).sum();
                ui.weak(format!("·   {calls} × API"));
                if cost != 0 {
                    ui.weak(format!("·   {cost} tokens"));
                }
            });
        }
        if self.team.members.is_empty() {
            ui.label(t("三名只读成员分别查证，选用报告后由主智能体继续。"));
            if self.phase == Phase::Idle {
                ui.checkbox(&mut self.team.enabled, t("多智能体"));
            } else {
                ui.weak(t("新建任务时可以启用多智能体。"));
            }
        }
        let subtitles = ["跟踪执行路径与关键定义", "检查边界条件与潜在回归", "定位构建入口与复现方法"];
        for (i, role) in team::ROLES.iter().enumerate() {
            ui.push_id(i, |ui| {
                let col = [ACCENT(), VIOLET(), OK()][i];
                egui::Frame::new().fill(BG1()).stroke(st(1., LINE())).corner_radius(10.).inner_margin(12).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    let member = self.team.members.get_mut(i);
                    ui.horizontal_wrapped(|ui| {
                        pill(ui, &format!("0{}", i + 1), col);
                        ui.strong(t(role));
                        ui.weak(t(subtitles[i]));
                        if let Some(m) = &member {
                            ui.colored_label(col, m.task.status());
                        }
                    });
                    let Some(m) = member else { return };
                    ui.horizontal_wrapped(|ui| {
                        if m.task.network.is_some() || m.task.running.is_some() {
                            ui.spinner();
                        }
                        ui.weak(format!("{}/3 {}    {}/8 {}", m.task.turns, t("轮"), m.task.calls, t("次工具调用")));
                        if m.task.tokens != 0 {
                            ui.weak(format!("{} tokens", m.task.tokens));
                        }
                        if m.report().is_some() {
                            ui.add_enabled(choosing, egui::Checkbox::new(&mut m.selected, t("选用报告")));
                        }
                    });
                    if let Some(report) = m.report() {
                        ui.add(egui::Label::new(report).wrap().selectable(true));
                    }
                    if !m.task.note.is_empty() {
                        ui.colored_label(WARN(), &m.task.note);
                    }
                    if !m.task.history.is_empty() {
                        ui.collapsing(t("查看调查过程"), |ui| m.task.timeline(ui));
                    }
                    if self.show_json && m.task.phase == Phase::Preview {
                        text_block(ui, &m.task.preview_text);
                    }
                });
            });
        }
    }
}
