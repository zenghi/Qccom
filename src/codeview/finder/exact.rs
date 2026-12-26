//! Keep semantic searches separate from fuzzy project symbols. Servers often
//! score substring matches first and can return library locations outside work.
use super::*;
use serde_json::Value;

pub(super) fn collect(v: &Value, name: &str, root: &Path, allowed: &HashSet<PathBuf>, stop: &AtomicBool) -> Option<(Vec<Hit>, Vec<usize>)> {
    let mut rows = Vec::new();
    let mut columns = Vec::new();
    let mut seen = HashSet::new();
    for symbol in v.as_array()? {
        if stop.load(Ordering::Relaxed) || rows.len() >= TEXT_LIMIT {
            break;
        }
        if symbol["name"].as_str() != Some(name) {
            continue;
        }
        let loc = &symbol["location"];
        let Some((path, line, column)) = lsp::locations(loc).into_iter().next() else { continue };
        let Ok(line) = u32::try_from(line) else { continue };
        let Ok(rel) = path.strip_prefix(root) else { continue };
        if !allowed.contains(rel) || !seen.insert((rel.to_owned(), line, column)) {
            continue;
        }
        let container = symbol["containerName"].as_str().unwrap_or("").trim();
        let mut text = name.to_owned();
        if !container.is_empty() {
            text.push_str("   ·   ");
            text.extend(container.chars().take(150));
        }
        rows.push(Hit {
            path: rel.to_owned(),
            line,
            text,
            m: (0, name.len()),
        });
        columns.push(column);
    }
    Some((rows, columns))
}

// Only select an exact identifier at the returned UTF-16 position. In
// particular, never silently select the first overload on the same line.
pub(super) fn range(buf: &Buf, line: usize, col: usize, name: &str) -> Option<(usize, usize)> {
    if line >= buf.lines() {
        return None;
    }
    let text = buf.line(line);
    let pos = lsp::byte_col(text, col);
    if lsp::utf16_col(text, pos) != col || !text[pos..].starts_with(name) {
        return None;
    }
    let start = buf.start(line) + pos;
    let end = start + name.len();
    if name.chars().all(crate::highlight::is_ident) && buf.word_at(start) != Some((start, end)) {
        return None;
    }
    Some((start, end))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn exact_result_keeps_distinct_scopes_and_columns_and_honors_exclusions() {
        let tmp = tempfile::tempdir().unwrap();
        let root = strip_unc(tmp.path().canonicalize().unwrap());
        let symbol = |file: &str, name: &str, scope: &str, col: u32| {
            json!({
                "name": name, "containerName":scope, "location":{"uri": lsp::to_uri(&root.join(file)),
                "range":{"start":{"line":0,"character":col}}}
            })
        };
        let data = json!([
            symbol("f.cpp", "read", "A", 5),
            symbol("f.cpp", "read", "B", 13),
            symbol("f.cpp", "read", "B", 13),
            symbol("f.cpp", "reader", "C", 0),
            symbol("f.cpp", "Read", "D", 0),
            symbol("vendor.cpp", "read", "X", 1)
        ]);
        let allowed = HashSet::from([PathBuf::from("f.cpp")]);
        let (hits, columns) = collect(&data, "read", &root, &allowed, &AtomicBool::new(false)).unwrap();
        assert_eq!(hits.len(), 2);
        assert!(hits[1].text.ends_with('B'));
        assert_eq!(columns, [5, 13]);
        let b = Buf::new("😀A::read B::read read2".into());
        let (a, z) = range(&b, 0, 13, "read").unwrap();
        assert_eq!(&b.text[..a], "😀A::read B::");
        assert_eq!(&b.text[a..z], "read");
        assert!(range(&b, 0, 1, "read").is_none());
        assert!(range(&b, 0, 18, "read").is_none());
    }
}
