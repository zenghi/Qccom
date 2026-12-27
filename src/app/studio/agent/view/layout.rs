use super::*;

fn panel(ui: &mut egui::Ui, id: impl Hash, r: Rect) -> egui::Ui {
    let mut child = ui.new_child(egui::UiBuilder::new().id_salt(id).max_rect(r).layout(Layout::top_down(Align::Min)));
    child.set_clip_rect(ui.clip_rect().intersect(r.expand(1.)));
    child.spacing_mut().item_spacing.y = 7.;
    child
}
impl Agent {
    pub(super) fn swap_to(&mut self, index: Option<usize>) {
        if self.task.active() {
            return;
        }
        if let Some(i) = index {
            let Some(next) = self.parked.get_mut(i) else { return };
            self.task.revoke();
            std::mem::swap(&mut self.task, next);
        } else if self.parked.len() < 4 {
            let mut old = std::mem::take(&mut self.task);
            old.revoke();
            if !old.title.is_empty() || !old.goal.is_empty() {
                self.parked.push(old);
            }
        }
        self.task.revoke();
        self.desk = Desk { focus: true, ..Default::default() };
        self.discard = false;
    }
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
        let center = ui.max_rect();
        ui.painter().rect_filled(center, 8., BG0());
        let pad = if center.width() > 600. { 20. } else { 9. };
        let mut area = center.shrink2(vec2(pad, 12.));
        if area.height() < 55. {
            return;
        }
        area = area.shrink2(vec2(((area.width() - 860.) * 0.5).max(0.), 0.));
        let task = &mut agent.task;
        let desk = &mut agent.desk;
        let page = desk.page;
        let showing_json = task.show_json;
        let status = task.active() || task.phase == Phase::Paused;
        let notice = !task.note.is_empty() || !stt.note.is_empty();
        let editing = page == Page::Chat && !task.local_check.running() && matches!(task.phase, Phase::Idle | Phase::Done) && !task.applied();
        if page == Page::Chat || status || notice || agent.discard {
            let approval = !agent.discard && (task.phase == Phase::Preview || task.phase == Phase::Team && task.team.waiting() && !task.team.busy());
            let stacked = area.width() < 576.;
            let action_height = if !approval {
                0.
            } else if stacked && !task.binding.as_ref().is_some_and(|b| b.local) {
                65.
            } else {
                38.
            };
            let height: f32 = if agent.discard {
                98.
            } else if editing {
                if desk.expanded {
                    226.
                } else {
                    110.
                }
            } else if approval {
                let local = task.binding.as_ref().is_some_and(|b| b.local);
                let cloud = if local {
                    0.
                } else if stacked {
                    47.
                } else {
                    26.
                };
                let members = if task.phase != Phase::Team {
                    0.
                } else if stacked {
                    54.
                } else {
                    28.
                };
                let metadata = if stacked { 132. } else { 96. };
                metadata + members + cloud + action_height
            } else if task.phase == Phase::Team && !task.team.busy() {
                if stacked {
                    142.
                } else {
                    102.
                }
            } else if task.local_check.running() {
                64.
            } else if matches!(task.phase, Phase::Verify | Phase::Device | Phase::Paused) {
                if stacked {
                    198.
                } else {
                    174.
                }
            } else {
                64.
            };
            let max_height = if approval {
                (area.height() * 0.64).max(action_height + 64.)
            } else {
                (area.height() * 0.52).max(90.)
            };
            let target = (height + if notice { 30. } else { 0. }).min(max_height).min(area.height());
            let mut r = area;
            r.min.y = r.bottom() - target;
            area.max.y = r.top() - 10.;
            let outline = if matches!(task.phase, Phase::Device | Phase::Verify) {
                WARN()
            } else if editing {
                ACCENT().gamma_multiply(0.5)
            } else {
                LINE_HI()
            };
            ui.painter().rect_filled(r, 12., BG1());
            ui.painter().rect_stroke(r, 12., st(1., outline), egui::StrokeKind::Inside);
            let mut body = r.shrink2(vec2(13., 10.));
            // Preserve access to the full preview even in a very short window.
            // If there isn't room for two regions, scroll them as one.
            let pinned = approval && body.height() >= action_height + 32.;
            let mut actions = body;
            if pinned {
                body.max.y -= action_height;
                actions.min.y = body.bottom() + 5.;
            }
            let mut foot = panel(ui, "compose", body);
            egui::ScrollArea::vertical()
                .min_scrolled_height(0.)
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
                    if editing {
                        task.compose(ui, &mut click, !stt.input.is_empty() && !stt.inline, desk, setup, target < 100., &agent.parked);
                    } else if approval {
                        task.controls(ui, &mut click);
                        if !pinned {
                            task.approval_actions(ui, &mut click);
                        }
                    } else {
                        let working = task.local_check.running() || matches!(task.phase, Phase::Working | Phase::Sending) || task.phase == Phase::Team && task.team.busy();
                        ui.horizontal(|ui| {
                            if task.active() {
                                let cancel = task.local_check.running();
                                if icon_button(ui, Icon::Pause, if cancel { t("取消验证") } else { t("暂停任务") }, false).clicked() {
                                    click = Click::Pause;
                                }
                                if working {
                                    ui.spinner();
                                    let caption = task.progress_caption();
                                    ui.add(egui::Label::new(&caption).truncate()).on_hover_text(caption);
                                }
                            } else if page == Page::Chat {
                                task.additions(ui, &mut click, false, desk, &agent.parked);
                                if task.phase != Phase::Paused && ui.add_enabled(agent.parked.len() < 4, egui::Button::new(t("新建任务"))).clicked() {
                                    click = Click::Switch(None);
                                }
                            }
                        });
                        if !working {
                            task.controls(ui, &mut click);
                        }
                    }
                });
            if pinned {
                let mut bar = panel(ui, "approval-actions", actions);
                bar.spacing_mut().item_spacing.y = 4.;
                task.approval_actions(&mut bar, &mut click);
            }
        }
        if area.height() > 12. {
            let mut content = panel(ui, "page", area);
            let preview = task.show_json && (task.phase == Phase::Preview || task.phase == Phase::Team && task.team.waiting());
            let jump = std::mem::take(&mut desk.bottom);
            let team = task.phase == Phase::Team || page == Page::Team;
            let follow = page == Page::Chat && !team && !preview;
            let output = egui::ScrollArea::vertical()
                .id_salt((page, task.title.as_str(), team, preview))
                .stick_to_bottom(follow && !task.history.is_empty())
                .auto_shrink([false, false])
                .show(&mut content, |ui| {
                    if page != Page::Chat {
                        if ui.small_button(format!("‹  {}", t("对话"))).clicked() {
                            desk.page = Page::Chat;
                        }
                        ui.separator();
                    }
                    match page {
                        Page::Memory => {
                            if let Some(text) = agent.memory.ui(ui, root, task, &stt.profile, &stt.safety.extra) {
                                click = Click::Attach(text, agent.memory.local_only());
                            }
                        }
                        Page::Team => task.collaborators(ui),
                        Page::Overview => task.inspector(ui),
                        Page::Chat if task.history.is_empty() => crate::app::studio::ask::greeting(ui),
                        Page::Chat if team => task.collaborators(ui),
                        Page::Chat if preview => text_block(ui, &task.preview_text),
                        Page::Chat => {
                            task.timeline(ui, desk.detailed);
                            if task.phase == Phase::Done && task.plan_only && !task.applied() && ui.small_button(t("继续编码")).clicked() {
                                task.start_coding(desk);
                            }
                            if matches!(task.phase, Phase::Failed | Phase::Paused) && ui.link(t("模型设置")).clicked() {
                                click = Click::Config;
                            }
                            task.review_ui(ui, &mut click);
                        }
                    }
                    // stick_to_bottom follows new content only for readers
                    // already at the end, including when the final reply arrives.
                    if follow && jump {
                        ui.scroll_to_cursor(Some(Align::BOTTOM));
                    }
                });
            if follow {
                let remaining = output.content_size.y - output.state.offset.y - output.inner_rect.height();
                if !task.history.is_empty() && crate::app::studio::ask::jump_to_latest(ui, area, remaining) {
                    desk.bottom = true;
                    ui.ctx().request_repaint();
                }
            }
            if !showing_json && preview && page != Page::Chat && !(task.phase == Phase::Team && page == Page::Team) {
                desk.page = Page::Chat;
            }
        }
        if click != Click::None {
            stt.note.clear();
            let resume_chat = matches!(
                click,
                Click::Begin | Click::Steer | Click::Combine | Click::Send | Click::FanOut | Click::RetryTeam | Click::SkipTeam | Click::Resume
            );
            // A grant exists only for this explicit confirmation, including
            // when validation fails before the request reaches Task::send.
            let confirmed = matches!(click, Click::Send | Click::FanOut);
            if confirmed {
                stt.agent.task.grant = true;
            }
            let result = self.agent_click(click, ui.ctx());
            if confirmed {
                self.studio.agent.task.grant = false;
            }
            match result {
                Err(e) => self.studio.agent.task.note = e,
                Ok(()) if resume_chat => self.studio.agent.desk.page = Page::Chat,
                _ => (),
            }
            ui.ctx().request_repaint();
        }
    }
}
