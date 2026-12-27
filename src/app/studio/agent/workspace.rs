//! A task sees tracked text and an in-memory overlay. Tool calls can never
//! install that overlay. Only local review may apply it, or undo the exact
//! bytes installed by this task.
use super::tools::Verification;
use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc,
};

const FILE_LIMIT: usize = 512 * 1024;
const SNAPSHOT_LIMIT: usize = 4 * 1024 * 1024;
const CHANGE_LIMIT: usize = 16;
const COPY_LIMIT: usize = 256 * 1024 * 1024;
const BOM: &str = "\u{feff}";

#[derive(Clone, Debug)]
pub(super) struct Change {
    pub path: String,
    pub created: bool,
    pub before: String,
    pub after: String,
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Replacement {
    pub before: String,
    pub after: String,
    pub start_line: Option<usize>,
}

// A line hint limits the start position, never substitutes for an exact
// match. Restrict the first line even when the replacement spans several.
fn locate(text: &str, before: &str, line: Option<usize>) -> Result<usize, &'static str> {
    let (base, span) = match line {
        None => (0, text),
        Some(0) => return Err("start_line 从 1 开始"),
        Some(n) => {
            let mut start = 0;
            if n > 1 {
                start = text.match_indices('\n').nth(n - 2).ok_or("start_line 超出文件范围")?.0 + 1;
            }
            (start, &text[start..])
        }
    };
    let miss = "指定位置未找到原文，请重新读取当前草稿";
    let index = span.find(before).ok_or(miss)?;
    let starts_here = |offset| line.is_none() || !span[..offset].contains('\n');
    if !starts_here(index) {
        return Err(miss);
    }
    // Ordinary match_indices would miss overlapping matches like aa in aaa.
    let second = index + before.chars().next().ok_or(miss)?.len_utf8();
    if span[second..].find(before).is_some_and(|i| starts_here(second + i)) {
        return Err("原文有多处匹配，请提供 start_line 或增加前后文");
    }
    Ok(base + index)
}

#[derive(Clone)]
struct Document {
    created: bool,
    original: Vec<u8>,
    before: String,
    after: String,
}

impl Document {
    fn encoded(&self) -> Vec<u8> {
        let mut bytes = Vec::new();
        if self.original.starts_with(BOM.as_bytes()) {
            bytes.extend_from_slice(BOM.as_bytes());
        }
        if self.original.contains(&b'\r') {
            bytes.extend_from_slice(self.after.replace('\n', "\r\n").as_bytes());
        } else {
            bytes.extend_from_slice(self.after.as_bytes());
        }
        bytes
    }
}

// A worker stages results independently. Sharing the index and unmodified
// documents keeps a checkpoint inexpensive even with a large source tree.
#[derive(Clone)]
pub(super) struct Workspace {
    pub root: PathBuf,
    // Relative paths as spelled by Git. Do not turn a model argument into
    // a pathspec or guess case-insensitive aliases on Windows.
    tracked: Arc<BTreeSet<String>>,
    revision: String,
    docs: BTreeMap<String, Arc<Document>>,
    installed: BTreeSet<String>,
}

fn portable(part: &str) -> bool {
    let name = part.split('.').next().unwrap_or("").trim_end();
    !part.is_empty()
        && !matches!(part, "target" | "node_modules" | "dist" | "build")
        && !part.starts_with('.')
        && !part.ends_with(['.', ' '])
        && !part
            .chars()
            .any(|c| c.is_control() || r#"\:*?"<>|"#.contains(c) || matches!(c, '\u{fffd}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}'))
        && !matches!(name, "con" | "prn" | "aux" | "nul" | "conin$" | "conout$")
        && !["com", "lpt"]
            .iter()
            .any(|p| name.strip_prefix(p).is_some_and(|s| s.len() == 1 && s.as_bytes()[0].is_ascii_digit() || matches!(s, "¹" | "²" | "³")))
        && !matches!(name, "keys" | "key" | "certs" | "cert" | "cookies" | "id_rsa" | "id_ed25519" | "token" | "tokens")
        && ![
            "secret",
            "password",
            "credential",
            "private_key",
            "private-key",
            "privatekey",
            "api_key",
            "api-key",
            "apikey",
            "access_token",
            "access-token",
            "accesstoken",
        ]
        .iter()
        .any(|word| part.contains(word))
}

fn safe_name(path: &str) -> bool {
    path.len() <= 1024 && path.split('/').count() <= 64 && path.to_ascii_lowercase().split('/').all(portable)
}

// Allow a smaller set for inspection/editing than for a trusted local build.
// In particular, the agent cannot mutate manifests, build scripts or hooks.
pub(in crate::app::studio) fn allowed(path: &str) -> bool {
    if !safe_name(path) {
        return false;
    }
    let name = path.rsplit('/').next().unwrap_or("").to_ascii_lowercase();
    if matches!(
        name.as_str(),
        "build.rs" | "setup.py" | "conftest.py" | "sconstruct.py" | "sitecustomize.py" | "usercustomize.py" | "cmakelists.txt"
    ) || name.contains(".config.")
        || name.starts_with("requirements")
    {
        return false;
    }
    matches!(
        name.rsplit_once('.').map(|(_, ext)| ext),
        Some(
            "c" | "h"
                | "cc"
                | "hh"
                | "cpp"
                | "cxx"
                | "hxx"
                | "hpp"
                | "inl"
                | "inc"
                | "s"
                | "asm"
                | "ino"
                | "pde"
                | "rs"
                | "go"
                | "zig"
                | "py"
                | "pyi"
                | "js"
                | "mjs"
                | "cjs"
                | "ts"
                | "jsx"
                | "tsx"
                | "vue"
                | "java"
                | "kt"
                | "cs"
                | "swift"
                | "lua"
                | "rb"
                | "php"
                | "dart"
                | "m"
                | "mm"
                | "v"
                | "sv"
                | "vhd"
                | "vhdl"
                | "proto"
                | "css"
                | "html"
                | "md"
                | "rst"
                | "txt"
        )
    )
}

fn index(root: &Path) -> Result<(BTreeSet<String>, String), String> {
    // Include staged object IDs and branch identity. Switching branches or
    // staging changes mid-task invalidates an earlier approval.
    let listing = crate::git::git(root, &["-c", "core.fsmonitor=false", "ls-files", "--stage", "-z", "--", "."])?;
    if listing.len() > 16 * 1024 * 1024 {
        return Err("工程索引过大，请选择较小的子目录".into());
    }
    let mut names = BTreeSet::new();
    for entry in listing.split_terminator('\0') {
        let Some((meta, path)) = entry.split_once('\t') else { continue };
        if (meta.starts_with("100644 ") || meta.starts_with("100755 ")) && meta.ends_with(" 0") && safe_name(path) {
            names.insert(path.to_owned());
        }
    }
    if names.is_empty() {
        return Err("请先打开有 Git 跟踪文件的工程".into());
    }
    let head = crate::git::git(root, &["rev-parse", "--verify", "HEAD"]).unwrap_or_default();
    let branch = crate::git::git(root, &["symbolic-ref", "--quiet", "HEAD"]).unwrap_or_default();
    if head.is_empty() && branch.is_empty() {
        return Err("无法确认当前 Git 分支".into());
    }
    let id = format!("{}\n{head}\n{branch}", crate::history::store::hash_of(listing.as_bytes()));
    Ok((names, id))
}

fn linked(meta: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        meta.file_attributes() & 0x400 != 0
    }
    #[cfg(not(windows))]
    {
        meta.is_symlink()
    }
}

fn single_link(file: &File) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        file.metadata().is_ok_and(|m| m.nlink() == 1)
    }
    #[cfg(windows)]
    {
        use std::os::windows::io::AsRawHandle;
        use windows_sys::Win32::Storage::FileSystem::{GetFileInformationByHandle, BY_HANDLE_FILE_INFORMATION};
        let mut info = BY_HANDLE_FILE_INFORMATION::default();
        // SAFETY: file owns the live handle, info is writable for this call.
        unsafe { GetFileInformationByHandle(file.as_raw_handle(), &mut info) != 0 && info.nNumberOfLinks == 1 }
    }
    #[cfg(not(any(windows, unix)))]
    {
        let _ = file;
        false
    }
}

// Check every component, including in-tree links and Windows junctions. Check
// the opened file as well, and limit actual bytes even if the file grows.
fn ordinary(root: &Path, name: &str) -> Result<File, String> {
    if !safe_name(name) {
        return Err("文件路径不安全".into());
    }
    let mut path = root.to_owned();
    for part in name.split('/') {
        path.push(part);
        let meta = path.symlink_metadata().map_err(|_| format!("文件不存在或不可访问 · {name}"))?;
        if linked(&meta) || !meta.is_dir() && !meta.is_file() {
            return Err(format!("不支持链接或特殊文件 · {name}"));
        }
    }
    if !path.is_file() || path.canonicalize().as_ref().ok() != Some(&path) {
        return Err(format!("文件路径已变化 · {name}"));
    }
    let file = File::open(path).map_err(crate::history::io_msg)?;
    if !single_link(&file) || !file.metadata().is_ok_and(|m| m.is_file() && !linked(&m)) {
        return Err(format!("不支持多重链接 · {name}"));
    }
    Ok(file)
}

fn bytes(root: &Path, name: &str, limit: usize) -> Result<Vec<u8>, String> {
    let file = ordinary(root, name)?;
    let mut data = Vec::new();
    file.take(limit as u64 + 1).read_to_end(&mut data).map_err(crate::history::io_msg)?;
    if data.len() > limit {
        return Err(format!("文件超出读取上限 · {name}"));
    }
    Ok(data)
}

fn source(raw: &[u8]) -> Result<String, String> {
    let text = std::str::from_utf8(raw).map_err(|_| "仅支持 UTF-8 文本")?;
    let text = text.strip_prefix(BOM).unwrap_or(text).replace("\r\n", "\n");
    if text.chars().any(|c| c.is_control() && !matches!(c, '\n' | '\t')) {
        return Err("不支持二进制或含控制字符的文件".into());
    }
    Ok(text)
}

impl Workspace {
    pub fn new(root: &Path) -> Result<Self, String> {
        let root = root.canonicalize().map_err(|_| "工程目录不存在")?;
        let (tracked, revision) = index(&root)?;
        Ok(Self {
            root,
            tracked: Arc::new(tracked),
            revision,
            docs: BTreeMap::new(),
            installed: BTreeSet::new(),
        })
    }
    pub(super) fn build_inputs(&self) -> impl Iterator<Item = &str> {
        self.tracked.iter().map(String::as_str)
    }
    pub fn paths(&self) -> impl Iterator<Item = &str> {
        self.tracked.iter().map(String::as_str).filter(|p| allowed(p))
    }
    fn check_target(&self, path: &str) -> Result<(), String> {
        if !allowed(path) || !self.tracked.contains(path) {
            return Err("仅允许本工程中由 Git 跟踪的普通源文件".into());
        }
        Ok(())
    }
    pub fn check_revision(&self) -> Result<(), String> {
        if self.root.canonicalize().as_ref().ok() != Some(&self.root) || index(&self.root)?.1 != self.revision {
            return Err("分支、索引或工程位置已变化，请重新开始任务".into());
        }
        Ok(())
    }
    /// Searching does not implicitly grant permission to replace hits.
    pub fn inspect(&self, path: &str) -> Result<String, String> {
        self.check_target(path)?;
        if let Some(doc) = self.docs.get(path) {
            return Ok(doc.after.clone());
        }
        source(&bytes(&self.root, path, FILE_LIMIT)?)
    }
    pub fn inspect_disk(&self, path: &str) -> Result<String, String> {
        self.check_target(path)?;
        if self.docs.get(path).is_some_and(|d| d.created) {
            return Err("新建草稿尚未由 Git 跟踪".into());
        }
        source(&bytes(&self.root, path, FILE_LIMIT)?)
    }
    #[cfg(test)]
    pub fn read(&mut self, path: &str) -> Result<String, String> {
        self.enroll(path, None)
    }
    pub fn enroll(&mut self, path: &str, expected: Option<&str>) -> Result<String, String> {
        self.check_target(path)?;
        if let Some(doc) = self.docs.get(path) {
            return Ok(doc.after.clone());
        }
        let original = bytes(&self.root, path, FILE_LIMIT)?;
        if self.docs.len() >= 64 || self.docs.values().map(|d| d.original.len()).sum::<usize>() + original.len() > SNAPSHOT_LIMIT {
            return Err("读取快照已达 64 个文件或 4 MiB 上限".into());
        }
        let text = source(&original)?;
        if expected.is_some_and(|s| s != text) {
            return Err("读取期间文件发生了变化，请重新读取".into());
        }
        self.docs.insert(
            path.into(),
            Arc::new(Document {
                created: false,
                original,
                before: text.clone(),
                after: text.clone(),
            }),
        );
        Ok(text)
    }
    pub fn create(&mut self, path: &str, content: &str) -> Result<String, String> {
        if self.applied() || self.docs.len() >= 64 || self.docs.values().filter(|d| d.before != d.after).count() >= CHANGE_LIMIT {
            return Err("本次任务已应用或达到文件数量上限".into());
        }
        if !allowed(path) || content.trim().is_empty() || content.len() > 64 * 1024 {
            return Err("请选择新的工程内源文件，内容不能为空且不超过 64 KiB".into());
        }
        let folded = path.to_lowercase();
        if self.tracked.iter().any(|name| name.to_lowercase() == folded) {
            return Err("文件已存在，请先读取并编辑".into());
        }
        if let Some((dir, _)) = path.rsplit_once('/') {
            let prefix = format!("{dir}/");
            if !self.tracked.iter().any(|name| name.starts_with(&prefix)) {
                return Err("只能在已有 Git 跟踪文件的目录新建源文件".into());
            }
        }
        self.check_revision()?;
        vacant(&self.root, path)?;
        // Respect tracked deletions, unresolved entries and sparse checkouts.
        let indexed = crate::git::git(&self.root, &["-c", "core.fsmonitor=false", "--literal-pathspecs", "ls-files", "-z", "--cached", "--", path])?;
        let staged_deletion =
            crate::git::git(&self.root, &["rev-parse", "--verify", "HEAD"]).is_ok() && !crate::git::git(&self.root, &["--literal-pathspecs", "ls-tree", "-z", "HEAD", "--", path])?.is_empty();
        if !indexed.is_empty() || staged_deletion {
            return Err("目标路径已有 Git 记录".into());
        }
        let after = source(content.as_bytes())?;
        if after.trim().is_empty() {
            return Err("新建源文件不能为空".into());
        }
        Arc::make_mut(&mut self.tracked).insert(path.into());
        self.docs.insert(
            path.into(),
            Arc::new(Document {
                created: true,
                original: Vec::new(),
                before: String::new(),
                after,
            }),
        );
        Ok(format!("已新建草稿 · {path}，未写入工程"))
    }
    #[cfg(test)]
    pub fn edit(&mut self, path: &str, before: &str, after: &str) -> Result<String, String> {
        self.edit_blocks(
            path,
            &[Replacement {
                before: before.into(),
                after: after.into(),
                start_line: None,
            }],
        )
    }

    // Resolve every match in one immutable version. A failing block leaves
    // all preceding replacements unmodified, even inside the draft.
    pub fn edit_blocks(&mut self, path: &str, edits: &[Replacement]) -> Result<String, String> {
        if self.applied() {
            return Err("本次改动已应用，请先撤销或另起任务".into());
        }
        if !(1..=8).contains(&edits.len()) {
            return Err("一次只接受同一个文件中的 1 至 8 处修改".into());
        }
        let count = self.docs.values().filter(|d| d.before != d.after).count();
        let doc = self.docs.get_mut(path).ok_or("请先读取需修改的文件")?;
        if count >= CHANGE_LIMIT && doc.before == doc.after {
            return Err("一次任务最多修改 16 个文件".into());
        }
        if doc.original.contains(&b'\r') && doc.original.iter().filter(|&&c| c == b'\r').count() != doc.before.matches('\n').count() {
            return Err("文件混用了不同换行，请先统一换行".into());
        }
        let mut parts = Vec::with_capacity(edits.len());
        for (index, edit) in edits.iter().enumerate() {
            let before = edit.before.replace("\r\n", "\n");
            let after = edit.after.replace("\r\n", "\n");
            if before.trim().is_empty() || before == after || before.len().max(after.len()) > 64 * 1024 || after.starts_with(BOM) || after.chars().any(|c| c.is_control() && !matches!(c, '\n' | '\t'))
            {
                return Err("替换内容无效，请提供唯一的原文与新内容，每段最多 64 KiB".into());
            }
            let start = locate(&doc.after, &before, edit.start_line).map_err(|e| format!("#{} · {e}", index + 1))?;
            let line = doc.after[..start].matches('\n').count() + 1;
            parts.push((start, start + before.len(), after, line));
        }
        parts.sort_unstable_by_key(|p| p.0);
        let mut next = String::with_capacity(doc.after.len());
        let mut cursor = 0;
        for (start, end, after, _) in &parts {
            if *start < cursor {
                return Err("修改范围重叠，请合并重叠部分后重试，草稿未变".into());
            }
            next.push_str(&doc.after[cursor..*start]);
            next.push_str(after);
            cursor = *end;
        }
        next.push_str(&doc.after[cursor..]);
        if next == doc.after {
            return Err("组合修改未产生变化".into());
        }
        if doc.created && next.trim().is_empty() {
            return Err("新建源文件不能为空".into());
        }
        let eol_bytes = if doc.original.contains(&b'\r') { next.matches('\n').count() } else { 0 };
        if next.len() + eol_bytes + usize::from(doc.original.starts_with(BOM.as_bytes())) * BOM.len() > FILE_LIMIT {
            return Err("修改后文件超过 512 KiB".into());
        }
        let doc = Arc::make_mut(doc);
        doc.after = next;
        let lines = parts.iter().map(|v| v.3.to_string()).collect::<Vec<_>>().join("、");
        Ok(format!("已更新草稿 · {path} · 修改前第 {lines} 行，未写入工程"))
    }
    pub fn changes(&self) -> Vec<Change> {
        self.docs
            .iter()
            .filter(|(_, d)| d.before != d.after)
            .map(|(p, d)| Change {
                path: p.clone(),
                created: d.created,
                before: d.before.clone(),
                after: d.after.clone(),
            })
            .collect()
    }
    pub fn applied(&self) -> bool {
        !self.installed.is_empty()
    }
    /// Includes any files that could not be rolled back after a failed install.
    pub fn installed_paths(&self) -> Vec<String> {
        self.installed.iter().cloned().collect()
    }
    fn copy(&self, cancel: &AtomicBool) -> Result<tempfile::TempDir, String> {
        if cancel.load(Ordering::Acquire) {
            return Err("已取消".into());
        }
        if self.applied() || self.tracked.len() > 20_000 {
            return Err("副本只支持未应用的任务和最多 2 万个跟踪文件".into());
        }
        self.check_revision()?;
        let tmp = tempfile::Builder::new().prefix("qccom-agent-").tempdir().map_err(crate::history::io_msg)?;
        let mut remaining = COPY_LIMIT;
        for name in self.tracked.iter() {
            if cancel.load(Ordering::Acquire) {
                return Err("已取消".into());
            }
            let doc = self.docs.get(name);
            let source = if doc.is_some_and(|d| d.created) {
                vacant(&self.root, name)?;
                None
            } else {
                Some(match ordinary(&self.root, name) {
                    Ok(f) => f,
                    Err(_) if doc.is_none() => continue,
                    Err(e) => return Err(e),
                })
            };
            let dest = tmp.path().join(name);
            fs::create_dir_all(dest.parent().ok_or("副本路径无效")?).map_err(crate::history::io_msg)?;
            let mut out = File::create_new(dest).map_err(crate::history::io_msg)?;
            let copied = if let Some(doc) = doc {
                if !doc.created && bytes(&self.root, name, FILE_LIMIT)? != doc.original {
                    return Err(format!("文件已有外部变更 · {name}"));
                }
                let data = if doc.after == doc.before { doc.original.clone() } else { doc.encoded() };
                out.write_all(&data).map_err(crate::history::io_msg)?;
                data.len()
            } else {
                std::io::copy(&mut source.ok_or("源文件缺失")?.take(remaining as u64 + 1), &mut out).map_err(crate::history::io_msg)? as usize
            };
            remaining = remaining.checked_sub(copied).ok_or("临时副本总量上限为 256 MiB")?;
        }
        self.check_revision()?;
        Ok(tmp)
    }

    pub(super) fn has_input(&self, name: &str) -> bool {
        self.tracked.contains(name) && ordinary(&self.root, name).is_ok()
    }
    pub fn verify(&self, action: Verification, cancel: Arc<AtomicBool>) -> Result<String, String> {
        self.verify_guarded(action, cancel, None)
    }
    pub(super) fn verify_guarded(&self, action: Verification, cancel: Arc<AtomicBool>, attempt: Option<&mut super::repair::Attempt>) -> Result<String, String> {
        let tmp = self.copy(&cancel)?;
        action.execute(self, tmp.path(), cancel, attempt)
    }

    fn selected_paths(&self, paths: &[String]) -> Result<BTreeSet<String>, String> {
        if self.applied() || paths.is_empty() || paths.len() > CHANGE_LIMIT {
            return Err("请选择尚未应用的改动".into());
        }
        let selected: BTreeSet<_> = paths.iter().cloned().collect();
        if selected.len() != paths.len() || paths.iter().any(|path| !self.docs.get(path).is_some_and(|d| d.before != d.after)) {
            return Err("选择项重复或已经过期".into());
        }
        Ok(selected)
    }

    /// Verify the exact overlay offered by local review. An unchecked edit
    /// still participates in stale-file checks, but contributes its original
    /// bytes. An unchecked addition is absent, including from build detection.
    pub(super) fn selection(&self, paths: &[String]) -> Result<Self, String> {
        let selected = self.selected_paths(paths)?;
        let mut tracked = self.tracked.clone();
        let mut docs = BTreeMap::new();
        for (name, doc) in &self.docs {
            let mut copy = doc.clone();
            if !selected.contains(name) {
                if doc.created {
                    Arc::make_mut(&mut tracked).remove(name);
                    continue;
                }
                if doc.after != doc.before {
                    Arc::make_mut(&mut copy).after.clone_from(&doc.before);
                }
            }
            docs.insert(name.clone(), copy);
        }
        Ok(Self {
            root: self.root.clone(),
            revision: self.revision.clone(),
            tracked,
            docs,
            installed: Default::default(),
        })
    }

    pub fn apply(&mut self, paths: &[String]) -> Result<(), String> {
        self.install(self.selected_paths(paths)?, false)
    }

    pub fn undo(&mut self) -> Result<(), String> {
        if !self.applied() {
            return Err("本任务没有可以撤销的改动".into());
        }
        self.install(self.installed.clone(), true)
    }

    fn install(&mut self, names: BTreeSet<String>, undo: bool) -> Result<(), String> {
        self.check_revision()?;
        // Prepare both directions before the first rename. Never use a fallback
        // that truncates the target. Atomicity is per file, not across a crash.
        let mut staged = Vec::with_capacity(names.len());
        for name in names {
            let doc = &self.docs[&name];
            let mut from = (!doc.created).then(|| doc.original.clone());
            let mut to = Some(doc.encoded());
            if undo {
                std::mem::swap(&mut from, &mut to);
            }
            staged.push(Staged::new(&self.root, name, from, to)?);
        }
        self.check_revision()?;
        let mut committed: Vec<Staged> = Vec::new();
        for mut file in staged {
            if let Err(mut error) = file.commit(&self.root, false) {
                for mut earlier in committed.into_iter().rev() {
                    if let Err(e) = earlier.commit(&self.root, true) {
                        error.push_str(&format!("\n自动恢复失败，请核对 {} · {e}", earlier.name));
                        continue;
                    }
                    self.mark(&earlier.name, undo);
                }
                return Err(error);
            }
            self.mark(&file.name, !undo);
            committed.push(file);
        }
        Ok(())
    }
    fn mark(&mut self, name: &str, applied: bool) {
        if applied {
            self.installed.insert(name.to_owned());
        } else {
            self.installed.remove(name);
        }
    }
}

// A new path is never resolved through a symlink, even one that points
// inside this repository. symlink_metadata also detects dangling links.
fn vacant(root: &Path, name: &str) -> Result<(), String> {
    if !allowed(name) {
        return Err("文件名无效".into());
    }
    let mut parent = root.to_owned();
    if let Some((prefix, _)) = name.rsplit_once('/') {
        for component in prefix.split('/') {
            parent.push(component);
            let meta = parent.symlink_metadata().map_err(|_| "请先创建工程目录")?;
            if !meta.is_dir() || linked(&meta) {
                return Err("目标目录不是普通文件夹".into());
            }
        }
    }
    if parent.canonicalize().as_ref().ok() != Some(&parent) || !root.join(name).symlink_metadata().is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound) {
        return Err(format!("目标文件已存在或目录已变化 · {name}"));
    }
    Ok(())
}

fn unchanged(root: &Path, name: &str, expected: Option<&[u8]>) -> Result<(), String> {
    match expected {
        None => vacant(root, name),
        Some(data) if bytes(root, name, FILE_LIMIT)? == data => Ok(()),
        _ => Err(format!("文件已被修改，请重新核对 · {name}")),
    }
}

struct Staged {
    name: String,
    from: Option<Vec<u8>>,
    to: Option<Vec<u8>>,
    replacement: Option<tempfile::NamedTempFile>,
    rollback: Option<tempfile::NamedTempFile>,
}
impl Staged {
    fn new(root: &Path, name: String, from: Option<Vec<u8>>, to: Option<Vec<u8>>) -> Result<Self, String> {
        unchanged(root, &name, from.as_deref())?;
        let path = root.join(&name);
        let permissions = if from.is_some() {
            let permissions = path.metadata().map_err(crate::history::io_msg)?.permissions();
            if permissions.readonly() {
                return Err(format!("文件为只读 · {name}"));
            }
            Some(permissions)
        } else {
            None
        };
        let stage = |data: Option<&[u8]>| -> Result<tempfile::NamedTempFile, String> {
            let dir = path.parent().ok_or("文件路径无效")?;
            let mut tmp = tempfile::Builder::new().prefix(".qccom-agent-").suffix(".qccom~").tempfile_in(dir).map_err(crate::history::io_msg)?;
            if let Some(data) = data {
                tmp.write_all(data).map_err(crate::history::io_msg)?;
                if let Some(mode) = &permissions {
                    tmp.as_file().set_permissions(mode.clone()).map_err(crate::history::io_msg)?;
                }
                tmp.as_file().sync_all().map_err(crate::history::io_msg)?;
            }
            Ok(tmp)
        };
        let replacement = Some(stage(to.as_deref())?);
        let rollback = Some(stage(from.as_deref())?);
        Ok(Self {
            name,
            from,
            to,
            replacement,
            rollback,
        })
    }
    fn commit(&mut self, root: &Path, rollback: bool) -> Result<(), String> {
        let (from, to, tmp) = if rollback {
            (&self.to, &self.from, self.rollback.take())
        } else {
            (&self.from, &self.to, self.replacement.take())
        };
        let tmp = tmp.ok_or("事务文件已使用")?;
        let path = root.join(&self.name);
        unchanged(root, &self.name, from.as_deref())?;
        if let Some(data) = to {
            if from.is_none() {
                tmp.persist_noclobber(&path).map_err(|e| crate::history::io_msg(e.error))?;
            } else {
                tmp.persist(&path).map_err(|e| crate::history::io_msg(e.error))?;
            }
            crate::history::saved(&path, data);
        } else {
            // Undo of a creation. Move into a private placeholder, then check
            // the actual displaced bytes. Never unlink a newly arrived file.
            let tmp = tmp.into_temp_path();
            fs::rename(&path, &tmp).map_err(crate::history::io_msg)?;
            let matches = tmp.symlink_metadata().is_ok_and(|m| m.is_file() && !linked(&m) && m.len() <= FILE_LIMIT as u64) && fs::read(&tmp).as_ref().ok() == from.as_ref();
            if !matches {
                if let Err(err) = tmp.persist_noclobber(&path) {
                    let backup = err.path.keep().map_err(|e| e.to_string())?;
                    return Err(format!("文件已变化，保留副本 · {}", backup.display()));
                }
                return Err(format!("文件已变化，撤销中止 · {}", self.name));
            }
            crate::history::removed(&path);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn project() -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        crate::git::git(root, &["init", "-q"]).unwrap();
        fs::create_dir(root.join("src")).unwrap();
        fs::write(root.join("src/a.c"), "\u{feff}int x = 2;\r\n// 测试\r\n").unwrap();
        fs::write(root.join("src/b.h"), "#define Y 3\n").unwrap();
        fs::write(root.join("src/secret.h"), "test").unwrap();
        fs::write(root.join("build.rs"), "fn main() {}\n").unwrap();
        fs::write(root.join("Cargo.toml"), "[package]\n").unwrap();
        crate::git::git(root, &["add", "-f", "."]).unwrap();
        fs::write(root.join("extra.c"), "untracked").unwrap();
        dir
    }
    fn changes(root: &Path) -> Workspace {
        let mut w = Workspace::new(root).unwrap();
        assert_eq!(w.read("src/a.c").unwrap(), "int x = 2;\n// 测试\n");
        w.read("src/b.h").unwrap();
        w.edit("src/a.c", "x = 2;", "x = 8;\r\nint z = 2;").unwrap();
        w.edit("src/b.h", "Y 3", "Y 9").unwrap();
        w
    }

    #[test]
    fn selected_verification_uses_only_chosen_changes_and_detects_disk_drift() {
        let dir = project();
        let root = dir.path();
        let mut w = changes(root);
        w.create("src/new.c", "int new_value;\n").unwrap();
        let paths = ["src/b.h".to_string()];
        let subset = w.selection(&paths).unwrap();
        let cancel = AtomicBool::new(false);
        let temp = subset.copy(&cancel).unwrap();
        assert_eq!(fs::read(temp.path().join("src/a.c")).unwrap(), fs::read(root.join("src/a.c")).unwrap());
        assert_eq!(fs::read_to_string(temp.path().join("src/b.h")).unwrap(), "#define Y 9\n");
        assert!(!temp.path().join("src/new.c").exists());
        assert_eq!(fs::read_to_string(root.join("src/b.h")).unwrap(), "#define Y 3\n");
        assert_eq!(w.changes().len(), 3);
        assert_eq!(subset.changes().len(), 1);
        assert!(w.selection(&[]).is_err() && w.selection(&["extra.c".into()]).is_err());
        assert!(w.selection(&["src/b.h".into(), "src/b.h".into()]).is_err());
        let addition = w.selection(&["src/new.c".into()]).unwrap().copy(&cancel).unwrap();
        assert!(addition.path().join("src/new.c").is_file() && !root.join("src/new.c").exists());
        fs::write(root.join("src/a.c"), "external").unwrap();
        assert!(subset.copy(&cancel).is_err());
    }

    #[test]
    fn edit_blocks_use_one_based_exact_anchors_and_one_immutable_snapshot() {
        let dir = project();
        let root = dir.path();
        let original = "首行\r\nwait(2);\r\nwait(2);\r\n// done\r\n";
        fs::write(root.join("src/a.c"), original).unwrap();
        let mut w = Workspace::new(root).unwrap();
        w.read("src/a.c").unwrap();
        let block = |before: &str, after: &str, start_line| Replacement {
            before: before.into(),
            after: after.into(),
            start_line,
        };
        for bad in [
            vec![block("wait(2);", "no", None)],
            vec![block("wait(2);", "no", Some(1))],
            vec![block("wait(2);", "no", Some(0))],
            vec![block("wait(2);", "no", Some(usize::MAX))],
            vec![block("首行", "new", None), block("not here", "missing", None)],
            vec![block("wait(2);", "no", Some(2)), block("2", "8", Some(2))],
            vec![block("wait(2);", "new", Some(2)), block("new", "no", Some(2))],
            vec![block("首行", "new", None), block("// done", "\0", None)],
        ] {
            assert!(w.edit_blocks("src/a.c", &bad).is_err());
            assert!(w.changes().is_empty());
        }
        assert!(locate("哈哈哈", "哈哈", Some(1)).is_err());
        let result = w
            .edit_blocks(
                "src/a.c",
                &[block("wait(2);\r\n// done", "wait(9);", Some(3)), block("首行", "首行\n新增", Some(1)), block("2", "6", Some(2))],
            )
            .unwrap();
        assert!(result.contains("1、2、3"));
        assert_eq!(w.inspect("src/a.c").unwrap(), "首行\n新增\nwait(6);\nwait(9);\n");
        assert_eq!(w.docs["src/a.c"].encoded(), "首行\r\n新增\r\nwait(6);\r\nwait(9);\r\n".as_bytes());
        assert_eq!(fs::read_to_string(root.join("src/a.c")).unwrap(), original);
    }

    #[test]
    fn source_boundary_and_unique_replacement() {
        let dir = project();
        let root = dir.path();
        let mut w = Workspace::new(root).unwrap();
        assert_eq!(w.paths().collect::<Vec<_>>(), ["src/a.c", "src/b.h"]);
        for bad in [
            "extra.c",
            "src/../extra.c",
            "src//a.c",
            "../main.c",
            ".git/main.c",
            ".env",
            "src/secret.h",
            "src/COM1.c",
            "build.rs",
            "Cargo.toml",
            "/src/a.c",
            "src\\a.c",
            "src/a.c:payload.c",
            "src/A.c",
            "src/keys/access.c",
        ] {
            assert!(w.read(bad).is_err(), "{bad}");
        }
        assert!(w.inspect("src/a.c").is_ok());
        assert!(w.edit("src/a.c", "2", "8").is_err());
        w.read("src/a.c").unwrap();
        w.edit("src/a.c", "2", "aaa").unwrap();
        assert!(w.edit("src/a.c", "aa", "abc").is_err());
        assert!(w.edit("src/a.c", "aaa", "x\0").is_err());
        assert_eq!(w.inspect("src/a.c").unwrap(), "int x = aaa;\n// 测试\n");
        assert_eq!(w.changes()[0].before, "int x = 2;\n// 测试\n");
        w.edit("src/a.c", "aaa", "2").unwrap();
        assert!(w.changes().is_empty());
    }

    #[test]
    fn verification_copy_contains_every_draft_without_writing_worktree() {
        let dir = project();
        let root = dir.path();
        let w = changes(root);
        assert!(w.copy(&AtomicBool::new(true)).is_err());
        assert!(w.verify(Verification::Ninja, Arc::new(AtomicBool::new(false))).is_err());
        let copy = w.copy(&AtomicBool::new(false)).unwrap();
        assert_eq!(fs::read_to_string(copy.path().join("src/a.c")).unwrap(), "\u{feff}int x = 8;\r\nint z = 2;\r\n// 测试\r\n");
        assert_eq!(fs::read_to_string(copy.path().join("src/b.h")).unwrap(), "#define Y 9\n");
        assert!(copy.path().join("Cargo.toml").exists());
        assert!(copy.path().join("build.rs").exists());
        for file in ["extra.c", ".git", "src/secret.h"] {
            assert!(!copy.path().join(file).exists());
        }
        assert_eq!(fs::read_to_string(root.join("src/b.h")).unwrap(), "#define Y 3\n");
        fs::write(root.join("src/a.c"), "external").unwrap();
        assert!(w.copy(&AtomicBool::new(false)).is_err());
    }

    #[test]
    fn multi_file_preflight_selected_apply_and_guarded_undo() {
        let dir = project();
        let root = dir.path();
        let mut w = changes(root);
        let a = root.join("src/a.c");
        let b = root.join("src/b.h");
        let original = fs::read(&a).unwrap();
        let paths = ["src/a.c".to_owned(), "src/b.h".to_owned()];
        fs::write(&b, "other").unwrap();
        assert!(w.apply(&paths).is_err());
        assert_eq!(fs::read(&a).unwrap(), original);
        fs::write(&b, "#define Y 3\n").unwrap();
        assert!(w.apply(&[]).is_err());
        w.apply(&paths[..1]).unwrap();
        assert!(w.applied());
        assert_eq!(w.installed_paths(), paths[..1]);
        assert_eq!(fs::read_to_string(&a).unwrap(), "\u{feff}int x = 8;\r\nint z = 2;\r\n// 测试\r\n");
        assert_eq!(fs::read_to_string(&b).unwrap(), "#define Y 3\n");
        w.undo().unwrap();
        assert!(!w.applied());
        assert_eq!(fs::read(&a).unwrap(), original);
        w.apply(&paths).unwrap();
        assert_eq!(fs::read_to_string(&b).unwrap(), "#define Y 9\n");
        fs::write(&b, "newer").unwrap();
        assert!(w.undo().is_err());
        assert_eq!(fs::read_to_string(&b).unwrap(), "newer");
        assert_ne!(fs::read(&a).unwrap(), original);
        fs::write(&b, "#define Y 9\n").unwrap();
        w.undo().unwrap();
        assert_eq!(fs::read(&a).unwrap(), original);
        assert_eq!(fs::read_to_string(&b).unwrap(), "#define Y 3\n");
    }

    #[test]
    fn new_source_is_in_the_copy_and_restores_absence() {
        let dir = project();
        let root = dir.path();
        let mut w = changes(root);
        let path = "src/test.c";
        for bad in [
            "src/a.c",
            "src/A.c",
            "extra.c",
            "src/no_dir/new.c",
            "src/test.bin",
            ".git/hooks/new.c",
            "src/build.rs",
            "../new.c",
            "src/secret.c",
            "src/CMakeLists.txt",
        ] {
            assert!(w.create(bad, "new").is_err(), "{bad}");
        }
        w.create(path, "int result;\r\n").unwrap();
        assert!(w.create(path, "another").is_err());
        assert!(w.paths().any(|p| p == path));
        assert!(w.inspect_disk(path).is_err());
        assert_eq!(w.read(path).unwrap(), "int result;\n");
        w.edit(path, "result", "test").unwrap();
        assert_eq!(w.inspect(path).unwrap(), "int test;\n");
        assert!(w.changes().iter().any(|c| c.path == path && c.created && c.before.is_empty()));
        let copy = w.copy(&AtomicBool::new(false)).unwrap();
        assert_eq!(fs::read_to_string(copy.path().join(path)).unwrap(), "int test;\n");
        assert!(!root.join(path).exists());
        w.apply(&["src/a.c".into(), path.into()]).unwrap();
        assert_eq!(fs::read_to_string(root.join(path)).unwrap(), "int test;\n");
        w.undo().unwrap();
        assert!(!root.join(path).exists());
        assert_eq!(fs::read_to_string(root.join("src/a.c")).unwrap(), "\u{feff}int x = 2;\r\n// 测试\r\n");
    }

    #[test]
    fn respects_staged_deletions_and_branch_switches() {
        let dir = project();
        let root = dir.path();
        crate::git::git(root, &["-c", "user.name=Test", "-c", "user.email=qa@example.test", "commit", "-qm", "base"]).unwrap();
        crate::git::git(root, &["rm", "-q", "src/a.c"]).unwrap();
        let mut w = Workspace::new(root).unwrap();
        assert!(w.create("src/a.c", "new").is_err());
        w.create("src/new.c", "new").unwrap();
        crate::git::git(root, &["checkout", "-qb", "switch-test"]).unwrap();
        assert!(w.apply(&["src/new.c".into()]).is_err());
        assert!(!root.join("src/new.c").exists());
    }

    #[test]
    fn creation_never_overwrites_local_work_or_cleans_up_edited_files() {
        let dir = project();
        let root = dir.path();
        let mut w = changes(root);
        let path = "src/local.rs";
        w.create(path, "fn test() {}").unwrap();
        fs::write(root.join(path), "my work").unwrap();
        assert!(w.copy(&AtomicBool::new(false)).is_err());
        assert!(w.apply(&["src/b.h".into(), path.into()]).is_err());
        assert_eq!(fs::read_to_string(root.join(path)).unwrap(), "my work");
        assert_eq!(fs::read_to_string(root.join("src/b.h")).unwrap(), "#define Y 3\n");
        fs::remove_file(root.join(path)).unwrap();
        w.apply(&[path.into()]).unwrap();
        fs::write(root.join(path), "further work").unwrap();
        assert!(w.undo().is_err());
        assert_eq!(fs::read_to_string(root.join(path)).unwrap(), "further work");
    }

    #[test]
    fn recheck_before_rename_and_rollback() {
        let dir = project();
        let root = dir.path().canonicalize().unwrap();
        let b = root.join("src/b.h");
        let mut file = Staged::new(&root, "src/b.h".into(), Some(fs::read(&b).unwrap()), Some(b"new".to_vec())).unwrap();
        file.commit(&root, false).unwrap();
        file.commit(&root, true).unwrap();
        assert_eq!(fs::read_to_string(&b).unwrap(), "#define Y 3\n");
        let mut file = Staged::new(&root, "src/b.h".into(), Some(fs::read(&b).unwrap()), Some(b"new".to_vec())).unwrap();
        fs::write(&b, "raced").unwrap();
        assert!(file.commit(&root, false).is_err());
        assert_eq!(fs::read_to_string(&b).unwrap(), "raced");
    }

    #[test]
    fn refuses_index_changes_and_binary_or_mixed_newlines() {
        let dir = project();
        let root = dir.path();
        let mut w = changes(root);
        crate::git::git(root, &["add", "-f", "extra.c"]).unwrap();
        assert!(w.apply(&["src/a.c".into()]).is_err());
        let mut w = Workspace::new(root).unwrap();
        fs::write(root.join("extra.c"), b"foo\0bar").unwrap();
        assert!(w.read("extra.c").is_err());
        fs::write(root.join("extra.c"), b"foo\r\nbar\n").unwrap();
        w.read("extra.c").unwrap();
        assert!(w.edit("extra.c", "foo", "baz").is_err());
    }

    #[cfg(unix)]
    #[test]
    fn links_cannot_escape_or_alias_targets() {
        let dir = project();
        let root = dir.path();
        let mut w = changes(root);
        let a = root.join("src/a.c");
        w.create("src/new.c", "void test(void);").unwrap();
        let missing = root.join("absent");
        std::os::unix::fs::symlink(&missing, root.join("src/new.c")).unwrap();
        assert!(w.apply(&["src/new.c".into()]).is_err());
        assert!(root.join("src/new.c").is_symlink());
        fs::remove_file(root.join("src/new.c")).unwrap();
        fs::hard_link(&a, root.join("alias.c")).unwrap();
        assert!(w.apply(&["src/a.c".into()]).is_err());
        fs::remove_file(root.join("alias.c")).unwrap();
        fs::rename(root.join("src"), root.join("renamed")).unwrap();
        std::os::unix::fs::symlink(root.join("renamed"), root.join("src")).unwrap();
        assert!(w.apply(&["src/a.c".into()]).is_err());
        assert!(w.apply(&["src/new.c".into()]).is_err());
        let mut other = Workspace::new(root).unwrap();
        assert!(other.read("src/a.c").is_err());
    }
}
