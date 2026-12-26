use super::*;

fn panel(ui: &mut egui::Ui, id: impl Hash, r: Rect) -> egui::Ui {
    let mut child = ui.new_child(egui::UiBuilder::new().id_salt(id).max_rect(r).layout(Layout::top_down(Align::Min)));
    child.set_clip_rect(ui.clip_rect().intersect(r.expand(1.)));
    child.spacing_mut().item_spacing.y = 7.;
    child
}
fn row(ui: &mut egui::Ui, icon: Icon, label: &str, count: usize, active: bool) -> egui::Response {
    let (r, response) = ui.allocate_exact_size(vec2(ui.available_width(), 34.), Sense::click());
    let color = if active { ACCENT() } else { TEXT2() };
    if active || response.hovered() {
        ui.painter().rect_filled(r, 7., if active { ACCENT().gamma_multiply(0.12) } else { BG2() });
    }
    draw_icon(ui.painter(), Rect::from_center_size(r.left_center() + vec2(19., 0.), vec2(18., 18.)), icon, color);
    let mut clip = r.shrink2(vec2(0., 2.));
    if count > 0 {
        clip.max.x -= 30.;
        ui.painter().text(r.right_center() - vec2(12., 0.), Align2::RIGHT_CENTER, count, FontId::monospace(12.), color);
    }
    ui.painter().with_clip_rect(ui.clip_rect().intersect(clip)).text(
        r.left_center() + vec2(38., 0.),
        Align2::LEFT_CENTER,
        label,
        FontId::proportional(14.),
        if active { color } else { TEXT() },
    );
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}
impl Page {
    fn items(diff: usize, notes: usize) -> [(Self, Icon, &'static str, usize); 5] {
        [
            (Self::Chat, Icon::Chat, t("对话"), 0),
            (Self::Diff, Icon::Compare, t("改动"), diff),
            (Self::Team, Icon::Relations, t("协作"), 0),
            (Self::Memory, Icon::Bookmark, t("项目记忆"), notes),
            (Self::Overview, Icon::Todo, t("概览"), 0),
        ]
    }
}
fn name(task: &Task) -> &str {
    if task.title.is_empty() {
        if task.goal.is_empty() {
            t("新建任务")
        } else {
            t("未发送草稿")
        }
    } else {
        &task.title
    }
}
impl Agent {
    fn swap_to(&mut self, index: Option<usize>) {
        if self.task.active() {
            return;
        }
        if let Some(i) = index {
            std::mem::swap(&mut self.task, &mut self.parked[i]);
        } else if self.parked.len() < 4 {
            let old = std::mem::take(&mut self.task);
            if !old.title.is_empty() || !old.goal.is_empty() {
                self.parked.push(old);
            }
        }
        self.task.revoke();
        self.desk = Desk::default();
        self.discard = false;
    }
    fn rail(&mut self, ui: &mut egui::Ui, aside: bool, root: Option<&Path>) {
        let n = self.memory.count(root);
        let mut new = false;
        let mut swap = None;
        ui.spacing_mut().item_spacing.y = 3.;
        ui.label(RichText::new("W O R K S P A C E").monospace().size(11.).color(TEXT3()));
        ui.add_space(5.);
        for (page, icon, label, count) in Page::items(self.task.review.len(), n) {
            if aside && page == Page::Overview {
                continue;
            }
            if row(ui, icon, label, count, page == self.desk.page).clicked() {
                self.desk.page = page;
            }
        }
        ui.add_space(14.);
        ui.separator();
        ui.horizontal(|ui| {
            ui.weak(format!("{}  ·  {}/5", t("任务列表"), self.parked.len() + 1))
                .on_hover_text(t("仅保留在本次会话，关闭软件后清除"));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.add_enabled_ui(!self.task.active() && self.parked.len() < 4, |ui| new = icon_button(ui, Icon::Plus, t("新建任务"), false).clicked());
            });
        });
        if row(ui, Icon::Pulse, name(&self.task), 0, true).on_hover_text(name(&self.task)).clicked() {
            self.desk.page = Page::Chat;
        }
        ui.add_enabled_ui(!self.task.active(), |ui| {
            for (i, item) in self.parked.iter().enumerate().rev() {
                if row(ui, Icon::History, name(item), 0, false).on_hover_text(name(item)).clicked() {
                    swap = Some(i);
                }
            }
        });
        if new || swap.is_some() {
            self.swap_to(swap);
        }
        if self.task.history.len() > 1 {
            ui.separator();
            ui.checkbox(&mut self.desk.detailed, t("展开工具步骤"));
        }
    }
    fn header(&mut self, ui: &mut egui::Ui, rail: bool, root: Option<&Path>, click: &mut Click) {
        ui.horizontal(|ui| {
            let active = self.task.active();
            let mut swap = None;
            ui.add_enabled_ui(!active, |ui| {
                if !rail && ui.add_enabled(self.parked.len() < 4, egui::Button::new("＋")).on_hover_text(t("新建任务")).clicked() {
                    self.swap_to(None);
                }
                ui.menu_button(if rail { t("任务") } else { t("任务列表") }, |ui| {
                    ui.weak(t("仅保留在本次会话，关闭软件后清除"));
                    for (i, item) in self.parked.iter().enumerate().rev() {
                        if ui.button(name(item)).clicked() {
                            swap = Some(i);
                            ui.close_menu();
                        }
                    }
                    if !rail {
                        ui.checkbox(&mut self.desk.detailed, t("展开工具步骤"));
                    }
                    if ui.button(t("清除此任务…")).clicked() {
                        self.discard = true;
                        ui.close_menu();
                    }
                });
            });
            if swap.is_some() {
                self.swap_to(swap);
            }
            if self.task.phase != Phase::Idle {
                pill(
                    ui,
                    self.task.status(),
                    if matches!(self.task.phase, Phase::Failed | Phase::Verify | Phase::Device) {
                        WARN()
                    } else {
                        ACCENT()
                    },
                );
            }
            if active && ui.button(t("暂停任务")).clicked() {
                *click = Click::Pause;
            }
            if ui.available_width() > 100. {
                let path = self.task.binding.as_ref().map(|b| b.root.as_path()).or(root);
                if let Some(path) = path {
                    if self.task.phase == Phase::Idle {
                        let (r, _) = ui.allocate_exact_size(vec2(17., 17.), Sense::hover());
                        draw_icon(ui.painter(), r, Icon::Folder, TEXT2());
                    }
                    ui.add(egui::Label::new(RichText::new(path.file_name().unwrap_or_default().to_string_lossy()).color(TEXT2())).truncate())
                        .on_hover_text(path.display().to_string());
                } else if ui.link(t("先用普通问答")).clicked() {
                    *click = Click::Ask;
                }
            }
        });
        if !rail {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = 2.;
                for (page, _, label, count) in Page::items(self.task.review.len(), self.memory.count(root)) {
                    let label = if count > 0 { format!("{label} {count}") } else { label.to_owned() };
                    ui.selectable_value(&mut self.desk.page, page, label);
                }
            });
        }
    }
}

fn hero(ui: &mut egui::Ui, task: &mut Task, desk: &mut Desk, setup: Setup, profile: &Profile, click: &mut Click) {
    let w = ui.available_width();
    let compact = w < 490. || ui.clip_rect().height() < 385.;
    let h = if compact { 84. } else { 130. };
    let (r, _) = ui.allocate_exact_size(vec2(w, h), Sense::hover());
    let p = ui.painter().with_clip_rect(ui.clip_rect().intersect(r));
    let center = r.center();
    let scale = if compact { 0.72 } else { 1. };
    let ax = vec2(1., 0.);
    // Draw the signal and the mark directly at the current pixel scale.
    for n in 0..6 {
        let f = n as f32 / 5.;
        let mut line = Vec::with_capacity(145);
        for i in 0..=144 {
            let x = i as f32 / 72. - 1.;
            let amp = (-x.abs() * 2.7).exp() * h * 0.36;
            line.push(center + vec2(x * w * 0.50, amp * (x * 18. + f * 2.6).sin() + h * (f - 0.5) * 0.14));
        }
        p.add(epaint::Shape::line(
            line,
            st(1.15, if n % 2 == 0 { ACCENT().gamma_multiply(0.40) } else { VIOLET().gamma_multiply(0.35) }),
        ));
    }
    for n in (1..=4).rev() {
        p.circle_filled(center, (29. + n as f32 * 5.) * scale, ACCENT().gamma_multiply(0.033));
    }
    p.circle_filled(center, 30. * scale, BG1());
    p.circle_stroke(center, 30. * scale, st(1., LINE_HI()));
    for (i, y) in [6., 14., 8., 17., 9.].iter().enumerate() {
        let mid = center + ax * ((i as f32 - 2.) * 6.5 * scale);
        let d = vec2(0., y * scale);
        let color = if i < 3 { ACCENT() } else { VIOLET() };
        p.line_segment([mid - d, mid + d], st(3. * scale, color));
    }
    ui.vertical_centered(|ui| {
        let (title, desc) = match setup {
            Setup::Project => (t("打开工程，开始协作"), t("选择 Git 工程即可检索源码、审阅改动和运行验证。")),
            Setup::Key => (t("连接你的模型"), t("在服务商官网创建密钥，回到这里完成配置。")),
            Setup::Model => (t("检查模型连接"), t("工程智能体需要支持工具调用的模型。")),
            Setup::LocalOnly => (t("仅限本机模型"), t("此工程或草稿仅限本机模型。请选择本机服务，或先清空受限草稿。")),
            Setup::Ready => (
                t("今天要在工程里解决什么问题？"),
                if task.plan_only {
                    t("检索文件、符号、提交和差异，给出带行号的方案。")
                } else {
                    t("先读代码，再生成多文件草稿。运行验证和写入工程分别确认。")
                },
            ),
        };
        ui.label(RichText::new(title).size(if compact { 19. } else { 24. }).strong().color(TEXT()));
        ui.label(RichText::new(desc).size(13.).color(TEXT2()));
        if setup != Setup::Ready {
            ui.add_space(5.);
            if matches!(setup, Setup::Project | Setup::Key) && profile.key.trim().is_empty() && !profile.provider().1.is_empty() && key_portals::portal(&profile.base).is_some() {
                ui.label(RichText::new(&profile.name).size(12.).color(TEXT2()));
                if key_portals::key_link(ui, &profile.base) {
                    *click = Click::Config;
                }
            }
            if setup == Setup::Project && ui.button(t("打开工程")).clicked() {
                *click = Click::Project;
            }
        }
    });
    ui.add_space(if compact { 5. } else { 18. });
    let choices = [
        (
            Icon::Search,
            ACCENT(),
            "熟悉工程",
            "梳理入口与通信链路",
            "梳理工程入口、设备通信链路和构建方式。指出关键文件及行号，列出最值得优先排查的三个风险。",
            true,
        ),
        (
            Icon::Branch,
            VIOLET(),
            "审查工作区",
            "检查 Git 改动与风险",
            "审查 Git 未提交改动，按严重程度给出证据、复现步骤和缺失的测试。",
            true,
        ),
        (
            Icon::Code,
            OK(),
            "修复与回归",
            "复现故障并验证草稿",
            "定位下面故障的根因，修改相关代码，补充回归用例，运行验证并根据结果继续修复。\\n",
            false,
        ),
        (
            Icon::Pulse,
            WARN(),
            "检查重连逻辑",
            "验证断线与计数边界",
            "追踪超时与重连逻辑，检查计数回绕、重复发送和断线恢复，补充边界测试并验证。",
            false,
        ),
    ];
    let columns = if w < 345. { 1 } else { 2 };
    for pair in choices.chunks(columns) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 10.;
            let cw = if columns == 1 { w } else { (w - 10.) / 2. };
            for &(icon, col, title, description, goal, plan) in pair {
                let (rect, response) = ui.allocate_exact_size(vec2(cw, if compact { 54. } else { 76. }), Sense::click());
                let hover = response.hovered();
                let painter = ui.painter().with_clip_rect(rect.intersect(ui.clip_rect()));
                painter.rect_filled(rect, 10., if hover { BG2() } else { BG1() });
                painter.rect_stroke(rect, 10., st(1., if hover { col } else { LINE() }), egui::StrokeKind::Inside);
                let mid = rect.left_center() + vec2(if compact { 22. } else { 32. }, 0.);
                painter.rect_filled(Rect::from_center_size(mid, vec2(32., 32.)), 9., col.gamma_multiply(0.11));
                draw_icon(&painter, Rect::from_center_size(mid, vec2(19., 19.)), icon, col);
                let x = mid + vec2(if compact { 22. } else { 29. }, 0.);
                painter.text(x - vec2(0., 10.), Align2::LEFT_CENTER, t(title), FontId::proportional(14.), TEXT());
                painter.text(x + vec2(0., 10.), Align2::LEFT_CENTER, t(description), FontId::proportional(12.), TEXT2());
                if response.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(t(goal)).clicked() {
                    if task.goal.trim().is_empty() {
                        task.plan_only = plan;
                    } else {
                        task.goal.push('\n');
                    }
                    task.goal.push_str(&t(goal).replace("\\n", "\n"));
                    desk.focus = true;
                }
            }
        });
    }
}

fn overview(ui: &mut egui::Ui, task: &mut Task, p: &Profile, root: Option<&Path>, click: &mut Click, desk: &mut Desk) {
    ui.label(RichText::new(t("概览")).strong().size(17.));
    ui.separator();
    ui.weak(t("模型服务"));
    if ui.link(&p.model).on_hover_text(&p.base).clicked() {
        *click = Click::Config;
    }
    if p.key.is_empty() && p.validate_address() != Ok(true) && ui.button(t("配置 API Key")).clicked() {
        *click = Click::Config;
    }
    if let Some(root) = root {
        ui.add(egui::Label::new(RichText::new(root.display().to_string()).size(12.).color(TEXT2())).wrap());
    }
    ui.add_space(8.);
    ui.separator();
    if task.phase == Phase::Idle {
        ui.strong(t("本次任务"));
        for (number, txt) in [
            ("01", t("查找源码与提交记录")),
            ("02", if task.plan_only { t("只读规划") } else { t("审阅多文件草稿") }),
            ("03", if task.plan_only { t("提出测试建议") } else { t("授权验证，确认写入") }),
        ] {
            ui.horizontal_wrapped(|ui| {
                pill(ui, number, ACCENT());
                ui.label(txt);
            });
        }
        ui.add_space(8.);
        ui.separator();
        ui.strong(t("多智能体"));
        ui.weak(t("三名只读成员分别查证，选用报告后由主智能体继续。"));
        if ui.link(t("查看分工")).clicked() {
            desk.page = Page::Team;
        }
    } else {
        task.inspector(ui);
        if !task.review.is_empty() && ui.link(t("查看逐行差异")).clicked() {
            desk.page = Page::Diff;
        }
        if !task.team.members.is_empty() {
            ui.separator();
            if ui.link(t("协作调查")).clicked() {
                desk.page = Page::Team;
            }
            for (role, m) in team::ROLES.iter().zip(&task.team.members) {
                ui.horizontal_wrapped(|ui| {
                    ui.label(t(role));
                    ui.weak(m.task.status());
                });
            }
        }
    }
    ui.separator();
    if ui.link(t("项目记忆")).clicked() {
        desk.page = Page::Memory;
    }
    ui.weak(t("仅在主动引用后加入任务。"));
}
impl App {
    pub(in crate::app::studio) fn agent_ui(&mut self, ui: &mut egui::Ui) {
        let root = self.studio_root();
        let root = root.as_deref();
        let restricted = self.draft_must_stay_local(true, self.studio.agent.task.has_logs) || self.studio.agent.task.local_only;
        let stt = &mut self.studio;
        let unavailable = stt.probes.unsupported(&stt.profile, provider::Probe::Tool);
        let setup = Setup::next(root.is_some(), &stt.profile, unavailable, restricted);
        let agent = &mut stt.agent;
        let mut click = Click::None;
        let mut center = ui.max_rect();
        let rail = center.width() > 924.;
        let aside = center.width() > 1180. && agent.task.phase != Phase::Idle;
        if rail {
            let mut r = center;
            r.max.x = r.left() + 200.;
            center.min.x = r.right();
            let mut left = panel(ui, "nav", r.shrink2(vec2(12., 18.)));
            egui::ScrollArea::vertical().auto_shrink([false, false]).show(&mut left, |ui| agent.rail(ui, aside, root));
        }
        if aside {
            let mut r = center;
            r.min.x = r.right() - 246.;
            center.max.x = r.left();
            let mut side = panel(ui, "details", r.shrink2(vec2(16., 18.)));
            egui::ScrollArea::vertical()
                .auto_shrink([false, false])
                .show(&mut side, |ui| overview(ui, &mut agent.task, &stt.profile, root, &mut click, &mut agent.desk));
            if agent.desk.page == Page::Overview {
                agent.desk.page = Page::Chat;
            }
        }
        ui.painter().rect_filled(center, 8., BG0());
        let pad = if center.width() > 600. { 20. } else { 9. };
        let mut area = center.shrink2(vec2(pad, 10.));
        let mut header = panel(ui, "breadcrumb", area);
        agent.header(&mut header, rail, root, &mut click);
        area.min.y = header.min_rect().bottom() + 10.;
        ui.painter().hline(center.x_range(), area.top(), st(1., LINE()));
        area.min.y += 10.;
        if area.height() < 55. {
            return;
        }
        let task = &mut agent.task;
        let compose = matches!(task.phase, Phase::Idle | Phase::Done) && !task.applied();
        let desk = &mut agent.desk;
        let page = desk.page;
        let showing_json = task.show_json;
        if page == Page::Chat {
            let margin = ((area.width() - 810.) * 0.5).max(0.);
            area = area.shrink2(vec2(margin, 0.));
        }
        let status = task.active() || task.phase == Phase::Paused;
        let notice = !task.note.is_empty() || !stt.note.is_empty();
        let review_footer = page == Page::Diff && !task.active() && !task.review.is_empty();
        let editing = compose && page == Page::Chat;
        if editing || status || notice || agent.discard || review_footer {
            let height: f32 = if agent.discard {
                98.
            } else if review_footer {
                if task.confirm_write {
                    126.
                } else if task.review.iter().any(|f| !f.keep) {
                    88.
                } else {
                    60.
                }
            } else if editing {
                if desk.expanded {
                    235.
                } else {
                    133.
                }
            } else if task.phase == Phase::Preview || task.phase == Phase::Team && task.team.waiting() {
                let local = task.binding.as_ref().is_some_and(|b| b.local);
                match (local, area.width() < 590.) {
                    (true, false) => 149.,
                    (true, true) => 175.,
                    (false, false) => 185.,
                    (false, true) => 230.,
                }
            } else if matches!(task.phase, Phase::Verify | Phase::Device | Phase::Paused) {
                155.
            } else {
                70.
            };
            let target = (height + if notice { 30. } else { 0. }).min((area.height() * 0.52).max(90.)).min(area.height());
            let mut r = area;
            r.min.y = r.bottom() - target;
            area.max.y = r.top() - 12.;
            let outline = if editing {
                ACCENT().gamma_multiply(0.52)
            } else if matches!(task.phase, Phase::Device | Phase::Verify) {
                WARN()
            } else {
                LINE_HI()
            };
            ui.painter().rect_filled(r, 13., BG1());
            ui.painter().rect_stroke(r, 13., st(1., outline), egui::StrokeKind::Inside);
            let mut foot = panel(ui, "compose", r.shrink2(vec2(13., 10.)));
            egui::ScrollArea::vertical()
                .id_salt(("controls", task.phase as u8, agent.discard))
                .auto_shrink([false, false])
                .show(&mut foot, |ui| {
                    if agent.discard {
                        ui.colored_label(WARN(), t("清除对话、草稿和本次撤销记录，保留已经写入磁盘的文件。"));
                        ui.horizontal(|ui| {
                            if ui.button(t("确认清除")).clicked() {
                                *task = agent.parked.pop().unwrap_or_default();
                                task.revoke();
                                agent.discard = false;
                                desk.page = Page::Chat;
                            }
                            if ui.button(t("取消")).clicked() {
                                agent.discard = false;
                            }
                        });
                        return;
                    }
                    if !stt.note.is_empty() {
                        ui.horizontal_wrapped(|ui| {
                            if ui.small_button("×").clicked() {
                                stt.note.clear();
                            }
                            ui.colored_label(ACCENT(), &stt.note);
                        });
                    }
                    if !task.note.is_empty() {
                        ui.horizontal_wrapped(|ui| {
                            if ui.small_button("×").clicked() {
                                task.note.clear();
                            }
                            ui.colored_label(if task.phase == Phase::Failed { ERR() } else { WARN() }, &task.note);
                        });
                    }
                    if review_footer {
                        task.review_actions(ui, &mut click);
                    } else if editing {
                        task.compose(ui, &mut click, !stt.input.is_empty() && !stt.inline, desk, setup, target < 120.);
                    } else if matches!(task.phase, Phase::Working | Phase::Sending) {
                        ui.horizontal_wrapped(|ui| {
                            ui.spinner();
                            ui.label(task.pending.front().map(tools::title).unwrap_or_else(|| task.status().to_string()));
                            ui.weak(format!("{} / {} {}", task.turns, task.budget, t("轮")));
                        });
                    } else {
                        task.controls(ui, &mut click);
                    }
                });
        }
        if area.height() > 12. {
            let mut content = panel(ui, "page", area);
            let preview = task.show_json && (task.phase == Phase::Preview || task.phase == Phase::Team && task.team.waiting());
            let new_content = desk.last_length != task.history.len();
            let jump = std::mem::take(&mut desk.bottom);
            let team = task.phase == Phase::Team || page == Page::Team;
            let follow = page == Page::Chat && !team && !preview;
            let output = egui::ScrollArea::vertical()
                .id_salt((page, task.title.as_str(), team, preview))
                .stick_to_bottom(follow && !task.history.is_empty())
                .auto_shrink([false, false])
                .show(&mut content, |ui| {
                    if page != Page::Chat {
                        ui.horizontal(|ui| {
                            if ui.small_button(format!("‹  {}", t("对话"))).clicked() {
                                desk.page = Page::Chat;
                            }
                            ui.separator();
                            ui.strong(Page::items(0, 0)[page as usize].2);
                        });
                        ui.separator();
                    }
                    match page {
                        Page::Memory => {
                            if let Some(text) = agent.memory.ui(ui, root, task, &stt.profile, &stt.safety.extra) {
                                click = Click::Attach(text, agent.memory.local_only());
                            }
                        }
                        Page::Team => task.collaborators(ui),
                        Page::Overview => overview(ui, task, &stt.profile, root, &mut click, desk),
                        Page::Diff => {
                            if task.review.is_empty() {
                                ui.weak(t("有文件改动时，可在这里逐行查看和选择写入。"));
                            }
                            task.review_ui(ui, &mut click);
                        }
                        Page::Chat => {
                            if task.history.is_empty() {
                                ui.add_space(((area.height() - 395.) * 0.32).clamp(0., 94.));
                                hero(ui, task, desk, setup, &stt.profile, &mut click);
                            } else if team {
                                task.collaborators(ui);
                            } else {
                                if !preview {
                                    task.timeline(ui, desk.detailed);
                                    ui.horizontal_wrapped(|ui| {
                                        if !task.review.is_empty() {
                                            let added: usize = task.review.iter().map(|f| f.added).sum();
                                            let removed: usize = task.review.iter().map(|f| f.removed).sum();
                                            if ui.button(format!("{}   ·   {}  ›", t("查看逐行差异"), task.review.len())).clicked() {
                                                desk.page = Page::Diff;
                                            }
                                            ui.colored_label(OK(), format!("+{added}"));
                                            ui.colored_label(ERR(), format!("−{removed}"));
                                            if let Some((cmd, pass)) = &task.checked {
                                                if *pass {
                                                    pill(ui, t("验证通过"), OK());
                                                } else {
                                                    pill(ui, t("未通过"), ERR());
                                                }
                                                ui.weak(cmd.title());
                                            }
                                        }
                                        if task.phase == Phase::Done {
                                            if task.plan_only && ui.button(t("继续编码")).clicked() {
                                                task.start_coding(desk);
                                            }
                                            if ui.link(t("项目记忆")).clicked() {
                                                desk.page = Page::Memory;
                                            }
                                        }
                                        if matches!(task.phase, Phase::Failed | Phase::Paused) && ui.link(t("模型设置")).clicked() {
                                            click = Click::Config;
                                        }
                                    });
                                }
                                if preview {
                                    ui.separator();
                                    text_block(ui, &task.preview_text);
                                }
                            }
                        }
                    }
                    if follow && (jump || new_content && task.phase == Phase::Done) {
                        ui.scroll_to_cursor(Some(Align::BOTTOM));
                    }
                });
            if follow {
                desk.last_length = task.history.len();
                if !task.history.is_empty() && output.content_size.y > output.state.offset.y + output.inner_rect.height() + 12. {
                    let r = Rect::from_center_size(area.right_bottom() - vec2(65., 19.), vec2(106., 28.));
                    if ui
                        .put(r, egui::Button::new(format!("↓  {}", t("回到最新"))).fill(BG3()).stroke(st(1., LINE_HI())).corner_radius(14.))
                        .clicked()
                    {
                        desk.bottom = true;
                    }
                }
            }
            if !showing_json && preview && page != Page::Chat && !(task.phase == Phase::Team && page == Page::Team) {
                desk.page = Page::Chat;
            }
        }
        if click != Click::None {
            stt.note.clear();
            let resume_chat = matches!(click, Click::Begin | Click::Steer | Click::Combine | Click::Send | Click::FanOut | Click::Resume);
            match self.agent_click(click, ui.ctx()) {
                Err(e) => self.studio.agent.task.note = e,
                Ok(()) if resume_chat => self.studio.agent.desk.page = Page::Chat,
                _ => (),
            }
            ui.ctx().request_repaint();
        }
    }
}
