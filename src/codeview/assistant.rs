use super::*;
impl CodeView {
    fn assist_doc(&self, path: &Path) -> Result<&Doc, String> {
        let doc = self
            .tabs
            .get(self.active)
            .filter(|d| d.textual() && !d.show_special && d.path.canonicalize().ok().as_deref() == Some(path))
            .ok_or("请先在代码页打开并选中目标文件")?;
        if doc.ext_changed || doc.missing || doc.format_job.is_some() {
            return Err("文件已变更或仍在格式化，请先确认编辑器状态".into());
        }
        Ok(doc)
    }
    pub(crate) fn assist_signature(&self, path: &Path, before: &str) -> Result<String, String> {
        let doc = self.assist_doc(path)?;
        let first = doc.buf.text.find(before).filter(|_| !before.is_empty()).ok_or("原文与当前文件不匹配")?;
        if doc.buf.text.rfind(before) != Some(first) {
            return Err("原文在文档中不唯一，请提供更多上下文".into());
        }
        Ok(crate::history::store::hash_of(doc.buf.text.as_bytes()))
    }
    pub(crate) fn assist_edit(&mut self, path: &Path, before: &str, after: String, expected: String, now: f64) -> Result<(), String> {
        if self.assist_signature(path, before)? != expected {
            return Err("文档在预览后已变化，未修改".into());
        }
        let d = &mut self.tabs[self.active];
        d.verify_saved()?;
        let a = d.buf.text.find(before).ok_or("找不到原文")?;
        d.ed.replace_ranges(&mut d.buf, vec![(a..a + before.len(), after)], now);
        d.syms_stale = Some(now);
        d.edited_at = Some(now);
        self.update_find();
        Ok(())
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reviewed_edits_require_exact_snapshot_and_leave_disk_untouched() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().canonicalize().unwrap().join("main.c");
        std::fs::write(&path, "int value = 1;\nint other;\n").unwrap();
        let mut code = CodeView::new(Default::default());
        code.open_file(&path, None);
        assert!(code.assist_signature(&path, "int").is_err());
        let sig = code.assist_signature(&path, "value = 1").unwrap();
        assert!(code.assist_edit(&path, "value = 1", "value = 2".into(), "stale".into(), 1.).is_err());
        code.assist_edit(&path, "value = 1", "value = 2".into(), sig, 1.).unwrap();
        assert!(code.tabs[0].buf.text.contains("value = 2"));
        assert!(std::fs::read_to_string(path).unwrap().contains("value = 1"));
        let doc = &mut code.tabs[0];
        assert!(doc.ed.undo(&mut doc.buf));
        assert!(doc.buf.text.contains("value = 1"));
    }
}

impl CodeView {
    pub(crate) fn assistant_version(&self, path: &Path) -> Result<String, String> {
        let d = self.assist_doc(path)?;
        Ok(format!("{}:{}:{}", d.buf.ver, d.saved_hash, crate::history::store::hash_of(d.buf.text.as_bytes())))
    }

    /// Ranges are located against a single immutable snapshot before any
    /// write. Discarded blocks never reach the editor or the verification copy.
    pub(crate) fn review_blocks(&mut self, path: &Path, version: &str, blocks: &[(String, String)], apply: bool, now: f64) -> Result<Vec<u8>, String> {
        if self.assistant_version(path)? != version {
            return Err("草稿已变化，请重新比对".into());
        }
        let doc = &mut self.tabs[self.active];
        doc.verify_saved()?;
        if blocks.is_empty() {
            return Err("请先勾选改动".into());
        }
        let mut ranges = vec![];
        for (before, after) in blocks {
            let Some(pos) = doc.buf.text.find(before) else {
                return Err("原文已变化，请重新比对".into());
            };
            if before.is_empty() || doc.buf.text.rfind(before) != Some(pos) {
                return Err("改动原文不唯一，请附加更多上下文".into());
            }
            if doc.gbk && encoding_rs::GBK.encode(after).2 {
                return Err("新内容无法使用当前 GBK 编码保存".into());
            }
            ranges.push((pos..pos + before.len(), after.clone()));
        }
        ranges.sort_by_key(|(r, _)| r.start);
        if ranges.windows(2).any(|p| p[0].0.end > p[1].0.start) {
            return Err("勾选的改动重叠，请仅保留其中一项".into());
        }
        if apply {
            doc.ed.replace_ranges(&mut doc.buf, ranges, now);
            doc.syms_stale = Some(now);
            doc.edited_at = Some(now);
            self.update_find();
            Ok(Vec::new())
        } else {
            let mut text = doc.buf.text.clone();
            for (r, after) in ranges.into_iter().rev() {
                text.replace_range(r, &after);
            }
            Ok(encoded_bytes(text, doc.crlf, doc.gbk, doc.bom))
        }
    }
}

#[cfg(test)]
mod block_tests {
    use super::*;
    #[test]
    fn review_is_atomic_preserves_encoding_and_can_undo() {
        let dir = tempfile::tempdir().unwrap();
        let f = dir.path().canonicalize().unwrap().join("code.c");
        let original = "\u{feff}// 中文\r\nint first;\r\nint second;\r\n";
        std::fs::write(&f, original).unwrap();
        let mut code = CodeView::new(Default::default());
        code.open_file(&f, None);
        let sig = code.assistant_version(&f).unwrap();
        let mut changes = vec![("int first".into(), "long first".into()), ("second".into(), "last".into())];
        let result = code.review_blocks(&f, &sig, &changes, false, 1.).unwrap();
        assert_eq!(result, original.replace("second", "last").replace("int first", "long first").as_bytes());
        changes.push(("first".into(), "oops".into()));
        assert!(code.review_blocks(&f, &sig, &changes, true, 1.).is_err());
        assert_eq!(sig, code.assistant_version(&f).unwrap());
        changes.pop();
        let before = code.tabs[0].buf.text.clone();
        code.review_blocks(&f, &sig, &changes, true, 1.).unwrap();
        assert!(code.review_blocks(&f, &sig, &changes, true, 1.).is_err());
        let d = &mut code.tabs[0];
        assert!(d.ed.undo(&mut d.buf));
        assert_eq!(d.buf.text, before);
        assert_eq!(std::fs::read_to_string(f).unwrap(), original);
    }
}

impl CodeView {
    /// Never approve a disk transaction over a dirty, conflicted or formatting tab.
    pub(crate) fn agent_write_guard(&mut self, root: &Path, paths: &[String]) -> Result<(), String> {
        for d in &mut self.tabs {
            if d.virt {
                continue;
            }
            let resolved = d.path.canonicalize().unwrap_or_else(|_| d.path.clone());
            if !paths.iter().any(|path| {
                let file = root.join(path);
                resolved == file || (cfg!(windows) && resolved.to_string_lossy().eq_ignore_ascii_case(&file.to_string_lossy()))
            }) {
                continue;
            }
            if d.dirty() || d.ext_changed || d.missing || d.format_job.is_some() {
                return Err(format!("请先处理未保存或已变化的文件 {}", d.path.display()));
            }
            d.verify_saved()?;
        }
        Ok(())
    }
}
