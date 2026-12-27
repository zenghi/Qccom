//! Local, bounded conversations. Only text and its provenance survive a switch.
//! No task, model request, executable proposal or desktop grant can be resumed here.
use super::*;
use std::collections::VecDeque;

const MAX_PAUSED: usize = 15;
const MAX_BYTES: usize = 8 * 1024 * 1024;

#[derive(Default)]
pub(super) struct Sessions {
    paused: VecDeque<Paused>,
    open: bool,
    filter: String,
    removing: Option<usize>,
    renaming: Option<(usize, String)>,
    label: String,
    feedback: &'static str,
}

struct Paused {
    label: String,
    root: Option<PathBuf>,
    canonical: Option<PathBuf>,
    endpoint: String,
    provider: String,
    credential: String,
    round: Option<Round>,
    history: VecDeque<Archived>,
    draft: SavedDraft,
    local: bool,
    answer: String,
    size: usize,
}

fn title(label: &str, history: &VecDeque<Archived>, round: Option<&Round>) -> String {
    let text = if !label.is_empty() {
        label
    } else {
        history.front().map(|a| a.question.as_str()).or_else(|| round.map(|r| r.question.as_str())).unwrap_or_default()
    };
    let text = text.lines().find(|line| !line.trim().is_empty()).unwrap_or_default().trim();
    if text.is_empty() {
        t("新对话").into()
    } else {
        text.chars().take(64).collect()
    }
}

impl Paused {
    fn title(&self) -> String {
        title(&self.label, &self.history, self.round.as_ref())
    }

    fn matches(&self, query: &str) -> bool {
        if query.is_empty() {
            return true;
        }
        let hit = |s: &str| s.to_ascii_lowercase().contains(query);
        hit(&self.label)
            || hit(&self.answer)
            || hit(&self.draft.input)
            || self
                .round
                .as_ref()
                .is_some_and(|r| hit(&r.question) || hit(&r.row_feedback) || r.quick_answer.as_ref().is_some_and(|(_, a)| hit(a)))
            || self.history.iter().any(|r| hit(&r.question) || hit(&r.answer) || r.quick_answer.as_ref().is_some_and(|(_, a)| hit(a)))
    }
}

impl Studio {
    fn session_ready(&self) -> bool {
        self.in_flight.is_none() && self.computer_job.is_none() && self.job.is_none() && !self.patch.running() && !self.inline && !self.pilot.in_chat() && self.safety.preview.is_none()
    }

    fn chat_has_content(&self) -> bool {
        self.ask.round.is_some() || !self.ask.history.is_empty() || !self.input.is_empty() || !self.output.is_empty() || !self.safety.attached.is_empty()
    }

    fn switch_chat(&mut self, root: Option<&std::path::Path>, index: Option<usize>) -> Result<(), &'static str> {
        if !self.session_ready() {
            return Err(t("请先结束当前任务"));
        }
        let list = &self.ask.sessions.paused;
        let canonical = root.and_then(|p| p.canonicalize().ok());
        let endpoint = self.profile.endpoint(false);
        let credential = hash_of(self.profile.key.as_bytes());
        if let Some(i) = index {
            let next = list.get(i).ok_or(t("请重新选择对话"))?;
            if next.root.as_deref() != root || next.canonical != canonical || root.is_some() && canonical.is_none() {
                return Err(t("请切回原工程"));
            }
            if next.endpoint != endpoint || next.provider != self.profile.name || next.credential != credential {
                return Err(t("原工程或密钥已变化，请恢复后再引用。"));
            }
        }
        let save = self.chat_has_content();
        let size = self.input.len()
            + self.output.len()
            + self.safety.attached.iter().map(String::len).sum::<usize>()
            + self.ask.history.iter().map(Archived::bytes).sum::<usize>()
            + self
                .ask
                .round
                .as_ref()
                .map_or(0, |r| r.question.len() + r.row_feedback.len() + r.quick_answer.as_ref().map_or(0, |(s, t)| s.len() + t.len()));
        let remaining: usize = list.iter().enumerate().filter(|(i, _)| Some(*i) != index).map(|(_, p)| p.size).sum();
        if save && (index.is_none() && list.len() >= MAX_PAUSED || remaining + size > MAX_BYTES) {
            return Err(t("请先在对话列表删除不再需要的对话"));
        }
        // Validate the destination and capacity before moving a single byte.
        let mut sessions = std::mem::take(&mut self.ask.sessions);
        let destination = index.and_then(|i| sessions.paused.remove(i));
        if save {
            let mut round = self.ask.round.take();
            let (project, location) = if let Some(r) = &mut round {
                r.retry = None;
                r.saved = None;
                r.failed_checks = None;
                if r.computer.take().is_some() || r.desktop_task {
                    r.desktop_task = true;
                    r.reusable = false;
                }
                (self.context.clone(), r.canonical.clone())
            } else {
                (root.map(ToOwned::to_owned), canonical)
            };
            let changed = project.as_deref() != root;
            sessions.paused.push_front(Paused {
                label: std::mem::take(&mut sessions.label),
                history: std::mem::take(&mut self.ask.history),
                round,
                draft: SavedDraft {
                    input: std::mem::take(&mut self.input),
                    attachments: std::mem::take(&mut self.safety.attached),
                    source: self.safety.source,
                    log: self.safety.log,
                },
                local: self.private_draft || changed,
                answer: std::mem::take(&mut self.output),
                root: project,
                canonical: location,
                provider: self.profile.name.clone(),
                endpoint,
                credential,
                size,
            });
        }
        self.reset_question(false);
        self.evidence = Default::default();
        self.last_draft = None;
        self.desktop_grant = None;
        self.pilot = Default::default();
        self.context = root.map(ToOwned::to_owned);
        self.ask.sessions.paused = sessions.paused;
        if let Some(p) = destination {
            self.ask.sessions.label = p.label;
            self.ask.history = p.history;
            self.ask.round = p.round;
            self.output = p.answer;
            self.input = p.draft.input;
            self.safety.attached = p.draft.attachments;
            self.safety.source = p.draft.source;
            self.safety.log = p.draft.log;
            self.private_draft = p.local;
            self.ask.jump_latest = true;
        }
        Ok(())
    }

    pub(super) fn clear_current_label(&mut self) {
        self.ask.sessions.label.clear();
    }
}

impl App {
    // Runs before the composer. A click switching threads cannot also submit a
    // stale command or apply a keyboard event to the incoming draft.
    pub(super) fn conversations(&mut self, ui: &mut egui::Ui, area: Rect, root: Option<&std::path::Path>) -> bool {
        let st = &mut self.studio;
        if !st.session_ready() || area.height() < 132. {
            return false;
        }
        let count = st.ask.sessions.paused.len();
        let active = title(&st.ask.sessions.label, &st.ask.history, st.ask.round.as_ref());
        let mut new = false;
        if !st.ask.sessions.open {
            ui.horizontal(|ui| {
                if ui.small_button(format!("{}  {}  ▾", t("对话"), count + 1)).on_hover_text(t("切换对话")).clicked() {
                    st.ask.sessions.open = true;
                }
                new = ui.add_enabled(st.chat_has_content(), egui::Button::new(format!("＋ {}", t("新对话"))).small()).clicked();
                if ui.available_width() > 76. && st.ask.round.is_some() {
                    ui.add(egui::Label::new(RichText::new(&active).small().color(TEXT2())).truncate());
                }
            });
            if !new {
                return false;
            }
        }
        let mut switch = None;
        if !new {
            let mut panel = region(ui, "chat-list", area);
            let book = &mut st.ask.sessions;
            let mut back = panel.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape));
            panel.horizontal_wrapped(|ui| {
                back |= ui.small_button(t("返回对话")).clicked();
                new = ui.small_button(format!("＋ {}", t("新对话"))).clicked();
            });
            panel.add(egui::TextEdit::singleline(&mut book.filter).hint_text(t("搜索对话内容")).desired_width(f32::INFINITY).char_limit(128));
            if !book.feedback.is_empty() {
                panel.colored_label(WARN(), book.feedback);
            }
            let query = book.filter.trim().to_ascii_lowercase();
            let mut remove = None;
            egui::ScrollArea::vertical().id_salt("saved-chats").show(&mut panel, |ui| {
                ui.add(egui::Label::new(RichText::new(format!("{}  ·  {active}", t("当前"))).color(ACCENT())).truncate());
                ui.weak(t("仅保存在本次运行中，退出后清除"));
                for (i, p) in book.paused.iter_mut().enumerate() {
                    if !p.matches(&query) {
                        continue;
                    }
                    ui.separator();
                    ui.push_id(i, |ui| {
                        if let Some((key, label)) = &mut book.renaming {
                            if *key == i {
                                let done = ui.add(egui::TextEdit::singleline(label).char_limit(64).desired_width(f32::INFINITY)).lost_focus() && ui.input(|input| input.key_pressed(Key::Enter));
                                let mut save = done;
                                let mut cancel = false;
                                ui.horizontal_wrapped(|ui| {
                                    save |= ui.small_button(t("确认")).clicked();
                                    cancel = ui.small_button(t("取消")).clicked();
                                });
                                if save {
                                    p.label = guard::mask(label.trim(), &st.profile.key, &st.safety.extra).0;
                                }
                                if save || cancel {
                                    book.renaming = None;
                                }
                                return;
                            }
                        }
                        let name = p.title();
                        if ui
                            .add_sized([ui.available_width(), 24.], egui::Button::new(RichText::new(&name).strong()).truncate())
                            .on_hover_text(&name)
                            .clicked()
                        {
                            switch = Some(i);
                        }
                        ui.horizontal_wrapped(|ui| {
                            ui.weak(format!("{} {}", p.history.len() + usize::from(p.round.is_some()), t("轮问答")));
                            if !p.draft.input.is_empty() {
                                ui.colored_label(ACCENT(), t("有草稿"));
                            }
                            if book.removing == Some(i) {
                                if ui.small_button(RichText::new(t("确认删除")).color(WARN())).clicked() {
                                    remove = Some(i);
                                }
                                if ui.small_button(t("取消")).clicked() {
                                    book.removing = None;
                                }
                            } else {
                                if ui.small_button(t("重命名")).clicked() {
                                    book.renaming = Some((i, name));
                                    book.removing = None;
                                }
                                if ui.small_button(t("删除")).clicked() {
                                    book.removing = Some(i);
                                    book.renaming = None;
                                }
                            }
                        });
                        if let Some(name) = p.root.as_deref().and_then(|path| path.file_name()) {
                            ui.add(egui::Label::new(RichText::new(name.to_string_lossy()).small().color(TEXT2())).truncate());
                        }
                    });
                }
            });
            if let Some(i) = remove {
                book.paused.remove(i);
                book.removing = None;
                book.feedback = "";
            }
            if back {
                book.open = false;
                book.filter.clear();
                book.renaming = None;
                book.removing = None;
                book.feedback = "";
                st.ask.focus = true;
                return true;
            }
        }
        if new || switch.is_some() {
            if let Err(reason) = st.switch_chat(root, switch) {
                st.ask.sessions.feedback = reason;
                st.ask.sessions.open = true;
            } else {
                self.enforce_draft_policy();
            }
            ui.ctx().request_repaint();
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::studio::tests::fixture;

    #[test]
    fn conversations_keep_drafts_distinct_and_restore_only_that_context() {
        let mut s = Studio::default();
        s.input = "故障 A".into();
        s.accept_turn(String::new());
        s.output = "board A evidence".into();
        s.input = "A 草稿".into();
        s.safety.extra = "private-label".into();
        s.safety.approval = true;
        s.switch_chat(None, None).unwrap();
        assert!(s.previous_exchange(None).is_none() && s.input.is_empty() && s.output.is_empty() && !s.safety.approval);
        assert_eq!(s.safety.extra, "private-label");
        assert!(s.ask.sessions.paused[0].matches("board a"));
        assert_eq!(s.ask.sessions.paused[0].title(), "故障 A");
        s.input = "问题 B".into();
        s.accept_turn(String::new());
        s.output = "answer B".into();
        s.input = "B draft".into();
        s.private_draft = true;
        s.safety.log = true;
        s.safety.attached.push("日志".into());
        s.switch_chat(None, Some(0)).unwrap();
        assert_eq!(s.input, "A 草稿");
        assert_eq!(s.output, "board A evidence");
        assert!(!s.private_draft && !s.safety.log && s.safety.attached.is_empty());
        assert!(!s.previous_exchange(None).unwrap().contains("answer B"));
        s.reset_question(false);
        s.switch_chat(None, Some(0)).unwrap();
        assert_eq!(s.input, "B draft");
        assert!(s.private_draft && s.safety.log && s.safety.attached == ["日志"]);
        assert_eq!(s.output, "answer B");
        assert!(s.ask.sessions.paused.is_empty());
    }

    #[test]
    fn credentials_project_and_busy_state_guard_switches_without_losing_any_text() {
        let mut s = Studio::default();
        let root = tempfile::tempdir().unwrap();
        s.input = "only for old project".into();
        s.switch_chat(Some(root.path()), None).unwrap();
        s.input = "other".into();
        assert!(s.switch_chat(None, Some(0)).is_err());
        s.inline = true;
        assert!(s.switch_chat(Some(root.path()), Some(0)).is_err());
        s.inline = false;
        s.profile.key = "changed".into();
        assert!(s.switch_chat(Some(root.path()), Some(0)).is_err());
        assert_eq!(s.ask.sessions.paused.front().unwrap().draft.input, "only for old project");
        assert_eq!(s.input, "other");
        s.ask.reset_credential_context();
        assert!(s.ask.sessions.paused.is_empty());
    }

    #[test]
    fn desktop_receipts_can_be_read_but_never_replayed() {
        let mut s = Studio::default();
        s.record_pilot(None, "打开记事本输入你好", "成功".into());
        s.desktop_details("已回读");
        s.switch_chat(None, None).unwrap();
        assert!(s.ask.sessions.paused[0].matches("已回读"));
        s.switch_chat(None, Some(0)).unwrap();
        assert_eq!(s.output, "成功");
        assert!(s.pending.is_none() && s.actions.is_empty() && s.desktop_grant.is_none() && !s.pilot.in_chat());
        assert!(s.previous_exchange(None).is_none());
        assert!(s.ask.round.as_ref().unwrap().saved.is_none());
    }

    #[test]
    fn full_list_allows_exchanging_chats_and_never_evicts_a_draft() {
        let mut s = Studio::default();
        for n in 0..MAX_PAUSED {
            s.input = format!("draft-{n}");
            s.switch_chat(None, None).unwrap();
        }
        s.input = "still here".into();
        assert!(s.switch_chat(None, None).is_err());
        assert_eq!(s.input, "still here");
        s.switch_chat(None, Some(MAX_PAUSED - 1)).unwrap();
        assert_eq!(s.input, "draft-0");
        assert_eq!(s.ask.sessions.paused[0].draft.input, "still here");
        assert_eq!(s.ask.sessions.paused.len(), MAX_PAUSED);
    }

    #[test]
    fn session_list_renders_at_phone_and_half_screen_sizes_without_sending() {
        let mut app = fixture();
        let ctx = app.ctx.clone();
        app.studio.record_pilot(None, "识别当前屏幕", "分析结果".into());
        app.studio.switch_chat(None, None).unwrap();
        app.studio.input = "未发送草稿".into();
        app.studio.ask.sessions.open = true;
        for w in [255., 430., 840.] {
            let raw = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(w, 410.))),
                ..Default::default()
            };
            let _ = ctx.run(raw, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| app.workbench_ai(ui));
            });
        }
        assert!(app.studio.ask.sessions.open && app.studio.in_flight.is_none());
        assert_eq!(app.studio.input, "未发送草稿");
    }
}
