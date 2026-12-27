//! In-memory conversation search. Display-only results have no action
//! handlers and neither the query nor a match becomes a draft.
use super::*;

#[derive(Default)]
pub(super) struct Find {
    pub(super) query: String,
    focused: bool,
    selected: usize,
    pub(super) jump: Option<usize>,
}

struct Turn<'a> {
    question: &'a str,
    answer: &'a str,
    origin: &'a str,
    alternate: Option<&'a (String, String)>,
    receipt: &'a str,
}

impl AskState {
    pub(super) fn can_find(&self) -> bool {
        self.round.is_some() || !self.history.is_empty()
    }
}

impl Studio {
    fn search_turns(&self) -> impl Iterator<Item = Turn<'_>> {
        let latest = self.ask.round.as_ref().map(|r| Turn {
            question: &r.question,
            answer: &self.output,
            origin: &r.origin_label,
            alternate: r.quick_answer.as_ref(),
            receipt: &r.row_feedback,
        });
        latest.into_iter().chain(self.ask.history.iter().rev().map(|r| Turn {
            question: &r.question,
            answer: &r.answer,
            origin: &r.origin,
            alternate: r.quick_answer.as_ref(),
            receipt: "",
        }))
    }
}

impl Turn<'_> {
    fn excerpt(&self, q: &str) -> Option<String> {
        let first = self.alternate.map_or("", |(_, a)| a.as_str());
        let alt_name = self.alternate.map_or("", |(name, _)| name.as_str());
        for part in [self.question, self.answer, self.receipt, first, self.origin, alt_name] {
            if part.is_empty() {
                continue;
            }
            // ASCII case folding preserves byte offsets in mixed-language
            // logs. Keep both ends of the highlighted match on UTF-8 boundaries.
            let at = if q.is_empty() {
                0
            } else if let Some(i) = part.find(q) {
                i
            } else if q.bytes().any(|v| v.is_ascii_alphabetic()) {
                let Some(i) = part.to_ascii_lowercase().find(q) else {
                    continue;
                };
                i
            } else {
                continue;
            };
            // Keep Markdown table separators and unrelated log lines out
            // of a result. Leave the exact match untouched, even for symbols.
            let part = if q.is_empty() { part.trim_start() } else { part };
            let before = &part[..at];
            let after = &part[at + q.len()..];
            let left = before.rsplit(['\n', '\r']).next().unwrap_or("");
            let right = after.split(['\n', '\r']).next().unwrap_or("");
            let start = left.floor_char_boundary(left.len().saturating_sub(18));
            let end = right.floor_char_boundary(right.len().min(110));
            let mut result = String::new();
            if start > 0 {
                result.push('…');
            }
            result.push_str(left[start..].trim_start_matches([' ', '\t', '|']));
            result.push_str(&part[at..at + q.len()]);
            result.push_str(right[..end].trim_end_matches([' ', '\t', '|']));
            if end < right.len() {
                result.push('…');
            }
            result = result.replace('\t', " ");
            if q.is_empty() && result.trim().is_empty() {
                continue;
            }
            return Some(result);
        }
        None
    }
    fn show(&self, ui: &mut egui::Ui) {
        chat_message(ui, true, self.question);
        if let Some((origin, text)) = self.alternate {
            message(ui, false, text, text, false, Some(origin));
        }
        if !self.answer.is_empty() {
            message(ui, false, self.answer, self.answer, false, Some(self.origin));
        }
        if !self.receipt.is_empty() {
            markdown::render(ui, self.receipt);
        }
    }
}

fn hit_title(ui: &egui::Ui, text: &str, query: &str) -> egui::WidgetText {
    if query.is_empty() {
        return RichText::new(text).color(TEXT()).into();
    }
    let mut title = egui::text::LayoutJob::default();
    let fmt = egui::TextFormat {
        font_id: egui::TextStyle::Body.resolve(ui.style()),
        color: TEXT(),
        ..Default::default()
    };
    let highlight = egui::TextFormat {
        background: ACCENT().gamma_multiply(0.22),
        color: ink(ACCENT()),
        ..fmt.clone()
    };
    let mut start = 0;
    for (i, _) in text.to_ascii_lowercase().match_indices(query) {
        let end = i + query.len();
        title.append(&text[start..i], 0., fmt.clone());
        title.append(&text[i..end], 0., highlight.clone());
        start = end;
    }
    title.append(&text[start..], 0., fmt);
    title.into()
}

impl Find {
    pub(super) fn ui(&mut self, ui: &mut egui::Ui, st: &Studio) -> bool {
        let mut close = false;
        let mut nav = None;
        ui.horizontal(|ui| {
            let width = (ui.available_width() - density().icon_size().x - ui.spacing().item_spacing.x - 8.).max(24.);
            let id = ui.id().with("find-input");
            if !self.focused {
                ui.memory_mut(|m| m.request_focus(id));
                self.focused = true;
            }
            if ui.memory(|m| m.has_focus(id)) {
                nav = ui.input_mut(|i| {
                    if i.events.iter().any(|e| matches!(e, egui::Event::Ime(_))) {
                        return None;
                    }
                    [Key::ArrowUp, Key::ArrowDown, Key::Enter].into_iter().find(|k| i.consume_key(Modifiers::NONE, *k))
                });
            }
            if ui
                .add(egui::TextEdit::singleline(&mut self.query).id(id).char_limit(96).desired_width(width).hint_text(t("查找本次对话")))
                .changed()
            {
                self.selected = 0;
                nav = None;
            }
            // The first frame cannot install egui's text focus filter yet.
            // A navigation key on that frame can schedule focus movement
            // *after* the editor. Reclaim it on the following frame only.
            if matches!(nav, Some(Key::ArrowUp | Key::ArrowDown)) || ui.is_sizing_pass() {
                self.focused = false;
                ui.ctx().request_repaint();
            }
            close = icon_button(ui, Icon::Close, t("返回对话"), false).clicked() || ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape));
        });
        let q = self.query.trim().to_ascii_lowercase();
        let hits = st.search_turns().enumerate().filter_map(|(n, turn)| turn.excerpt(&q).map(|text| (n, turn, text))).collect::<Vec<_>>();
        let total = st.ask.history.len() + usize::from(st.ask.round.is_some());
        self.selected = self.selected.min(hits.len().saturating_sub(1));
        let seek = matches!(nav, Some(Key::ArrowUp | Key::ArrowDown));
        if !hits.is_empty() {
            match nav {
                Some(Key::ArrowDown) => self.selected = (self.selected + 1) % hits.len(),
                Some(Key::ArrowUp) => self.selected = (self.selected + hits.len() - 1) % hits.len(),
                _ => {}
            }
        }
        ui.horizontal_wrapped(|ui| {
            let shown = if hits.is_empty() { 0 } else { self.selected + 1 };
            ui.small(format!("{} · {shown}/{}", t("仅搜索本机对话记录"), hits.len()));
            if let Some((n, _, _)) = hits.get(self.selected) {
                if ui.small_button(t("回到原文")).on_hover_text(t("用上下方向键选择，按 Enter 回到该轮对话。")).clicked() || nav == Some(Key::Enter) {
                    self.jump = Some(total - 1 - *n);
                    close = true;
                }
            }
        });
        egui::ScrollArea::vertical().id_salt(("find-results", &q)).auto_shrink([false, false]).show(ui, |ui| {
            if hits.is_empty() {
                ui.weak(t("没有匹配的内容"));
            }
            for (hit, (i, turn, text)) in hits.into_iter().enumerate() {
                let title = hit_title(ui, &text, &q);
                let width = (ui.available_width() - ui.spacing().indent - 12.).max(12.);
                let response = egui::CollapsingHeader::new(title.into_galley(ui, Some(egui::TextWrapMode::Truncate), width, egui::TextStyle::Body))
                    .id_salt(("find-turn", i, &q))
                    .show(ui, |ui| turn.show(ui))
                    .header_response;
                if response.clicked() {
                    self.selected = hit;
                }
                if self.selected == hit {
                    let rect = response.rect;
                    ui.painter().rect_stroke(rect, 4., egui::Stroke::new(1.0_f32, ACCENT()), egui::StrokeKind::Inside);
                    if seek {
                        response.scroll_to_me(Some(Align::Center));
                    }
                }
                ui.separator();
            }
        });
        close
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn excerpts_stay_on_the_matching_line_and_preserve_symbols() {
        let turn = Turn {
            question: "\n 串口 ℹ️",
            answer: "|---|---|\r\n| 1 · `src/Retry.rs` | 140 B |\n| 2 · `src/lib.rs` | 12 B |",
            origin: "",
            alternate: None,
            receipt: "",
        };
        assert_eq!(turn.excerpt("").unwrap(), "串口 ℹ️");
        assert_eq!(turn.excerpt("retry").unwrap(), "1 · `src/Retry.rs` | 140 B");
        assert!(turn.excerpt("|---|").unwrap().contains("|---|"));
    }
    #[test]
    fn keyboard_jump_accounts_for_nonmatching_messages_and_keeps_drafts() {
        let ctx = egui::Context::default();
        let mut st = Studio::default();
        for q in ["match older", "unrelated", "match latest"] {
            st.input = q.into();
            st.accept_turn(String::new());
        }
        st.input = "draft, not sent".into();
        let mut find = Find {
            query: "match".into(),
            ..Default::default()
        };
        let frame = |find: &mut Find, key: Option<Key>| {
            let mut input = egui::RawInput::default();
            if let Some(key) = key {
                input.events.push(egui::Event::Key {
                    key,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: Modifiers::NONE,
                });
            }
            let mut closed = false;
            let _ = ctx.run(input, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    closed = find.ui(ui, &st);
                });
            });
            closed
        };
        assert!(!frame(&mut find, None));
        assert!(!frame(&mut find, Some(Key::ArrowDown)));
        assert_eq!(find.selected, 1);
        assert!(!frame(&mut find, Some(Key::ArrowDown)));
        assert_eq!(find.selected, 0);
        assert!(!frame(&mut find, Some(Key::ArrowUp)));
        assert!(frame(&mut find, Some(Key::Enter)));
        assert_eq!(find.jump, Some(0));
        assert_eq!(st.input, "draft, not sent");
        assert!(st.in_flight.is_none());
    }

    #[test]
    fn search_is_private_and_matches_mixed_text_receipts_and_both_answers() {
        let mut st = Studio::default();
        st.input = "当前串口状态".into();
        st.accept_turn(String::new());
        st.output = format!("{}RX 321", "串".repeat(130));
        st.accept_turn(st.output.clone());
        st.output = "main response".into();
        let r = st.ask.round.as_mut().unwrap();
        r.quick_answer = Some(("fast".into(), "8N1 sample".into()));
        r.row_feedback = "SHA-256".into();
        st.input = "unsent draft".into();
        for text in ["rx 321", "当前串口", "main response", "8n1", "sha-256", "fast"] {
            assert_eq!(st.search_turns().filter(|t| t.excerpt(text).is_some()).count(), 1, "{text}");
        }
        assert!(st.search_turns().all(|t| t.excerpt("unsent draft").is_none()));
        let mut find = Find {
            query: "RX 321".into(),
            ..Default::default()
        };
        for w in [236., 368., 768.] {
            let out = egui::Context::default().run(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, vec2(w, 320.))),
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        let frame = ui.max_rect();
                        assert!(!find.ui(ui, &st));
                        assert!(ui.min_rect().right() <= frame.right() + 2.);
                    });
                },
            );
            assert!(out.platform_output.commands.is_empty());
        }
        assert!(st.in_flight.is_none() && st.safety.preview.is_none() && st.input == "unsent draft");
        st.ask.find = Some(find);
        st.ask.reset_credential_context();
        assert!(st.ask.find.is_none() && st.search_turns().next().is_none());
    }
}
