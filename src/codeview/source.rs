//! Resolve build-machine diagnostics against the current project. Never probe an
//! arbitrary absolute path (including network shares) received from a device.
use super::{CodeView, Path, PathBuf};

fn source_candidates<'a>(root: &Path, name: &str, files: impl Iterator<Item = &'a Path>) -> Vec<PathBuf> {
    let parts: Vec<_> = name.split(['/', '\\']).filter(|p| !p.is_empty() && *p != "." && *p != "..").collect();
    let Some(basename) = parts.last() else { return Vec::new() };
    let mut best = 0;
    let mut hits = Vec::new();
    for rel in files {
        let Some(filename) = rel.file_name().and_then(|n| n.to_str()) else { continue };
        if !filename.eq_ignore_ascii_case(basename) {
            continue;
        }
        if !rel.components().all(|p| matches!(p, std::path::Component::Normal(_))) {
            continue;
        }
        let matched = rel
            .iter()
            .rev()
            .zip(parts.iter().rev())
            .take_while(|(a, b)| a.to_str().is_some_and(|v| v.eq_ignore_ascii_case(b)))
            .count();
        let exact = matched > 1 && matched == parts.len() && matched == rel.components().count();
        let score = matched * 2 + usize::from(exact);
        if score > best {
            hits.clear();
            best = score;
        }
        if score == best {
            hits.push(root.join(rel));
        }
    }
    hits.sort_unstable();
    hits.dedup();
    hits
}

impl CodeView {
    pub fn source_candidates(&self, name: &str) -> Vec<PathBuf> {
        let Some(root) = self.root() else { return Vec::new() };
        let indexed = self.index.iter().flat_map(|idx| idx.files.iter().map(PathBuf::as_path));
        let open = self.tabs.iter().filter(|d| !d.virt).filter_map(|d| d.path.strip_prefix(root).ok());
        source_candidates(root, name, indexed.chain(open))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn log_source_resolution_prefers_directories_and_never_silently_picks_a_duplicate() {
        let root = Path::new("project");
        let lookup = |key| {
            source_candidates(
                root,
                key,
                ["src/main.c", "test/src/main.c", "test/src/main.c", "app/main.c", "中文/灯.c", "../outside.c"]
                    .map(Path::new)
                    .into_iter(),
            )
        };
        assert_eq!(lookup("main.c").len(), 3);
        assert_eq!(lookup("src/main.c"), [root.join("src/main.c")]);
        assert_eq!(lookup(r"C:\fw\test\src\main.c"), [root.join("test/src/main.c")]);
        assert_eq!(lookup(r"C:\fw\src\MAIN.c").len(), 2);
        assert_eq!(lookup("中文/灯.c"), [root.join("中文/灯.c")]);
        assert!(lookup("../outside.c").is_empty());
        assert!(lookup(r"\\server\external\file.c").is_empty());
    }
}
