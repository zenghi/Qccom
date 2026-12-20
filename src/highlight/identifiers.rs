//! Lightweight lexical roles for the code renderer. Work directly on the
//! existing token buffer; never parse strings, comments or preprocessor text.
use super::{Lang, Tok};

type Token = (usize, usize, Tok);
const HEADER_LIMIT: usize = 384;

pub(super) fn delimiter(c: u8) -> bool {
    matches!(c, b'(' | b')' | b'{' | b'}' | b'[' | b']' | b',' | b';')
}

struct Tokens<'a, 'b> {
    text: &'a str,
    tokens: &'b mut [Token],
    lang: Lang,
}

impl<'a> Tokens<'a, '_> {
    fn word(&self, i: usize) -> &'a str {
        self.tokens.get(i).map_or("", |&(a, b, _)| &self.text[a..b])
    }

    fn kind(&self, i: usize) -> Tok {
        self.tokens.get(i).map_or(Tok::Text, |t| t.2)
    }

    fn next(&self, i: usize) -> usize {
        let mut j = i + 1;
        while j < self.tokens.len() && matches!(self.tokens[j].2, Tok::Text | Tok::Comment) {
            j += 1;
        }
        j
    }

    // Bound lookahead for unfinished edits and deeply nested expressions.
    fn closing(&self, open: usize) -> Option<usize> {
        let mut depth = 0;
        for i in open..(open + HEADER_LIMIT).min(self.tokens.len()) {
            if self.kind(i) != Tok::Punct {
                continue;
            }
            match self.word(i) {
                "(" => depth += 1,
                ")" if depth == 1 => return Some(i),
                ")" => depth -= 1,
                ";" => break,
                _ => {}
            }
        }
        None
    }

    /// Returns the last parameter delimiter and whether a body follows.
    fn signature(&self, open: usize, prev: usize, member: bool) -> Option<(usize, bool)> {
        let prior = self.word(prev);
        let declared = match self.lang {
            Lang::Python => prior == "def",
            Lang::Rust | Lang::Rhai => prior == "fn",
            Lang::Lua | Lang::Js => prior == "function",
            Lang::Go => prior == "func" || prior == ")",
            Lang::Java => prior == "fun",
            _ => false,
        };
        let typed = matches!(self.kind(prev), Tok::Ty | Tok::Variable) || matches!(prior, "*" | "&" | ">" | ">>" | "::");
        if !declared && (member || !matches!(self.lang, Lang::C | Lang::Java | Lang::Js) || !(typed || matches!(prior, "{" | "}" | ";" | "public" | "private" | "static" | "async"))) {
            return None;
        }
        let close = self.closing(open)?;
        if declared {
            return Some((close, self.word(self.next(close)) != ";"));
        }
        let mut after = self.next(close);
        while matches!(self.word(after), "const" | "noexcept" | "override" | "final" | "&" | "&&") {
            after = self.next(after);
        }
        match self.word(after) {
            "{" => Some((close, true)),
            ";" if typed && matches!(self.lang, Lang::C | Lang::Java) && !matches!(prior, "::" | "*" | "&") => Some((close, false)),
            ":" if self.lang == Lang::Js => Some((close, true)),
            "->" | "throws" if typed => Some((close, true)),
            _ => None,
        }
    }

    fn parameters(&mut self, open: usize, close: usize, names: &mut Vec<&'a str>) {
        let c_style = matches!(self.lang, Lang::C | Lang::Java);
        let mut candidate = None;
        let mut nested = 0usize;
        let mut default = false;
        let mut has_type = false;
        for i in open + 1..=close {
            let word = self.word(i);
            if i == close || word == "," && nested == 0 {
                if let Some(index) = candidate.take() {
                    if !c_style || has_type {
                        names.push(self.word(index));
                        self.tokens[index].2 = Tok::Param;
                    }
                }
                default = false;
                has_type = false;
            } else if word == "=" && nested == 0 {
                default = true;
            } else if matches!(word, "(" | "[" | "{") || word == "<" && !default && matches!(self.lang, Lang::C | Lang::Java | Lang::Rust | Lang::Js) {
                nested += 1;
            } else if matches!(word, ")" | "]" | "}" | ">") {
                nested = nested.saturating_sub(1);
            } else if !default && nested == 0 {
                let kind = self.kind(i);
                if c_style && matches!(kind, Tok::Ty | Tok::Macro) {
                    has_type = true;
                } else if kind == Tok::Variable || (!c_style && (word == "self" || kind == Tok::Macro)) {
                    if c_style {
                        // In "Device dev", Device is the user-defined type.
                        if let Some(ty) = candidate {
                            self.tokens[ty].2 = Tok::Ty;
                            has_type = true;
                        }
                        candidate = Some(i);
                    } else {
                        candidate.get_or_insert(i);
                    }
                }
            }
        }
    }
}

struct Scope {
    depth: usize,
    indent: usize,
    first_param: usize,
}

pub(super) fn classify(text: &str, lang: Lang, tokens: &mut [Token]) {
    let mut t = Tokens { text, tokens, lang };
    let mut scopes = Vec::<Scope>::new();
    let mut records = Vec::<usize>::new();
    let mut pending_record = false;
    let mut names = Vec::new();
    let mut depth = 0usize;
    let mut indent = 0;
    let mut line_start = true;
    let mut prev = t.tokens.len();
    let mut i = 0;
    while i < t.tokens.len() {
        let kind = t.kind(i);
        let word = t.word(i);
        if lang == Lang::C && kind == Tok::Pre {
            // Braces inside a macro must never open or close a function.
            i += 1;
            while i < t.tokens.len() {
                let (start, end, k) = t.tokens[i];
                i += 1;
                if k == Tok::Text && text[start..end].match_indices('\n').any(|(j, _)| !text[..start + j].trim_end_matches('\r').ends_with('\\')) {
                    break;
                }
            }
            continue;
        }
        if matches!(kind, Tok::Text | Tok::Comment) {
            if lang == Lang::Python && kind == Tok::Text {
                if let Some((_, padding)) = word.rsplit_once('\n') {
                    indent = padding.len();
                    line_start = true;
                }
            }
            i += 1;
            continue;
        }
        let closing = match lang {
            Lang::Python => line_start,
            Lang::Lua => matches!(word, "end" | "until"),
            _ => word == "}",
        };
        let opening = if lang == Lang::Lua { matches!(word, "function" | "do" | "if" | "repeat") } else { word == "{" };
        if closing {
            if records.last() == Some(&depth) {
                records.pop();
            }
            while let Some(scope) = scopes.last() {
                let inside = if lang == Lang::Python { indent > scope.indent } else { depth > scope.depth };
                if inside {
                    break;
                }
                names.truncate(scope.first_param);
                scopes.pop();
            }
            depth = depth.saturating_sub(1);
        } else if opening {
            depth += 1;
            if pending_record {
                records.push(depth);
                pending_record = false;
            }
        } else if matches!(lang, Lang::C | Lang::Java | Lang::Rust) {
            match word {
                "struct" | "class" | "union" => pending_record = true,
                ";" | "=" | "(" | ")" => pending_record = false,
                _ => {}
            }
        }
        line_start = false;
        if matches!(kind, Tok::Variable | Tok::Ty | Tok::Macro | Tok::Func) || word == "self" {
            let prior = t.word(prev);
            let member = matches!(prior, "." | "?." | "->") || (lang == Lang::Lua && prior == ":");
            let next = t.next(i);
            let call = t.word(next) == "(";
            if call {
                pending_record = false;
                if let Some((close, body)) = t.signature(next, prev, member) {
                    let first_param = names.len();
                    t.tokens[i].2 = Tok::Definition;
                    t.parameters(next, close, &mut names);
                    if body {
                        scopes.push(Scope {
                            depth: depth + usize::from(!matches!(lang, Lang::Lua | Lang::Python)),
                            indent,
                            first_param,
                        });
                    } else {
                        names.truncate(first_param);
                    }
                    prev = close;
                    i = close + 1;
                    continue;
                }
            }
            if member {
                t.tokens[i].2 = if call { Tok::Method } else { Tok::Field };
            } else if records.last() == Some(&depth) && kind == Tok::Variable && matches!(t.word(next), ";" | ":" | "=" | "[" | ",") {
                t.tokens[i].2 = Tok::Field;
            } else if !names.is_empty() && names.iter().rev().take(64).any(|&name| name == word) {
                t.tokens[i].2 = Tok::Param;
            } else if call && (kind == Tok::Variable || lang == Lang::Python && matches!(word, "print" | "len" | "range" | "open")) {
                t.tokens[i].2 = Tok::Func;
            }
        }
        prev = i;
        i += 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::highlight::tokenize;

    // Check each range against the original UTF-8 source as used by the editor.
    fn roles(text: &str, lang: Lang, word: &str) -> Vec<Tok> {
        let mut prev = 0;
        let mut roles = Vec::new();
        for (s, e, t) in tokenize(text, lang) {
            assert_eq!(s, prev);
            assert!(s < e);
            if &text[s..e] == word {
                roles.push(t);
            }
            prev = e;
        }
        assert_eq!(prev, text.len());
        roles
    }

    #[test]
    fn fields_override_parameters_only_after_member_access() {
        let text = "void read(Device *dev, int n) { /* n */ int v = dev->read(n); dev->n = v; out(n); } int n;";
        assert_eq!(roles(text, Lang::C, "read"), [Tok::Definition, Tok::Method]);
        assert_eq!(roles(text, Lang::C, "n"), [Tok::Param, Tok::Param, Tok::Field, Tok::Param, Tok::Variable]);
        assert_eq!(roles(text, Lang::C, "dev"), [Tok::Param; 3]);
        assert_eq!(roles(text, Lang::C, "v"), [Tok::Variable; 2]);
        assert_eq!(roles(text, Lang::C, "out"), [Tok::Func]);
    }

    #[test]
    fn parameter_references_follow_the_function_scope() {
        for (lang, text) in [
            (Lang::Python, "def get(arg):\n    if arg:\n        emit(arg)\narg"),
            (Lang::Rust, "fn get(arg: u16) { if arg > 0 { emit(arg); } } let arg = 0;"),
            (Lang::Js, "function get(arg: number) { if (arg) emit(arg); } let arg;"),
            (Lang::Lua, "function get(arg) if arg then emit(arg) end end local arg"),
            (Lang::Rhai, "fn get(arg) { if arg > 0 { emit(arg); } } let arg;"),
            (Lang::Go, "func get(arg int) { if arg > 0 { emit(arg) } } var arg int"),
            (Lang::Java, "void get(int arg) { if (arg > 0) emit(arg); } int arg;"),
        ] {
            assert_eq!(roles(text, lang, "get"), [Tok::Definition], "{lang:?}");
            assert_eq!(roles(text, lang, "arg"), [Tok::Param, Tok::Param, Tok::Param, Tok::Variable], "{lang:?}");
            assert_eq!(roles(text, lang, "emit"), [Tok::Func], "{lang:?}");
        }
    }

    #[test]
    fn record_fields_and_macro_braces_do_not_affect_local_scope() {
        let text = "struct Port { int id; void set(int arg) {\n#define OPEN { \\\n {\n int id = arg; this->id = id; } }; int arg;";
        assert_eq!(roles(text, Lang::C, "id"), [Tok::Field, Tok::Variable, Tok::Field, Tok::Variable]);
        assert_eq!(roles(text, Lang::C, "arg"), [Tok::Param, Tok::Param, Tok::Variable]);
    }

    #[test]
    fn prototype_parameters_do_not_leak_into_calls_or_literals() {
        let text = "int fetch(const char *内容); int 内容; fetch /* 内容 */ (内容); log(\"内容\");";
        assert_eq!(roles(text, Lang::C, "内容"), [Tok::Param, Tok::Variable, Tok::Variable]);
        assert_eq!(roles(text, Lang::C, "fetch"), [Tok::Definition, Tok::Func]);
    }

    #[test]
    fn legacy_call_and_property_overrides_stay_separate() {
        use crate::highlight::{pal::CodeColors, role};
        let colors: CodeColors = serde_json::from_str(r#"{"dark":{"FUNC":[1,2,3],"VAR":[4,5,6]}}"#).unwrap();
        assert_eq!(colors.dark[&role(Tok::Func)], [1, 2, 3]);
        for (lang, text, key) in [(Lang::Json, r#"{"port":3}"#, "\"port\""), (Lang::Xml, "<probe port='3'/>", "port")] {
            let property = roles(text, lang, key);
            assert_eq!(property, [Tok::Property]);
            assert_eq!(colors.dark[&role(property[0])], [4, 5, 6]);
        }
        for token in [Tok::Variable, Tok::Param, Tok::Field, Tok::Definition, Tok::Method] {
            assert!(!colors.dark.contains_key(&role(token)));
        }
    }
}
