//! 可复用的终端视图：串口的终端模式和内置命令行终端共用。
//! 负责画屏幕、回滚、拖选复制、键盘输入转字节；数据从哪来、发到哪去由调用方决定。

mod snapshot;

use std::time::{Duration, Instant};

use eframe::egui::{self, epaint, pos2, vec2, Align2, Color32, CornerRadius, FontId, Rect, Sense, Shape, TextStyle};

use crate::app::{draw_icon, hgrad_line, Icon};
use crate::i18n::{t, tf};
use crate::term::{self, Term};
use crate::theme::*;

#[derive(Default)]
pub struct TermOut {
    /// 要发给对端的字节
    pub input: Vec<u8>,
    pub toast: Option<&'static str>,
    pub focused: bool,
    /// Ctrl+点击的 `文件:行号`
    pub open: Option<(String, usize)>,
    /// 命令行里按了回车：回车前光标所在行的文字（提示符 + 命令）
    pub enter_line: Option<String>,
}

pub struct QuickPaste<'a> {
    pub enabled: &'a mut bool,
    pub accepts_input: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SerialBackspace {
    Bs,
    Del,
}

pub struct TermView {
    pub term: Term,
    /// 往回翻了多少行（0 = 最新）
    pub scroll: usize,
    pub sel: Option<((usize, usize), (usize, usize))>,
    wheel: f32,
    pub blink_at: f64,
    pub focus_req: bool,
    pub serial_backspace: Option<SerialBackspace>,
    id: egui::Id,
    /// 用哪一处的背景图
    pub bg: crate::bgimg::Slot,
    /// 字号倍数（Ctrl+滚轮）
    pub zoom: f32,
    /// 命令行终端（本地 shell / SSH）：Ctrl+F 查找、Ctrl+↑↓ 在命令之间跳、记录命令块
    pub blocks: bool,
    /// 输入法组字状态
    ime: crate::ime::Ime,
    /// 命令块：每次回车时光标所在的行（稳定行号，见 Screen::dropped）
    pub marks: Vec<u64>,
    /// 最近一条命令什么时候发出、最后一次有输出是什么时候（判断长命令跑完）
    cmd_at: Option<Instant>,
    last_out: Option<Instant>,
    /// 最后一次收到输出的时间
    pub fed_at: Option<Instant>,
    find: Option<Find>,
    snapshot: Option<Box<snapshot::Snapshot>>,
}

#[derive(Default)]
struct Find {
    q: String,
    focus: bool,
    /// (稳定行号, 起始列, 占几列)
    hits: Vec<(u64, usize, usize)>,
    cur: usize,
    case_sensitive: bool,
    key: (String, bool, Option<Instant>, usize, usize),
    at: Option<Instant>,
    /// 下一帧要滚到当前命中
    jump: bool,
}

/// Bound painted labels to a single row, leaving room for tab controls.
pub(crate) fn session_label(ui: &egui::Ui, text: String, font: FontId, color: egui::Color32, width: f32) -> std::sync::Arc<egui::Galley> {
    let mut job = egui::text::LayoutJob::simple_singleline(text, font, color);
    job.wrap = egui::text::TextWrapping::truncate_at_width(width.max(1.0));
    ui.fonts(|fonts| fonts.layout_job(job))
}

pub(crate) fn active_after_close(active: usize, closed: usize, remaining: usize) -> usize {
    active.saturating_sub(usize::from(closed < active)).min(remaining.saturating_sub(1))
}

// Recover a low-contrast ANSI foreground on the theme canvas. Leave
// application-specified background/foreground pairs and VT data untouched.
fn terminal_ink(fg: Color32, canvas: Color32) -> Color32 {
    let surface = luminance(canvas);
    if contrast(surface, luminance(fg)) >= 4.5 {
        return fg;
    }
    let towards = if contrast(surface, 0.0) > contrast(surface, 1.0) { Color32::BLACK } else { Color32::WHITE };
    for n in 1..10 {
        let candidate = fg.lerp_to_gamma(towards, n as f32 * 0.1);
        if contrast(surface, luminance(candidate)) >= 4.5 {
            return candidate;
        }
    }
    towards
}

fn paste_text(text: &str) -> String {
    text.replace("\r\n", "\n").replace('\n', "\r")
}

impl TermView {
    pub fn new(id: impl std::hash::Hash, cols: usize, rows: usize) -> Self {
        Self {
            term: Term::new(cols, rows),
            scroll: 0,
            sel: None,
            wheel: 0.0,
            blink_at: 0.0,
            focus_req: false,
            serial_backspace: None,
            id: egui::Id::new(id),
            bg: crate::bgimg::Slot::Serial,
            zoom: 1.0,
            blocks: false,
            ime: Default::default(),
            marks: vec![],
            cmd_at: None,
            last_out: None,
            fed_at: None,
            find: None,
            snapshot: None,
        }
    }

    /// 长命令跑完了（发出后超过 8 秒，且已经 2.5 秒没有新输出）：返回用时，只报一次
    pub fn take_done(&mut self) -> Option<Duration> {
        let (at, last) = (self.cmd_at?, self.last_out?);
        if last > at && last.elapsed() > Duration::from_millis(2500) {
            self.cmd_at = None;
            let d = last - at;
            return (d > Duration::from_secs(8)).then_some(d);
        }
        None
    }

    /// 全部内容（回滚 + 屏幕），保存输出用
    pub fn all_text(&self) -> String {
        let s = &self.term.s;
        let mut lines: Vec<String> = s.scrollback.iter().chain(s.grid.iter()).map(|r| term::row_text(r, 0, r.len())).collect();
        while lines.last().is_some_and(|l| l.trim().is_empty()) {
            lines.pop();
        }
        lines.join("\n")
    }

    /// 光标所在行的稳定行号
    pub fn cursor_row(&self) -> u64 {
        let s = &self.term.s;
        s.dropped + (s.scrollback.len() + s.y) as u64
    }

    /// 光标所在行的文字（去掉行尾空白）
    pub fn cursor_line(&self) -> String {
        let s = &self.term.s;
        s.grid.get(s.y).map(|r| term::row_text(r, 0, r.len()).trim_end().to_string()).unwrap_or_default()
    }

    /// 从某一行（稳定行号）到最后的文字
    pub fn text_since(&self, row: u64) -> String {
        let s = &self.term.s;
        let from = row.saturating_sub(s.dropped) as usize;
        let mut lines: Vec<String> = s.scrollback.iter().chain(s.grid.iter()).skip(from).map(|r| term::row_text(r, 0, r.len())).collect();
        while lines.last().is_some_and(|l| l.trim().is_empty()) {
            lines.pop();
        }
        lines.join("\n")
    }

    fn stable(&self, abs: usize) -> u64 {
        self.term.s.dropped + abs as u64
    }

    /// 某个稳定行号对应的绝对行（已经被挤出回滚区就是 None）
    fn abs_of(&self, row: u64) -> Option<usize> {
        row.checked_sub(self.term.s.dropped).map(|r| r as usize)
    }

    fn scroll_to_abs(&mut self, abs: usize) {
        let sbl = self.term.s.scrollback.len();
        let top = abs.saturating_sub(self.term.s.rows / 2);
        self.scroll = sbl.saturating_sub(top).min(sbl);
    }

    /// Ctrl+↑ / Ctrl+↓：跳到上一条 / 下一条命令
    fn jump_mark(&mut self, up: bool) {
        let sbl = self.term.s.scrollback.len();
        let top = self.stable(sbl - self.scroll.min(sbl));
        let target = if up {
            self.marks.iter().rev().find(|&&m| m < top).copied()
        } else {
            self.marks.iter().find(|&&m| m > top).copied()
        };
        match target.and_then(|m| self.abs_of(m)) {
            Some(abs) => {
                let sbl = self.term.s.scrollback.len();
                self.scroll = sbl.saturating_sub(abs).min(sbl);
            }
            None if !up => self.scroll = 0,
            None => {}
        }
    }

    /// 某条命令块的输出（从这条命令到下一条命令之前）
    fn block_text(&self, mark: u64) -> String {
        let s = &self.term.s;
        let total = s.scrollback.len() + s.rows;
        let Some(a) = self.abs_of(mark) else { return String::new() };
        let next = self.marks.iter().find(|&&m| m > mark).and_then(|&m| self.abs_of(m)).unwrap_or(total);
        let mut out = vec![];
        for abs in a..next.min(total) {
            if let Some(r) = self.row(abs) {
                out.push(term::row_text(r, 0, r.len()));
            }
        }
        while out.last().is_some_and(|l| l.trim().is_empty()) {
            out.pop();
        }
        out.join("\n")
    }

    fn refresh_find(&mut self, ctx: &egui::Context) {
        let Some(f) = self.find.as_mut() else { return };
        let s = &self.term.s;
        let first = f.key.0 != f.q || f.key.1 != f.case_sensitive;
        if !first {
            if f.key.2 == self.fed_at && (f.key.3, f.key.4) == (s.cols, s.rows) {
                return;
            }
            // Coalesce updates during a burst without delaying a new query.
            if let Some(wait) = f.at.and_then(|at| Duration::from_millis(180).checked_sub(at.elapsed())) {
                ctx.request_repaint_after(wait);
                return;
            }
        }
        f.key = (f.q.clone(), f.case_sensitive, self.fed_at, s.cols, s.rows);
        f.at = Some(Instant::now());
        let q: Vec<char> = if f.case_sensitive { f.q.chars().collect() } else { f.q.to_lowercase().chars().collect() };
        let mut hits = vec![];
        if !q.is_empty() {
            let mut text = Vec::with_capacity(s.cols);
            let mut cols = Vec::with_capacity(s.cols);
            for (abs, row) in s.scrollback.iter().chain(s.grid.iter()).enumerate() {
                text.clear();
                cols.clear();
                for (c, cell) in row.iter().enumerate() {
                    if !cell.wide_tail {
                        for ch in cell.chars() {
                            if f.case_sensitive {
                                text.push(ch);
                                cols.push(c);
                            } else {
                                for lower in ch.to_lowercase() {
                                    text.push(lower);
                                    cols.push(c);
                                }
                            }
                        }
                    }
                }
                if text.len() < q.len() {
                    continue;
                }
                let mut i = 0;
                while i + q.len() <= text.len() {
                    if text[i..i + q.len()] == q[..] {
                        let last = cols[i + q.len() - 1];
                        let w = if term::is_wide(row[last].ch) { 2 } else { 1 };
                        hits.push((s.dropped + abs as u64, cols[i], last + w - cols[i]));
                        i += q.len();
                    } else {
                        i += 1;
                    }
                }
            }
        }
        // 新的查找词：从最新（最下面）的命中开始
        if first {
            f.cur = hits.len().saturating_sub(1);
            f.jump = !hits.is_empty();
        } else {
            let current = f.hits.get(f.cur).copied();
            f.cur = current.map_or(0, |needle| hits.partition_point(|&hit| hit < needle)).min(hits.len().saturating_sub(1));
        }
        f.hits = hits;
    }

    pub(crate) fn finding(&self) -> bool {
        self.find.is_some() && !self.snapshot_open()
    }

    pub fn open_find(&mut self) {
        let f = self.find.get_or_insert_with(Find::default);
        f.focus = true;
        if let Some(sel) = self.sel_text().filter(|t| !t.contains('\n') && !t.trim().is_empty()) {
            let f = self.find.as_mut().unwrap();
            f.q = sel;
        }
    }

    pub fn id(&self) -> egui::Id {
        self.id
    }

    /// 喂数据；正在往回翻时保持视图不动。返回终端要回给对端的应答（如光标位置查询）
    pub fn feed(&mut self, d: &[u8]) -> Vec<u8> {
        self.fed_at = Some(Instant::now());
        if self.cmd_at.is_some() {
            self.last_out = Some(Instant::now());
        }
        let before = self.history_position();
        self.term.feed(d);
        self.preserve_history(before);
        std::mem::take(&mut self.term.s.reply)
    }

    // Scroll offsets are relative to the live screen. A full ring can evict
    // rows while its length remains unchanged, even during a window resize.
    fn history_position(&self) -> (u64, u64) {
        (self.term.s.dropped, self.stable(self.term.s.scrollback.len()))
    }

    fn preserve_history(&mut self, (oldest, live): (u64, u64)) {
        let (new_oldest, new_live) = self.history_position();
        if new_oldest < oldest || new_live < live {
            self.scroll = 0;
            self.sel = None;
            return;
        }
        if self.scroll > 0 {
            self.scroll = self.scroll.saturating_add((new_live - live) as usize).min(self.term.s.scrollback.len());
        }
        let lost = (new_oldest - oldest) as usize;
        if lost != 0 {
            self.sel = self.sel.and_then(|((a, x), (b, y))| Some(((a.checked_sub(lost)?, x), (b.checked_sub(lost)?, y))));
        }
    }

    pub fn cancel_preedit(&mut self) {
        self.ime.preedit.clear();
    }

    pub fn reset(&mut self) {
        self.cancel_preedit();
        self.snapshot = None;
        self.term.reset();
        self.scroll = 0;
        self.sel = None;
        self.marks.clear();
        self.find = None;
    }

    fn row(&self, abs: usize) -> Option<&term::Row> {
        let sb = &self.term.s.scrollback;
        if abs < sb.len() {
            sb.get(abs)
        } else {
            self.term.s.grid.get(abs - sb.len())
        }
    }

    pub fn screen_text(&self) -> String {
        let s = &self.term.s;
        let mut lines: Vec<String> = s.grid.iter().map(|r| term::row_text(r, 0, s.cols)).collect();
        while lines.last().is_some_and(|l| l.is_empty()) {
            lines.pop();
        }
        lines.join("\n")
    }

    pub fn sel_text(&self) -> Option<String> {
        let (a, b) = self.sel?;
        let (a, b) = (a.min(b), a.max(b));
        let mut out = vec![];
        for abs in a.0..=b.0 {
            let row = self.row(abs)?;
            let from = if abs == a.0 { a.1 } else { 0 };
            let to = if abs == b.0 { b.1 + 1 } else { row.len() };
            out.push(term::row_text(row, from, to));
        }
        Some(out.join("\n"))
    }

    /// 键盘、粘贴 → 发给设备
    fn input(&mut self, ui: &egui::Ui, enc: &dyn Fn(&str) -> Vec<u8>, quick_paste: bool, o: &mut TermOut) {
        let (events, shift, time) = ui.input(|i| (i.events.clone(), i.modifiers.shift, i.time));
        let events = self.ime.filter(events);
        let app_cursor = self.term.s.app_cursor;
        let mut out = Vec::new();
        for e in events {
            match e {
                egui::Event::Text(t) => out.extend(enc(&t)),
                egui::Event::Key { key, pressed: true, modifiers, .. } => {
                    if self.blocks && modifiers.command && !modifiers.shift && !modifiers.alt {
                        match key {
                            egui::Key::F => {
                                self.open_find();
                                continue;
                            }
                            egui::Key::ArrowUp | egui::Key::ArrowDown => {
                                self.jump_mark(key == egui::Key::ArrowUp);
                                continue;
                            }
                            _ => {}
                        }
                    }
                    if let (egui::Key::Backspace, Some(mode)) = (key, self.serial_backspace) {
                        // Never send both bytes: on devices accepting both that would erase twice.
                        let alternate = modifiers.ctrl && !modifiers.alt;
                        out.push(if (mode == SerialBackspace::Bs) ^ alternate { 0x08 } else { 0x7f });
                        continue;
                    }
                    if let Some(b) = term::key_bytes(key, modifiers, app_cursor) {
                        out.extend(b);
                    }
                }
                egui::Event::Copy => {
                    // Ctrl+Shift+C 复制选中；Ctrl+C 照常发 ^C 给设备
                    match self.sel_text().filter(|_| shift) {
                        Some(tv) => {
                            ui.ctx().copy_text(tv);
                            o.toast = Some(t("已复制"));
                        }
                        None => out.push(0x03),
                    }
                }
                egui::Event::Cut => out.push(0x18),
                egui::Event::Paste(p) => out.extend(enc(&paste_text(&p))),
                _ => {}
            }
        }
        if quick_paste {
            if let Ok(text) = arboard::Clipboard::new().and_then(|mut clipboard| clipboard.get_text()) {
                out.extend(enc(&paste_text(&text)));
            }
        }
        if !out.is_empty() {
            // 命令块：回车时记下光标所在行（全屏程序里的回车不算）
            if self.blocks && out.contains(&b'\r') && !self.term.s.in_alt() {
                o.enter_line = Some(self.cursor_line());
                let s = &self.term.s;
                let row = s.dropped + (s.scrollback.len() + s.y) as u64;
                if self.marks.last() != Some(&row) {
                    self.marks.push(row);
                }
                let dropped = s.dropped;
                self.marks.retain(|&m| m >= dropped);
                self.cmd_at = Some(std::time::Instant::now());
                self.last_out = None;
            }
            self.scroll = 0;
            self.sel = None;
            self.blink_at = time;
            o.input.extend(out);
        }
    }

    /// 画终端并处理输入。enc 把文字编成发给对端的字节；empty 是空屏时（未聚焦, 已聚焦）的提示；
    /// links 打开后按住 Ctrl 悬停 `文件:行号` 会加下划线，点击后通过 TermOut::open 交给调用方
    pub fn show(&mut self, ui: &mut egui::Ui, enc: &dyn Fn(&str) -> Vec<u8>, empty: Option<[(&str, &str); 2]>, links: bool, paste_option: Option<QuickPaste<'_>>) -> TermOut {
        let mut o = TermOut::default();
        let card_rect = ui.max_rect();
        let id = self.id;
        if let Some(snapshot) = self.snapshot.as_mut() {
            // Input belongs to the read-only viewer, never echo its filter text
            // to a connected device. The normal feed path continues unchanged.
            ui.memory_mut(|m| m.surrender_focus(id));
            self.focus_req = false;
            if snapshot.show(ui, id, self.zoom, &mut o) {
                self.snapshot = None;
                self.focus_req = true;
                ui.ctx().request_repaint();
            }
            return o;
        }
        let resp = ui.interact(card_rect, id, Sense::click_and_drag());
        if self.focus_req {
            self.cancel_preedit();
            resp.request_focus();
            self.focus_req = false;
        }
        if resp.clicked() || resp.drag_started() || resp.secondary_clicked() {
            resp.request_focus();
        }
        let focused = resp.has_focus();
        if resp.gained_focus() {
            self.blink_at = ui.input(|i| i.time);
        }
        if !focused || resp.gained_focus() {
            self.cancel_preedit();
        }
        let quick_paste = resp.secondary_clicked() && paste_option.as_ref().is_some_and(|option| *option.enabled && option.accepts_input) && ui.input(|i| i.focused && !i.modifiers.any());
        if focused {
            crate::keymap::mark_command_input(ui.ctx(), id, egui::Modifiers::NONE);
            // Tab、方向键、Esc 也交给终端，不用来切换焦点
            ui.memory_mut(|m| {
                m.set_focus_lock_filter(
                    id,
                    egui::EventFilter {
                        tab: true,
                        horizontal_arrows: true,
                        vertical_arrows: true,
                        escape: true,
                    },
                )
            });
            self.input(ui, enc, quick_paste, &mut o);
        }
        if resp.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::Text);
        }

        let painter = ui.painter_at(card_rect);
        painter.rect(
            card_rect,
            R_CARD,
            BG0(),
            st(
                1.0,
                if focused {
                    ACCENT().gamma_multiply(0.62)
                } else if resp.hovered() {
                    LINE_HI()
                } else {
                    LINE()
                },
            ),
            egui::StrokeKind::Inside,
        );
        crate::bgimg::paint(&painter, card_rect.shrink(1.0), self.bg);
        if focused {
            hgrad_line(&painter, card_rect.top() + 0.5, card_rect.x_range().shrink(6.0), ACCENT().gamma_multiply(0.85));
        }

        // 按可用空间算出行列数
        if resp.hovered() {
            let z = ui.input(|i| i.zoom_delta());
            if z != 1.0 {
                self.zoom = (self.zoom * z).clamp(0.6, 2.5);
            }
        }
        let mut font = TextStyle::Monospace.resolve(&ui.ctx().style());
        font.size = (font.size * self.zoom).max(7.0);
        let bold_font = FontId::new(font.size, mono_bold());
        // 用一长串字符量出实际步进（排版时会按像素取整，单个字宽乘列数会越画越偏）
        let cw = ui.fonts(|f| f.layout_no_wrap("0".repeat(100), font.clone(), TEXT()).size().x / 100.0);
        let rh = (ui.fonts(|f| f.row_height(&font)) + 2.0).round();
        let inner = card_rect.shrink2(vec2(12.0, 10.0));
        let cols = ((inner.width() - 10.0) / cw).floor().max(0.0) as usize;
        let rows = (inner.height() / rh).floor().max(0.0) as usize;
        if cols >= 10 && rows >= 3 && (cols, rows) != (self.term.s.cols, self.term.s.rows) {
            let before = self.history_position();
            self.term.s.resize(cols, rows);
            self.preserve_history(before);
        }

        // 滚轮翻看历史
        let sbl = self.term.s.scrollback.len();
        if resp.hovered() {
            self.wheel += ui.input(|i| i.smooth_scroll_delta.y);
            let n = (self.wheel / rh).trunc();
            if n != 0.0 {
                self.wheel -= n * rh;
                self.scroll = (self.scroll as i64 + n as i64 * 3).clamp(0, sbl as i64) as usize;
            }
        }
        self.scroll = self.scroll.min(sbl);
        let bar = if sbl > 0 && inner.height() >= 32.0 && inner.width() > 0.0 {
            let rail = Rect::from_min_max(pos2(card_rect.right() - 13.0, inner.top()), pos2(card_rect.right() - 1.0, inner.bottom()));
            let rows = self.term.s.rows as f32;
            let h = (rail.height() * rows / (sbl as f32 + rows)).clamp(18.0, rail.height() - 1.0);
            let range = rail.height() - h;
            let bar_id = id.with("history");
            let bar = ui.interact(rail, bar_id, Sense::click_and_drag()).on_hover_cursor(egui::CursorIcon::PointingHand);
            let dragging = bar.is_pointer_button_down_on() && ui.input(|i| i.pointer.primary_down());
            let finished = bar.clicked() || bar.drag_stopped_by(egui::PointerButton::Primary);
            if dragging || finished {
                let top = rail.top() + range * (1.0 - self.scroll as f32 / sbl as f32);
                let grab = ui.data_mut(|d| {
                    *d.get_temp_mut_or_insert_with(bar_id, || {
                        let dy = bar.interact_pointer_pos().map_or(h * 0.5, |p| p.y - top);
                        if (0.0..=h).contains(&dy) {
                            dy
                        } else {
                            h * 0.5
                        }
                    })
                });
                if let Some(pos) = bar.interact_pointer_pos() {
                    let progress = ((pos.y - rail.top() - grab) / range).clamp(0.0, 1.0);
                    self.scroll = ((1.0 - progress) * sbl as f32).round() as usize;
                    self.wheel = 0.0;
                }
            }
            if !dragging {
                ui.data_mut(|d| d.remove::<f32>(bar_id));
            }
            let active = bar.hovered() || dragging;
            if finished {
                self.focus_req = true;
            }
            Some((rail, h, active))
        } else {
            None
        };
        let top_abs = sbl - self.scroll;
        let (tcols, trows) = (self.term.s.cols, self.term.s.rows);
        let origin = inner.min;
        let cell_at = |p: egui::Pos2| {
            let c = ((p.x - origin.x) / cw).floor().clamp(0.0, (tcols - 1) as f32) as usize;
            let r = ((p.y - origin.y) / rh).floor().clamp(0.0, (trows - 1) as f32) as usize;
            (top_abs + r, c)
        };
        let text_rect = Rect::from_min_size(origin, vec2(tcols as f32 * cw, trows as f32 * rh)).intersect(inner);
        let command_click = ui.input(|i| i.modifiers.command);

        // Ctrl+悬停 `文件:行号`：下划线，点击打开
        if resp.hovered() && command_click {
            if let Some(p) = resp.hover_pos() {
                let (abs, c) = cell_at(p);
                if let Some(row) = self.row(abs) {
                    let chars: Vec<char> = row.iter().map(|c| if c.wide_tail { '\u{0}' } else { c.ch }).collect();
                    if let Some((a, b, url)) = find_url(&chars, c) {
                        let y = origin.y + (abs - top_abs) as f32 * rh + rh - 2.0;
                        ui.painter().hline(origin.x + a as f32 * cw..=origin.x + b as f32 * cw, y, st(1.0, ACCENT()));
                        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                        if resp.clicked() {
                            crate::app::open_url(&url);
                        }
                    } else if let Some((a, b, file, line)) = find_link(&chars, c).filter(|_| links) {
                        let y = origin.y + (abs - top_abs) as f32 * rh + rh - 2.0;
                        ui.painter().hline(origin.x + a as f32 * cw..=origin.x + b as f32 * cw, y, st(1.0, ACCENT()));
                        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                        if resp.clicked() {
                            o.open = Some((file, line));
                        }
                    }
                }
            }
        }

        // 拖动或双击选择，选完自动复制。Ctrl+点击仍用于打开链接。
        let select_cell = |this: &Self, p| {
            let (abs, col) = cell_at(p);
            (abs, this.row(abs).map_or(col, |row| cell_head(row, col)))
        };
        if resp.drag_started_by(egui::PointerButton::Primary) {
            if let Some(p) = ui.input(|i| i.pointer.press_origin()) {
                let c = select_cell(self, p);
                self.sel = Some((c, c));
            }
        }
        if resp.dragged_by(egui::PointerButton::Primary) {
            if let (Some((a, _)), Some(p)) = (self.sel, resp.interact_pointer_pos()) {
                self.sel = Some((a, select_cell(self, p)));
            }
        }
        let double_click = resp.double_clicked() && !command_click;
        if double_click {
            self.sel = resp.interact_pointer_pos().filter(|p| text_rect.contains(*p)).and_then(|p| {
                let (abs, col) = cell_at(p);
                let (first, last) = word_at(self.row(abs)?, col)?;
                Some(((abs, first), (abs, last)))
            });
        } else if resp.clicked() {
            self.sel = None;
        }
        if double_click || resp.drag_stopped_by(egui::PointerButton::Primary) {
            if let Some(tv) = self.sel_text().filter(|tv| !tv.trim().is_empty()) {
                ui.ctx().copy_text(tv);
                o.toast = Some(t("已复制选中文本"));
            }
        }
        let mut paste = None;
        let mut reset = false;
        let mut find_open = false;
        let mut save = false;
        let mut save_selection = false;
        let mut pin = false;
        if !quick_paste {
            resp.context_menu(|ui| {
                if self.sel.is_some() && ui.button(t("复制选中")).clicked() {
                    if let Some(t) = self.sel_text() {
                        ui.ctx().copy_text(t);
                    }
                    ui.close_menu();
                }
                if ui.button(t("粘贴")).clicked() {
                    paste = Some(());
                    ui.close_menu();
                }
                if let Some(option) = paste_option {
                    let checkbox = ui.checkbox(option.enabled, t("终端右键快速粘贴")).on_hover_text(t("在底部命令行终端右键粘贴，Shift + 右键打开菜单。"));
                    if checkbox.changed() {
                        self.focus_req = true;
                        ui.close_menu();
                    }
                }
                if ui.button(t("复制整屏")).clicked() {
                    ui.ctx().copy_text(self.screen_text());
                    ui.close_menu();
                }
                if ui.button(t("查找…")).clicked() {
                    find_open = true;
                    ui.close_menu();
                }
                if ui.button(t("固定当前内容")).on_hover_text(t("固定选区或当前缓冲区的显示文本，终端继续接收数据")).clicked() {
                    pin = true;
                    ui.close_menu();
                }
                if self.sel.is_some() && ui.button(t("保存选区文本…")).clicked() {
                    save_selection = true;
                    ui.close_menu();
                }
                if ui.button(t("保存显示文本…")).clicked() {
                    save = true;
                    ui.close_menu();
                }
                if self.zoom != 1.0 && ui.button(t("恢复默认字号")).clicked() {
                    self.zoom = 1.0;
                    ui.close_menu();
                }
                ui.separator();
                if ui.button(t("清屏并重置终端")).clicked() {
                    reset = true;
                    ui.close_menu();
                }
            });
        }
        if paste.is_some() {
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::RequestPaste);
            self.focus_req = true;
        }
        if reset {
            self.reset();
        }
        if find_open {
            self.open_find();
        }
        if pin {
            self.pin_snapshot();
            ui.ctx().request_repaint();
        } else if save_selection {
            o.toast = self.sel_text().and_then(|s| snapshot::save_text(&s));
        } else if save {
            o.toast = snapshot::save_text(&self.all_text());
        }
        self.refresh_find(ui.ctx());
        if let Some(f) = self.find.as_mut() {
            if f.jump {
                f.jump = false;
                if let Some(&(row, _, _)) = f.hits.get(f.cur) {
                    if let Some(abs) = row.checked_sub(self.term.s.dropped) {
                        let abs = abs as usize;
                        let sbl = self.term.s.scrollback.len();
                        let top = sbl - self.scroll.min(sbl);
                        if abs < top || abs >= top + trows {
                            self.scroll_to_abs(abs);
                        }
                    }
                }
            }
        }
        self.scroll = self.scroll.min(sbl);
        let top_abs = sbl - self.scroll;

        // 画屏幕
        let sel = self.sel.map(|(a, b)| (a.min(b), a.max(b)));
        let canvas = BG0();
        let normal = LOG_TEXT();
        let strong = TEXT();
        let sel_bg = BG2().lerp_to_gamma(ACCENT(), if focused { 0.32 } else { 0.21 });
        let sel_fg = terminal_ink(strong, sel_bg);
        let mut ansi = None;
        let mut blank = sbl == 0;
        let mut mark_rows: Vec<(u64, Rect)> = vec![];
        for r in 0..trows {
            let abs = top_abs + r;
            let Some(row) = self.row(abs) else { continue };
            let y = origin.y + r as f32 * rh;
            let stable = self.term.s.dropped + abs as u64;
            let mut hit = self.find.as_ref().map_or(0, |f| f.hits.partition_point(|h| h.0 < stable));
            if focused && self.scroll == 0 && self.term.s.cursor_visible && !self.term.s.in_alt() && self.term.s.y == r {
                let line = Rect::from_min_size(pos2(origin.x - 3.0, y), vec2(tcols as f32 * cw + 6.0, rh));
                painter.rect_filled(line, 2.0, ACCENT().gamma_multiply(0.045));
            }
            // 命令块：每条命令上方一道细线，左边一个小标记
            if self.blocks && self.marks.binary_search(&stable).is_ok() {
                if r > 0 {
                    painter.hline(card_rect.x_range().shrink(8.0), y - 0.5, st(1.0, LINE()));
                }
                mark_rows.push((stable, Rect::from_min_size(pos2(card_rect.left() + 3.0, y + 3.0), vec2(4.0, rh - 6.0))));
            }
            let mut run = String::new();
            let mut run_x = 0usize;
            let mut run_key: Option<(Color32, bool)> = None;
            let flush = |run: &mut String, run_x: usize, key: Option<(Color32, bool)>| {
                if let Some((c, b)) = key {
                    if !run.trim().is_empty() {
                        let f = if b { &bold_font } else { &font };
                        painter.text(pos2(origin.x + run_x as f32 * cw, y + rh / 2.0), Align2::LEFT_CENTER, run.as_str(), f.clone(), c);
                    }
                }
                run.clear();
            };
            for (c, cell) in row.iter().enumerate() {
                if cell.wide_tail {
                    continue;
                }
                let wide = term::is_wide(cell.ch);
                let w = if wide { 2.0 } else { 1.0 };
                let st_ = cell.style;
                let (mut fg, mut bg) = (st_.fg.unwrap_or(if st_.bold { strong } else { normal }), st_.bg);
                if st_.inverse {
                    (fg, bg) = (bg.unwrap_or(BG0()), Some(fg));
                }
                if bg.is_none() && st_.fg.is_some() {
                    fg = match ansi {
                        Some((key, color)) if key == fg => color,
                        _ => {
                            let readable = terminal_ink(fg, canvas);
                            ansi = Some((fg, readable));
                            readable
                        }
                    };
                }
                let in_sel = sel.is_some_and(|(a, b)| (abs, c) >= a && (abs, c) <= b);
                let cell_rect = Rect::from_min_size(pos2(origin.x + c as f32 * cw, y), vec2(cw * w, rh));
                if let Some(b) = bg {
                    painter.rect_filled(cell_rect, 0.0, b);
                }
                if let Some(f) = &self.find {
                    while let Some(&(line, start, len)) = f.hits.get(hit) {
                        if line != stable || start > c {
                            break;
                        }
                        if start + len <= c {
                            hit += 1;
                            continue;
                        }
                        if hit == f.cur {
                            painter.rect_filled(cell_rect, 0.0, pal().find_bg);
                            fg = pal().find_fg;
                        } else {
                            painter.rect_filled(cell_rect, 0.0, WARN().gamma_multiply(0.23));
                            painter.hline(cell_rect.x_range(), cell_rect.bottom() - 1.0, st(1.0, WARN()));
                        }
                        break;
                    }
                }
                if in_sel {
                    painter.rect_filled(cell_rect, 0.0, sel_bg);
                    fg = sel_fg;
                }
                if cell.ch != ' ' {
                    blank = false;
                }
                if st_.underline {
                    painter.hline(cell_rect.x_range(), cell_rect.bottom() - 1.5, st(1.0, fg));
                }
                // ASCII 连成一段画；中文、线框等非 ASCII 字符按格子单独放，保证对齐
                if cell.ch.is_ascii() && cell.combining.is_none() {
                    let key = Some((fg, st_.bold));
                    if key != run_key {
                        flush(&mut run, run_x, run_key);
                        run_key = key;
                        run_x = c;
                    }
                    run.push(cell.ch);
                } else {
                    flush(&mut run, run_x, run_key);
                    run_key = None;
                    if !draw_block_char(&painter, cell_rect, cell.ch, fg) {
                        let f = if st_.bold { &bold_font } else { &font };
                        painter.text(cell_rect.center(), Align2::CENTER_CENTER, cell.chars().collect::<String>(), f.clone(), fg);
                    }
                }
            }
            flush(&mut run, run_x, run_key);
        }

        // 光标：获得焦点时闪烁的实心块，失去焦点时空心框
        let s = &self.term.s;
        if self.scroll == 0 && s.cursor_visible {
            let wide = s.grid.get(s.y).and_then(|r| r.get(s.x)).is_some_and(|c| term::is_wide(c.ch));
            let cr = Rect::from_min_size(pos2(origin.x + s.x as f32 * cw, origin.y + s.y as f32 * rh), vec2(cw * if wide { 2.0 } else { 1.0 }, rh));
            if focused {
                // 输入法：候选框跟着光标，正在输入的拼音画在光标处
                crate::ime::Ime::allow(ui, card_rect, cr);
            }
            if focused && !self.ime.preedit.is_empty() {
                self.ime.paint(&painter, cr.min, rh, font.clone(), TEXT(), BG2());
            } else if focused {
                let t = ui.input(|i| i.time) - self.blink_at;
                let phase = t % 1.06;
                if phase < 0.6 {
                    painter.rect_filled(cr, 1.0, ACCENT());
                    if let Some(c) = s.grid.get(s.y).and_then(|r| r.get(s.x)).filter(|c| c.ch != ' ') {
                        painter.text(cr.center(), Align2::CENTER_CENTER, c.chars().collect::<String>(), font.clone(), ON_ACCENT());
                    }
                } else {
                    painter.hline(cr.x_range(), cr.bottom() - 1.0, st(1.5, ACCENT().gamma_multiply(0.8)));
                }
                let next = if phase < 0.6 { 0.6 - phase } else { 1.06 - phase };
                ui.ctx().request_repaint_after(Duration::from_secs_f64(next.max(0.02)));
            } else {
                painter.rect_stroke(cr.shrink(0.5), 1.0, st(1.0, ACCENT().gamma_multiply(0.6)), egui::StrokeKind::Inside);
            }
        }

        // 空屏提示
        if let (true, Some(e)) = (blank, empty) {
            let (t1, t2) = e[focused as usize];
            let c = card_rect.center();
            painter.text(c - vec2(0.0, 12.0), Align2::CENTER_CENTER, t1, FontId::new(15.0, bold()), TEXT2());
            painter.text(c + vec2(0.0, 14.0), Align2::CENTER_CENTER, t2, FontId::proportional(12.5), TEXT3());
        }

        if let Some((rail, h, active)) = bar {
            let top = rail.top() + top_abs as f32 / sbl as f32 * (rail.height() - h);
            let w = if active { 7.0 } else { 4.0 };
            let thumb = Rect::from_center_size(pos2(rail.center().x, top + h * 0.5), vec2(w, h));
            let color = if active {
                ACCENT()
            } else if self.scroll > 0 {
                ACCENT().gamma_multiply(0.64)
            } else {
                LINE_HI()
            };
            painter.rect_filled(thumb, w * 0.5, color);
        }
        if self.scroll > 0 && card_rect.height() > 52.0 && card_rect.width() >= 88.0 {
            let font = FontId::new(12.0, bold());
            let label = t("回到最新");
            let full = tf("回滚 {} 行", &[&self.scroll]);
            let detail = format!("{}   ·   {}", label, self.scroll);
            let available = card_rect.width() - 40.0;
            let mut text = ui.fonts(|f| f.layout_no_wrap(detail, font.clone(), TEXT()));
            if text.size().x + 38.0 > available {
                text = ui.fonts(|f| f.layout_no_wrap(label.into(), font, TEXT()));
            }
            let show_text = text.size().x + 38.0 <= available;
            let w = if show_text { text.size().x + 38.0 } else { 30.0 };
            let r = Rect::from_center_size(pos2(card_rect.center().x, card_rect.bottom() - 26.0), vec2(w, 28.0));
            let jr = ui
                .interact(r, id.with("jump"), Sense::click())
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .on_hover_text(format!("{full} · {label}"));
            painter.add(
                epaint::Shadow {
                    offset: [0, 3],
                    blur: 10,
                    spread: 0,
                    color: shade(75),
                }
                .as_shape(r, CornerRadius::same(14)),
            );
            painter.rect(
                r,
                CornerRadius::same(14),
                if jr.hovered() { BG3() } else { BG2() },
                st(1.0, ACCENT().gamma_multiply(if jr.hovered() { 0.9 } else { 0.45 })),
                egui::StrokeKind::Inside,
            );
            let a = pos2(r.left() + 15.0, r.center().y);
            painter.add(Shape::line(vec![a + vec2(-4.0, -2.0), a + vec2(0.0, 2.5), a + vec2(4.0, -2.0)], st(1.5, ACCENT())));
            if show_text {
                painter.galley(pos2(r.left() + 26.0, r.center().y - text.size().y * 0.5), text, TEXT());
            }
            if jr.clicked() {
                self.scroll = 0;
                self.wheel = 0.0;
                self.focus_req = true;
            }
        }
        // 命令块标记：悬停高亮，单击复制这条命令和它的输出
        for (k, (row, r)) in mark_rows.into_iter().enumerate() {
            let mr = ui.interact(r.expand2(vec2(3.0, 0.0)), id.with(("mark", k)), Sense::click());
            let c = if mr.hovered() { ACCENT() } else { ACCENT().gamma_multiply(0.45) };
            painter.rect_filled(r, 2.0, c);
            if mr.hovered() {
                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            }
            if mr.on_hover_text(t("单击复制这条命令和输出 · Ctrl+↑↓ 在命令之间跳")).clicked() {
                ui.ctx().copy_text(self.block_text(row));
                o.toast = Some(t("已复制这条命令的输出"));
            }
        }
        self.find_bar(ui, card_rect);
        o.focused = focused;
        o
    }

    /// 查找栏（右上角）：回车上一个、Shift+回车下一个、Esc 关闭
    fn find_bar(&mut self, ui: &mut egui::Ui, card: Rect) {
        let Some(f) = self.find.as_mut() else { return };
        let width = (card.width() - 24.0).clamp(0.0, 410.0);
        let r = Rect::from_min_size(pos2(card.right() - width - 12.0, card.top() + 8.0), vec2(width, 32.0));
        let p = ui.painter();
        p.add(
            epaint::Shadow {
                offset: [0, 4],
                blur: 14,
                spread: 0,
                color: shade(140),
            }
            .as_shape(r, CornerRadius::same(7)),
        );
        glass_surface(p, r, 7.0, BG2(), true);
        let mut close = false;
        let mut step: i32 = 0;
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(r.shrink2(vec2(8.0, 3.0))).layout(egui::Layout::left_to_right(egui::Align::Center)));
        let ui = &mut child;
        ui.spacing_mut().item_spacing.x = 4.0;
        let show_arrows = width >= 195.0;
        let show_count = width >= 288.0;
        let show_case = width >= 240.0;
        if width >= 340. {
            let (icon, _) = ui.allocate_exact_size(vec2(15., 15.), Sense::hover());
            draw_icon(ui.painter(), icon, Icon::Search, ACCENT());
        }
        let reserved = if show_count {
            188.0
        } else if show_arrows {
            106.0
        } else {
            40.0
        };
        let available = ui.available_width() - reserved - if show_case { 32.0 } else { 0.0 };
        let te = ui.add(egui::TextEdit::singleline(&mut f.q).hint_text(t("查找")).desired_width(available.max(16.0)).frame(false));
        if show_case && ui.selectable_label(f.case_sensitive, egui::RichText::new("Aa").size(12.0)).on_hover_text(t("区分大小写")).clicked() {
            f.case_sensitive = !f.case_sensitive;
            te.request_focus();
        }
        if f.focus {
            te.request_focus();
            f.focus = false;
        }
        if te.has_focus() || te.lost_focus() {
            let (enter, shift, esc) = ui.input(|i| (i.key_pressed(egui::Key::Enter), i.modifiers.shift, i.key_pressed(egui::Key::Escape)));
            if esc {
                close = true;
            } else if enter {
                step = if shift { 1 } else { -1 };
                te.request_focus();
            }
        }
        let n = f.hits.len();
        let label = if f.q.is_empty() {
            String::new()
        } else if n == 0 {
            t("无结果").to_string()
        } else {
            format!("{}/{}", f.cur + 1, n)
        };
        if show_count {
            ui.add_sized(
                vec2(68.0, 22.0),
                egui::Label::new(egui::RichText::new(&label).size(11.5).color(if n == 0 && !f.q.is_empty() { ERR() } else { TEXT2() })).truncate(),
            )
            .on_hover_text(&label);
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let b = |ui: &mut egui::Ui, s: &str, tip: &str| ui.add(egui::Button::new(egui::RichText::new(s).size(13.0)).frame(false)).on_hover_text(tip).clicked();
            if b(ui, "✕", "Esc") {
                close = true;
            }
            if show_arrows && b(ui, "↓", t("下一个  Shift+Enter")) {
                step = 1;
            }
            if show_arrows && b(ui, "↑", t("上一个  Enter")) {
                step = -1;
            }
        });
        if step != 0 && n > 0 {
            te.request_focus();
            f.cur = ((f.cur as i64 + step as i64).rem_euclid(n as i64)) as usize;
            f.jump = true;
            ui.ctx().request_repaint();
        }
        if close {
            self.find = None;
            self.focus_req = true;
        }
    }
}

/// 线框和方块字符自己画：字体里的线框字宽度不一，画出来对不齐
pub fn draw_block_char(p: &egui::Painter, r: Rect, ch: char, c: Color32) -> bool {
    let (l, rt, u, d) = match ch {
        '─' | '━' | '═' => (1, 1, 0, 0),
        '│' | '┃' | '║' => (0, 0, 1, 1),
        '┌' | '┏' | '╔' | '╭' => (0, 1, 0, 1),
        '┐' | '┓' | '╗' | '╮' => (1, 0, 0, 1),
        '└' | '┗' | '╚' | '╰' => (0, 1, 1, 0),
        '┘' | '┛' | '╝' | '╯' => (1, 0, 1, 0),
        '├' | '┣' | '╠' => (0, 1, 1, 1),
        '┤' | '┫' | '╣' => (1, 0, 1, 1),
        '┬' | '┳' | '╦' => (1, 1, 0, 1),
        '┴' | '┻' | '╩' => (1, 1, 1, 0),
        '┼' | '╋' | '╬' => (1, 1, 1, 1),
        '█' => return fill(p, r, c),
        '▀' => return fill(p, Rect::from_min_max(r.min, pos2(r.right(), r.center().y)), c),
        '▄' => return fill(p, Rect::from_min_max(pos2(r.left(), r.center().y), r.max), c),
        '▌' => return fill(p, Rect::from_min_max(r.min, pos2(r.center().x, r.bottom())), c),
        '▐' => return fill(p, Rect::from_min_max(pos2(r.center().x, r.top()), r.max), c),
        '░' => return fill(p, r, c.gamma_multiply(0.25)),
        '▒' => return fill(p, r, c.gamma_multiply(0.5)),
        '▓' => return fill(p, r, c.gamma_multiply(0.75)),
        _ => return false,
    };
    let m = pos2(r.center().x.round() + 0.5, r.center().y.round() + 0.5);
    let s = st(1.0, c);
    if l == 1 {
        p.hline(r.left()..=m.x, m.y, s);
    }
    if rt == 1 {
        p.hline(m.x..=r.right(), m.y, s);
    }
    if u == 1 {
        p.vline(m.x, r.top()..=m.y, s);
    }
    if d == 1 {
        p.vline(m.x, m.y..=r.bottom(), s);
    }
    true
}

fn fill(p: &egui::Painter, r: Rect, c: Color32) -> bool {
    p.rect_filled(r, 0.0, c);
    true
}

fn cell_head(row: &[term::Cell], col: usize) -> usize {
    if row.get(col).is_some_and(|c| c.wide_tail) {
        col.saturating_sub(1)
    } else {
        col
    }
}

/// 双击选择一个单词（首尾列都包含）；宽字符的后一格也算同一个字。
fn word_at(row: &[term::Cell], col: usize) -> Option<(usize, usize)> {
    let col = cell_head(row, col);
    let ch = row.get(col)?.ch;
    if ch.is_whitespace() {
        return None;
    }
    let is_word = |c: char| c.is_alphanumeric() || c == '_';
    let (mut first, mut last) = (col, col);
    if is_word(ch) {
        while first > 0 {
            let prev = cell_head(row, first - 1);
            if !is_word(row[prev].ch) {
                break;
            }
            first = prev;
        }
        loop {
            let next = last + 1 + usize::from(row.get(last + 1).is_some_and(|c| c.wide_tail));
            if !row.get(next).is_some_and(|c| is_word(c.ch)) {
                break;
            }
            last = next;
        }
    }
    Some((first, last))
}

/// 找 col 所在的 `文件:行号`（也认 `文件:行:列` 和 Keil / MSVC 的 `文件(行)`），返回 [起, 止) 列和解析结果
pub fn find_link(chars: &[char], col: usize) -> Option<(usize, usize, String, usize)> {
    let delim = |c: char| c.is_whitespace() || c == '\u{0}' || "\"'`<>[]{},;|".contains(c);
    if col >= chars.len() || delim(chars[col]) {
        return None;
    }
    let mut a = col;
    while a > 0 && !delim(chars[a - 1]) {
        a -= 1;
    }
    let mut b = col;
    while b < chars.len() && !delim(chars[b]) {
        b += 1;
    }
    let tok: String = chars[a..b].iter().collect();
    let tok = tok.trim_end_matches([':', '.', ')', ',']).to_string();
    let tok = if tok.contains('(') && !tok.ends_with(')') { format!("{tok})") } else { tok };
    // 文件(行) 或 文件(行,列)
    if let Some(i) = tok.find('(') {
        let inner = tok[i + 1..].trim_end_matches(')');
        let line = inner.split(',').next()?.trim().parse::<usize>().ok()?;
        let file = &tok[..i];
        return (looks_like_file(file) && line > 0).then(|| (a, a + tok.chars().count(), file.to_string(), line));
    }
    // 文件:行[:列]，后面可以跟别的内容（grep -n 的 `文件:行:内容`）；Windows 盘符的冒号算在文件名里
    let parts: Vec<&str> = tok.split(':').collect();
    for i in 1..parts.len() {
        let num = parts[i];
        if num.is_empty() || !num.chars().all(|c| c.is_ascii_digit()) {
            continue;
        }
        let file = parts[..i].join(":");
        if !looks_like_file(&file) {
            continue;
        }
        let line = num.parse::<usize>().ok().filter(|&l| l > 0)?;
        let end = a + file.chars().count() + 1 + num.len();
        return (col < end).then_some((a, end, file, line));
    }
    None
}

/// 光标下的网址：(起始列, 结束列, 网址)
pub fn find_url(chars: &[char], col: usize) -> Option<(usize, usize, String)> {
    let delim = |c: char| c.is_whitespace() || c == '\u{0}' || "\"'`<>[]{}|".contains(c);
    if col >= chars.len() || delim(chars[col]) {
        return None;
    }
    let mut a = col;
    while a > 0 && !delim(chars[a - 1]) {
        a -= 1;
    }
    let mut b = col;
    while b < chars.len() && !delim(chars[b]) {
        b += 1;
    }
    let tok: String = chars[a..b].iter().collect();
    let start = tok.find("https://").or_else(|| tok.find("http://"))?;
    let a = a + tok[..start].chars().count();
    let url = tok[start..].trim_end_matches(['.', ',', ';', ':', ')', '!', '?']).to_string();
    let b = a + url.chars().count();
    (col >= a && col < b && url.len() > 8).then_some((a, b, url))
}

fn looks_like_file(f: &str) -> bool {
    let name = f.rsplit(['/', '\\']).next().unwrap_or(f);
    name.contains('.') && !name.starts_with('.') || f.contains('/') || f.contains('\\')
}

#[cfg(test)]
mod tests {
    use super::{find_link, term, word_at, TermOut, TermView};
    use eframe::egui::{self, pos2, vec2, Event, Key, Modifiers, PointerButton, Rect};

    fn frame(ctx: &egui::Context, tv: &mut TermView, time: f64, events: Vec<Event>) -> TermOut {
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(500.0, 300.0))),
            time: Some(time),
            events,
            ..Default::default()
        };
        let mut out = TermOut::default();
        let _ = ctx.run(input, |ctx| {
            egui::CentralPanel::default().frame(egui::Frame::NONE).show(ctx, |ui| {
                out = tv.show(ui, &|s| s.as_bytes().to_vec(), None, false, None);
            });
        });
        out
    }

    #[test]
    fn snapshot_filter_does_not_send_text_or_commands_to_the_device() {
        let ctx = egui::Context::default();
        crate::theme::load_fonts(&ctx);
        let mut tv = TermView::new("pinned", 30, 3);
        tv.focus_req = true;
        frame(&ctx, &mut tv, 0.0, vec![]);
        tv.feed(b"OK");
        tv.pin_snapshot();
        frame(&ctx, &mut tv, 0.1, vec![]);
        let out = frame(&ctx, &mut tv, 0.2, vec![Event::Text("test".into()), key_event(Key::Enter, Modifiers::NONE)]);
        assert!(out.input.is_empty());
        assert!(out.enter_line.is_none());
    }

    #[test]
    fn terminal_search_respects_case_and_wide_column_positions() {
        let ctx = egui::Context::default();
        let mut tv = TermView::new("find", 30, 3);
        tv.feed("中ERR err".as_bytes());
        tv.open_find();
        tv.find.as_mut().unwrap().q = "err".into();
        tv.refresh_find(&ctx);
        assert_eq!(tv.find.as_ref().unwrap().hits, [(0, 2, 3), (0, 6, 3)]);
        tv.find.as_mut().unwrap().case_sensitive = true;
        tv.refresh_find(&ctx);
        assert_eq!(tv.find.as_ref().unwrap().hits, [(0, 6, 3)]);
    }

    #[test]
    fn ansi_contrast_preserves_readable_colors_and_lifts_dim_ink() {
        use egui::Color32;
        let blue = Color32::from_rgb(0, 0, 96);
        for bg in [Color32::WHITE, Color32::BLACK] {
            let result = super::terminal_ink(blue, bg);
            assert!(crate::theme::contrast(crate::theme::luminance(bg), crate::theme::luminance(result)) >= 4.5);
        }
        assert_eq!(super::terminal_ink(blue, Color32::WHITE), blue);
    }

    #[test]
    fn closing_an_earlier_tab_keeps_the_active_shell() {
        assert_eq!(super::active_after_close(2, 1, 3), 1);
        assert_eq!(super::active_after_close(1, 2, 3), 1);
        assert_eq!(super::active_after_close(1, 1, 3), 1);
        assert_eq!(super::active_after_close(2, 2, 2), 1);
        assert_eq!(super::active_after_close(0, 0, 0), 0);
    }

    #[test]
    fn scrollback_and_selection_stay_on_the_same_text_when_history_is_full() {
        let mut tv = TermView::new("ring", 30, 3);
        tv.term.s.max_scrollback = 4;
        tv.feed(b"A\r\nB\r\nC\r\nD\r\nE\r\nF\r\nG");
        tv.scroll = 2;
        tv.sel = Some(((2, 0), (2, 0)));
        tv.feed(b"\r\nH");
        assert_eq!(tv.scroll, 3);
        assert_eq!(tv.sel_text().as_deref(), Some("C"));
        tv.feed(b"\r\nI\r\nJ");
        assert_eq!(tv.scroll, 4);
        assert!(tv.sel.is_none());
        tv.scroll = 0;
        tv.feed(b"\r\nK");
        assert_eq!(tv.scroll, 0);
    }

    #[test]
    fn terminal_uses_updated_shared_font_size_and_preserves_zoom() {
        use eframe::egui::{FontId, Shape, TextStyle};

        let ctx = egui::Context::default();
        crate::theme::load_fonts(&ctx);
        let mut tv = TermView::new("live-font", 30, 3);
        tv.zoom = 1.5;
        tv.feed(b"terminal font probe");
        let mut draw = |size| {
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(500.0, 300.0))),
                ..Default::default()
            };
            ctx.run(input, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    // The panel's existing local style predates this global change.
                    ctx.all_styles_mut(|style| {
                        style.text_styles.insert(TextStyle::Monospace, FontId::monospace(size));
                    });
                    tv.show(ui, &|s| s.as_bytes().to_vec(), None, false, None);
                });
            })
            .shapes
            .into_iter()
            .find_map(|entry| match entry.shape {
                Shape::Text(text) if text.galley.job.text.starts_with("terminal font probe") => Some(text.galley.job.sections[0].format.font_id.clone()),
                _ => None,
            })
            .expect("terminal rendered the existing text")
        };
        assert_eq!(draw(11.0), FontId::monospace(16.5));
        assert_eq!(draw(13.0), FontId::monospace(19.5));
    }

    #[test]
    fn double_click_selects_text_and_later_single_click_clears() {
        let ctx = egui::Context::default();
        crate::theme::load_fonts(&ctx);
        let mut tv = TermView::new("click-selection", 30, 3);
        tv.feed(b"hello world");
        let p = pos2(13.0, 11.0);
        let button = |pressed| Event::PointerButton {
            pos: p,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        frame(&ctx, &mut tv, 0.0, vec![Event::PointerMoved(p)]);
        frame(&ctx, &mut tv, 0.1, vec![button(true)]);
        frame(&ctx, &mut tv, 0.15, vec![button(false)]);
        assert_eq!(tv.sel_text(), None);
        frame(&ctx, &mut tv, 0.2, vec![button(true)]);
        frame(&ctx, &mut tv, 0.25, vec![button(false)]);
        assert_eq!(tv.sel_text().as_deref(), Some("hello"));
        frame(&ctx, &mut tv, 1.0, vec![button(true)]);
        frame(&ctx, &mut tv, 1.05, vec![button(false)]);
        assert_eq!(tv.sel_text(), None);
    }

    fn key_event(key: Key, modifiers: Modifiers) -> Event {
        Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers,
        }
    }

    #[test]
    fn serial_backspace_sends_one_byte_per_press_with_a_temporary_override() {
        use super::SerialBackspace::{Bs, Del};
        let ctx = egui::Context::default();
        let mut tv = TermView::new("backspace", 30, 3);
        tv.focus_req = true;
        frame(&ctx, &mut tv, 0.0, vec![]);
        let bs = key_event(Key::Backspace, Modifiers::NONE);
        let alt = key_event(Key::Backspace, Modifiers::CTRL);
        let ctrl_h = key_event(Key::H, Modifiers::CTRL);
        assert_eq!(frame(&ctx, &mut tv, 0.1, vec![bs.clone()]).input, [0x7f]);
        tv.serial_backspace = Some(Bs);
        assert_eq!(frame(&ctx, &mut tv, 0.2, vec![bs.clone(), bs.clone(), alt.clone(), ctrl_h.clone()]).input, [8, 8, 127, 8]);
        tv.serial_backspace = Some(Del);
        assert_eq!(frame(&ctx, &mut tv, 0.3, vec![bs.clone(), alt, ctrl_h, bs]).input, [127, 8, 8, 127]);
    }

    #[test]
    fn stale_composition_does_not_swallow_backspace_after_focus_loss_or_reset() {
        let ctx = egui::Context::default();
        let mut tv = TermView::new("ime-backspace", 30, 3);
        tv.focus_req = true;
        tv.serial_backspace = Some(super::SerialBackspace::Bs);
        frame(&ctx, &mut tv, 0.0, vec![]);
        let bs = key_event(Key::Backspace, Modifiers::NONE);
        let composing = Event::Ime(egui::ImeEvent::Preedit("ni".into()));
        assert!(frame(&ctx, &mut tv, 0.1, vec![composing.clone(), bs.clone()]).input.is_empty());
        ctx.memory_mut(|m| m.surrender_focus(tv.id()));
        assert!(frame(&ctx, &mut tv, 0.2, vec![bs.clone()]).input.is_empty());
        assert!(tv.ime.preedit.is_empty());
        tv.focus_req = true;
        assert_eq!(frame(&ctx, &mut tv, 0.3, vec![bs.clone()]).input, [8]);
        frame(&ctx, &mut tv, 0.4, vec![composing]);
        tv.reset();
        assert_eq!(frame(&ctx, &mut tv, 0.5, vec![bs]).input, [8]);
    }

    #[test]
    fn paste_normalizes_windows_line_endings_once() {
        let ctx = egui::Context::default();
        let mut tv = TermView::new("terminal-paste", 30, 3);
        tv.focus_req = true;
        frame(&ctx, &mut tv, 0.0, vec![]);
        let out = frame(&ctx, &mut tv, 0.1, vec![Event::Paste("one\r\ntwo\nthree".into())]);
        assert_eq!(out.input, b"one\rtwo\rthree");
    }

    #[test]
    fn ime_enter_does_not_send_a_command_until_composition_finishes() {
        let ctx = egui::Context::default();
        crate::theme::load_fonts(&ctx);
        let mut tv = TermView::new("terminal-ime", 30, 3);
        tv.blocks = true;
        tv.focus_req = true;
        let enter = Event::Key {
            key: Key::Enter,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        };
        frame(&ctx, &mut tv, 0.0, vec![]);
        let composing = frame(&ctx, &mut tv, 0.1, vec![Event::Ime(egui::ImeEvent::Preedit("ni".into())), enter.clone()]);
        assert!(composing.input.is_empty() && composing.enter_line.is_none());
        let committed = frame(&ctx, &mut tv, 0.2, vec![Event::Ime(egui::ImeEvent::Commit("ni".into()))]);
        assert_eq!(committed.input, b"ni");
        assert!(committed.enter_line.is_none());
        assert_eq!(frame(&ctx, &mut tv, 0.3, vec![enter]).input, b"\r");
    }

    #[test]
    fn double_click_word_at_wide_cells_and_delimiters() {
        let mut tv = TermView::new("selection", 30, 3);
        tv.feed("echo 中文_name! ok".as_bytes());
        let row = tv.row(0).unwrap();
        for col in [5, 6, 7, 8, 9, 13] {
            let (a, b) = word_at(row, col).unwrap();
            assert_eq!(term::row_text(row, a, b + 1), "中文_name");
        }
        assert_eq!(word_at(row, 14), Some((14, 14)));
        assert_eq!(word_at(row, 4), None);
        assert_eq!(word_at(row, 30), None);
    }

    fn link(s: &str, col: usize) -> Option<(String, usize)> {
        let v: Vec<char> = s.chars().collect();
        find_link(&v, col).map(|(_, _, f, l)| (f, l))
    }

    #[test]
    fn links() {
        assert_eq!(link("src/main.c:12:5: error: x", 3), Some(("src/main.c".into(), 12)));
        assert_eq!(link("main.c(42): error C2065", 2), Some(("main.c".into(), 42)));
        assert_eq!(link("at C:\\fw\\uart.c:7", 6), Some(("C:\\fw\\uart.c".into(), 7)));
        assert_eq!(link("time 12:30:01 ok", 7), None);
        assert_eq!(link("src/uart.c:5:void uart_init", 1), Some(("src/uart.c".into(), 5)));
        assert_eq!(link("src/uart.c:5:void uart_init", 14), None);
        assert_eq!(link("hello world", 2), None);
        let v: Vec<char> = "see (https://zenghi.com/a?b=1).".chars().collect();
        assert_eq!(super::find_url(&v, 10).map(|u| u.2), Some("https://zenghi.com/a?b=1".into()));
        assert_eq!(super::find_url(&v, 1), None);
    }
}
