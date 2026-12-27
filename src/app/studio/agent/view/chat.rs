use super::*;
use crate::app::studio::markdown;

fn nested(ui: &mut egui::Ui, title: &str, content: impl FnOnce(&mut egui::Ui)) {
    // egui 0.31 always places a submenu at the right edge of its parent.
    // Expand in place on narrow displays so neither menu covers the other.
    if ui.ctx().screen_rect().width() < 500. {
        ui.collapsing(title, content);
    } else {
        ui.menu_button(title, content);
    }
}

// CollapsingHeader uses Extend, even inside a narrow scroll area. Pre-layout
// its title so one long tool path cannot widen every following message.
fn summary_header(ui: &egui::Ui, title: &str, color: Color32) -> egui::CollapsingHeader {
    let width = (ui.available_width() - ui.spacing().indent - ui.spacing().button_padding.x - 3.).max(8.);
    let text = egui::WidgetText::from(RichText::new(title).color(color));
    egui::CollapsingHeader::new(text.into_galley(ui, Some(egui::TextWrapMode::Truncate), width, egui::TextStyle::Button))
}

impl Task {
    pub(super) fn approval(&mut self, ui: &mut egui::Ui, click: &mut Click) {
        let Some(b) = &self.binding else { return };
        let team = self.phase == Phase::Team;
        if team && self.team.busy() {
            ui.spinner();
            ui.weak(t("正在并行调查，完成后可选择要汇总的报告。"));
            return;
        }
        let recover = |ui: &mut egui::Ui, click: &mut Click| {
            let pending = self.team.interrupted();
            if pending > 0
                && ui
                    .button(format!("{} · {pending}", t("恢复中断成员")))
                    .on_hover_text(t("保留已完成的报告，重新预览待发请求。已发请求仍计入轮次。"))
                    .clicked()
            {
                *click = Click::RetryTeam;
            }
        };
        if team && !self.team.waiting() {
            let n = self.team.members.iter().filter(|m| m.selected && m.report().is_some()).count();
            ui.horizontal_wrapped(|ui| {
                if primary_button(ui, if n == 0 { t("仅主智能体继续") } else { t("汇总并预览") }).clicked() {
                    *click = Click::Combine;
                }
                recover(ui, click);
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
            if !team {
                ui.label(b.model.trim());
            }
            ui.label(format!("{n} × API  ·  {:.1} KiB", bytes as f32 / 1024.));
            if ui.selectable_label(self.show_json, if self.show_json { t("收起") } else { t("检查完整请求 JSON") }).clicked() {
                self.show_json = !self.show_json;
            }
        });
        if team {
            recover(ui, click);
            // Show only requests awaiting this grant. Keep role names visible
            // even when a long deployment ID wraps on a half-width window.
            let routes = team::ROLES
                .iter()
                .zip(&self.team.members)
                .filter(|(_, m)| m.task.phase == Phase::Preview)
                .filter_map(|(role, m)| Some(format!("{} → {}", t(role), m.task.binding.as_ref()?.model.trim())))
                .collect::<Vec<_>>();
            ui.add(egui::Label::new(RichText::new(routes.join("    ·    ")).size(12.)).wrap());
        }
        ui.add(egui::Label::new(RichText::new(format!("{}  ·  {}", b.root.display(), b.endpoint)).color(TEXT2()).size(12.)).wrap());
        if !b.local {
            ui.colored_label(WARN(), t("请求可能计费。后续源码、差异和工具结果会发送到此端点，请核对脱敏内容。"));
        }
    }
    // Kept outside the scrollable request metadata so a long endpoint or
    // three different model descriptions cannot push confirmation off-screen.
    pub(super) fn approval_actions(&mut self, ui: &mut egui::Ui, click: &mut Click) {
        let Some(binding) = &self.binding else { return };
        let team = self.phase == Phase::Team;
        let local = binding.local;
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
        let continuous = |ui: &mut egui::Ui, auto: &mut bool| {
            ui.checkbox(auto, format!("{}  ≤ {remaining}", t("本次任务允许连续请求"))).on_hover_text(if team {
                t("各成员的后续请求自动发往上方对应的模型。关闭后逐轮预览。")
            } else {
                t("后续读取、搜索和草稿结果自动发送到同一模型。关闭后逐轮预览。")
            });
        };
        let stacked = ui.available_width() < 550.;
        if !local && stacked {
            continuous(ui, &mut self.auto);
        }
        let action = match (local, self.auto, team) {
            (false, true, _) => t("确认连续发送"),
            (false, false, true) => t("确认并行发送"),
            (false, false, false) => t("确认发送本轮"),
            (true, _, true) => t("并行调查"),
            (true, _, _) if self.turns == 0 => t("开始任务"),
            _ => t("发送本轮"),
        };
        ui.horizontal(|ui| {
            if icon_button(ui, Icon::Pause, t("暂停任务"), false).clicked() {
                *click = Click::Pause;
            }
            if !local && !stacked {
                continuous(ui, &mut self.auto);
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if primary_button(ui, action).clicked() {
                    *click = if team { Click::FanOut } else { Click::Send };
                }
                if self.turns == 0 && self.team.members.iter().all(|m| m.task.turns == 0) {
                    let back = if ui.available_width() < 105. {
                        icon_button(ui, Icon::Restore, t("返回编辑"), false)
                    } else {
                        ui.button(t("返回编辑"))
                    };
                    if back.clicked() {
                        self.restore_unsubmitted();
                    }
                } else if team && ui.button(t("跳过待发项")).on_hover_text(t("仅汇总已选报告，预览主智能体的请求。")).clicked() {
                    *click = Click::SkipTeam;
                }
            });
        });
    }
    pub(super) fn additions(&mut self, ui: &mut egui::Ui, click: &mut Click, has_draft: bool, desk: &mut Desk, parked: &[Task]) {
        let idle = self.phase == Phase::Idle;
        let editing = (idle || self.phase == Phase::Done) && !self.applied();
        ui.menu_button(RichText::new("＋").size(19.).strong(), |ui| {
            ui.set_min_width(158.);
            ui.set_max_width(238.);
            if editing {
                for (label, action) in [(t("函数或选区"), Click::Selection), (t("最近日志"), Click::Logs)] {
                    if ui.button(label).clicked() {
                        *click = action;
                        ui.close_menu();
                    }
                }
                if ui.button(t("项目记忆")).clicked() {
                    desk.page = Page::Memory;
                    ui.close_menu();
                }
                if has_draft && ui.button(t("引用问答草稿")).clicked() {
                    *click = Click::Import;
                    ui.close_menu();
                }
                ui.separator();
            }
            if !self.active() {
                nested(ui, t("任务列表"), |ui| {
                    ui.set_max_width(215.);
                    if ui.add_enabled(parked.len() < 4, egui::Button::new(t("新建任务"))).clicked() {
                        *click = Click::Switch(None);
                        ui.close_menu();
                    }
                    for (i, task) in parked.iter().enumerate().rev() {
                        let name = if task.title.is_empty() { t("未发送草稿") } else { &task.title };
                        if ui.add(egui::Button::new(name).truncate()).on_hover_text(name).clicked() {
                            *click = Click::Switch(Some(i));
                            ui.close_menu();
                        }
                    }
                    if !self.history.is_empty() || !self.goal.is_empty() {
                        ui.separator();
                        if ui.button(t("清除此任务…")).clicked() {
                            *click = Click::Discard;
                            ui.close_menu();
                        }
                    }
                    ui.weak(t("仅保留在本次会话，关闭软件后清除"));
                });
            }
            nested(ui, t("任务策略"), |ui| {
                if editing {
                    if idle {
                        ui.selectable_value(&mut self.plan_only, false, t("编码与验证"));
                        ui.selectable_value(&mut self.plan_only, true, t("只读规划"));
                        ui.checkbox(&mut self.team.enabled, t("多智能体")).on_hover_text(t("三名只读成员分别查证，选用报告后由主智能体继续。"));
                    } else if self.plan_only && ui.button(t("继续编码")).clicked() {
                        self.start_coding(desk);
                        ui.close_menu();
                    }
                    ui.horizontal(|ui| {
                        ui.label(t("最多"));
                        let mut n = self.cap();
                        if ui.add(egui::DragValue::new(&mut n).range(2..=24).suffix(t("轮"))).changed() {
                            self.cap = n;
                        }
                    });
                    ui.checkbox(&mut desk.expanded, t("展开输入框"));
                }
                ui.checkbox(&mut desk.detailed, t("展开工具步骤"));
                if !self.history.is_empty() && ui.button(t("概览")).clicked() {
                    desk.page = Page::Overview;
                    ui.close_menu();
                }
                if !self.team.members.is_empty() && ui.button(t("协作调查")).clicked() {
                    desk.page = Page::Team;
                    ui.close_menu();
                }
                if editing && !self.goal.is_empty() && ui.button(t("清空输入")).clicked() {
                    self.clear_input();
                    ui.close_menu();
                }
            });
            if idle && ui.button(t("先用普通问答")).clicked() {
                *click = Click::Ask;
                ui.close_menu();
            }
        })
        .response
        .on_hover_text(t("上下文"));
    }
    pub(super) fn compose(&mut self, ui: &mut egui::Ui, click: &mut Click, has_draft: bool, desk: &mut Desk, setup: Setup, short: bool, parked: &[Task]) {
        let id = self.input_id();
        let editor = ui.make_persistent_id(("agent-goal", id));
        let shortcut = ui.memory(|m| m.has_focus(editor)) && ui.input_mut(|i| i.consume_key(Modifiers::CTRL, Key::Enter));
        let rows = if short {
            1
        } else if desk.expanded {
            8
        } else {
            2
        };
        let response = egui::ScrollArea::vertical()
            .max_height((rows * 20 + 5) as f32)
            .id_salt(("goal", id))
            .show(ui, |ui| {
                ui.add(
                    egui::TextEdit::multiline(&mut self.goal)
                        .id(editor)
                        .frame(false)
                        .desired_width(f32::INFINITY)
                        .desired_rows(rows)
                        .hint_text(t("描述你的需求…"))
                        .char_limit(48000),
                )
            })
            .inner;
        if std::mem::take(&mut desk.focus) {
            response.request_focus();
        }
        ui.horizontal(|ui| {
            self.additions(ui, click, has_draft, desk, parked);
            if self.local_only {
                pill(ui, t("仅本机"), WARN());
            } else if self.phase == Phase::Idle && self.team.enabled {
                pill(ui, t("多智能体"), VIOLET());
            } else if self.plan_only {
                pill(ui, t("只读规划"), TEXT2());
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let setup = if self.attached_root.is_none() && super::super::super::computer::Plan::parse(&self.goal).is_some() {
                    Setup::Ready
                } else {
                    setup
                };
                let ready = setup != Setup::Ready || !self.goal.trim().is_empty();
                let action = match setup {
                    Setup::Project => t("打开工程"),
                    Setup::Key => t("配置 API Key"),
                    Setup::Model | Setup::LocalOnly => t("模型设置"),
                    Setup::Ready => t("预览任务"),
                };
                let send = if setup != Setup::Ready {
                    ui.button(action)
                } else {
                    crate::app::studio::ask::chat_arrow(ui, ready)
                };
                if send.on_hover_text(format!("{action}  ·  Ctrl + Enter")).clicked() || shortcut {
                    match setup {
                        Setup::Project => *click = Click::Project,
                        Setup::Key | Setup::Model | Setup::LocalOnly => *click = Click::Config,
                        Setup::Ready if self.goal.trim().is_empty() => desk.focus = true,
                        Setup::Ready => *click = Click::Begin,
                    }
                }
            });
        });
    }
    fn clear_input(&mut self) {
        self.goal.clear();
        self.draft_id = None;
        if self.binding.is_none() {
            self.attached_root = None;
            self.local_only = false;
            self.has_ids = false;
            self.has_logs = false;
        }
    }
    pub(super) fn start_coding(&mut self, desk: &mut Desk) {
        self.plan_only = false;
        if self.goal.is_empty() {
            self.goal = t("按照这份计划开始编码，完成后验证修改。").into();
        }
        desk.focus = true;
    }

    pub(super) fn timeline(&self, ui: &mut egui::Ui, detailed: bool) {
        if let Some(quoted) = &self.quoted_context {
            ui.collapsing(t("已附上轮问答"), |ui| {
                ui.add(egui::Label::new(quoted).wrap().selectable(true));
            });
        }
        let mut idx = 0;
        while idx < self.history.len() {
            let e = &self.history[idx];
            if !detailed && e.kind == Kind::Success {
                let count = self.history[idx..].iter().take_while(|v| v.kind == Kind::Success).count();
                if count > 1 {
                    let group = &self.history[idx..idx + count];
                    let topics = group.iter().filter_map(|item| item.title.split('·').next()).map(str::trim).take(3).collect::<Vec<_>>().join("  ·  ");
                    let title = format!("✓   {count} {}   ·   {topics}{}", t("次工具调用"), if count > 3 { "…" } else { "" });
                    summary_header(ui, &title, TEXT2())
                        .id_salt(("bundle", idx))
                        .show(ui, |ui| {
                            for (i, item) in group.iter().enumerate() {
                                ui.push_id(i, |ui| Self::detail(ui, item));
                            }
                        })
                        .header_response
                        .on_hover_text(title);
                    idx += count;
                    continue;
                }
            }
            ui.push_id(idx, |ui| {
                let user = e.kind == Kind::User;
                match e.kind {
                    Kind::User | Kind::Assistant => crate::app::studio::ask::chat_message(ui, user, &e.body),
                    _ => Self::detail(ui, e),
                }
            });
            idx += 1;
        }
    }
    fn detail(ui: &mut egui::Ui, e: &Entry) {
        let (glyph, color) = match e.kind {
            Kind::Success => ("✓", OK()),
            Kind::Error => ("!", ERR()),
            _ => ("·", TEXT2()),
        };
        summary_header(ui, &format!("{}   {}", glyph, e.title), color)
            .id_salt("result")
            .show(ui, |ui| {
                if ui.small_button(t("复制结果")).clicked() {
                    ui.ctx().copy_text(e.body.clone());
                }
                text_block(ui, &e.body);
            })
            .header_response
            .on_hover_text(&e.title);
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
                        if let Some(m) = &member {
                            ui.colored_label(col, m.task.status());
                        }
                        ui.weak(t(subtitles[i]));
                    });
                    let Some(m) = member else { return };
                    if let Some(binding) = &m.task.binding {
                        ui.add(egui::Label::new(RichText::new(binding.model.trim()).size(12.).color(col)).wrap());
                    }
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
                        if ui.small_button(t("复制结果")).clicked() {
                            ui.ctx().copy_text(report.to_owned());
                        }
                        markdown::render(ui, report);
                    }
                    if !m.task.note.is_empty() {
                        ui.colored_label(WARN(), &m.task.note);
                    }
                    if !m.task.history.is_empty() {
                        ui.collapsing(t("查看调查过程"), |ui| m.task.timeline(ui, false));
                    }
                    if self.show_json && m.task.phase == Phase::Preview {
                        text_block(ui, &m.task.preview_text);
                    }
                });
            });
        }
    }
}
