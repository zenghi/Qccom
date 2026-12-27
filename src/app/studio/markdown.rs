//! Markdown in untrusted model replies. Share the document parser, never the
//! document viewer: a reply cannot load images, open paths or navigate a URL.
use crate::{
    app::{draw_icon, icon_button, Icon},
    highlight::{self, Lang},
    i18n::t,
    theme::*,
    viewer::md::{self, Block},
};
use eframe::egui::{self, text::LayoutJob, vec2, Align, Color32, FontFamily, FontId, Label, Layout, RichText, TextFormat, Ui};
use regex_lite::Regex;
use std::{
    path::Path,
    sync::{Arc, OnceLock},
};

type Blocks = Arc<Vec<(usize, Block)>>;

#[derive(Default)]
struct Parser;
impl egui::cache::ComputerMut<&str, Option<Blocks>> for Parser {
    fn compute(&mut self, text: &str) -> Option<Blocks> {
        // Fall back to selectable source for huge transcripts or pathological
        // tables. Never silently discard a suffix, including a partial stream.
        if text.len() > 96 * 1024 || text.lines().take(1201).count() > 1200 || text.matches('|').take(1537).count() > 1536 {
            return None;
        }
        let mut blocks = md::parse(text);
        if blocks.len() > 512 {
            return None;
        }
        // Document paragraphs fold line breaks. Chat replies frequently contain
        // un-fenced serial transcripts, for which line breaks are significant.
        let lines: Vec<_> = text.lines().collect();
        for i in 0..blocks.len() {
            let end = blocks.get(i + 1).map_or(lines.len(), |v| v.0);
            let (start, block) = &mut blocks[i];
            match block {
                Block::Para(s) if end > *start + 1 => *s = lines[*start..end].join("\n").trim_end().to_owned(),
                // Keep the literal reference, including its complete URL, without
                // decoding an image or hiding the destination behind its alt text.
                Block::Image(_, target) => *target = lines[*start].to_owned(),
                _ => (),
            }
        }
        Some(Arc::new(blocks))
    }
}

struct Typography {
    body: f32,
    strong: FontFamily,
}
impl Typography {
    fn new(ui: &Ui) -> Self {
        let strong = bold();
        let loaded = ui.fonts(|f| f.families().contains(&strong));
        Self {
            body: egui::TextStyle::Body.resolve(ui.style()).size.max(13.),
            strong: if loaded { strong } else { FontFamily::Proportional },
        }
    }
    fn job(&self, text: &str, size: f32, color: Color32, strong: bool) -> LayoutJob {
        // Keep one shaped, selectable paragraph per block. Unclosed delimiters
        // in streaming text stay literal until the closing delimiter arrives.
        static INLINE: OnceLock<Regex> = OnceLock::new();
        let parser = INLINE.get_or_init(|| Regex::new(r"`[^`\n]+`|\*\*[^*\n]+\*\*|__[^_\n]+__|~~[^~\n]+~~|\*[^*\n]+\*|!?\[[^\]\n]+\]\([^\n)]+\)").unwrap());
        let base = TextFormat {
            font_id: FontId::new(size, if strong { self.strong.clone() } else { FontFamily::Proportional }),
            line_height: Some((size * 1.48).round()),
            color,
            ..Default::default()
        };
        let mut out = LayoutJob::default();
        let mut last = 0;
        for m in parser.find_iter(text).take(256) {
            if last < m.start() {
                out.append(&text[last..m.start()], 0., base.clone());
            }
            let token = m.as_str();
            let mut fmt = base.clone();
            let content = if token.starts_with('`') {
                fmt.font_id = FontId::monospace((size - 0.5).max(12.));
                fmt.color = ink(ACCENT());
                fmt.background = ACCENT().gamma_multiply(0.10);
                &token[1..token.len() - 1]
            } else if token.starts_with("**") || token.starts_with("__") {
                fmt.font_id.family = self.strong.clone();
                fmt.color = TEXT();
                &token[2..token.len() - 2]
            } else if token.starts_with("~~") {
                fmt.strikethrough = st(1., TEXT3());
                fmt.color = TEXT2();
                &token[2..token.len() - 2]
            } else if token.starts_with('*') {
                let inner = &token[1..token.len() - 1];
                if inner.trim() != inner {
                    // Preserve arithmetic such as 115200 * 60 * 30 in replies.
                    token
                } else {
                    fmt.italics = true;
                    inner
                }
            } else if let Some((caption, target)) = token.trim_start_matches('!').strip_prefix('[').and_then(|s| s.strip_suffix(')')).and_then(|s| s.split_once("](")) {
                fmt.color = ink(ACCENT());
                out.append(caption, 0., fmt.clone());
                if target != caption {
                    fmt.color = TEXT2();
                    out.append(&format!(" ({target})"), 0., fmt);
                }
                last = m.end();
                continue;
            } else {
                token
            };
            out.append(content, 0., fmt);
            last = m.end();
        }
        if last < text.len() {
            out.append(&text[last..], 0., base);
        }
        out
    }
    fn prose(&self, ui: &mut Ui, text: &str, color: Color32) {
        ui.add(Label::new(self.job(text, self.body, color, false)).wrap().selectable(true));
    }
}

fn language(tag: &str) -> Lang {
    match tag.to_ascii_lowercase().as_str() {
        "rust" => Lang::Rust,
        "python" | "python3" => Lang::Python,
        "javascript" | "typescript" => Lang::Js,
        "shell" | "powershell" => Lang::Shell,
        "make" | "makefile" => Lang::Make,
        "verilog" | "systemverilog" => Lang::Verilog,
        "kconfig" => Lang::Kconfig,
        "html" => Lang::Xml,
        ext => Lang::from_path(Path::new(&format!("snippet.{ext}"))),
    }
}

fn code(ui: &mut Ui, style: &Typography, info: &str, body: &str) {
    let tag = info.split_whitespace().next().filter(|s| s.len() < 32).unwrap_or("");
    let checksum = tag.eq_ignore_ascii_case("SHA-256") && body.len() == 64 && body.bytes().all(|b| b.is_ascii_hexdigit());
    egui::Frame::new().fill(BG1()).stroke(st(1., LINE())).corner_radius(9.).inner_margin(10).show(ui, |ui| {
        ui.set_width(ui.available_width());
        let copied = ui.id().with("copied");
        let now = ui.input(|i| i.time);
        ui.horizontal(|ui| {
            let (r, _) = ui.allocate_exact_size(vec2(16., 16.), egui::Sense::hover());
            draw_icon(ui.painter(), r, Icon::Code, ACCENT());
            let caption = if tag.is_empty() { t("代码") } else { tag };
            let width = (ui.available_width() - 42.).clamp(24., 132.);
            ui.add_sized([width, 19.], Label::new(RichText::new(caption).size(12.).color(TEXT2())).truncate());
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if icon_button(ui, Icon::Copy, if checksum { t("复制校验值") } else { t("复制代码") }, false).clicked() {
                    ui.ctx().copy_text(body.to_owned());
                    ui.data_mut(|d| d.insert_temp(copied, now));
                    ui.ctx().request_repaint_after(std::time::Duration::from_millis(1100));
                }
                if ui.available_width() > 76. && ui.data(|d| d.get_temp::<f64>(copied)).is_some_and(|v| now - v < 1.05) {
                    ui.small(RichText::new(t("已复制")).color(OK()));
                }
            });
        });
        ui.separator();
        let font = FontId::monospace((style.body - 0.5).max(12.));
        if !checksum && body.len() <= 16 * 1024 {
            let mut job = highlight::layout(body, language(tag), font);
            for part in &mut job.sections {
                part.format.line_height = Some((style.body * 1.44).round());
            }
            ui.add(Label::new(job).wrap().selectable(true));
        } else {
            ui.add(Label::new(RichText::new(body).font(font)).wrap().selectable(true));
        }
    });
}

// Pre-shape each label separately. With Ui::columns egui justifies the
// individual lines of wrapped text, even stretching the digits of a date.
fn cell(ui: &Ui, mut job: LayoutJob, width: f32) -> Arc<egui::Galley> {
    job.wrap.max_width = width.max(1.);
    ui.fonts(|fonts| fonts.layout_job(job))
}

fn compact_row(ui: &mut Ui, style: &Typography, head: &[String], row: &[String]) {
    let value = |i| row.get(i).map(String::as_str).filter(|s| !s.is_empty()).unwrap_or("—");
    let width = (ui.available_width() - 1.).max(1.);
    let mut primary = style.job(value(0), style.body, TEXT(), true);
    // The entire path is often inline code. It already has its own line.
    if let [section] = primary.sections.as_mut_slice() {
        section.format.background = Color32::TRANSPARENT;
    }
    ui.spacing_mut().item_spacing.y = 3.;
    ui.add(Label::new(cell(ui, primary, width)).selectable(true));
    // A size and a timestamp should travel with their labels when the panel
    // shrinks. Only a pair wider than a whole row needs a stacked label.
    let size = (style.body - 1.).max(12.);
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(16., 3.);
        ui.spacing_mut().interact_size.y = size;
        for i in 1..head.len().max(row.len()) {
            let key = head.get(i).map(String::as_str).unwrap_or("");
            let name = cell(ui, style.job(key, size, TEXT2(), false), width);
            let data = cell(ui, style.job(value(i), size, TEXT(), false), width);
            let pair = name.size().x + 6. + data.size().x;
            let layout = if pair <= width { Layout::left_to_right(Align::Center) } else { Layout::top_down(Align::Min) };
            ui.allocate_ui_with_layout(vec2(pair.min(width), data.size().y), layout, |ui| {
                ui.spacing_mut().item_spacing = vec2(6., 1.);
                if !key.is_empty() {
                    ui.add(Label::new(name).selectable(true));
                }
                ui.add(Label::new(data).selectable(true));
            });
        }
    });
}

const CELL_GAP: f32 = 12.;

// Share unused space from short columns with longer ones, e.g. file sizes
// with paths. Sample only the first few rows so large reports stay cheap.
fn column_widths(ui: &Ui, style: &Typography, head: &[String], rows: &[Vec<String>], count: usize, room: f32) -> Vec<f32> {
    let avg = room / count as f32;
    let mut widths = vec![avg * 0.5; count];
    for (i, row) in std::iter::once(head).chain(rows.iter().take(8).map(Vec::as_slice)).enumerate() {
        for (w, text) in widths.iter_mut().zip(row) {
            let job = style.job(text, (style.body - 0.5).max(12.), TEXT(), i == 0);
            *w = w.max(cell(ui, job, avg * 2.).size().x.ceil() + 2.);
        }
    }
    let spare: f32 = widths.iter().map(|w| (avg - w).max(0.)).sum();
    let need: f32 = widths.iter().map(|w| (w - avg).max(0.)).sum();
    let shift = need.min(spare);
    for w in &mut widths {
        let total = if *w > avg { need } else { spare };
        *w = avg + (*w - avg) * shift / total.max(1.);
    }
    widths
}

// Keep small comparison tables in columns when every cell actually
// fits. Limit shaping work for untrusted, potentially long model replies.
fn fitted_columns(ui: &Ui, style: &Typography, head: &[String], rows: &[Vec<String>], count: usize, room: f32) -> Option<Vec<f32>> {
    if count > 4 || rows.len() > 12 || room < style.body * 3. * count as f32 || head.len() != count {
        return None;
    }
    let mut widths = vec![style.body * 2.5; count];
    for (i, row) in std::iter::once(head).chain(rows.iter().map(Vec::as_slice)).enumerate() {
        if row.len() != count {
            return None;
        }
        for (width, text) in widths.iter_mut().zip(row) {
            if text.len() > 96 {
                return None;
            }
            let galley = cell(ui, style.job(text, (style.body - 0.5).max(12.), TEXT(), i == 0), room);
            if galley.rows.len() > 1 {
                return None;
            }
            *width = width.max(galley.size().x.ceil() + 3.);
        }
    }
    let spare = room - widths.iter().sum::<f32>();
    if spare < 0. {
        return None;
    }
    for width in &mut widths {
        *width += spare / count as f32;
    }
    Some(widths)
}

fn table(ui: &mut Ui, style: &Typography, head: &[String], rows: &[Vec<String>]) {
    let count = rows.iter().map(Vec::len).fold(head.len(), usize::max).max(1);
    if rows.is_empty() {
        // A streaming reply can pause between the header and the first row.
        style.prose(ui, &head.join(" | "), ink(ACCENT()));
        return;
    }
    // Ragged tables and pathological labels should not multiply one very
    // long row by every other row. Preserve the source values in this case.
    if count > 12 || count * rows.len() > 1200 || head.iter().map(String::len).sum::<usize>() * rows.len() > 96 * 1024 {
        for row in std::iter::once(head).chain(rows.iter().map(Vec::as_slice)) {
            style.prose(ui, &row.join(" | "), TEXT());
        }
        return;
    }
    egui::Frame::new().stroke(st(1., LINE())).corner_radius(8.).inner_margin(1).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.spacing_mut().item_spacing = vec2(CELL_GAP, 0.);
        let inner = (ui.available_width() - 18.).max(1.);
        let room = inner - CELL_GAP * (count - 1) as f32;
        let min_column = style.body * if count == 2 { 7.5 } else { 10. };
        let narrow = count > 1 && room < min_column * count as f32;
        let fitted = if narrow { fitted_columns(ui, style, head, rows, count, room) } else { None };
        let compact = narrow && fitted.is_none();
        // In a compact list the first heading spans the list. The other
        // headings appear beside their values in each record.
        let widths = fitted.unwrap_or_else(|| if compact { vec![inner] } else { column_widths(ui, style, head, rows, count, room) });
        for (i, row) in std::iter::once(head).chain(rows.iter().map(Vec::as_slice)).enumerate() {
            let bg = if i == 0 {
                ACCENT().gamma_multiply(0.12)
            } else if i % 2 == 0 {
                BG2().gamma_multiply(0.6)
            } else {
                Color32::TRANSPARENT
            };
            egui::Frame::new().fill(bg).inner_margin(egui::Margin::symmetric(9, 6)).show(ui, |ui| {
                ui.set_width(ui.available_width());
                if compact && i > 0 {
                    compact_row(ui, style, head, row);
                    return;
                }
                let size = (style.body - 0.5).max(12.);
                ui.horizontal_top(|ui| {
                    for (&w, text) in widths.iter().zip(row) {
                        let job = style.job(text, size, if i == 0 { ink(ACCENT()) } else { TEXT() }, i == 0);
                        let galley = cell(ui, job, w);
                        let h = galley.size().y;
                        ui.allocate_ui_with_layout(vec2(w, h), Layout::top_down(Align::Min), |ui| {
                            ui.set_width(w);
                            ui.add(Label::new(galley).selectable(true));
                        });
                    }
                });
            });
        }
    });
}

pub(crate) fn render(ui: &mut Ui, text: &str) {
    if text.trim().is_empty() {
        return;
    }
    type Cache = egui::cache::FrameCache<Option<Blocks>, Parser>;
    let Some(blocks) = ui.ctx().memory_mut(|m| m.caches.cache::<Cache>().get(text)) else {
        ui.add(Label::new(text).wrap().selectable(true));
        return;
    };
    let style = Typography::new(ui);
    ui.scope(|ui| {
        ui.spacing_mut().item_spacing.y = 6.;
        for (i, (line, block)) in blocks.iter().enumerate() {
            ui.push_id(("ai-md", line), |ui| match block {
                Block::Heading(level, title) => {
                    if i != 0 {
                        ui.add_space(if *level <= 2 { 7. } else { 4. });
                    }
                    let scale = match level {
                        1 => 1.48,
                        2 => 1.30,
                        3 => 1.17,
                        _ => 1.06,
                    };
                    ui.add(Label::new(style.job(title, (style.body * scale).round(), TEXT(), true)).wrap().selectable(true));
                    if *level == 1 {
                        ui.separator();
                    }
                }
                Block::Para(s) => style.prose(ui, s, TEXT()),
                Block::Item(indent, num, done, s) => {
                    ui.horizontal_top(|ui| {
                        ui.add_space((*indent as f32 * 14.).min(ui.available_width() * 0.3));
                        let (symbol, color) = match (done, num) {
                            (Some(true), _) => ("✓".to_owned(), OK()),
                            (Some(false), _) => ("○".to_owned(), TEXT2()),
                            (None, Some(n)) => (format!("{n}."), ACCENT()),
                            _ => ("•".to_owned(), ACCENT()),
                        };
                        ui.label(RichText::new(symbol).size(style.body).color(ink(color)));
                        ui.vertical(|ui| style.prose(ui, s, if *done == Some(true) { TEXT2() } else { TEXT() }));
                    });
                }
                Block::Code(info, body) => code(ui, &style, info, body),
                Block::Quote(s) => {
                    let rect = egui::Frame::new()
                        .fill(ACCENT().gamma_multiply(0.055))
                        .corner_radius(7.)
                        .inner_margin(egui::Margin::symmetric(12, 8))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            style.prose(ui, s, TEXT2());
                        })
                        .response
                        .rect;
                    ui.painter().vline(rect.left() + 2., (rect.top() + 5.)..=(rect.bottom() - 5.), st(2.5, ACCENT().gamma_multiply(0.78)));
                }
                Block::Table(head, rows) => table(ui, &style, head, rows),
                Block::Image(_, raw) => {
                    ui.add(Label::new(RichText::new(raw).color(TEXT2()).monospace()).wrap().selectable(true));
                }
                Block::Hr => {
                    ui.separator();
                }
            });
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::cache::ComputerMut;
    #[test]
    fn stream_preserves_lines_indentation_and_languages() {
        let blocks = Parser.compute("RX 28 B\n+CSQ: 27,99\nOK\n\n```rust\n    let x = 2;").unwrap();
        assert_eq!(blocks[0].1, Block::Para("RX 28 B\n+CSQ: 27,99\nOK".into()));
        assert_eq!(blocks[1].1, Block::Code("rust".into(), "    let x = 2;".into()));
        assert_eq!(language("rust"), Lang::Rust);
        assert_eq!(language("C++"), Lang::C);
        assert_eq!(language("python"), Lang::Python);
        assert!(Parser.compute(&"a|".repeat(3000)).is_none());
        assert!(Parser.compute(&"a".repeat(120000)).is_none());
    }
    #[test]
    fn inert_inline_content_keeps_url_and_unclosed_markers() {
        let style = Typography {
            body: 14.,
            strong: FontFamily::Proportional,
        };
        let job = style.job("**QCCOM** `AT+CSQ` ~~old~~ [guide](file:///tmp/x) **partial", 14., TEXT(), false);
        assert_eq!(job.text, "QCCOM AT+CSQ old guide (file:///tmp/x) **partial");
        assert_eq!(job.sections[2].format.font_id.family, FontFamily::Monospace);
        assert!(job.sections[4].format.strikethrough.width > 0.);
        assert_eq!(style.job("115200 * 60 * 30", 14., TEXT(), false).text, "115200 * 60 * 30");
    }
    // The app builds egui without default fonts. Install only bundled fonts,
    // otherwise every measured string is zero pixels wide in headless tests.
    fn test_context() -> egui::Context {
        let ctx = egui::Context::default();
        let mut fonts = egui::FontDefinitions::empty();
        for (family, name, bytes) in [
            (FontFamily::Proportional, "inter", include_bytes!("../../../assets/Inter-Regular.ttf").as_slice()),
            (FontFamily::Monospace, "mono", include_bytes!("../../../assets/JetBrainsMono-Regular.ttf").as_slice()),
            (bold(), "bold", include_bytes!("../../../assets/Inter-SemiBold.ttf").as_slice()),
        ] {
            fonts.font_data.insert(name.into(), Arc::new(egui::FontData::from_static(bytes)));
            fonts.families.insert(family, vec![name.into()]);
        }
        ctx.set_fonts(fonts);
        ctx
    }
    fn table_text(text: &str, width: f32, light: bool) -> Vec<(String, egui::Rect, usize)> {
        let ctx = test_context();
        ctx.set_visuals(if light { egui::Visuals::light() } else { egui::Visuals::dark() });
        let raw = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, vec2(width, 2400.))),
            ..Default::default()
        };
        let out = ctx.run(raw, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                let w = ui.available_width();
                render(ui, text);
                assert!(ui.min_rect().width() <= w + 2., "{w} {:?}", ui.min_rect());
            });
        });
        assert!(out.platform_output.commands.is_empty());
        let mut result = Vec::new();
        for shape in out.shapes {
            if let egui::Shape::Text(t) = shape.shape {
                let rect = egui::Rect::from_min_size(t.pos, t.galley.size());
                assert!(shape.clip_rect.expand(1.).contains_rect(rect), "{width} {:?} {:?} {}", rect, shape.clip_rect, t.galley.text());
                assert!(!t.galley.elided);
                result.push((t.galley.text().into(), rect, t.galley.rows.len()));
            }
        }
        result
    }

    #[test]
    fn comparison_metrics_keep_aligned_columns_when_they_fit_the_dock() {
        let text = "|Pane|Main|Side|\n|---|---|---|\n|Source|MQTT|Serial|\n|RX / TX|92 / 14|15 / 2|\n|Last RX|18:20:11.040|18:20:20.430|";
        for light in [true, false] {
            let cells = table_text(text, 366., light);
            let get = |s: &str| cells.iter().find(|(a, _, _)| a == s).unwrap().1;
            for (name, first, second) in [("Source", "MQTT", "Serial"), ("RX / TX", "92 / 14", "15 / 2"), ("Last RX", "18:20:11.040", "18:20:20.430")] {
                assert!((get(name).top() - get(first).top()).abs() < 1.);
                assert!(get(first).left() > get(name).right() && get(first).right() < get(second).left());
                assert!((get(first).left() - get("Main").left()).abs() < 1.);
            }
            assert_eq!(cells.iter().filter(|(a, _, _)| a == "Main").count(), 1);
            let compact = table_text(text, 195., light);
            assert_eq!(compact.iter().filter(|(a, _, _)| a == "Main").count(), 3);
        }
    }

    #[test]
    fn file_rows_reflow_without_splitting_the_timestamp_or_losing_fields() {
        let text = "| Relative path | Size | Modified |\n|---|---|---|\n| `logs/device-reconnect-with-checks.csv` | 12 B | 2026-12-26 23:22 |\n| `测试用例.xlsx` | 2048 B | 2026-12-27 00:30 |";
        for light in [true, false] {
            for width in [232., 366., 820.] {
                let cells = table_text(text, width, light);
                let get = |name: &str| cells.iter().find(|(s, _, _)| s == name).unwrap_or_else(|| panic!("missing {name}"));
                let path = get("logs/device-reconnect-with-checks.csv").1;
                let bytes = get("12 B").1;
                let (_, stamp, lines) = get("2026-12-26 23:22");
                assert_eq!(*lines, 1);
                assert!(get("测试用例.xlsx").1.top() >= stamp.bottom() - 1.);
                assert!(!bytes.shrink(1.).intersects(*stamp));
                if width < 400. {
                    assert!(bytes.top() >= path.bottom() - 1.);
                    assert!(stamp.top() >= path.bottom() - 1.);
                    assert_eq!(cells.iter().filter(|(s, _, _)| s == "Modified").count(), 2);
                } else {
                    assert!((bytes.top() - path.top()).abs() < 1.);
                    assert!((stamp.top() - path.top()).abs() < 1.);
                    assert!(bytes.left() >= path.right());
                    assert_eq!(cells.iter().filter(|(s, _, _)| s == "Modified").count(), 1);
                }
            }
        }
    }

    #[test]
    fn compact_tables_keep_ragged_cells_and_inert_links() {
        let text = format!("|Device|Status|Guide|Notes|\n|---|---|---|---|\n|Receiver|OK|[local](file:///tmp/test)|{}|\n|Other|?", "A".repeat(96));
        let cells = table_text(&text, 244., false);
        assert!(cells.iter().any(|(s, _, _)| s == "local (file:///tmp/test)"));
        assert!(cells.iter().any(|(s, _, lines)| s.len() == 96 && *lines > 1));
        assert!(cells.iter().any(|(s, _, _)| s == "Other"));
    }

    #[test]
    fn a_streamed_header_is_readable_before_and_after_the_first_row() {
        let head = "| Interface | IPv4 | MAC | State | Type | Host | Metric | Scope |\n|---|---|---|---|---|---|---|---|";
        let complete = format!("{head}\n| Ethernet | 192.0.2.12 | 00-00-5E-00-53-23 | Cached | LAN | Example | 23 | Current |");
        for width in [181., 300., 430., 572., 1100., 1520.] {
            let initial = table_text(head, width, false);
            assert!(initial.iter().any(|(s, _, _)| s.contains("Scope")));
            let cells = table_text(&complete, width, false);
            assert!(cells.iter().any(|(s, r, _)| s == "Current" && r.width() > 1.));
            for (i, (text, r, _)) in cells.iter().enumerate() {
                for (other, s, _) in &cells[..i] {
                    assert!(!r.shrink(0.5).intersects(s.shrink(0.5)), "width {width}, {text} {r:?} vs {other} {s:?}");
                }
            }
        }
    }

    #[test]
    fn narrow_and_full_width_keep_long_code_and_tables_contained() {
        let text=format!("# Header\n## 子标题\n> Note\n- [x] **Bold**\n1. Item\n\n|Name|Value|Scope|Detail|\n|---|---|---|---|\n|`AT`|27|99|{}|\n\n```python\nx='{}'\n```\n![x](https://example.invalid/no.png)\n[local](file:///tmp/test)","A".repeat(64),"A".repeat(720));
        for width in [232., 360., 890.] {
            let ctx = test_context();
            let raw = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, vec2(width, 2400.))),
                ..Default::default()
            };
            let out = ctx.run(raw, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    let w = ui.available_width();
                    render(ui, &text);
                    assert!(ui.min_rect().width() <= w + 2., "{w} {:?}", ui.min_rect());
                });
            });
            assert!(out.platform_output.commands.is_empty());
        }
    }
}
