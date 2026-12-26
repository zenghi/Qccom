//! The language server can propose edits, never execute commands or write files.
use super::*;

struct Change {
    range: Range<usize>,
    before: String,
    after: String,
    line: usize,
    selected: bool,
}
struct File {
    path: PathBuf,
    ver: Option<u64>,
    text: String,
    disk: String,
    edits: Vec<Change>,
}
pub(super) struct Review(Vec<File>);

fn checked_path(root: &Path, uri: &str) -> Option<PathBuf> {
    let path = lsp::from_uri(uri)?;
    if !path.is_absolute() || !path.starts_with(root) {
        return None;
    }
    let p = strip_unc(path.canonicalize().ok()?);
    let rel = p.strip_prefix(root).ok()?;
    if p != path || rel.components().any(|c| c.as_os_str().eq_ignore_ascii_case(".git")) {
        return None;
    }
    Some(p)
}

fn safe(d: &Doc) -> bool {
    d.textual() && !d.show_special && !d.missing && !d.ext_changed && d.format_job.is_none()
}

fn unsupported() -> String {
    t("不支持该编辑。仅支持工程内文本文件，不执行命令或文件操作。").into()
}

impl Review {
    fn build(view: &CodeView, req: &Request, v: &Value) -> Result<Self, String> {
        let root = view.root.as_deref().ok_or_else(changed)?;
        let mut changes = Vec::new();
        if let Some(map) = v["changes"].as_object() {
            if !v["documentChanges"].is_null() {
                return Err(unsupported());
            }
            for (uri, items) in map {
                changes.push((uri.as_str(), None, items));
            }
        } else if let Some(list) = v["documentChanges"].as_array() {
            for part in list {
                if part.get("kind").is_some() {
                    return Err(unsupported());
                }
                let doc = &part["textDocument"];
                changes.push((doc["uri"].as_str().ok_or_else(unsupported)?, doc["version"].as_i64(), &part["edits"]));
            }
        } else {
            return Err(unsupported());
        }
        if changes.is_empty() || changes.len() > 32 {
            return Err(unsupported());
        }
        let mut seen = HashSet::new();
        let mut files = Vec::new();
        let mut budget = 8 * 1024 * 1024;
        let mut count = 0;
        for (uri, version, items) in changes {
            let path = checked_path(root, uri).ok_or_else(unsupported)?;
            if !seen.insert(path.clone()) {
                return Err(unsupported());
            }
            let saved = req.snapshots.get(&path);
            if let Some(n) = version {
                if saved.and_then(|x| x.1) != Some(n) {
                    return Err(changed());
                }
            }
            let tab = view.tabs.iter().find(|d| d.path == path);
            if saved.map(|x| x.0) != tab.map(|d| d.buf.ver) {
                return Err(changed());
            }
            let loaded;
            let d = if let Some(d) = tab {
                d
            } else {
                if std::fs::metadata(&path).map_err(|_| changed())?.len() > 2 * 1024 * 1024 {
                    return Err(unsupported());
                }
                loaded = Doc::load(&path, root)?;
                &loaded
            };
            if !safe(d) || d.buf.text.len() > budget {
                return Err(changed());
            }
            budget -= d.buf.text.len();
            let mut edits = Vec::new();
            for edit in items.as_array().ok_or_else(unsupported)? {
                let range = span(&d.buf, &edit["range"]).ok_or_else(changed)?;
                let after = edit["newText"].as_str().ok_or_else(unsupported)?;
                if after.contains('\0')
                    || after.len() > budget
                    || d.gbk && encoding_rs::GBK.encode(after).2
                    || count >= 512
                    || edit
                        .get("annotationId")
                        .is_some_and(|id| id != "default" || v["changeAnnotations"]["default"]["needsConfirmation"] == true)
                {
                    return Err(unsupported());
                }
                let before = &d.buf.text[range.clone()];
                // A server may have looked at a stale on-disk index for closed files.
                if req.action == Act::SemanticRename && before != req.word {
                    return Err(changed());
                }
                if before == after {
                    continue;
                }
                budget -= after.len();
                count += 1;
                let line = d.buf.line_of(range.start);
                edits.push(Change {
                    range,
                    before: before.to_owned(),
                    after: after.replace("\r\n", "\n"),
                    line,
                    selected: true,
                });
            }
            edits.sort_by_key(|e| e.range.start);
            if edits.windows(2).any(|a| a[0].range.end > a[1].range.start || a[0].range.start == a[1].range.start) {
                return Err(unsupported());
            }
            if !edits.is_empty() {
                files.push(File {
                    path,
                    ver: tab.map(|d| d.buf.ver),
                    text: d.buf.text.clone(),
                    disk: d.saved_hash.clone(),
                    edits,
                });
            }
        }
        if files.is_empty() {
            return Err(nothing().to_owned());
        }
        Ok(Self(files))
    }
    pub(super) fn selected(&self) -> bool {
        self.0.iter().any(|f| f.edits.iter().any(|e| e.selected))
    }
    pub(super) fn draw(&mut self, ui: &mut Ui) {
        for file in &mut self.0 {
            ui.separator();
            ui.strong(file.path.display().to_string());
            for item in &mut file.edits {
                ui.checkbox(&mut item.selected, format!("L{}", item.line + 1));
                if !item.before.is_empty() {
                    ui.label(RichText::new(format!("− {}", item.before)).monospace().color(ERR()));
                }
                if !item.after.is_empty() {
                    ui.label(RichText::new(format!("+ {}", item.after)).monospace().color(OK()));
                }
            }
        }
    }
    fn apply(self, view: &mut CodeView, now: f64) -> Result<(), String> {
        let root = view.root.as_deref().ok_or_else(changed)?;
        let mut new_docs = Vec::new();
        let mut stages = Vec::new();
        // No tab insertions and no buffer changes until every selected file passes preflight.
        for f in self.0 {
            let changes: Vec<_> = f.edits.into_iter().filter(|e| e.selected).map(|e| (e.range, e.after)).collect();
            if changes.is_empty() {
                continue;
            }
            if checked_path(root, &lsp::to_uri(&f.path)).is_none() {
                return Err(changed());
            }
            let idx = if let Some(i) = view.tabs.iter().position(|d| d.path == f.path) {
                let d = &mut view.tabs[i];
                if Some(d.buf.ver) != f.ver || !safe(d) || d.buf.text != f.text || d.saved_hash != f.disk {
                    return Err(changed());
                }
                d.verify_saved()?;
                i
            } else {
                if f.ver.is_some() {
                    return Err(changed());
                }
                let d = Doc::load(&f.path, root)?;
                if !safe(&d) || d.buf.text != f.text || d.saved_hash != f.disk {
                    return Err(changed());
                }
                new_docs.push(d);
                view.tabs.len() + new_docs.len() - 1
            };
            stages.push((idx, changes));
        }
        if stages.is_empty() {
            return Err(changed());
        }
        view.tabs.extend(new_docs);
        view.semantic.undo.clear();
        for (idx, changes) in stages {
            let d = &mut view.tabs[idx];
            d.ed.replace_ranges(&mut d.buf, changes, now);
            d.syms_stale = Some(now);
            d.edited_at = Some(now);
            view.semantic.undo.push((d.path.clone(), d.buf.ver, crate::history::store::hash_of(d.buf.text.as_bytes())));
        }
        view.sync_tabs();
        view.update_find();
        Ok(())
    }
}
impl CodeView {
    pub(super) fn review_workspace(&mut self, req: &Request, v: &Value) {
        match Review::build(self, req, v) {
            Ok(review) => self.semantic.popup = Some(Panel::Review(review)),
            Err(e) => self.toast(e, WARN()),
        }
    }
    pub(super) fn apply_workspace(&mut self, review: Review, now: f64) {
        if let Err(e) = review.apply(self, now) {
            self.toast(e, WARN())
        } else {
            self.toast(t("已应用到编辑器草稿"), OK());
        }
    }
    pub(super) fn undo_workspace(&mut self) {
        let mut indices = Vec::new();
        for (p, ver, hash) in &self.semantic.undo {
            let Some(i) = self
                .tabs
                .iter()
                .position(|d| d.path == *p && d.buf.ver == *ver && safe(d) && crate::history::store::hash_of(d.buf.text.as_bytes()) == *hash)
            else {
                self.toast(changed(), WARN());
                return;
            };
            if self.tabs[i].verify_saved().is_err() {
                self.toast(changed(), WARN());
                return;
            }
            indices.push(i);
        }
        self.semantic.undo.clear();
        for i in indices {
            let d = &mut self.tabs[i];
            d.ed.undo(&mut d.buf);
            d.syms_stale = Some(0.);
            d.edited_at = Some(0.);
        }
        self.update_find();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn request(view: &CodeView) -> Request {
        let d = &view.tabs[0];
        Request {
            action: Act::SemanticRename,
            path: d.path.clone(),
            ver: d.buf.ver,
            head: d.ed.head(),
            rx: mpsc::channel().1,
            started: Instant::now(),
            automatic: false,
            word: "pin".into(),
            snapshots: HashMap::from([(d.path.clone(), (d.buf.ver, Some(5)))]),
        }
    }
    #[test]
    fn cross_file_semantic_review_is_all_or_nothing_and_undoable() {
        let dir = tempfile::tempdir().unwrap();
        let root = strip_unc(dir.path().canonicalize().unwrap());
        let a = root.join("a.c");
        let b = root.join("b.c");
        std::fs::write(&a, "/*😀*/pin;\r\n").unwrap();
        std::fs::write(&b, "pin++;\n").unwrap();
        let mut view = CodeView::new(Default::default());
        view.root = Some(root.clone());
        let mut d = Doc::load(&a, &root).unwrap();
        d.ed.replace_ranges(&mut d.buf, vec![(11..11, " ".to_owned())], 0.);
        let draft = d.buf.text.clone();
        view.tabs.push(d);
        let req = request(&view);
        let edit = |offset: usize| json!({"newText":"led","annotationId":"default","range":{"start":{"line":0,"character":offset},"end":{"line":0,"character":offset+3}}});
        let mut msg = json!({"documentChanges":[
            {"textDocument":{"uri":lsp::to_uri(&a),"version":5},"edits":[edit(6)]},
            {"textDocument":{"uri":lsp::to_uri(&b),"version":null},"edits":[edit(0)]}
        ]});
        let r = Review::build(&view, &req, &msg).unwrap();
        std::fs::write(&b, "ext++;\n").unwrap();
        assert!(r.apply(&mut view, 1.).is_err());
        assert_eq!(view.tabs.len(), 1);
        assert_eq!(view.tabs[0].buf.text, draft);
        std::fs::write(&b, "pin++;\n").unwrap();
        let r = Review::build(&view, &req, &msg).unwrap();
        msg["documentChanges"][0]["textDocument"]["version"] = json!(6);
        assert!(Review::build(&view, &req, &msg).is_err());
        msg["documentChanges"][0]["textDocument"]["version"] = json!(5);
        msg["documentChanges"][0]["edits"] = json!([edit(6), edit(6)]);
        assert!(Review::build(&view, &req, &msg).is_err());
        r.apply(&mut view, 2.).unwrap();
        assert_eq!(view.tabs[1].buf.text, "led++;\n");
        assert_eq!(view.tabs[0].buf.text, draft.replace("pin", "led"));
        assert_eq!(std::fs::read_to_string(&b).unwrap(), "pin++;\n");
        view.undo_workspace();
        assert_eq!(view.tabs[0].buf.text, draft);
        assert!(view.tabs[0].dirty());
        assert_eq!(view.tabs[1].buf.text, "pin++;\n");
        assert!(!view.tabs[1].dirty());
    }
    #[test]
    fn quick_fix_must_be_local_and_reviewed() {
        let dir = tempfile::tempdir().unwrap();
        let root = strip_unc(dir.path().canonicalize().unwrap());
        let path = root.join("main.cpp");
        std::fs::write(&path, "int i\n").unwrap();
        let mut view = CodeView::new(Default::default());
        view.root = Some(root.clone());
        view.tabs.push(Doc::load(&path, &root).unwrap());
        let mut req = request(&view);
        req.action = Act::QuickFix;
        let pos = json!({"line":0,"character":5});
        let edits = json!([{"newText":";","range":{"start":pos,"end":pos}}]);
        let outside = tempfile::NamedTempFile::new().unwrap();
        let mut data = json!({"changes":{(lsp::to_uri(&path)):edits}});
        let review = Review::build(&view, &req, &data).unwrap();
        assert_eq!(view.tabs[0].buf.text, "int i\n");
        data["changes"][lsp::to_uri(outside.path())] = edits;
        assert!(Review::build(&view, &req, &data).is_err());
        assert!(Review::build(&view, &req, &json!({"documentChanges":[{"kind":"delete"}]})).is_err());
        review.apply(&mut view, 1.).unwrap();
        assert_eq!(view.tabs[0].buf.text, "int i;\n");
    }
}
