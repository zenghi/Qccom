//! Unified diff reader. This index only refers to the display rows, never
//! rewriting the bytes used for staging, copying patches or opening files.
use super::*;
use crate::compare::diff;
use unicode_width::UnicodeWidthChar;

#[derive(Default)]
pub(super) struct PatchIndex {
    hunks: Vec<usize>,
    columns: usize,
    digits: usize,
    marks: Vec<(usize, Vec<(usize, usize)>)>,
    registers: Vec<(usize, usize, registers::Pair)>,
}

fn columns(c: char) -> usize {
    if c == '\t' {
        4
    } else {
        c.width().unwrap_or(1)
    }
}

impl PatchIndex {
    pub(super) fn new(lines: &[DiffLine]) -> Self {
        let mut index = Self::default();
        let mut max_line = 0;
        for (i, l) in lines.iter().enumerate() {
            if l.kind == DiffKind::Hunk {
                index.hunks.push(i);
            }
            max_line = max_line.max(l.old.unwrap_or(0)).max(l.new.unwrap_or(0));
            index.columns = index.columns.max(l.text.chars().map(columns).sum());
        }
        index.digits = max_line.to_string().len();
        index.word_changes(lines);
        index
    }

    // Bound similarity work for generated code. A large rewrite still gets
    // full-line highlights, the same line numbers and every hunk action.
    fn word_changes(&mut self, lines: &[DiffLine]) {
        let mut i = 0;
        let mut remaining = 96 * 1024usize;
        while i < lines.len() && remaining > 0 {
            if lines[i].kind != DiffKind::Del {
                i += 1;
                continue;
            }
            let start = i;
            while i < lines.len() && lines[i].kind == DiffKind::Del {
                i += 1;
            }
            let mid = i;
            while i < lines.len() && lines[i].kind == DiffKind::Add {
                i += 1;
            }
            if mid == i || i - start > 20 || lines[start..i].iter().any(|l| l.text.len() > 512) {
                continue;
            }
            let cost = lines[start..i].iter().map(|l| l.text.len() + 32).sum::<usize>();
            if cost > remaining {
                break;
            }
            remaining -= cost;
            let texts = |rows: &[DiffLine]| rows.iter().map(|l| l.text.clone()).collect::<Vec<_>>();
            let a = texts(&lines[start..mid]);
            let b = texts(&lines[mid..i]);
            for row in diff::align(&a, &b, &diff::Opts::default(), diff::CommentStyle::None, &[]) {
                if let (Some(l), Some(r)) = (row.l, row.r) {
                    if let Some(pair) = registers::Pair::recognize(&a[l], &b[r]) {
                        self.registers.push((start + l, mid + r, pair));
                    }
                    let (old, new) = diff::inline(&a[l], &b[r]);
                    for (line, marks) in [(start + l, old), (mid + r, new)] {
                        if !marks.is_empty() {
                            self.marks.push((line, marks));
                        }
                    }
                }
            }
        }
        self.marks.sort_unstable_by_key(|m| m.0);
    }

    fn marks(&self, row: usize) -> &[(usize, usize)] {
        self.marks.binary_search_by_key(&row, |m| m.0).map(|n| self.marks[n].1.as_slice()).unwrap_or_default()
    }

    fn hunk_at(&self, row: usize) -> usize {
        self.hunks.partition_point(|&start| start <= row).saturating_sub(1)
    }
}

#[derive(Default)]
pub(super) struct Reader {
    current: usize,
    jump: bool,
    previous_y: Option<f32>,
    whitespace: bool,
    register_enabled: bool,
    pub(super) register_request: Option<registers::Panel>,
}

impl Reader {
    fn step(&mut self, count: usize, next: bool) {
        if count > 0 {
            self.current = if next { (self.current + 1) % count } else { (self.current + count - 1) % count };
            self.jump = true;
        }
    }
}

impl DiffView {
    fn tools(&mut self, ui: &mut Ui) {
        let count = self.index.hunks.len();
        let w = ui.available_width();
        ui.spacing_mut().item_spacing.x = 3.;
        if count > 0 {
            if icon_button(ui, Icon::Maximize, tr("上一处不同"), false).clicked() {
                self.reader.step(count, false);
            }
            let location = format!("{}/{}", self.reader.current + 1, count);
            ui.label(RichText::new(location).font(FontId::monospace(11.5)).color(TEXT2()))
                .on_hover_text(&self.lines[self.index.hunks[self.reader.current]].text);
            if icon_button(ui, Icon::Restore, tr("下一处不同"), false).clicked() {
                self.reader.step(count, true);
            }
        }
        if ui
            .selectable_label(self.reader.whitespace, RichText::new("¶").size(14.))
            .on_hover_text(tr("显示 / 隐藏空白字符"))
            .clicked()
        {
            self.reader.whitespace = !self.reader.whitespace;
        }
        let changed = self.index.hunks.get(self.reader.current).and_then(|&start| {
            let end = self.index.hunks.get(self.reader.current + 1).copied().unwrap_or(self.lines.len());
            self.index.registers.iter().find(|(i, _, _)| (start..end).contains(i))
        });
        if let Some((_, _, pair)) = changed.filter(|_| w > 265.) {
            if ui
                .selectable_label(false, RichText::new("BIT").monospace().size(11.5).color(VIOLET()))
                .on_hover_text(tr("寄存器位差异"))
                .clicked()
            {
                self.reader.register_request = Some(registers::Panel::from(pair));
            }
        }
        if w > 190. {
            ui.add_space(4.);
            for (sign, n, c) in [("+", self.adds, OK()), ("−", self.dels, ERR())] {
                ui.label(RichText::new(format!("{sign}{n}")).font(FontId::new(11.5, mono_bold())).color(c));
            }
            if ui.available_width() >= 40. && self.adds + self.dels > 0 {
                let (r, _) = ui.allocate_exact_size(vec2(38., 4.), Sense::hover());
                let center = r.left() + r.width() * self.adds as f32 / (self.adds + self.dels) as f32;
                if self.adds != 0 {
                    ui.painter().rect_filled(r.with_max_x(center), 1., OK());
                }
                if self.dels != 0 {
                    ui.painter().rect_filled(r.with_min_x(center), 1., ERR());
                }
            }
        }
    }

    pub(super) fn title_bar(&mut self, ui: &mut Ui, comparison: bool, trace: Option<u32>, to_code: &mut Option<usize>) -> bool {
        self.reader.register_enabled = true;
        let mut back = false;
        self.reader.current = self.reader.current.min(self.index.hunks.len().saturating_sub(1));
        let bar = egui::Frame::new().fill(BG1()).inner_margin(egui::Margin::symmetric(8, 5)).show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.spacing_mut().item_spacing = vec2(4., 2.);
            let wide = ui.available_width() >= 520.;
            ui.horizontal(|ui| {
                let tip = if comparison { tr("提交比较") } else { tr("返回提交列表  Esc") };
                back = icon_button(ui, Icon::Back, tip, false).clicked();
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if !comparison && icon_button(ui, Icon::Code, tr("在代码查看中打开"), false).clicked() {
                        let start = self.index.hunks.get(self.reader.current).copied().unwrap_or(0);
                        let end = self.index.hunks.get(self.reader.current + 1).copied().unwrap_or(self.lines.len());
                        let block = &self.lines[start..end];
                        *to_code = Some(
                            trace
                                .or_else(|| block.iter().find_map(|l| (l.kind == DiffKind::Add).then_some(l.new).flatten()))
                                .or_else(|| block.iter().find_map(|l| l.new))
                                .unwrap_or(1) as usize,
                        );
                    }
                    if let Some(target) = trace {
                        if hash_chip(ui, &format!("L{target}"), ACCENT()).on_hover_text(tf("跳到第 {} 行", &[&target])).clicked() {
                            self.scroll_to_blame = true;
                        }
                    }
                    if wide {
                        ui.allocate_ui_with_layout(vec2(280., 28.), egui::Layout::left_to_right(egui::Align::Center), |ui| self.tools(ui));
                    }
                    let name = self.path.rsplit('/').next().unwrap_or(&self.path);
                    ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                        let (r, _) = ui.allocate_exact_size(vec2(16., 16.), Sense::hover());
                        file_badge(ui.painter(), r.center(), &self.path);
                        let mut title = egui::text::LayoutJob::simple_singleline(name.to_owned(), FontId::new(13., bold()), TEXT());
                        if ui.available_width() > 230. {
                            title.append(&self.title, 9., egui::TextFormat::simple(FontId::proportional(11.5), TEXT3()));
                        }
                        ui.add(egui::Label::new(title).truncate()).on_hover_text(format!("{}\n{}", self.path, self.title));
                    });
                });
            });
            if !wide && !self.lines.is_empty() {
                ui.horizontal(|ui| self.tools(ui));
            }
        });
        ui.painter().hline(bar.response.rect.x_range(), bar.response.rect.bottom() - 0.5, st(1., LINE()));
        back
    }

    pub(super) fn body(&mut self, ui: &mut Ui, scroll_id: u64, trace: Option<u32>, comparison: bool, to_code: &mut Option<usize>, hunk_act: &mut Option<(usize, bool)>) {
        let font = FontId::monospace(12.5);
        let cw = ui.fonts(|f| f.glyph_width(&font, '0')).max(1.);
        let lh = (ui.fonts(|f| f.row_height(&font)) + 5.).ceil().max(21.);
        let viewport = ui.available_rect_before_wrap();
        let digits = self.index.digits.max(if viewport.width() < 430. { 3 } else { 4 });
        let gutter = 2. * (digits as f32 * ui.fonts(|f| f.glyph_width(&FontId::monospace(11.), '0')) + 10.) + 18.;
        let width = (gutter + self.index.columns as f32 * cw + 28.).max(viewport.width());
        ui.spacing_mut().item_spacing.y = 0.;
        let mut area = egui::ScrollArea::both().auto_shrink([false, false]).id_salt(("git-diff", scroll_id));
        let blame = if std::mem::take(&mut self.scroll_to_blame) {
            trace.and_then(|n| self.lines.iter().position(|l| l.new == Some(n)))
        } else {
            None
        };
        let jump = std::mem::take(&mut self.reader.jump);
        if let Some(i) = blame {
            self.reader.current = self.index.hunk_at(i);
            area = area.vertical_scroll_offset((i as f32 * lh - viewport.height() * 0.35).max(0.));
        } else if jump {
            if let Some(i) = self.index.hunks.get(self.reader.current) {
                area = area.scroll_offset(vec2(0., *i as f32 * lh));
            }
        }
        let current = self.reader.current;
        let result = area.show_rows(ui, lh, self.lines.len(), |ui, range| {
            for i in range {
                let line = &self.lines[i];
                let (content, resp) = ui.allocate_exact_size(vec2(width, lh), Sense::click());
                let rect = Rect::from_x_y_ranges(viewport.x_range(), content.y_range());
                let k = self.index.hunk_at(i);
                if line.kind == DiffKind::Hunk {
                    if self.hunk(ui, rect, i, k) {
                        *hunk_act = Some((k, k < self.staged_hunks));
                    }
                    resp.on_hover_text(&line.text);
                    continue;
                }
                let p = ui.painter_at(rect);
                if line.kind == DiffKind::Meta {
                    p.text(pos2(content.left() + 10., rect.center().y), Align2::LEFT_CENTER, &line.text, font.clone(), TEXT3());
                    continue;
                }
                let (mark, col) = match line.kind {
                    DiffKind::Add => ("+", OK()),
                    DiffKind::Del => ("−", ERR()),
                    _ => ("", TEXT3()),
                };
                let left = rect.left() + gutter;
                let g = rect.with_max_x(left - 18.);
                p.rect_filled(g, 0., BG1());
                if !mark.is_empty() {
                    p.rect_filled(rect, 0., col.gamma_multiply(0.095));
                    p.rect_filled(g, 0., col.gamma_multiply(0.07));
                    p.rect_filled(rect.with_max_x(rect.left() + 2.), 0., col);
                    p.text(pos2(left - 9., rect.center().y), Align2::CENTER_CENTER, mark, FontId::new(12., mono_bold()), col);
                }
                p.vline(g.right(), g.y_range(), st(1., LINE()));
                for (num, right) in [(line.old, g.center().x), (line.new, g.right())] {
                    if let Some(num) = num {
                        p.text(pos2(right - 5., g.center().y), Align2::RIGHT_CENTER, num.to_string(), FontId::monospace(11.), col);
                    }
                }
                let clip = rect.with_min_x(left);
                let offset = (rect.left() - content.left()).max(0.);
                let paint = p.with_clip_rect(clip);
                let (src, skipped, at_end) = window(&line.text, offset, clip.width(), cw);
                let text = src.replace('\t', "    ");
                let galley = ui.fonts(|f| f.layout_job(highlight::layout(&text, self.lang, font.clone())));
                let x = content.left() + gutter + skipped as f32 * cw;
                let at = |n| x + galley.pos_from_ccursor(egui::text::CCursor::new(n)).left();
                for &(a, b) in self.index.marks(i) {
                    // Word ranges are UTF-8 offsets, while galley cursors count
                    // characters after tabs have been expanded for display.
                    let col_at = |n| src[..n].chars().map(|c| if c == '\t' { 4 } else { 1 }).sum();
                    let hit = Rect::from_x_y_ranges(at(col_at(a))..=at(col_at(b)), rect.y_range().shrink(2.));
                    paint.rect_filled(hit, 2., col.gamma_multiply(0.23));
                }
                if self.reader.whitespace {
                    let mut n = 0;
                    for ch in src.chars() {
                        let step = if ch == '\t' { 4 } else { 1 };
                        if matches!(ch, ' ' | '\t') {
                            let start = at(n);
                            if start > clip.right() {
                                break;
                            }
                            if start >= left - 2. {
                                if ch == '\t' {
                                    paint.text(pos2(start + 2., rect.center().y), Align2::LEFT_CENTER, "→", font.clone(), TEXT3());
                                } else {
                                    paint.circle_filled(pos2((start + at(n + 1)) * 0.5, rect.center().y), 1., TEXT3());
                                }
                            }
                        }
                        n += step;
                    }
                }
                if line.kind == DiffKind::Add && at_end {
                    let end = text.trim_end_matches(' ').len();
                    if end < text.len() {
                        paint.hline(at(text[..end].chars().count())..=x + galley.size().x, rect.bottom() - 2., st(1., WARN()));
                    }
                }
                paint.galley(pos2(x, rect.center().y - galley.size().y * 0.5), galley, TEXT());
                if !comparison && resp.double_clicked() {
                    if let Some(n) = line.new {
                        *to_code = Some(n as usize);
                    }
                }
                if trace.is_some_and(|t| line.new == Some(t)) {
                    p.rect_stroke(rect, 0., st(1.5, ACCENT()), egui::StrokeKind::Inside);
                } else if resp.hovered() {
                    p.rect_filled(rect, 0., tint(7));
                }
                resp.context_menu(|ui| {
                    if self.reader.register_enabled && matches!(line.kind, DiffKind::Del | DiffKind::Add) && ui.button(tr("寄存器位差异")).clicked() {
                        let pair = self.index.registers.iter().find(|(a, b, _)| i == *a || i == *b);
                        self.reader.register_request = Some(pair.map(|(_, _, p)| registers::Panel::from(p)).unwrap_or_default());
                        ui.close_menu();
                    }
                    if ui.button(tr("复制此行")).clicked() {
                        ui.ctx().copy_text(line.text.clone());
                        ui.close_menu();
                    }
                    if !self.index.hunks.is_empty() && self.raw.starts_with("diff --git ") && ui.button(tr("复制此块补丁")).clicked() {
                        if let Some(patch) = GitView::hunk_patch(&self.raw, k) {
                            ui.ctx().copy_text(patch);
                        }
                        ui.close_menu();
                    }
                });
            }
        });
        let y = result.state.offset.y;
        if !jump && blame.is_none() && self.reader.previous_y.is_none_or(|old| (old - y).abs() > 0.5) {
            self.reader.current = self.index.hunk_at(((y + 0.5) / lh).floor() as usize);
        }
        if current != self.reader.current {
            ui.ctx().request_repaint();
        }
        self.reader.previous_y = Some(y);
    }

    fn hunk(&self, ui: &Ui, rect: Rect, row: usize, k: usize) -> bool {
        let p = ui.painter_at(rect);
        let mut right = rect.right() - 8.;
        let active = k == self.reader.current;
        let color = if active { ACCENT() } else { VIOLET() };
        p.rect_filled(rect, 0., BG1().lerp_to_gamma(color, if active { 0.11 } else { 0.055 }));
        let counter = p.text(
            pos2(rect.left() + 10., rect.center().y),
            Align2::LEFT_CENTER,
            format!("#{}", k + 1),
            FontId::new(11., mono_bold()),
            color,
        );
        let mut clicked = false;
        if self.work.is_some() {
            let staged = k < self.staged_hunks;
            let label = if staged { tr("取消暂存此块") } else { tr("暂存此块") };
            let galley = p.layout_no_wrap(label.to_string(), FontId::proportional(11.5), ACCENT());
            let button = Rect::from_min_max(pos2(right - galley.size().x - 16., rect.top() + 1.), pos2(right, rect.bottom() - 1.));
            let r = ui.interact(button, ui.id().with(("hunk", row)), Sense::click());
            p.rect_filled(button, 5., ACCENT().gamma_multiply(if r.hovered() { 0.23 } else { 0.10 }));
            p.galley(button.center() - galley.size() * 0.5, galley, ACCENT());
            if staged {
                p.circle_filled(pos2(button.left() - 6., rect.center().y), 2.5, OK());
            }
            right = button.left() - 12.;
            clicked = r.clicked();
        }
        let left = counter.right() + 10.;
        if right > left {
            let mut job = egui::text::LayoutJob::simple_singleline(self.lines[row].text.clone(), FontId::monospace(11.5), TEXT2());
            job.wrap = egui::text::TextWrapping::truncate_at_width(right - left);
            let g = p.layout_job(job);
            p.galley(pos2(left, rect.center().y - g.size().y * 0.5), g, TEXT2());
        }
        clicked
    }
}

// Avoid constructing a galley for a multi-megabyte minified source line.
// Horizontal scrolling and copy still reach the original full line.
fn window(text: &str, offset: f32, width: f32, cw: f32) -> (&str, usize, bool) {
    if text.len() <= 8192 {
        return (text, 0, true);
    }
    let start = (offset / cw).floor() as usize;
    let first = start.saturating_sub(80);
    let end = start + (width.max(0.) / cw).ceil() as usize + 80;
    if text.is_ascii() && !text.contains('\t') {
        return (&text[first.min(text.len())..end.min(text.len())], first, end >= text.len());
    }
    let mut col = 0;
    let mut begin = None;
    for (i, c) in text.char_indices() {
        if col >= first && begin.is_none() {
            begin = Some((i, col));
        }
        if col >= end {
            let (byte, skipped) = begin.unwrap_or((i, col));
            return (&text[byte..i], skipped, false);
        }
        col += columns(c);
    }
    let (i, skipped) = begin.unwrap_or((text.len(), col));
    (&text[i..], skipped, true)
}

#[cfg(test)]
mod tests {
    use super::*;

    const PATCH: &str = "diff --git a/x.c b/x.c\n--- a/x.c\n+++ b/x.c\n@@ -1 +1 @@\n-\tint 速度 = 9600;\n+\tint 速度 = 115200;  \n@@ -123456 +123456 @@\n-old\n+new\n";

    #[test]
    fn index_tracks_hunks_and_utf8_ranges_without_changing_stage_input() {
        let content = DiffContent::prepare((PATCH.to_owned(), 1));
        assert_eq!(content.raw, PATCH);
        assert_eq!(content.staged_hunks, 1);
        assert_eq!((content.adds, content.dels), (2, 2));
        assert_eq!(content.index.hunks, [0, 3]);
        assert_eq!(content.index.digits, 6);
        assert_eq!(content.index.hunk_at(2), 0);
        assert_eq!(content.index.hunk_at(3), 1);
        let marked = |i: usize| content.index.marks(i).iter().map(|&(s, e)| &content.lines[i].text[s..e]).collect::<Vec<_>>();
        assert!(marked(1).contains(&"9600"));
        assert!(marked(2).contains(&"115200"));
        assert_eq!(
            GitView::hunk_patch(&content.raw, 1).unwrap(),
            "diff --git a/x.c b/x.c\n--- a/x.c\n+++ b/x.c\n@@ -123456 +123456 @@\n-old\n+new\n"
        );
    }

    #[test]
    fn register_actions_follow_the_aligned_change_not_another_hunk() {
        let raw = "@@ -1 +1 @@\n-#define GPIO_MODER 0x24\n+#define GPIO_MODER 0x2C\n@@ -14 +14 @@\n-X=1;\n+Y=2;\n";
        let content = DiffContent::prepare((raw.into(), 0));
        assert_eq!(content.index.registers.len(), 1);
        let (old, new, _) = &content.index.registers[0];
        assert_eq!((*old, *new), (1, 2));
        assert_eq!(content.raw, raw);
    }

    #[test]
    fn long_lines_keep_horizontal_access_to_last_column_without_laying_out_everything() {
        let line = format!("{}END", "\t中文".repeat(5000));
        let (start, skip, is_end) = window(&line, 0., 300., 8.);
        assert_eq!(skip, 0);
        assert!(start.len() < 512 && !is_end);
        let (last, skip, is_end) = window(&line, 40000. * 8., 300., 8.);
        assert!(skip > 39000 && last.ends_with("END") && is_end);
        let line = format!("{}END", "q".repeat(100000));
        let (last, _, is_end) = window(&line, 100000. * 8., 300., 8.);
        assert!(last.ends_with("END") && is_end);
        let patch = format!("@@ -1 +1 @@\n-{line}\n+{line}x\n");
        let content = DiffContent::prepare((patch, 0));
        assert_eq!(content.index.columns, 100004);
        assert!(content.index.marks.is_empty());
    }

    #[test]
    fn navigation_wraps_even_if_every_hunk_already_fits_the_view() {
        let ctx = egui::Context::default();
        crate::theme::load_fonts(&ctx);
        let c = DiffContent::prepare((PATCH.to_owned(), 0));
        let mut d = DiffView {
            scroll_to_blame: false,
            title: "HEAD".to_owned(),
            path: "x.c".to_owned(),
            lang: Lang::C,
            lines: c.lines,
            adds: c.adds,
            dels: c.dels,
            loading: false,
            err: None,
            index: c.index,
            raw: c.raw,
            work: None,
            staged_hunks: 0,
            reader: Reader {
                whitespace: true,
                ..Default::default()
            },
        };
        for width in [285., 940.] {
            d.reader.step(d.index.hunks.len(), false);
            assert_eq!(d.reader.current, 1);
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(pos2(0., 0.), vec2(width, 430.))),
                ..Default::default()
            };
            let _ = ctx.run(input, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    let mut code = None;
                    let mut stage = None;
                    assert!(!d.title_bar(ui, false, None, &mut code));
                    d.body(ui, 1, None, false, &mut code, &mut stage);
                    assert!(code.is_none() && stage.is_none());
                });
            });
            assert_eq!(d.reader.current, 1);
            d.reader.step(d.index.hunks.len(), true);
            assert_eq!(d.reader.current, 0);
        }
    }
}
