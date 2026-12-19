//! On-demand reader for the two bundled guides. Only the selected language
//! is inflated. The tour owns the parsed text and its search index.
use crate::{i18n, theme::*};
use eframe::egui::{self, text::LayoutJob, vec2, Color32, FontId, TextFormat, Ui};
use std::ops::Range;

pub(super) struct Manual(Vec<Chapter>);

struct Chapter {
    title: String,
    subheading: bool,
    index: String,
    body: Vec<Block>,
}

enum Block {
    Text(Line),
    Item { nested: bool, marker: String, text: Line },
    Code(Line),
    Table(Vec<Vec<Line>>),
}

#[derive(Clone, Copy, PartialEq)]
enum Style {
    Body,
    Strong,
    Emphasis,
    Code,
}

#[derive(Default)]
struct Line {
    text: String,
    // End offsets always refer to the displayed text, with Markdown removed.
    runs: Vec<(usize, Style)>,
}

impl Line {
    fn push(&mut self, value: &str, kind: Style) {
        if value.is_empty() {
            return;
        }
        self.text.push_str(value);
        if let Some((end, previous)) = self.runs.last_mut() {
            if *previous == kind {
                *end = self.text.len();
                return;
            }
        }
        self.runs.push((self.text.len(), kind));
    }

    // The guides use a small Markdown subset. Keep fenced and inline code
    // literal, including backslashes, doubled backticks and punctuation.
    fn parse(mut s: &str) -> Self {
        let mut line = Self::default();
        while !s.is_empty() {
            if let Some(tail) = s.strip_prefix('\\') {
                if tail.starts_with(['\\', '`', '|', '*', '[', ']']) {
                    line.push(&tail[..1], Style::Body);
                    s = &tail[1..];
                    continue;
                }
            }
            let image = s.starts_with("![");
            if image || s.starts_with('[') {
                let tail = &s[(if image { 2 } else { 1 })..];
                if let Some((name, to)) = tail.split_once("](") {
                    if let Some((url, rest)) = to.split_once(')') {
                        if !image {
                            line.push(name, Style::Emphasis);
                            if url != name && url.starts_with("https://") {
                                line.push(" (", Style::Body);
                                line.push(url, Style::Code);
                                line.push(")", Style::Body);
                            }
                        }
                        s = rest;
                        continue;
                    }
                }
            }
            let tag = ["``", "`", "**", "*"].into_iter().find(|m| s.starts_with(*m));
            if let Some(tag) = tag {
                if let Some((word, rest)) = s[tag.len()..].split_once(tag) {
                    match tag {
                        "``" | "`" => line.push(word.trim_matches(' '), Style::Code),
                        "**" if word.starts_with('`') && word.ends_with('`') => line.push(word.trim_matches('`'), Style::Code),
                        "**" => line.push(word, Style::Strong),
                        _ => line.push(word, Style::Emphasis),
                    }
                    s = rest;
                    continue;
                }
            }
            let n = s.chars().next().unwrap().len_utf8();
            line.push(&s[..n], Style::Body);
            s = &s[n..];
        }
        line
    }
}

fn cells(row: &str) -> Vec<Line> {
    let mut cells = Vec::new();
    let mut start = 0;
    let mut code = false;
    let row = row.trim_matches('|');
    for (i, ch) in row.char_indices() {
        match ch {
            '`' if !row[..i].ends_with('\\') => code = !code,
            '|' if !code && !row[..i].ends_with('\\') => {
                cells.push(Line::parse(row[start..i].trim()));
                start = i + 1;
            }
            _ => {}
        }
    }
    cells.push(Line::parse(row[start..].trim()));
    cells
}

impl Manual {
    pub(super) fn new() -> Self {
        Self::load(matches!(i18n::LANGS[i18n::current()].0, "zh-CN" | "zh-TW"))
    }

    fn load(chinese: bool) -> Self {
        let data: &[u8] = if chinese {
            include_bytes!(concat!(env!("OUT_DIR"), "/manual-zh.deflate"))
        } else {
            include_bytes!(concat!(env!("OUT_DIR"), "/manual-en.deflate"))
        };
        let source = miniz_oxide::inflate::decompress_to_vec(data).expect("bundled user guide");
        Self::parse(std::str::from_utf8(&source).expect("UTF-8 user guide"))
    }

    fn parse(source: &str) -> Self {
        let mut chapters = Vec::new();
        let mut lines = source.lines().peekable();
        while let Some(raw) = lines.next() {
            let s = raw.trim();
            if s.is_empty() {
                continue;
            }
            if let Some(title) = s.strip_prefix("## ").or_else(|| s.strip_prefix("### ")) {
                chapters.push(Chapter {
                    title: title.trim().to_owned(),
                    subheading: s.starts_with("### "),
                    index: title.to_lowercase(),
                    body: Vec::new(),
                });
                continue;
            }
            // Skip the document title, language switcher and table of contents.
            let Some(chapter) = chapters.last_mut() else { continue };
            let block = if s.starts_with("```") {
                let mut code = Line::default();
                for row in lines.by_ref() {
                    if row.trim().starts_with("```") {
                        break;
                    }
                    if !code.text.is_empty() {
                        code.push("\n", Style::Code);
                    }
                    code.push(row, Style::Code);
                }
                Block::Code(code)
            } else if s.starts_with('|') && lines.peek().is_some_and(|r| r.contains("---") && r.trim_start().starts_with('|')) {
                lines.next();
                let mut rows = vec![cells(s)];
                while let Some(row) = lines.next_if(|r| r.trim_start().starts_with('|')) {
                    rows.push(cells(row.trim()));
                }
                Block::Table(rows)
            } else if let Some(text) = s.strip_prefix("- ").or_else(|| s.strip_prefix("* ")) {
                Block::Item {
                    nested: raw.len() > raw.trim_start().len(),
                    marker: "•".into(),
                    text: Line::parse(text),
                }
            } else if let Some((n, text)) = s.split_once(". ").filter(|(n, _)| n.parse::<u16>().is_ok()) {
                Block::Item {
                    nested: false,
                    marker: format!("{n}."),
                    text: Line::parse(text),
                }
            } else {
                let line = Line::parse(s);
                if line.text.trim().is_empty() {
                    continue;
                }
                Block::Text(line)
            };
            let mut index = |line: &Line| {
                chapter.index.push('\n');
                chapter.index.push_str(&line.text.to_lowercase());
            };
            match &block {
                Block::Code(text) | Block::Text(text) | Block::Item { text, .. } => index(text),
                Block::Table(rows) => rows.iter().flatten().for_each(index),
            }
            chapter.body.push(block);
        }
        Self(chapters)
    }

    pub(super) fn len(&self) -> usize {
        self.0.len()
    }

    pub(super) fn title(&self, index: usize) -> &str {
        self.0.get(index).map_or("", |c| c.title.as_str())
    }

    pub(super) fn subheading(&self, index: usize) -> bool {
        self.0.get(index).is_some_and(|c| c.subheading)
    }

    pub(super) fn matches(&self, index: usize, query: &str) -> bool {
        self.0
            .get(index)
            .is_some_and(|chapter| query.to_lowercase().split_whitespace().all(|word| chapter.index.contains(word)))
    }

    pub(super) fn draw(&self, ui: &mut Ui, index: usize, query: &str) {
        let Some(chapter) = self.0.get(index) else { return };
        let query = query.to_lowercase();
        let words: Vec<_> = query.split_whitespace().collect();
        ui.scope(|ui| {
            ui.spacing_mut().item_spacing = vec2(6., 8.);
            for block in &chapter.body {
                match block {
                    Block::Text(line) => line.draw(ui, &words, Style::Body),
                    Block::Item { nested, marker, text } => {
                        ui.horizontal_top(|ui| {
                            if *nested {
                                ui.add_space(13.);
                            }
                            let (r, _) = ui.allocate_exact_size(vec2(16., 21.), egui::Sense::hover());
                            ui.painter().text(r.center(), egui::Align2::CENTER_CENTER, marker.as_str(), FontId::new(13., bold()), ACCENT());
                            ui.vertical(|ui| text.draw(ui, &words, Style::Body));
                        });
                    }
                    Block::Code(code) => {
                        egui::Frame::new().fill(BG0()).stroke(st(1., LINE())).inner_margin(9).corner_radius(7.).show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            code.draw(ui, &words, Style::Code);
                        });
                    }
                    Block::Table(rows) => table(ui, rows, &words),
                }
            }
        });
    }
}

// Map case-folded matches back to UTF-8 source offsets. An uppercase letter
// can change byte width when lowercased. One hit may span several style runs.
fn matches_in(text: &str, words: &[&str]) -> Vec<Range<usize>> {
    if words.is_empty() {
        return Vec::new();
    }
    let mut lower = String::with_capacity(text.len());
    let mut offsets = Vec::with_capacity(text.len());
    for (byte, ch) in text.char_indices() {
        lower.extend(ch.to_lowercase());
        offsets.resize(lower.len(), byte);
    }
    let mut hits = Vec::new();
    for &word in words {
        if word.is_empty() {
            continue;
        }
        for (start, _) in lower.match_indices(word) {
            let last = offsets[start + word.len() - 1];
            let end = last + text[last..].chars().next().unwrap().len_utf8();
            hits.push(offsets[start]..end);
        }
    }
    hits.sort_unstable_by_key(|h| h.start);
    hits
}

impl Line {
    fn draw(&self, ui: &mut Ui, words: &[&str], default: Style) {
        let mut job = LayoutJob::default();
        let hits = matches_in(&self.text, words);
        let mut hits = hits.iter().peekable();
        let mut start = 0;
        for &(end, kind) in &self.runs {
            let kind = if kind == Style::Body { default } else { kind };
            let (font_id, color) = match kind {
                Style::Body => (FontId::proportional(13.5), TEXT()),
                Style::Strong => (FontId::new(13.5, bold()), TEXT()),
                Style::Emphasis => (FontId::proportional(13.5), ink(ACCENT())),
                Style::Code => (FontId::monospace(12.5), ink(VIOLET())),
            };
            let background = if kind == Style::Code && default != Style::Code {
                BG2().lerp_to_gamma(VIOLET(), 0.09)
            } else {
                Color32::TRANSPARENT
            };
            let normal = TextFormat {
                font_id,
                color,
                background,
                line_height: Some(21.),
                ..Default::default()
            };
            while start < end {
                while hits.peek().is_some_and(|h| h.end <= start) {
                    hits.next();
                }
                let (next, matched) = match hits.peek() {
                    Some(h) if h.start <= start => (end.min(h.end), true),
                    Some(h) => (end.min(h.start), false),
                    None => (end, false),
                };
                let mut format = normal.clone();
                if matched {
                    format.background = FIND_BG();
                    format.color = FIND_FG();
                }
                job.append(&self.text[start..next], 0., format);
                start = next;
            }
        }
        ui.add(egui::Label::new(job).wrap().selectable(true));
    }
}

fn table(ui: &mut Ui, rows: &[Vec<Line>], words: &[&str]) {
    let Some(header) = rows.first() else { return };
    let cols = header.len();
    let stacked = cols > 2 && ui.available_width() < 420.;
    let keys = matches!(header[0].text.as_str(), "Keys" | "按键" | "快捷键");
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = 2.;
        for (i, row) in rows.iter().enumerate() {
            if stacked && i == 0 {
                continue;
            }
            let fill = match i {
                0 => BG2().lerp_to_gamma(ACCENT(), 0.10),
                _ if i % 2 == 0 => BG2(),
                _ => BG1(),
            };
            egui::Frame::new().fill(fill).inner_margin(6).corner_radius(4.).show(ui, |ui| {
                ui.set_width(ui.available_width());
                if stacked {
                    for (j, cell) in row.iter().enumerate() {
                        if let Some(label) = header.get(j) {
                            label.draw(ui, words, Style::Emphasis);
                        }
                        cell.draw(ui, words, if j == 0 { Style::Strong } else { Style::Body });
                    }
                } else {
                    ui.horizontal_top(|ui| {
                        let gaps = row.len().saturating_sub(1) as f32 * ui.spacing().item_spacing.x;
                        let width = (ui.available_width() - gaps).max(1.);
                        for (j, cell) in row.iter().enumerate() {
                            let share = match row.len() {
                                2 => [0.38, 0.62][j],
                                3 => [0.22, 0.34, 0.44][j],
                                n => 1. / n as f32,
                            };
                            let style = if i == 0 {
                                Style::Strong
                            } else if j == 0 && keys {
                                Style::Code
                            } else if j == 0 {
                                Style::Strong
                            } else {
                                Style::Body
                            };
                            let w = (width * share).floor();
                            ui.allocate_ui_with_layout(vec2(w, 0.), egui::Layout::top_down(egui::Align::Min), |ui| {
                                ui.set_width(w);
                                cell.draw(ui, words, style);
                            });
                        }
                    });
                }
            });
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bundled_guides_contain_searchable_chapters() {
        for chinese in [false, true] {
            let manual = Manual::load(chinese);
            assert!(manual.len() >= 50);
            assert!((0..manual.len()).any(|i| manual.subheading(i)));
            assert!((0..manual.len()).any(|i| manual.matches(i, "mqtt QoS")));
            assert!((0..manual.len()).any(|i| manual.matches(i, "Ctrl+Shift+T")));
            assert!(manual.0.iter().all(|chapter| !chapter.index.contains("![") && !chapter.index.contains("](gif/")));
            assert!(!manual.matches(manual.len(), ""));
        }
    }

    #[test]
    fn guide_strips_markup_but_keeps_shortcuts_code_and_table_contents() {
        let source = r#"# Contents
- [Title](#title)

## Port
1. **Press** `` Ctrl+` `` on `COM3`
![Image](never-loaded.gif)

### 设置
| Keys | Command |
|---|---|
| Ctrl+\\ | *Split* |
| F1 | `A|B` |

```rust
## literal
  print("*");
```"#;
        let manual = Manual::parse(source);
        assert_eq!(manual.len(), 2);
        assert_eq!(manual.title(0), "Port");
        assert!(manual.matches(0, "  port\tPRESS  ctrl+`  COM3"));
        assert!(!manual.matches(0, "image"));
        assert!(!manual.matches(0, "COM3 split"));
        assert!(manual.subheading(1));
        assert!(manual.matches(1, "设置 ctrl+\\ SPLIT A|B literal"));
        let Block::Table(rows) = &manual.0[1].body[0] else { panic!() };
        assert_eq!(rows[1][0].text, "Ctrl+\\");
        assert_eq!(rows[2].len(), 2);
        let Block::Code(code) = &manual.0[1].body[1] else { panic!() };
        assert_eq!(code.text, "## literal\n  print(\"*\");");
    }

    #[test]
    fn highlighting_preserves_original_utf8_ranges_across_styles() {
        let line = Line::parse("串口 **AT**+CSQ · K码");
        assert_eq!(line.text, "串口 AT+CSQ · K码");
        let hits = matches_in(&line.text, &["k码", "at+csq", "口"]);
        let words: Vec<_> = hits.into_iter().map(|r| &line.text[r]).collect();
        assert_eq!(words, ["口", "AT+CSQ", "K码"]);
    }
}
