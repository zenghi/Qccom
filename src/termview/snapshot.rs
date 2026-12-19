//! Immutable view of rendered terminal text. Never owns the PTY or the live VT screen.
mod compare;
mod diff;

use super::{egui, t, tf, TermOut, TermView};
use crate::app::{draw_icon, icon_button, Icon};
use crate::theme::*;
use egui::{pos2, vec2, Align, FontId, Layout, Rect, RichText, Sense};
use std::sync::Arc;

const MAX_MIB: usize = 4;
const MAX_BYTES: usize = MAX_MIB * 1024 * 1024;

pub(super) struct Snapshot {
    rows: Arc<Vec<String>>,
    source: String,
    comparison: Option<compare::Comparison>,
    visible: Vec<usize>,
    filter: String,
    truncated: bool,
    selected: bool,
    focus: bool,
    close: bool,
    captured_at: String,
}

impl Snapshot {
    fn capture(tv: &TermView, limit: usize) -> Self {
        let screen = &tv.term.s;
        let selected = tv.sel.is_some();
        let (start, end) = match tv.sel {
            Some((a, b)) => (a.min(b), a.max(b)),
            None => ((0, 0), (screen.scrollback.len() + screen.rows - 1, usize::MAX)),
        };
        // Walk backwards so a single large capture never allocates the entire
        // buffer before applying the cap. Preserve blank lines inside the range.
        let mut rows = Vec::new();
        let mut remaining = limit;
        let mut truncated = false;
        for abs in (start.0..=end.0).rev() {
            let Some(row) = tv.row(abs) else { continue };
            let from = if abs == start.0 { start.1 } else { 0 };
            let to = if abs == end.0 { end.1.saturating_add(1) } else { row.len() };
            let text = crate::term::row_text(row, from, to);
            if !selected && rows.is_empty() && text.is_empty() {
                continue;
            }
            let bytes = text.len() + usize::from(!rows.is_empty());
            if bytes > remaining {
                truncated = true;
                break;
            }
            remaining -= bytes;
            rows.push(text);
        }
        rows.reverse();
        Self {
            visible: (0..rows.len()).collect(),
            rows: Arc::new(rows),
            source: String::new(),
            comparison: None,
            selected,
            truncated,
            filter: String::new(),
            focus: true,
            close: false,
            captured_at: chrono::Local::now().format("%H:%M:%S").to_string(),
        }
    }

    fn refilter(&mut self) {
        let key = self.filter.to_lowercase();
        self.visible.clear();
        self.visible
            .extend(self.rows.iter().enumerate().filter_map(|(i, row)| (key.is_empty() || row.to_lowercase().contains(&key)).then_some(i)));
    }

    fn visible_text(&self) -> String {
        self.visible.iter().map(|&i| self.rows[i].as_str()).collect::<Vec<_>>().join("\n")
    }

    pub(super) fn show(&mut self, ui: &mut egui::Ui, id: egui::Id, zoom: f32, out: &mut TermOut) -> bool {
        let card = ui.max_rect();
        let p = ui.painter_at(card);
        p.rect(card, R_CARD, BG0(), st(1.0, LINE()), egui::StrokeKind::Inside);
        let mut child = ui.new_child(
            egui::UiBuilder::new()
                .id_salt(id.with("snapshot"))
                .max_rect(card.shrink2(vec2(7.0, 4.0)))
                .layout(Layout::top_down(Align::Min)),
        );
        let ui = &mut child;
        ui.set_clip_rect(ui.clip_rect().intersect(card));
        ui.spacing_mut().item_spacing = vec2(3., 3.);
        let width = ui.available_width();
        let base = compare::baseline(ui.ctx());
        if let Some(mut comparison) = self.comparison.take() {
            if let Some(a) = base.as_ref().filter(|a| comparison.matches(a)) {
                if comparison.show(ui, a, self, zoom, out) {
                    self.comparison = Some(comparison);
                    return self.close;
                }
            }
            self.focus = true;
            ui.ctx().request_repaint();
            return self.close;
        }
        let compact = width < 580.0;
        let stacked = width < 304.0;
        let mut rewind = false;
        ui.horizontal(|ui| {
            let btn = icon_button(ui, Icon::Back, t("返回实时终端"), false);
            self.close |= btn.clicked();
            if !compact {
                ui.label(RichText::new(t("终端文本快照")).font(FontId::new(12., bold())).color(TEXT()));
                if width >= 760.0 {
                    ui.label(RichText::new(&self.captured_at).monospace().small().color(TEXT3()));
                }
            }
            self.baseline_controls(ui, base.as_ref(), width, out);
            if stacked {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| self.export_buttons(ui, out));
            } else {
                self.filter_field(ui, &mut rewind, false);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| self.export_buttons(ui, out));
            }
        });
        if stacked {
            ui.horizontal(|ui| self.filter_field(ui, &mut rewind, true));
        }
        if self.truncated {
            ui.colored_label(WARN(), tf("仅保留最近 {} MiB 的完整行", &[&MAX_MIB]));
        }
        p.hline(card.x_range().shrink(7.), ui.cursor().top() - 1., st(1., LINE()));
        if self.visible.is_empty() {
            let r = ui.available_rect_before_wrap();
            p.text(r.center(), egui::Align2::CENTER_CENTER, t("无结果"), FontId::proportional(12.5), TEXT3());
            return self.close;
        }
        self.rows_ui(ui, zoom, out, rewind);
        self.close
    }

    fn filter_field(&mut self, ui: &mut egui::Ui, rewind: &mut bool, own_row: bool) {
        let available = ui.available_width();
        let count = available > 278.;
        let reserve = if count {
            177.0
        } else if own_row {
            16.0
        } else {
            98.0
        };
        let edit = ui.add(
            egui::TextEdit::singleline(&mut self.filter)
                .hint_text(t("筛选…"))
                .desired_width((available - reserve).clamp(22., 380.))
                .margin(vec2(6., 4.)),
        );
        if self.focus {
            edit.request_focus();
            self.focus = false;
            *rewind = true;
        }
        if edit.changed() {
            self.refilter();
            *rewind = true;
        }
        if edit.has_focus() || edit.lost_focus() {
            if ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)) {
                if self.filter.is_empty() {
                    self.close = true;
                } else {
                    self.filter.clear();
                    self.refilter();
                    edit.request_focus();
                    *rewind = true;
                }
            }
        }
        if count {
            let label = format!("{}/{}", self.visible.len(), self.rows.len());
            ui.label(RichText::new(label).font(FontId::monospace(11.5)).color(if self.visible.is_empty() { WARN() } else { TEXT2() }));
        }
    }

    fn export_buttons(&self, ui: &mut egui::Ui, out: &mut TermOut) {
        let filtered = !self.filter.is_empty();
        ui.add_enabled_ui(!self.visible.is_empty(), |ui| {
            let save = if filtered {
                t("保存筛选结果…")
            } else if self.selected {
                t("保存选区文本…")
            } else {
                t("保存显示文本…")
            };
            if icon_button(ui, Icon::Save, save, false).clicked() {
                out.toast = save_text(&self.visible_text());
            }
            if icon_button(ui, Icon::Copy, if filtered { t("复制筛选结果") } else { t("复制全部") }, false).clicked() {
                ui.ctx().copy_text(self.visible_text());
                out.toast = Some(t("已复制到剪贴板"));
            }
        });
    }

    fn rows_ui(&self, ui: &mut egui::Ui, zoom: f32, out: &mut TermOut, rewind: bool) {
        let mut mono = egui::TextStyle::Monospace.resolve(ui.style());
        mono.size = (mono.size * zoom).max(7.0);
        let line_h = (ui.fonts(|f| f.row_height(&mono)) + 4.).ceil();
        ui.spacing_mut().item_spacing.y = 0.;
        let mut scroll = egui::ScrollArea::both().id_salt("rows").auto_shrink([false, false]);
        if rewind {
            scroll = scroll.scroll_offset(egui::Vec2::ZERO);
        }
        scroll.show_rows(ui, line_h, self.visible.len(), |ui, range| {
            for k in range {
                let i = self.visible[k];
                let line = &self.rows[i];
                let galley = if self.filter.is_empty() {
                    ui.painter().layout_no_wrap(line.clone(), mono.clone(), LOG_TEXT())
                } else {
                    let mut job = egui::text::LayoutJob::default();
                    let plain = egui::TextFormat::simple(mono.clone(), LOG_TEXT());
                    let hit = egui::TextFormat {
                        color: FIND_FG(),
                        background: FIND_BG(),
                        ..plain.clone()
                    };
                    let mut start = 0;
                    // Work in the original UTF-8 byte offsets, including Chinese log tags.
                    for (a, b) in crate::app::find_all_ci(line, &self.filter) {
                        if start < a {
                            job.append(&line[start..a], 0., plain.clone());
                        }
                        job.append(&line[a..b], 0., hit.clone());
                        start = b;
                    }
                    if start < line.len() {
                        job.append(&line[start..], 0., plain);
                    }
                    ui.painter().layout_job(job)
                };
                let w = ui.available_width().max(galley.size().x + 61.0);
                let (r, resp) = ui.allocate_exact_size(vec2(w, line_h), Sense::click());
                let p = ui.painter();
                if resp.hovered() {
                    p.rect_filled(r, 2.0, ACCENT().gamma_multiply(0.09));
                    draw_icon(p, Rect::from_center_size(pos2(r.left() + 9., r.center().y), vec2(12., 12.)), Icon::Copy, ACCENT());
                }
                p.text(pos2(r.left() + 49., r.center().y), egui::Align2::RIGHT_CENTER, (i + 1).to_string(), FontId::monospace(11.), TEXT3());
                p.galley(pos2(r.left() + 57., r.center().y - galley.size().y * 0.5), galley, LOG_TEXT());
                if resp.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(t("复制此行")).clicked() {
                    ui.ctx().copy_text(line.clone());
                    out.toast = Some(t("已复制"));
                }
            }
        });
    }
}

pub(super) fn save_text(text: &str) -> Option<&'static str> {
    let name = chrono::Local::now().format("terminal-%Y%m%d-%H%M%S.txt").to_string();
    let path = crate::diagnostics::file_dialog().set_file_name(&name).save_file()?;
    Some(if std::fs::write(path, text).is_ok() { t("已保存") } else { t("保存失败") })
}

impl TermView {
    /// A label is captured once, even if the connection is renamed later.
    pub(crate) fn set_snapshot_source(&mut self, source: &str) {
        if let Some(snapshot) = self.snapshot.as_mut().filter(|s| s.source.is_empty()) {
            snapshot.source = source.trim().chars().filter(|c| !c.is_control()).take(96).collect();
        }
    }

    pub(crate) fn snapshot_open(&self) -> bool {
        self.snapshot.is_some()
    }

    pub(super) fn pin_snapshot(&mut self) {
        self.snapshot = Some(Box::new(Snapshot::capture(self, MAX_BYTES)));
        self.cancel_preedit();
        self.focus_req = false;
    }

    pub(crate) fn snapshot_button(&mut self, ui: &mut egui::Ui) {
        let active = self.snapshot_open();
        let tip = if active {
            t("返回实时终端")
        } else {
            t("固定选区或当前缓冲区的显示文本，终端继续接收数据")
        };
        if icon_button(ui, Icon::Bookmark, tip, active).clicked() {
            if let Some(snapshot) = &mut self.snapshot {
                snapshot.close = true;
            } else {
                self.pin_snapshot();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn snapshot_is_rendered_text_and_does_not_freeze_live_parser() {
        let mut tv = TermView::new("snapshot", 20, 5);
        tv.feed(b"hi\r\n\x1b[31mError\x1b[0m\r\n\r\nOK");
        tv.pin_snapshot();
        assert_eq!(tv.feed(b"\x1b[6n"), b"\x1b[4;3R");
        tv.feed(b"\r\nnext\r\nprompt>");
        let snapshot = tv.snapshot.as_mut().unwrap();
        assert_eq!(snapshot.visible_text(), "hi\nError\n\nOK");
        snapshot.filter = "err".into();
        snapshot.refilter();
        assert_eq!(snapshot.visible_text(), "Error");
        assert_eq!(tv.cursor_line(), "prompt>");
    }

    #[test]
    fn snapshot_respects_reverse_selection_and_utf8_line_cap() {
        let mut tv = TermView::new("selection", 28, 5);
        tv.feed("abc\r\n中文\r\ndone".as_bytes());
        tv.sel = Some(((2, 1), (0, 1)));
        let full = Snapshot::capture(&tv, MAX_BYTES);
        assert!(full.selected);
        assert_eq!(full.visible_text(), "bc\n中文\ndo");
        let tail = Snapshot::capture(&tv, 9);
        assert!(tail.truncated);
        assert_eq!(tail.visible_text(), "中文\ndo");
    }
}
