//! Optional SDK identifier and comment marker colors. Keep the lexer cache
//! independent of settings: repaint visible words without re-tokenizing files.
use super::{is_ident, is_ident_start, Lang, Tok};
use eframe::egui::Color32;
use serde::{Deserialize, Serialize};
use std::{cell::RefCell, rc::Rc};

pub const PRESETS: &[&str] = &["HAL_*", "GPIO_*", "lv_*", "ESP_*"];
pub const MARKERS: &[&str] = &["TODO", "FIXME"];
const LIMIT: usize = 64;

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Keywords {
    pub enabled: bool,
    pub rules: Vec<Rule>,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Rule {
    pub pattern: String,
    pub comment: bool,
    pub colors: [[u8; 3]; 2],
}

pub fn defaults(pattern: &str, comment: bool) -> [[u8; 3]; 2] {
    // Dark and light themes use independent colors, including for user rules.
    match (comment, pattern) {
        (true, "FIXME") => [[255, 134, 136], [175, 34, 52]],
        (true, _) => [[255, 200, 96], [140, 75, 0]],
        (_, "HAL_*") => [[97, 219, 206], [0, 104, 99]],
        (_, "GPIO_*") => [[255, 178, 130], [157, 65, 13]],
        (_, "lv_*") => [[209, 161, 255], [116, 56, 173]],
        (_, "ESP_*") => [[244, 153, 193], [164, 47, 96]],
        _ => [[127, 193, 255], [20, 86, 166]],
    }
}

#[derive(Debug, PartialEq)]
pub enum Error {
    Invalid,
    Duplicate,
    Full,
}

fn valid(pattern: &str, comment: bool) -> bool {
    if comment {
        return MARKERS.contains(&pattern);
    }
    let name = pattern.strip_suffix('*').unwrap_or(pattern);
    let mut chars = name.chars();
    pattern.len() <= 256 && chars.next().is_some_and(is_ident_start) && chars.all(is_ident)
}

impl Keywords {
    pub fn is_empty(&self) -> bool {
        self.rules.is_empty()
    }

    pub fn check(&self, pattern: &str, comment: bool) -> Result<(), Error> {
        if !valid(pattern, comment) {
            return Err(Error::Invalid);
        }
        if self.rules.iter().any(|r| r.comment == comment && r.pattern == pattern) {
            return Err(Error::Duplicate);
        }
        if self.rules.len() >= LIMIT {
            return Err(Error::Full);
        }
        Ok(())
    }

    pub fn add(&mut self, pattern: &str, comment: bool) -> Result<(), Error> {
        self.check(pattern, comment)?;
        self.rules.push(Rule {
            pattern: pattern.to_owned(),
            comment,
            colors: defaults(pattern, comment),
        });
        self.enabled = true;
        Ok(())
    }

    pub(super) fn apply(&self) {
        let active = (self.enabled && !self.rules.is_empty()).then(|| {
            let mut lookup = Lookup::default();
            for rule in self.rules.iter().take(LIMIT).filter(|r| valid(&r.pattern, r.comment)) {
                let name = rule.pattern.strip_suffix('*').unwrap_or(&rule.pattern);
                let list = if rule.comment { &mut lookup.comments } else { &mut lookup.code };
                let colors = rule.colors.map(|[r, g, b]| Color32::from_rgb(r, g, b));
                list.push(Entry {
                    name: name.to_owned(),
                    prefix: name.len() < rule.pattern.len(),
                    colors,
                });
            }
            // Exact names win first, then the most specific prefix.
            lookup.code.sort_by_key(|r| (r.prefix, std::cmp::Reverse(r.name.len())));
            Rc::new(lookup)
        });
        ACTIVE.with(|p| *p.borrow_mut() = active);
    }
}

struct Entry {
    name: String,
    prefix: bool,
    colors: [Color32; 2],
}

#[derive(Default)]
struct Lookup {
    code: Vec<Entry>,
    comments: Vec<Entry>,
}

thread_local! {
    static ACTIVE: RefCell<Option<Rc<Lookup>>> = const { RefCell::new(None) };
}

/// One cursor per paint pass. The lexer merges adjacent Text tokens (including
/// whitespace); match each identifier only once, even across wrapped rows.
pub struct Paint {
    lookup: Rc<Lookup>,
    mode: usize,
    until: usize,
    color: Option<Color32>,
}

impl Paint {
    pub fn current(lang: Lang) -> Option<Self> {
        if !lang.is_code() {
            return None;
        }
        let lookup = ACTIVE.with(|p| p.borrow().clone())?;
        Some(Self {
            lookup,
            mode: crate::theme::is_light() as usize,
            until: 0,
            color: None,
        })
    }

    /// Offsets are monotonically increasing. When the viewport starts inside
    /// a word, recover its true start before testing an exact or prefix rule.
    pub fn at(&mut self, text: &str, byte: usize, (a, b, token): (usize, usize, Tok)) -> Option<Color32> {
        if byte < self.until {
            return self.color;
        }
        self.until = b;
        self.color = None;
        let list = match token {
            Tok::Comment => &self.lookup.comments,
            Tok::Text | Tok::Kw | Tok::Ty | Tok::Func | Tok::Definition | Tok::Method | Tok::Variable | Tok::Param | Tok::Field | Tok::Const | Tok::Macro => &self.lookup.code,
            _ => return None,
        };
        if list.is_empty() {
            return None;
        }
        let tail = &text[byte..b];
        if !tail.starts_with(is_ident) {
            self.until = tail.find(is_ident).map_or(b, |n| byte + n);
            return None;
        }
        let start = byte - text[a..byte].chars().rev().take_while(|&c| is_ident(c)).map(char::len_utf8).sum::<usize>();
        self.until = tail.find(|c| !is_ident(c)).map_or(b, |n| byte + n);
        let word = &text[start..self.until];
        self.color = list.iter().find(|r| if r.prefix { word.starts_with(&r.name) } else { word == r.name }).map(|r| r.colors[self.mode]);
        self.color
    }

    /// Split only matched names out of a token so normal body text keeps
    /// its original section count and comment formatting.
    pub(super) fn sections(&mut self, text: &str, token: (usize, usize, Tok), base: Color32, mut add: impl FnMut(usize, usize, Color32)) {
        let (mut next, end, _) = token;
        let mut plain = next;
        while next < end {
            if let Some(color) = self.at(text, next, token) {
                if plain < next {
                    add(plain, next, base);
                }
                add(next, self.until, color);
                plain = self.until;
            }
            next = self.until;
        }
        if plain < end {
            add(plain, end, base);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::highlight::{layout, pal::CodeColors, tokenize};
    use eframe::egui::FontId;

    fn add(k: &mut Keywords, pattern: &str, comment: bool, red: u8) {
        k.add(pattern, comment).unwrap();
        k.rules.last_mut().unwrap().colors = [[red, 13, 7]; 2];
    }

    fn marked(text: &str) -> Vec<(&str, u8)> {
        let job = layout(text, Lang::C, FontId::monospace(13.));
        let mut next = 0;
        let mut marked = vec![];
        for section in job.sections {
            let range = section.byte_range;
            assert_eq!(range.start, next);
            next = range.end;
            let c = section.format.color;
            if c.g() == 13 && c.b() == 7 {
                marked.push((&text[range], c.r()));
            }
        }
        assert_eq!(next, text.len());
        marked
    }

    #[test]
    fn sdk_words_prefer_exact_then_longest_prefix_and_skip_strings_and_comments() {
        let mut k = Keywords::default();
        add(&mut k, "HAL_*", false, 1);
        add(&mut k, "HAL_GPIO_*", false, 2);
        add(&mut k, "HAL_GPIO_Init", false, 3);
        add(&mut k, "lv_*", false, 4);
        add(&mut k, "主板", false, 5);
        k.apply();
        let text = "HAL_GPIO_Init(); HAL_GPIO_MODE = HAL_Init(); lv_btn_t data 主板;\n\
                    HAL_GPIO_Initialize(); xHAL_GPIO_Init(); hal_Init(); \"HAL_Init TODO\"; /* HAL_Init */ // lv_label";
        assert_eq!(
            marked(text),
            [("HAL_GPIO_Init", 3), ("HAL_GPIO_MODE", 2), ("HAL_Init", 1), ("lv_btn_t", 4), ("主板", 5), ("HAL_GPIO_Initialize", 2)]
        );
        Keywords::default().apply();
    }

    #[test]
    fn only_explicit_comment_markers_color_whole_words_in_comments() {
        let mut k = Keywords::default();
        add(&mut k, "TODO", true, 7);
        add(&mut k, "FIXME", true, 8);
        add(&mut k, "TODO", false, 9);
        k.apply();
        let text = "TODO(); FIXME(); \"TODO\"; // NOTODO TODO: 测试\n/* FIXME(42)\n TODO_2 TODO */";
        assert_eq!(marked(text), [("TODO", 9), ("TODO", 7), ("FIXME", 8), ("TODO", 7)]);
        Keywords::default().apply();
    }

    #[test]
    fn visible_cursor_restores_boundaries_across_wraps_without_retokenizing() {
        let text = "  device_name next value";
        let tokens = tokenize(text, Lang::C);
        let mut k = Keywords::default();
        add(&mut k, "name", false, 1);
        add(&mut k, "next", false, 2);
        k.apply();
        let mut paint = Paint::current(Lang::C).unwrap();
        for (i, _) in text.char_indices().skip(9) {
            let token = tokens.iter().find(|(a, b, _)| (*a..*b).contains(&i)).unwrap();
            let color = paint.at(text, i, *token);
            assert_eq!(color.map(|c| c.r()), (14..18).contains(&i).then_some(2));
        }
        k.enabled = false;
        k.apply();
        assert!(Paint::current(Lang::C).is_none());
        assert!(marked(text).is_empty());
    }

    #[test]
    fn rules_are_optional_checked_and_persist_both_theme_colors() {
        let mut settings: CodeColors = serde_json::from_str("{}").unwrap();
        assert!(settings.keywords.is_empty());
        for bad in ["", "*", "HAL_*_x", "HAL_**", "2foo", "a b", ".*", "foo()"] {
            assert_eq!(settings.keywords.add(bad, false), Err(Error::Invalid));
        }
        assert_eq!(settings.keywords.add("HAL_*", true), Err(Error::Invalid));
        settings.keywords.add("HAL_*", false).unwrap();
        assert_eq!(settings.keywords.add("HAL_*", false), Err(Error::Duplicate));
        settings.keywords.rules[0].colors = [[1, 2, 3], [4, 5, 6]];
        let mut loaded: CodeColors = serde_json::from_str(&serde_json::to_string(&settings).unwrap()).unwrap();
        loaded.apply();
        assert!(Paint::current(Lang::Json).is_none());
        assert!(Paint::current(Lang::C).is_some());
        assert_eq!(loaded.keywords.rules[0].colors, [[1, 2, 3], [4, 5, 6]]);
        for n in 1..LIMIT {
            loaded.keywords.add(&format!("port_{n}"), false).unwrap();
        }
        assert_eq!(loaded.keywords.add("GPIO_*", false), Err(Error::Full));
        loaded.keywords.rules.clear();
        loaded.apply();
        assert!(Paint::current(Lang::C).is_none());
        assert!(!serde_json::to_string(&loaded).unwrap().contains("keywords"));
    }
}
