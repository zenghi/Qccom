//! Conservative fallback when no project formatter is available. Only touch
//! horizontal whitespace at a physical line boundary. Never reflow tokens.

use crate::i18n::t;

#[derive(Default, Clone, Copy, PartialEq, Eq)]
struct Depth {
    braces: usize,
    parens: usize,
    single: usize,
}

// Only carry a changed level out of #if if all arms agree, including the implicit
// empty arm when no #else is present.
struct Branch {
    base: Depth,
    merged: Option<Depth>,
    has_else: bool,
}

impl Branch {
    fn merge(&mut self, current: Depth) -> Depth {
        let merged = if self.merged.is_some_and(|last| last != current) { self.base } else { current };
        self.merged = Some(merged);
        merged
    }
}

#[derive(Default)]
struct Lexer {
    block: bool,
    raw_end: String,
    off: bool,
}

#[derive(Default)]
struct Line {
    directive: bool,
    protected: bool,
    comment: bool,
    comment_start: Option<usize>,
    leading_closes: usize,
}

// Only accept an actual R, u8R, uR, UR or LR token, not an identifier ending in R.
fn raw_open(s: &str) -> Option<&str> {
    let tail = s.strip_prefix("R\"")?;
    let end = tail.bytes().take(17).position(|b| b == b'(')?;
    let delimiter = &tail.as_bytes()[..end];
    if delimiter.iter().all(|b| b.is_ascii_graphic() && !matches!(b, b')' | b'\\')) {
        Some(&tail[..end])
    } else {
        None
    }
}

fn word(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_' || b >= 128
}

impl Lexer {
    fn scan(&mut self, s: &str, joins: &[usize], depth: &mut Depth, mut visit: impl FnMut(usize, &str)) -> Line {
        let mut line = Line {
            protected: self.off || self.block || !self.raw_end.is_empty(),
            ..Line::default()
        };
        let mut leading = true;
        let mut i = 0;
        let bytes = s.as_bytes();
        while i < bytes.len() {
            if self.block {
                let Some(end) = s[i..].find("*/") else { break };
                self.block = false;
                i += end + 2;
                continue;
            }
            if !self.raw_end.is_empty() {
                // C++ restores spliced newlines in a raw literal. A closing
                // delimiter straddling a splice is literal data, not a terminator.
                let ends_here = |&(offset, _): &(usize, &str)| {
                    let start = i + offset;
                    joins.get(joins.partition_point(|&pos| pos <= start)).is_none_or(|&pos| pos >= start + self.raw_end.len())
                };
                let Some((end, _)) = s[i..].match_indices(&self.raw_end).find(ends_here) else {
                    line.protected = true;
                    break;
                };
                i += end + self.raw_end.len();
                self.raw_end.clear();
                leading = false;
                continue;
            }
            let b = bytes[i];
            if b.is_ascii_whitespace() {
                i += 1;
                continue;
            }
            if b == b'/' && matches!(bytes.get(i + 1), Some(b'/' | b'*')) {
                line.comment = true;
                line.comment_start.get_or_insert(i);
                let comment = &s[i + 2..];
                if comment.trim_start().starts_with("clang-format off") {
                    self.off = true;
                    line.protected = true;
                } else if comment.trim_start().starts_with("clang-format on") {
                    self.off = false;
                    line.protected = true;
                }
                if bytes[i + 1] == b'/' {
                    break;
                }
                self.block = true;
                i += 2;
                continue;
            }
            line.comment_start = None;
            if leading && (b == b'#' || bytes[i..].starts_with(b"%:") || bytes[i..].starts_with(b"??=")) {
                line.directive = true;
            }
            if b != b'}' {
                leading = false;
            }
            if word(b) {
                let start = i;
                i += 1;
                // Apostrophes within preprocessing numbers are C++ digit separators.
                while i < bytes.len() && (word(bytes[i]) || (b.is_ascii_digit() && bytes[i] == b'\'')) {
                    i += 1;
                }
                // Never report literal prefixes or user-defined literal suffixes.
                let literal = matches!(bytes.get(i), Some(b'\'' | b'"')) && matches!(&bytes[start..i], b"R" | b"u8R" | b"uR" | b"UR" | b"LR" | b"L" | b"u" | b"u8" | b"U");
                if !line.directive && !literal && !(start > 0 && matches!(bytes[start - 1], b'\'' | b'"')) {
                    visit(start, &s[start..i]);
                }
                if matches!(&bytes[start..i], b"R" | b"u8R" | b"uR" | b"UR" | b"LR") {
                    if let Some(delimiter) = raw_open(&s[i - 1..]) {
                        self.raw_end = format!("){delimiter}\"");
                        i += delimiter.len() + 2;
                    }
                }
                continue;
            }
            i += 1;
            match b {
                b'"' | b'\'' => loop {
                    let Some(&c) = bytes.get(i) else {
                        line.protected = true;
                        break;
                    };
                    i += 1;
                    if c == b {
                        break;
                    }
                    if c == b'\\' {
                        i += 1;
                    }
                },
                _ if line.directive => {}
                b'{' => depth.braces += 1,
                b'}' => {
                    if leading {
                        line.leading_closes += 1;
                    }
                    depth.braces = depth.braces.saturating_sub(1);
                }
                b'(' | b'[' => depth.parens += 1,
                b')' | b']' => depth.parens = depth.parens.saturating_sub(1),
                _ => {}
            }
        }
        line.protected |= self.block || !self.raw_end.is_empty() || line.directive;
        line
    }
}

fn control_header(body: &str) -> bool {
    let keyword = body.split(|c: char| !c.is_alphanumeric() && c != '_').next().unwrap_or("");
    matches!(body, "do" | "else") || (body.ends_with(')') && matches!(keyword, "for" | "while" | "if" | "else" | "switch"))
}

fn outdent_label(body: &str) -> bool {
    if !body.contains(':') {
        return false;
    }
    let keyword = body.split(|ch: char| !ch.is_alphanumeric() && ch != '_').next().unwrap_or_default();
    match keyword {
        "case" => true,
        "default" | "public" | "private" | "protected" => body[keyword.len()..].trim_start().starts_with(':'),
        _ => false,
    }
}

pub(super) fn format(source: &str, indent: &str, lines: Option<(usize, usize)>, trim_only: bool) -> Result<String, &'static str> {
    let (from, to) = lines.unwrap_or((1, usize::MAX));
    if !matches!(indent, "  " | "    " | "\t") || source.len() > 32 * 1024 * 1024 {
        return Err(t("超出范围"));
    }
    let mut output = String::with_capacity(source.len());
    let mut lexer = Lexer::default();
    let mut depth = Depth::default();
    let mut branches = Vec::new();
    let mut splice = String::new();
    let mut joins = Vec::new();
    let mut added = 0;
    let prefix = indent.repeat(128);
    for (index, physical) in source.split_inclusive('\n').enumerate() {
        let mut raw = physical;
        if index == 0 && raw.starts_with('\u{feff}') {
            output.push('\u{feff}');
            raw = &raw[3..];
        }
        let content = raw.strip_suffix("\r\n").or_else(|| raw.strip_suffix('\n')).unwrap_or(raw);
        let trimmed = content.trim_end_matches([' ', '\t']);
        // Backslash-newline removal precedes tokenization. Protect every physical line
        // in the group, even a backslash followed by spaces, and scan the joined text.
        if let Some(part) = trimmed.strip_suffix('\\').or_else(|| trimmed.strip_suffix("??/")) {
            splice.push_str(part);
            if joins.len() >= 4096 {
                return Err(t("超出范围"));
            }
            joins.push(splice.len());
            output.push_str(raw);
            continue;
        }
        let logical = if !joins.is_empty() {
            splice.push_str(content);
            splice.as_str()
        } else {
            content
        };
        let before = depth;
        let line = lexer.scan(logical, &joins, &mut depth, |_, _| {});
        if line.directive && !trim_only {
            // Start each conditional arm at the same level. An inactive arm may
            // contain unmatched braces, so do not accumulate both arms' depths.
            let directive = logical.trim_start().strip_prefix('#').unwrap_or("").trim_start();
            let keyword = directive.split(|c: char| !c.is_ascii_alphanumeric() && c != '_').next().unwrap_or("");
            match keyword {
                "if" | "ifdef" | "ifndef" => {
                    if branches.len() >= 256 {
                        return Err(t("超出范围"));
                    }
                    branches.push(Branch {
                        base: before,
                        merged: None,
                        has_else: false,
                    });
                }
                "else" | "elif" | "elifdef" | "elifndef" => {
                    if let Some(branch) = branches.last_mut() {
                        branch.merge(before);
                        branch.has_else |= keyword == "else";
                        depth = branch.base;
                    }
                }
                "endif" => {
                    if let Some(mut branch) = branches.pop() {
                        depth = if branch.has_else { branch.merge(before) } else { branch.base };
                    }
                }
                _ => {}
            }
        }
        // Keep bodies of simple unbraced control statements visually subordinate.
        // A comment or blank line between the header and body does not consume it.
        let code = logical[..line.comment_start.unwrap_or(logical.len())].trim();
        if !trim_only && !line.directive && !code.is_empty() && !line.protected {
            depth.single = if control_header(code) { before.single + 1 } else { 0 };
        }
        let skip = !joins.is_empty() || line.protected || content.contains('\r') || !(from..=to).contains(&(index + 1));
        joins.clear();
        splice.clear();
        if skip || (trim_only && line.comment) {
            output.push_str(raw);
        } else if trim_only {
            output.push_str(trimmed);
            output.push_str(&raw[content.len()..]);
        } else if trimmed.is_empty() {
            output.push_str(raw);
        } else {
            let body = content.trim_start_matches([' ', '\t']);
            let closes = line.leading_closes + usize::from(outdent_label(body));
            let extra = usize::from(before.parens > 0 && !body.starts_with([')', ']', '{', '}']));
            let single = if body.starts_with(['{', '}']) { 0 } else { before.single };
            let level = before.braces.saturating_sub(closes) + extra + single;
            if level > 128 {
                return Err(t("超出范围"));
            }
            let width = level * indent.len();
            added += width.saturating_sub(content.len() - body.len());
            if added > 8 * 1024 * 1024 {
                return Err(t("超出范围"));
            }
            output.push_str(&prefix[..width]);
            output.push_str(&raw[content.len() - body.len()..]);
        }
    }
    Ok(output)
}

#[cfg(test)]
mod tests {
    use super::format;

    #[test]
    fn selected_lines_use_full_context_and_keep_mixed_line_endings() {
        let input = "\u{feff}void f() {\r\nif (ok) {\n foo();  \r\n  } else {\r\n  bar();\n}\n}";
        let out = format(input, "\t", Some((3, 4)), false).unwrap();
        assert_eq!(out, "\u{feff}void f() {\r\nif (ok) {\n\t\tfoo();  \r\n\t} else {\r\n  bar();\n}\n}");
        assert_eq!(format(&out, "\t", Some((3, 4)), false).unwrap(), out);
        assert_eq!(format("", "    ", None, false).unwrap(), "");
    }

    #[test]
    fn literals_comments_and_preprocessor_branches_do_not_distort_depth() {
        let input = r#"int f() {
#if OPT
if (ok) {
#else
if (other) {
#endif
int x = 12'345;
const char c = '}';
puts("escaped \" } //"); /* { */
} else {
return 0;
}
return 1;
}"#;
        let out = format(input, "  ", None, false).unwrap();
        assert!(out.contains("#endif\n    int x = 12'345;"));
        assert!(out.contains("  } else {\n    return 0;\n  }\n  return 1;\n}"));
        assert_eq!(format(&out, "  ", None, false).unwrap(), out);
    }

    #[test]
    fn macros_literals_comments_and_escaped_lines_are_byte_exact() {
        for sensitive in [
            " #define X() do { \\\r\n    a();  \\  \r\n  } while(0)  \r\n",
            "const char *s = \"hello\\\n  world\";   \n",
            "// } \\\n   } comment  \n",
            "/* {\n     * }  \n */   \n",
            "auto s = u8R\"delim({  \n   }} \"  // /* \n )delim\";  \n",
            "auto s = R\"(\n  )\\\n\"\n       still raw   \n)\";\n",
            "// clang-format off\n z(   1 );  \n// clang-format on\n",
        ] {
            let source = format!("void f() {{\n{sensitive}ok();  \n}}\n");
            assert_eq!(format(&source, "  ", None, false).unwrap(), format!("void f() {{\n{sensitive}  ok();  \n}}\n"));
            assert_eq!(format(&source, "  ", None, true).unwrap(), format!("void f() {{\n{sensitive}ok();\n}}\n"));
        }
    }

    #[test]
    fn trim_only_keeps_indentation_and_does_not_create_a_splice() {
        let line = "\tint 温度 = 42; \t\r\n\t  \n    a();  \n   \\   \n  b();   \n   c();  ";
        assert_eq!(format(line, "    ", Some((1, 5)), true).unwrap(), "\tint 温度 = 42;\r\n\n    a();\n   \\   \n  b();   \n   c();  ");
    }

    #[test]
    fn single_statement_blocks_and_switch_labels() {
        let source = "void f() {\nif (a) // note\n// reason\nfor (;;)\nbreak;\nwhile (flag)\n{\nswitch (n) {\ncase 0:\nreturn;\ndefault:\nbreak;\n}\n}\n}";
        let expected =
            "void f() {\n  if (a) // note\n    // reason\n    for (;;)\n      break;\n  while (flag)\n  {\n    switch (n) {\n    case 0:\n      return;\n    default:\n      break;\n    }\n  }\n}";
        assert_eq!(format(source, "  ", None, false).unwrap(), expected);
        assert_eq!(format(expected, "  ", None, false).unwrap(), expected);
    }

    #[test]
    fn pathological_depth_never_produces_unbounded_padding() {
        let value = format!("{}\nx();\n", "{".repeat(10_000));
        assert!(format(&value, "    ", None, false).is_err());
        assert_eq!(format(&value, "    ", None, true).unwrap(), value);
    }
}

/// Maintain the same comment and raw-string state as indentation. A spliced
/// group can change that state, but its logical offsets cannot safely be used
/// to modify physical lines, so offer no edits within the group.
pub(super) fn visit_identifiers(source: &str, mut visit: impl FnMut(usize, &str)) {
    let mut lexer = Lexer::default();
    let mut depth = Depth::default();
    let mut splice = String::new();
    let mut joins = Vec::new();
    let mut offset = 0;
    for physical in source.split_inclusive('\n') {
        let line = physical.trim_end_matches(['\r', '\n']);
        let trimmed = line.trim_end_matches([' ', '\t']);
        if let Some(part) = trimmed.strip_suffix('\\').or_else(|| trimmed.strip_suffix("??/")) {
            splice.push_str(part);
            joins.push(splice.len());
        } else if joins.is_empty() {
            lexer.scan(line, &[], &mut depth, |at, word| visit(offset + at, word));
        } else {
            splice.push_str(line);
            lexer.scan(&splice, &joins, &mut depth, |_, _| {});
            splice.clear();
            joins.clear();
        }
        offset += physical.len();
    }
}
