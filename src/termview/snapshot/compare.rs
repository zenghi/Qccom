//! One shared, non-persistent A per egui context. Only visible snapshots
//! allocate comparison state. Alignment never runs on the terminal input path.

use super::{diff, Snapshot, TermOut, MAX_MIB};
use crate::app::{icon_button, Icon};
use crate::i18n::{t, tf};
use crate::theme::*;
use eframe::egui::{self, pos2, vec2, Align2, FontId, Rect, RichText, Sense};
use std::fmt::Write;
use std::sync::{mpsc, Arc, Weak};

pub(super) struct Baseline {
    rows: Arc<Vec<String>>,
    title: String,
    truncated: bool,
}

fn key() -> egui::Id {
    egui::Id::new("terminal-snapshot-baseline")
}

pub(super) fn baseline(ctx: &egui::Context) -> Option<Arc<Baseline>> {
    ctx.data(|data| data.get_temp(key()))
}

fn clear(ctx: &egui::Context) {
    ctx.data_mut(|data| data.remove::<Arc<Baseline>>(key()));
    ctx.request_repaint();
}

fn clear_button(ui: &mut egui::Ui, narrow: bool) -> bool {
    let label = t("清除 A");
    let clicked = if narrow {
        ui.small_button("× A").on_hover_text(label).clicked()
    } else {
        ui.small_button(label).clicked()
    };
    if clicked {
        clear(ui.ctx());
    }
    clicked
}

impl Snapshot {
    fn caption(&self) -> String {
        let name = if self.source.is_empty() { t("终端") } else { self.source.as_str() };
        format!("{}  ·  {}", name, self.captured_at)
    }

    fn set_base(&self, ctx: &egui::Context) {
        let base = Arc::new(Baseline {
            rows: self.rows.clone(),
            title: self.caption(),
            truncated: self.truncated,
        });
        ctx.data_mut(|data| data.insert_temp(key(), base));
        ctx.request_repaint();
    }

    pub(super) fn baseline_controls(&mut self, ui: &mut egui::Ui, base: Option<&Arc<Baseline>>, width: f32, out: &mut TermOut) {
        let small = width < 390.;
        let is_base = base.is_some_and(|a| Arc::ptr_eq(&a.rows, &self.rows));
        let label = match (base.is_some(), is_base, small) {
            (false, _, true) => "+ A",
            (false, _, false) => t("设为 A"),
            (_, true, true) => "A ✓",
            (_, true, false) => t("已固定 A"),
            (_, false, true) => "A / B",
            (_, false, false) => t("对比 A/B"),
        };
        let tip = match base {
            None => t("将完整快照设为基准 A，仅保存在内存中，不受筛选影响").to_owned(),
            Some(a) => format!("A   {}\n{}", a.title, t("在另一份快照中对比 A/B，支持跨终端和跨会话")),
        };
        let button = egui::Button::new(RichText::new(label).strong().size(12.).color(ACCENT()))
            .min_size(vec2(if small { 40. } else { 68. }, 24.))
            .fill(ACCENT().gamma_multiply(0.10))
            .stroke(st(1., ACCENT().gamma_multiply(0.30)));
        let response = ui.add(button).on_hover_text(tip);
        if response.clicked() {
            match base {
                None => {
                    self.set_base(ui.ctx());
                    out.toast = Some(t("已固定 A，打开另一份快照即可对比"));
                }
                Some(a) if !is_base => {
                    self.comparison = Some(Comparison::start(ui.ctx(), a, &self.rows, false));
                    ui.ctx().request_repaint();
                }
                Some(_) => out.toast = Some(t("已固定 A，打开另一份快照即可对比")),
            }
        }
        if base.is_some() {
            clear_button(ui, small);
        }
    }
}

struct Aligned {
    rows: Vec<diff::Row>,
    changes: Vec<usize>,
    added: usize,
    removed: usize,
    edited: usize,
}

impl Aligned {
    fn new(a: &[String], b: &[String], ignore_time: bool) -> Self {
        let rows = diff::align(a, b, ignore_time);
        let mut changes = Vec::new();
        let (mut added, mut removed, mut edited) = (0, 0, 0);
        for (index, row) in rows.iter().enumerate() {
            match (row.a, row.b) {
                (None, Some(_)) => added += 1,
                (Some(_), None) => removed += 1,
                (Some(_), Some(_)) if row.changed => edited += 1,
                _ => continue,
            }
            changes.push(index);
        }
        Self {
            rows,
            changes,
            added,
            removed,
            edited,
        }
    }

    fn copy_text(&self, a: &[String], b: &[String]) -> String {
        let mut text = String::new();
        for &idx in &self.changes {
            let row = self.rows[idx];
            if let Some(i) = row.a {
                let _ = writeln!(text, "- A:{}  {}", i + 1, a[i]);
            }
            if let Some(i) = row.b {
                let _ = writeln!(text, "+ B:{}  {}", i + 1, b[i]);
            }
        }
        text
    }
}

/// Emphasise edits only on visible lines. Keep a changed number or identifier
/// together (27 -> 7), and keep ignored timestamps visible but unhighlighted.
fn edit_span(text: &str, other: &str, ignore_time: bool) -> std::ops::Range<usize> {
    let line = diff::key(text, ignore_time);
    let peer = diff::key(other, ignore_time);
    let common = |(a, b): &(char, char)| a == b;
    let prefix: usize = line.chars().zip(peer.chars()).take_while(common).map(|(a, _)| a.len_utf8()).sum();
    let suffix: usize = line[prefix..].chars().rev().zip(peer[prefix..].chars().rev()).take_while(common).map(|(a, _)| a.len_utf8()).sum();
    let word = |ch: char| ch.is_ascii_alphanumeric() || ch == '_';
    let start = if line[prefix..].starts_with(word) && peer[prefix..].starts_with(word) {
        line[..prefix].trim_end_matches(word).len()
    } else {
        prefix
    };
    let end = line.len() - suffix;
    let end = if line[..end].ends_with(word) || peer[..peer.len() - suffix].ends_with(word) {
        line.len() - line[end..].trim_start_matches(word).len()
    } else {
        end
    };
    let offset = text.len() - line.len();
    start + offset..end + offset
}

fn edited_line(text: &str, peer: &str, ignore_time: bool, font: &FontId, right: bool) -> egui::text::LayoutJob {
    let range = edit_span(text, peer, ignore_time);
    let mut job = egui::text::LayoutJob::default();
    let plain = egui::TextFormat::simple(font.clone(), LOG_TEXT());
    let c = if right { OK() } else { ERR() };
    let mark = egui::TextFormat {
        background: c.gamma_multiply(0.22),
        underline: st(1., c),
        ..plain.clone()
    };
    job.append(&text[..range.start], 0., plain.clone());
    job.append(&text[range.clone()], 0., mark);
    job.append(&text[range.end..], 0., plain);
    job
}

enum Alignment {
    Busy(mpsc::Receiver<Aligned>),
    Ready(Aligned),
    Failed,
}

pub(super) struct Comparison {
    base: Weak<Baseline>,
    alignment: Alignment,
    ignore_time: bool,
    changes_only: bool,
    current: usize,
    jump: bool,
    longest: f32,
}

impl Comparison {
    fn start(ctx: &egui::Context, base: &Arc<Baseline>, rows: &Arc<Vec<String>>, ignore_time: bool) -> Self {
        let a = base.rows.clone();
        let b = rows.clone();
        let ctx = ctx.clone();
        let (tx, rx) = mpsc::channel();
        let worker = std::thread::Builder::new().name("terminal-diff".into()).spawn(move || {
            let _ = tx.send(Aligned::new(&a, &b, ignore_time));
            ctx.request_repaint();
        });
        Self {
            base: Arc::downgrade(base),
            alignment: if worker.is_ok() { Alignment::Busy(rx) } else { Alignment::Failed },
            ignore_time,
            changes_only: false,
            current: 0,
            jump: true,
            longest: 0.,
        }
    }

    pub(super) fn matches(&self, base: &Arc<Baseline>) -> bool {
        self.base.ptr_eq(&Arc::downgrade(base))
    }

    fn poll(&mut self) {
        if let Alignment::Busy(rx) = &self.alignment {
            self.alignment = match rx.try_recv() {
                Ok(rows) => Alignment::Ready(rows),
                Err(mpsc::TryRecvError::Disconnected) => Alignment::Failed,
                Err(mpsc::TryRecvError::Empty) => return,
            };
        }
    }

    fn navigate(&mut self, forward: bool) {
        let Alignment::Ready(data) = &self.alignment else { return };
        let n = data.changes.len();
        if n == 0 {
            return;
        }
        self.current = if forward { (self.current + 1) % n } else { (self.current + n - 1) % n };
        self.jump = true;
    }

    pub(super) fn show(&mut self, ui: &mut egui::Ui, base: &Arc<Baseline>, b: &Snapshot, zoom: f32, out: &mut TermOut) -> bool {
        self.poll();
        let width = ui.available_width();
        let compact = width < 506.;
        let stacked = width < 560.;
        let mut showing = true;
        let mut ignore = self.ignore_time;
        let busy = matches!(self.alignment, Alignment::Busy(_));
        let total = match &self.alignment {
            Alignment::Ready(data) => data.changes.len(),
            _ => 0,
        };
        ui.horizontal_wrapped(|ui| {
            showing &= !icon_button(ui, Icon::Back, t("关闭对比"), false).clicked();
            if compact {
                ui.menu_button(t("筛选"), |ui| {
                    if ui.checkbox(&mut self.changes_only, t("只看不同")).changed() {
                        self.jump = true;
                    }
                    ui.add_enabled(!busy, egui::Checkbox::new(&mut ignore, t("忽略行首时间")));
                });
            } else {
                if ui.selectable_label(self.changes_only, t("只看不同")).clicked() {
                    self.changes_only = !self.changes_only;
                    self.jump = true;
                }
                if ui.add_enabled(!busy, egui::SelectableLabel::new(ignore, t("忽略行首时间"))).clicked() {
                    ignore = !ignore;
                }
            }
            ui.add_enabled_ui(total > 0, |ui| {
                if icon_button(ui, Icon::Maximize, t("上一处不同"), false).clicked() {
                    self.navigate(false);
                }
                if width > 302. {
                    ui.label(
                        RichText::new(format!("{}/{}", if total == 0 { 0 } else { self.current + 1 }, total))
                            .font(FontId::monospace(11.5))
                            .color(TEXT2()),
                    );
                }
                if icon_button(ui, Icon::Restore, t("下一处不同"), false).clicked() {
                    self.navigate(true);
                }
                if icon_button(ui, Icon::Copy, t("复制差异"), false).clicked() {
                    if let Alignment::Ready(data) = &self.alignment {
                        ui.ctx().copy_text(data.copy_text(&base.rows, &b.rows));
                        out.toast = Some(t("已复制到剪贴板"));
                    }
                }
            });
            if width >= 690. {
                if let Alignment::Ready(data) = &self.alignment {
                    for (sign, n, col) in [("+", data.added, OK()), ("−", data.removed, ERR()), ("~", data.edited, WARN())] {
                        ui.label(RichText::new(format!(" {sign}{n} ")).font(FontId::monospace(11.5)).color(col));
                    }
                }
            }
            showing &= !clear_button(ui, compact);
        });
        if !showing {
            ui.ctx().request_repaint();
            return false;
        }
        if ignore != self.ignore_time {
            let only = self.changes_only;
            *self = Self::start(ui.ctx(), base, &b.rows, ignore);
            self.changes_only = only;
        }
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 21.), Sense::hover());
        let caption = b.caption();
        for (side, name, color, x) in [("A", base.title.as_str(), VIOLET(), r.left()), ("B", caption.as_str(), ACCENT(), r.center().x)] {
            let half = Rect::from_min_size(pos2(x, r.top()), vec2(r.width() * 0.5, 21.));
            ui.painter().rect_filled(half, 3., color.gamma_multiply(0.09));
            let text = format!("{side}   {name}");
            let galley = crate::termview::session_label(ui, text.clone(), FontId::proportional(11.5), TEXT2(), half.width() - 13.);
            ui.painter().galley(pos2(x + 6., half.center().y - galley.size().y * 0.5), galley, TEXT2());
            ui.interact(half, ui.id().with(side), Sense::hover()).on_hover_text(text);
        }
        if base.truncated || b.truncated {
            ui.colored_label(WARN(), tf("仅保留最近 {} MiB 的完整行", &[&MAX_MIB]));
        }
        match &self.alignment {
            Alignment::Busy(_) => {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(t("正在对比…"));
                });
            }
            Alignment::Failed => {
                ui.colored_label(ERR(), t("对比失败"));
            }
            Alignment::Ready(data) => {
                if data.changes.is_empty() {
                    ui.colored_label(OK(), t("按当前设置未发现差异"));
                }
                self.display_rows(ui, &base.rows, &b.rows, stacked, zoom, out);
            }
        }
        true
    }

    fn display_rows(&mut self, ui: &mut egui::Ui, a: &[String], b: &[String], stacked: bool, zoom: f32, out: &mut TermOut) {
        let Alignment::Ready(data) = &self.alignment else {
            return;
        };
        let changes = &data.changes;
        let count = if self.changes_only { changes.len() } else { data.rows.len() };
        if count == 0 {
            return;
        }
        let mut font = egui::TextStyle::Monospace.resolve(ui.style());
        font.size = (font.size * zoom).max(7.);
        let line = (ui.fonts(|f| f.row_height(&font)) + 4.).ceil();
        let height = if stacked { line * 2. + 1. } else { line };
        let viewport = ui.available_rect_before_wrap();
        let selected = changes.get(self.current).copied();
        let mut scroll = egui::ScrollArea::both().id_salt("snapshot-comparison").auto_shrink([false, false]);
        if std::mem::take(&mut self.jump) {
            let index = if self.changes_only { self.current } else { selected.unwrap_or(0) };
            scroll = scroll.scroll_offset(vec2(0., ((index as f32 + 0.5) * height - viewport.height() * 0.5).max(0.)));
        }
        ui.spacing_mut().item_spacing.y = 0.;
        scroll.show_rows(ui, height, count, |ui, range| {
            let width = viewport.width();
            let col_width = if stacked { width } else { width * 0.5 };
            let gutter = if stacked { 72. } else { 57. };
            let offset = (viewport.left() - ui.max_rect().left()).max(0.);
            for index in range {
                let i = if self.changes_only { changes[index] } else { index };
                let row = data.rows[i];
                let (allocation, _) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
                let top = allocation.top();
                let active = selected == Some(i);
                for (right, number, source) in [(false, row.a, a), (true, row.b, b)] {
                    let left = viewport.left() + if right && !stacked { col_width } else { 0. };
                    let y = top + if right && stacked { line } else { 0. };
                    let rect = Rect::from_min_size(pos2(left, y), vec2(col_width, line));
                    let p = ui.painter_at(rect);
                    let Some(n) = number else {
                        p.rect_filled(rect, 0., tint(6));
                        continue;
                    };
                    let side = if right { "B" } else { "A" };
                    let (mark, color) = match (row.a, row.b) {
                        (None, _) => ("+", OK()),
                        (_, None) => ("−", ERR()),
                        _ if row.changed => ("~", WARN()),
                        _ => (" ", TEXT3()),
                    };
                    if mark != " " {
                        p.rect_filled(rect, 0., color.gamma_multiply(if active { 0.18 } else { 0.085 }));
                    }
                    if active {
                        p.vline(left + 1., rect.y_range(), st(2., color));
                    }
                    let label = if stacked { format!("{side} {} {mark}", n + 1) } else { format!("{} {mark}", n + 1) };
                    p.text(pos2(left + gutter - 7., rect.center().y), Align2::RIGHT_CENTER, label, FontId::monospace(11.), color);
                    let text = &source[n];
                    let peer = if right { row.a.map(|j| &a[j]) } else { row.b.map(|j| &b[j]) };
                    let galley = if let Some(other) = peer.filter(|_| row.changed) {
                        p.layout_job(edited_line(text, other, self.ignore_time, &font, right))
                    } else {
                        p.layout_no_wrap(text.clone(), font.clone(), LOG_TEXT())
                    };
                    self.longest = self.longest.max(galley.size().x);
                    let clip = Rect::from_min_max(pos2(left + gutter, y), rect.max);
                    p.with_clip_rect(clip).galley(pos2(left + gutter - offset, rect.center().y - galley.size().y * 0.5), galley, LOG_TEXT());
                    let hit = ui.interact(rect, ui.id().with((i, right)), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
                    if hit.hovered() {
                        p.rect_filled(rect, 0., tint(10));
                    }
                    if hit.on_hover_text(t("复制此行")).clicked() {
                        ui.ctx().copy_text(text.clone());
                        out.toast = Some(t("已复制"));
                        if let Ok(k) = changes.binary_search(&i) {
                            self.current = k;
                        }
                    }
                }
            }
            // Both panes follow one horizontal offset, keeping the two gutters fixed.
            ui.set_min_width(width + (self.longest + gutter + 12. - col_width).max(0.));
        });
        if !stacked {
            ui.painter().vline(viewport.center().x, viewport.y_range(), st(1., LINE()));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::termview::TermView;
    use egui::{Event, Key, Modifiers};
    use std::time::Duration;

    #[test]
    fn edits_highlight_whole_values_after_timestamps_without_splitting_unicode() {
        let a = "[10:20:01.001] 信号 +CSQ: 27,99";
        let b = "10:21:01 信号 +CSQ: 7,99";
        assert_eq!(&a[edit_span(a, b, true)], "27");
        assert_eq!(&b[edit_span(b, a, true)], "7");
        let c = "温度 低";
        assert_eq!(&c[edit_span(c, "温度 高", false)], "低");
        assert_eq!(edit_span("", "数据", true), 0..0);
        assert_eq!(&"PASS"[edit_span("PASS", "FAIL", false)], "PASS");
    }

    fn terminal(source: &str, text: &str) -> TermView {
        let mut tv = TermView::new(source, 40, 5);
        tv.feed(text.as_bytes());
        tv.pin_snapshot();
        tv.set_snapshot_source(source);
        tv
    }

    fn compare(ctx: &egui::Context, a: &Arc<Baseline>, b: &Snapshot) -> Comparison {
        let mut state = Comparison::start(ctx, a, &b.rows, false);
        let Alignment::Busy(rx) = &state.alignment else { panic!("worker not started") };
        let ready = rx.recv_timeout(Duration::from_secs(5)).unwrap();
        state.alignment = Alignment::Ready(ready);
        state
    }

    #[test]
    fn one_in_memory_baseline_per_context_uses_full_snapshot_and_survives_closing_source() {
        let ctx = egui::Context::default();
        let mut first = terminal("COM3", "ok\r\nError");
        first.set_snapshot_source("renamed");
        let snap = first.snapshot.as_mut().unwrap();
        snap.filter = "err".into();
        snap.refilter();
        assert_eq!(snap.visible_text(), "Error");
        snap.set_base(&ctx);
        assert!(Arc::ptr_eq(&baseline(&ctx).unwrap().rows, &snap.rows));
        assert!(baseline(&egui::Context::default()).is_none());
        drop(first);
        let a = baseline(&ctx).unwrap();
        assert!(a.title.starts_with("COM3"));
        assert_eq!(a.rows.as_slice(), ["ok", "Error"]);
        let second = terminal("SSH", "ok\r\nWarning");
        let b = second.snapshot.as_ref().unwrap();
        let state = compare(&ctx, &a, b);
        assert!(state.matches(&a));
        drop(a);
        b.set_base(&ctx);
        assert!(!state.matches(&baseline(&ctx).unwrap()));
        assert!(state.base.upgrade().is_none());
        clear(&ctx);
        assert!(baseline(&ctx).is_none());
    }

    #[test]
    fn copied_diff_uses_original_line_numbers_and_text_even_when_ignoring_times() {
        let a = ["12:34:05 idle", "12:34:06 旧值", "tail"].map(String::from);
        let b = ["12:35:05 idle", "12:35:06 新值", "tail"].map(String::from);
        let aligned = Aligned::new(&a, &b, true);
        assert_eq!((aligned.added, aligned.removed, aligned.edited), (0, 0, 1));
        assert_eq!(aligned.copy_text(&a, &b), "- A:2  12:34:06 旧值\n+ B:2  12:35:06 新值\n");
        assert_eq!(Aligned::new(&[], &b, false).added, 3);
        assert_eq!(Aligned::new(&a, &[], false).removed, 3);
        assert!(Aligned::new(&a, &a, false).copy_text(&a, &a).is_empty());
    }

    #[test]
    fn comparison_wraps_navigation_and_never_forwards_keyboard_or_paste_to_live_device() {
        let ctx = egui::Context::default();
        crate::theme::load_fonts(&ctx);
        terminal("shell", "a\r\ncommon\r\nb").snapshot.unwrap().set_base(&ctx);
        let a = baseline(&ctx).unwrap();
        let mut tv = terminal("COM3", "new\r\ncommon\r\nchanged");
        let b = tv.snapshot.as_mut().unwrap();
        let mut state = compare(&ctx, &a, b);
        state.navigate(false);
        assert_eq!(state.current, 1);
        state.navigate(true);
        assert_eq!(state.current, 0);
        b.comparison = Some(state);
        tv.feed(b"\r\nnext>");
        for width in [220.0, 880.0] {
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(pos2(0., 0.), vec2(width, 240.))),
                events: vec![
                    Event::Text("AT".into()),
                    Event::Paste("reset".into()),
                    Event::Key {
                        key: Key::Enter,
                        physical_key: None,
                        pressed: true,
                        repeat: false,
                        modifiers: Modifiers::NONE,
                    },
                ],
                ..Default::default()
            };
            let _ = ctx.run(input, |ctx| {
                egui::CentralPanel::default().frame(egui::Frame::NONE).show(ctx, |ui| {
                    let out = tv.show(ui, &|s| s.as_bytes().to_vec(), None, false, None);
                    assert!(out.input.is_empty());
                    assert!(out.enter_line.is_none());
                    assert!(!out.focused);
                });
            });
        }
        assert_eq!(tv.cursor_line(), "next>");
        assert_eq!(tv.snapshot.as_ref().unwrap().visible_text(), "new\ncommon\nchanged");
    }
}
