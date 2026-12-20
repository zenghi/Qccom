//! Resolve the active editor selection before handing its snapshot to Git.
use super::*;

impl CodeView {
    pub(crate) fn evolution_range(&self) -> Option<(PathBuf, usize, usize, String)> {
        let doc = self.tabs.get(self.active).filter(|d| d.textual() && !d.show_special)?;
        let (start, end) = range(doc);
        Some((doc.path.clone(), start + 1, end + 1, doc.buf.text.clone()))
    }
}

fn range(doc: &Doc) -> (usize, usize) {
    let span = doc.ed.sel_line_span(&doc.buf);
    // Never extend an explicit selection or consult a stale symbol table.
    if !doc.ed.primary_sel().empty() || doc.syms_stale.is_some() {
        return span;
    }
    match doc.lang {
        Lang::C | Lang::Rust | Lang::Js | Lang::Rhai | Lang::Go | Lang::Java => gen::enclosing_func(doc, span.0).map(|(_, a, b)| (a, b)),
        Lang::Python => python_function(doc, span.0),
        _ => None,
    }
    .unwrap_or(span)
}

// A closing parenthesis and return annotation may be dedented. Find the
// outer colon before applying the indentation rule to the body.
fn python_header_end(buf: &Buf, first: usize) -> Option<usize> {
    let start = buf.start(first);
    let end = buf.floor(buf.start(first + 128).min(start + 16 * 1024));
    let text = &buf.text[start..end];
    let mut depth = 0usize;
    for (a, b, kind) in highlight::tokenize(text, Lang::Python) {
        if matches!(kind, highlight::Tok::Comment | highlight::Tok::Str) {
            continue;
        }
        for (offset, c) in text[a..b].bytes().enumerate() {
            match c {
                b'(' | b'[' | b'{' => depth += 1,
                b')' | b']' | b'}' => depth = depth.checked_sub(1)?,
                b':' if depth == 0 => return Some(buf.line_of(start + a + offset)),
                _ => {}
            }
        }
    }
    None
}

fn python_function(doc: &Doc, line: usize) -> Option<(usize, usize)> {
    let indent = |s: &str| s.len() - s.trim_start().len();
    for sym in doc.syms.iter().rev().filter(|s| s.kind == Kind::Func && s.line as usize <= line).take(4) {
        let first = sym.line as usize;
        let base = indent(doc.buf.line(first));
        let Some(mut last) = python_header_end(&doc.buf, first) else { continue };
        for n in last + 1..doc.buf.lines() {
            let s = doc.buf.line(n);
            if s.trim().is_empty() || s.trim_start().starts_with('#') {
                continue;
            }
            if indent(s) <= base {
                break;
            }
            last = n;
        }
        if line <= last {
            return Some((first, last));
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cursor_expands_to_function_but_reverse_selection_stops_at_line_start() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("port.c");
        std::fs::write(&p, "// UART\nint init(void) {\n  /* } */\n  return 1;\n}\nint baud;\n").unwrap();
        let mut doc = Doc::load(&p, dir.path()).unwrap();
        let at = doc.buf.start(3);
        doc.ed.select(at, at);
        assert_eq!(range(&doc), (1, 4));
        doc.ed.select(at, doc.buf.start(2));
        assert_eq!(range(&doc), (2, 2));
        doc.ed.select(doc.buf.start(5), doc.buf.start(5));
        assert_eq!(range(&doc), (5, 5));
    }

    #[test]
    fn python_indent_limits_current_function() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("port.py");
        std::fs::write(&p, "def open_port():\n    baud = 9600\n\n    return baud\n\ndef close():\n    pass\n").unwrap();
        let mut doc = Doc::load(&p, dir.path()).unwrap();
        doc.ed.select(doc.buf.start(1), doc.buf.start(1));
        assert_eq!(range(&doc), (0, 3));
    }

    #[test]
    fn multiline_python_signatures_include_the_dedented_closing_parenthesis_and_body() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("port.py");
        for signature in ["def f(\n    x,\n):", "async def f(\n    x: str = '):',  # ):\n) -> str:"] {
            std::fs::write(&p, format!("{signature}\n    return x\nother = 1\n")).unwrap();
            let mut doc = Doc::load(&p, dir.path()).unwrap();
            for line in 0..=3 {
                doc.ed.select(doc.buf.start(line), doc.buf.start(line));
                assert_eq!(range(&doc), (0, 3));
            }
            doc.ed.select(doc.buf.start(4), doc.buf.start(4));
            assert_eq!(range(&doc), (4, 4));
        }
    }
}
