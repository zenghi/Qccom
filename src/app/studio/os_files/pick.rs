//! A row number refers to a displayed file, never the result of re-running
//! a search, reading rendered Markdown, or taking a path from the model.
mod inspect;
use super::*;
use std::{sync::OnceLock, time::SystemTime};

#[derive(Debug, Clone, PartialEq, Hash)]
pub(in crate::app::studio) struct Rows {
    folder: Folder,
    dir: PathBuf,
    items: Vec<Item>,
}

#[derive(Debug, Clone, PartialEq, Hash)]
struct Item {
    relative: PathBuf,
    id: Option<Stamp>,
}

#[derive(Debug, Clone, PartialEq, Hash)]
struct Stamp {
    time: SystemTime,
    bytes: u64,
    volume: u64,
    index: u64,
}

fn stamp(path: &Path) -> Option<Stamp> {
    let m = path.symlink_metadata().ok()?;
    if blocked(&m) || !m.is_file() {
        return None;
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        use windows_sys::Win32::Storage::FileSystem::{FILE_FLAG_OPEN_REPARSE_POINT, FILE_READ_ATTRIBUTES};
        // Listing uses attribute-only access. Only an explicit row operation
        // may open a separate handle for content.
        let file = fs::OpenOptions::new().access_mode(FILE_READ_ATTRIBUTES).custom_flags(FILE_FLAG_OPEN_REPARSE_POINT).open(path).ok()?;
        let actual = file.metadata().ok()?;
        if actual.len() != m.len() || actual.modified().ok()? != m.modified().ok()? {
            return None;
        }
        file_stamp(&actual, Some(&file))
    }
    #[cfg(not(windows))]
    file_stamp(&m, None)
}

fn file_stamp(m: &fs::Metadata, _handle: Option<&fs::File>) -> Option<Stamp> {
    if blocked(m) || !m.is_file() {
        return None;
    }
    #[cfg(unix)]
    let (volume, index) = {
        use std::os::unix::fs::MetadataExt;
        if m.nlink() != 1 {
            return None;
        }
        (m.dev(), m.ino())
    };
    #[cfg(windows)]
    let (volume, index) = {
        use std::os::windows::io::AsRawHandle;
        use windows_sys::Win32::Storage::FileSystem::{GetFileInformationByHandle, BY_HANDLE_FILE_INFORMATION};
        let file = _handle?;
        let mut info = BY_HANDLE_FILE_INFORMATION::default();
        // SAFETY: file owns the live handle, info is writable for the duration of the call.
        if unsafe { GetFileInformationByHandle(file.as_raw_handle(), &mut info) } == 0 || info.nNumberOfLinks != 1 {
            return None;
        }
        (u64::from(info.dwVolumeSerialNumber), (u64::from(info.nFileIndexHigh) << 32) | u64::from(info.nFileIndexLow))
    };
    #[cfg(not(any(unix, windows)))]
    let (volume, index) = (0, 0);
    if index == 0 {
        return None;
    }
    Some(Stamp {
        time: m.modified().ok()?,
        bytes: m.len(),
        volume,
        index,
    })
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(in crate::app::studio) enum Action {
    Copy,
    Reveal,
    Digest,
    Verify([u8; 32]),
    AnalyzeLog,
    Compare(usize),
}

#[derive(Debug, Clone, PartialEq)]
pub(in crate::app::studio) struct Pick {
    folder: Folder,
    dir: PathBuf,
    target: Item,
    number: usize,
    other: Option<Item>,
    action: Action,
    clipboard: Option<String>,
}

fn descend(mut path: PathBuf, relative: &Path) -> Option<PathBuf> {
    let mut parts = relative.components().peekable();
    while let Some(part) = parts.next() {
        let Component::Normal(name) = part else { return None };
        let name = name.to_str()?;
        if excluded(&name.to_lowercase()) || name.contains(['\\', ':']) || name.ends_with([' ', '.']) {
            return None;
        }
        path.push(name);
        if parts.peek().is_some() {
            let m = path.symlink_metadata().ok()?;
            if blocked(&m) || !m.is_dir() {
                return None;
            }
        }
    }
    Some(path)
}

fn source_name(relative: &Path) -> Option<String> {
    let name = relative.to_str()?.replace('\\', "/");
    crate::app::studio::agent::source_name(&name).then_some(name)
}

pub(in crate::app::studio) fn source_path(root: &Path, name: &str) -> Option<PathBuf> {
    let relative = Path::new(name);
    if source_name(relative)? != name {
        return None;
    }
    let file = descend(base(Folder::Project, Some(root)).ok()?, relative)?;
    let id = stamp(&file)?;
    if id.bytes > 2 * 1024 * 1024 {
        return None;
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        use windows_sys::Win32::Storage::FileSystem::FILE_ATTRIBUTE_OFFLINE;
        if file.symlink_metadata().ok()?.file_attributes() & FILE_ATTRIBUTE_OFFLINE != 0 {
            return None;
        }
    }
    let resolved = crate::app::studio::desktop::project_file(root, name).ok()?;
    (stamp(&resolved)? == id).then_some(resolved)
}

impl Item {
    fn is_log(&self) -> bool {
        self.id.is_some()
            && self
                .relative
                .extension()
                .and_then(|v| v.to_str())
                .is_some_and(|v| v.eq_ignore_ascii_case("log") || v.eq_ignore_ascii_case("txt"))
    }
}

impl Rows {
    pub fn log_row(&self, n: usize) -> bool {
        self.items.get(n.wrapping_sub(1)).is_some_and(Item::is_log)
    }
    pub fn code_row(&self, n: usize) -> Option<String> {
        let item = self.items.get(n.checked_sub(1)?)?;
        if self.folder != Folder::Project || item.id.as_ref()?.bytes > 2 * 1024 * 1024 {
            return None;
        }
        source_name(&item.relative)
    }
    pub fn source_path(&self, root: &Path, n: usize) -> Option<PathBuf> {
        if base(Folder::Project, Some(root)).ok()? != self.dir {
            return None;
        }
        let path = source_path(root, &self.code_row(n)?)?;
        (stamp(&path)?.eq(self.items[n - 1].id.as_ref()?)).then_some(path)
    }

    pub(super) fn new(folder: Folder, dir: PathBuf) -> Self {
        Self { folder, dir, items: Vec::new() }
    }
    pub(super) fn add(&mut self, relative: PathBuf, time: SystemTime, bytes: u64) {
        let id = stamp(&self.dir.join(&relative)).filter(|s| s.time == time && s.bytes == bytes);
        self.items.push(Item { relative, id });
    }
    pub fn available(&self) -> bool {
        self.items.iter().any(|i| i.id.is_some())
    }
    pub fn items(&self) -> impl Iterator<Item = (usize, &Path, bool)> {
        self.items.iter().enumerate().map(|(n, item)| (n + 1, item.relative.as_path(), item.id.is_some()))
    }
    pub fn pick(&self, number: usize, action: Action) -> Option<Pick> {
        let target = self.items.get(number.checked_sub(1)?)?.clone();
        target.id.as_ref()?;
        let other = match action {
            Action::Compare(second) if number != second => {
                let item = self.items.get(second.checked_sub(1)?)?;
                item.id.as_ref()?;
                Some(item.clone())
            }
            Action::Compare(_) => return None,
            Action::AnalyzeLog if !target.is_log() => return None,
            _ => None,
        };
        Some(Pick {
            number,
            other,
            folder: self.folder,
            dir: self.dir.clone(),
            target,
            action,
            clipboard: None,
        })
    }
}

pub(in crate::app::studio) fn ordinal(num: &str) -> usize {
    let num = num.trim_start_matches('#');
    if let Ok(n) = num.parse::<usize>() {
        return n;
    }
    let digit = |s: &str| ["", "一", "二", "三", "四", "五", "六", "七", "八", "九"].iter().position(|v| *v == s);
    if let Some((a, b)) = num.split_once('十') {
        match (digit(a), digit(b)) {
            (Some(n), Some(m)) => n.max(1) * 10 + m,
            _ => 0,
        }
    } else {
        digit(num).unwrap_or(0)
    }
}

/// A pasted checksum with a typo is still a local operation. Keep even
/// incomplete row requests away from the chat provider.
pub(in crate::app::studio) fn verify_candidate(text: &str) -> bool {
    if !text.contains("sha") {
        return false;
    }
    static VERIFY: OnceLock<regex_lite::Regex> = OnceLock::new();
    VERIFY
        .get_or_init(|| {
            regex_lite::Regex::new(concat!(
                r"(?i)^(?:请帮我|请|帮我|please\s+)?\s*(?:",
                r"(?:核对|校验|验证|比对)(?:一下)?\s*第.{1,30}sha",
                r"|(?:check|verify)\s+sha[-0-9]*\s+(?:(?:for|of)\s+)?(?:row\s+|file\s+)?#?[0-9])"
            ))
            .unwrap()
        })
        .is_match(text)
}

pub(in crate::app::studio) fn request(text: &str) -> Option<(usize, Action)> {
    if text.len() > 160 || text.chars().any(char::is_control) {
        return None;
    }
    static GRAMMAR: OnceLock<regex_lite::Regex> = OnceLock::new();
    let re = GRAMMAR.get_or_init(|| {
        regex_lite::Regex::new(concat!(
            r"(?i)^(?:请|帮我|请帮我|please\s+)?\s*(?:",
            r"(?:复制|拷贝)\s*第\s*([0-9一二三四五六七八九十]{1,3})\s*(?:个文件|个|条|项|行)?(?:的)?(?:完整|绝对|文件)?路径",
            r"|(?:定位|在文件夹中显示|在资源管理器中显示)(?:到)?\s*第\s*([0-9一二三四五六七八九十]{1,3})\s*(?:个文件|个|条|项|行)?",
            r"|copy\s+(?:the\s+)?path\s+(?:of\s+|for\s+)?(?:file\s+|row\s+)?(#?[0-9]{1,3})",
            r"|(?:reveal|locate|show\s+in\s+folder)\s+(?:file\s+|row\s+)?(#?[0-9]{1,3})",
            r")\s*[。.]?$"
        ))
        .unwrap()
    });
    if let Some(request) = inspect::request(text.trim()) {
        return Some(request);
    }
    let cap = re.captures(text.trim())?;
    for (group, action) in [(1, Action::Copy), (2, Action::Reveal), (3, Action::Copy), (4, Action::Reveal)] {
        if let Some(n) = cap.get(group) {
            return Some((ordinal(n.as_str()), action));
        }
    }
    None
}

impl Pick {
    pub fn label(&self) -> &'static str {
        use crate::i18n::t;
        match self.action {
            Action::Copy => t("复制路径"),
            Action::Reveal => t("定位文件"),
            Action::Digest => t("计算 SHA-256"),
            Action::Verify(_) => t("核对 SHA-256"),
            Action::AnalyzeLog => t("分析本地日志"),
            Action::Compare(_) => t("比较文件内容"),
        }
    }
    pub fn copy(&self) -> bool {
        self.action == Action::Copy
    }
    pub fn take_clipboard(&mut self) -> Option<String> {
        self.clipboard.take()
    }
    fn checked(&self, root: Option<&Path>) -> Option<PathBuf> {
        self.checked_item(root, &self.target)
    }
    fn checked_item(&self, root: Option<&Path>, item: &Item) -> Option<PathBuf> {
        let mut path = base(self.folder, root).ok()?;
        if path != self.dir {
            return None;
        }
        path = descend(path, &item.relative)?;
        if stamp(&path)?.eq(item.id.as_ref()?) && path.to_str().is_some_and(|v| !v.chars().any(char::is_control)) {
            Some(path)
        } else {
            None
        }
    }

    pub fn run(&mut self, root: Option<&Path>, cancel: &AtomicBool) -> Result<String, String> {
        self.clipboard = None;
        if !matches!(self.action, Action::Copy | Action::Reveal) {
            return self.inspect(root, cancel);
        }
        let path = self
            .checked(root)
            .ok_or_else(|| label("文件或目录已变化，请刷新列表后重新选择。", "File or folder changed. Refresh the list and choose again."))?;
        if cancel.load(Ordering::Acquire) {
            return Err("已停止".into());
        }
        let name = self.target.relative.to_string_lossy().replace('\\', "/").replace('`', "ˋ");
        let msg = if self.copy() {
            self.clipboard = Some(path.to_str().ok_or("无法复制路径")?.to_owned());
            label("已请求复制完整路径", "Requested a copy of the full path")
        } else {
            reveal(&path, cancel)?;
            if cfg!(any(windows, target_os = "macos")) {
                label("已请求系统定位文件", "Requested file selection")
            } else {
                label("已请求打开所在目录", "Requested the containing folder")
            }
        };
        Ok(format!("**{msg}** · `{name}`"))
    }
}

#[cfg(windows)]
fn reveal(path: &Path, cancel: &AtomicBool) -> Result<(), String> {
    use windows::{
        core::HSTRING,
        Win32::{
            System::Com::{CoInitializeEx, CoTaskMemFree, CoUninitialize, COINIT_APARTMENTTHREADED},
            UI::Shell::{ILCreateFromPathW, SHOpenFolderAndSelectItems},
        },
    };
    let error = label("无法在资源管理器中定位文件。", "Could not reveal the file in Explorer.");
    let name = HSTRING::from(path.as_os_str());
    // SAFETY: COM is initialized on the worker that performs this operation.
    // With zero children the shell selects this absolute PIDL in its parent.
    // No path is executed or embedded in a command line.
    unsafe {
        CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok().map_err(|_| error)?;
        let item = ILCreateFromPathW(&name);
        let ok = !item.is_null() && !cancel.load(Ordering::Acquire) && SHOpenFolderAndSelectItems(item, None, 0).is_ok();
        CoTaskMemFree(Some(item.cast()));
        CoUninitialize();
        if ok {
            Ok(())
        } else {
            Err(error.into())
        }
    }
}
#[cfg(not(windows))]
fn reveal(path: &Path, cancel: &AtomicBool) -> Result<(), String> {
    #[cfg(target_os = "macos")]
    let mut cmd = {
        let mut c = Command::new("/usr/bin/open");
        c.arg("-R").arg(path);
        c
    };
    #[cfg(not(target_os = "macos"))]
    let mut cmd = {
        let mut c = Command::new("/usr/bin/xdg-open");
        c.arg(path.parent().ok_or("缺少目录")?);
        c
    };
    if cancel.load(Ordering::Acquire) {
        return Err("已停止".into());
    }
    let mut child = cmd.spawn().map_err(|_| label("无法打开目录。", "Cannot open this folder."))?;
    std::thread::spawn(move || {
        let _ = child.wait();
    });
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn fixture() -> tempfile::TempDir {
        let dir = tempfile::Builder::new().prefix("file-pick-").tempdir().unwrap();
        fs::create_dir(dir.path().join("板卡")).unwrap();
        fs::write(dir.path().join("板卡/v1,例程.bin"), [1u8; 8192]).unwrap();
        fs::write(dir.path().join("short.bin"), "short").unwrap();
        fs::write(dir.path().join("ignored.bin"), "xx").unwrap();
        fs::write(dir.path().join("credential.bin"), [0u8; 12_000]).unwrap();
        dir
    }
    fn list(root: &Path) -> Rows {
        let q = Search::request("最大的 2 个 BIN", "*.bin".into());
        let (text, rows) = lookup(Folder::Project, Some(root), &q, &AtomicBool::new(false)).unwrap();
        assert!(text.contains("| 1 · `板卡/v1,例程.bin`") && text.contains("| 2 · `short.bin`"));
        assert!(!text.contains("ignored.bin") && !text.contains("credential.bin"));
        rows
    }
    #[test]
    fn copy_uses_display_order_and_identity_never_searches_again() {
        let d = fixture();
        let root = d.path();
        let rows = list(root);
        assert_eq!(rows.items().count(), 2);
        assert!(rows.pick(0, Action::Copy).is_none() && rows.pick(3, Action::Reveal).is_none());
        let selected = root.join("板卡/v1,例程.bin");
        let mut pick = rows.pick(1, Action::Copy).unwrap();
        let stop = AtomicBool::new(false);
        fs::write(root.join("newest.bin"), [0u8; 9000]).unwrap();
        let text = pick.run(Some(root), &stop).unwrap();
        assert!(!text.contains(&*root.to_string_lossy()));
        assert_eq!(pick.take_clipboard().as_deref(), selected.to_str());
        assert!(pick.take_clipboard().is_none());
        assert!(pick.run(Some(fixture().path()), &stop).is_err() && pick.take_clipboard().is_none());
        let time = selected.metadata().unwrap().modified().unwrap();
        fs::rename(&selected, root.join("old.bin")).unwrap();
        fs::write(&selected, [1u8; 8192]).unwrap();
        fs::File::options().write(true).open(&selected).unwrap().set_modified(time).unwrap();
        assert!(pick.run(Some(root), &stop).is_err() && pick.take_clipboard().is_none());
        let mut reveal = rows.pick(2, Action::Reveal).unwrap();
        assert!(reveal.run(Some(root), &AtomicBool::new(true)).is_err());
        assert!(reveal.take_clipboard().is_none());
    }

    #[cfg(unix)]
    #[test]
    fn reject_even_a_parent_symlink_to_the_same_file() {
        let d = fixture();
        let root = d.path();
        let rows = list(root);
        fs::rename(root.join("板卡"), root.join("real")).unwrap();
        std::os::unix::fs::symlink(root.join("real"), root.join("板卡")).unwrap();
        for action in [Action::Copy, Action::Reveal] {
            let pick = rows.pick(1, action).unwrap();
            assert!(pick.checked(Some(root)).is_none());
        }
    }
    #[test]
    fn strict_row_grammar_never_picks_from_quoted_or_negative_instructions() {
        for (s, n, action) in [
            ("请帮我复制第 2 个的路径", 2, Action::Copy),
            ("复制第十二个文件的完整路径", 12, Action::Copy),
            ("定位第一项", 1, Action::Reveal),
            ("在资源管理器中显示第二十四个", 24, Action::Reveal),
            ("Reveal file 3", 3, Action::Reveal),
            ("copy path for row #15", 15, Action::Copy),
        ] {
            assert_eq!(request(s), Some((n, action)), "{s}");
        }
        for s in [
            "不要复制第2个的路径",
            "如何定位第一个",
            "例如“定位第一项”",
            "复制第2个文件",
            "定位第1个并运行",
            "open 2",
            "show 1 or 2",
            "reveal file 1;cmd",
            "reveal file 1\n",
            "定位第①个",
            "定位第一个？",
        ] {
            assert!(request(s).is_none(), "{s}");
        }
    }
}
