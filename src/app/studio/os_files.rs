//! Bounded metadata lookup. Opening project source, calculating checksums
//! and comparing results are separate, explicit operator actions.
//! Query text is a literal file-name filter, never a path or a command.
pub(super) mod pick;
mod search;
pub(super) use search::Search;
use std::{
    fmt::Write,
    fs,
    path::{Component, Path, PathBuf},
    process::Command,
    sync::atomic::{AtomicBool, Ordering},
    time::{Duration, Instant},
};

#[derive(Debug, PartialEq, Eq, Clone, Copy, Hash)]
pub(super) enum Folder {
    Desktop,
    Downloads,
    Documents,
    Project,
}

fn label(zh: &'static str, en: &'static str) -> &'static str {
    if matches!(crate::i18n::current(), 0 | 2) {
        zh
    } else {
        en
    }
}

impl Folder {
    fn title(self) -> &'static str {
        match self {
            Self::Desktop => label("桌面", "Desktop"),
            Self::Downloads => label("下载", "Downloads"),
            Self::Documents => label("文档", "Documents"),
            Self::Project => label("当前工程", "Current project"),
        }
    }
}

#[cfg(windows)]
fn known(id: &windows::core::GUID) -> Option<PathBuf> {
    use std::os::windows::ffi::OsStringExt;
    use windows::Win32::{
        System::Com::CoTaskMemFree,
        UI::Shell::{SHGetKnownFolderPath, KF_FLAG_DONT_VERIFY},
    };
    // SAFETY: A successful call returns a NUL-terminated COM allocation.
    // Copy it before freeing it. Do not probe redirected locations here.
    unsafe {
        let ptr = SHGetKnownFolderPath(id, KF_FLAG_DONT_VERIFY, None).ok()?;
        let path = std::ffi::OsString::from_wide(ptr.as_wide());
        CoTaskMemFree(Some(ptr.0.cast()));
        Some(path.into())
    }
}

#[cfg(windows)]
fn personal(folder: Folder) -> Option<PathBuf> {
    use windows::Win32::UI::Shell::{FOLDERID_Desktop, FOLDERID_Documents, FOLDERID_Downloads};
    match folder {
        Folder::Desktop => known(&FOLDERID_Desktop),
        Folder::Downloads => known(&FOLDERID_Downloads),
        Folder::Documents => known(&FOLDERID_Documents),
        Folder::Project => None,
    }
}

#[cfg(not(windows))]
fn personal(folder: Folder) -> Option<PathBuf> {
    let home = PathBuf::from(std::env::var_os("HOME")?);
    let names = match folder {
        Folder::Desktop => ["Desktop", "桌面"],
        Folder::Downloads => ["Downloads", "下载"],
        Folder::Documents => ["Documents", "文档"],
        Folder::Project => return None,
    };
    names.into_iter().map(|name| home.join(name)).find(|dir| dir.symlink_metadata().is_ok())
}

pub(super) fn linked(meta: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        use windows_sys::Win32::Storage::FileSystem::FILE_ATTRIBUTE_REPARSE_POINT;
        if meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
            return true;
        }
    }
    meta.file_type().is_symlink()
}

fn blocked(meta: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        use windows_sys::Win32::Storage::FileSystem::{FILE_ATTRIBUTE_HIDDEN, FILE_ATTRIBUTE_SYSTEM};
        if meta.file_attributes() & (FILE_ATTRIBUTE_HIDDEN | FILE_ATTRIBUTE_SYSTEM) != 0 {
            return true;
        }
    }
    linked(meta)
}

fn base(folder: Folder, root: Option<&Path>) -> Result<PathBuf, String> {
    let dir = match folder {
        Folder::Project => root.ok_or(label("请先打开工程。", "Open a project first."))?.to_owned(),
        _ => personal(folder).ok_or(label("找不到本机目录。", "Local folder not found."))?,
    };
    let invalid = label("目录不可用，仅支持本机普通目录。", "Choose an accessible local directory without links.");
    if !dir.is_absolute() || dir.parent().is_none() {
        return Err(invalid.into());
    }
    let mut path = PathBuf::new();
    for part in dir.components() {
        path.push(part);
        match part {
            Component::ParentDir => return Err(invalid.into()),
            #[cfg(windows)]
            Component::Prefix(prefix) if !matches!(prefix.kind(), std::path::Prefix::Disk(_) | std::path::Prefix::VerbatimDisk(_)) => return Err(invalid.into()),
            Component::Normal(name) => {
                let meta = path.symlink_metadata().map_err(|_| invalid)?;
                // A legitimate user folder can be under a hidden parent, such as
                // AppData on Windows. Never traverse a link in any component.
                if !meta.is_dir() || linked(&meta) || (path == dir && blocked(&meta)) || name.to_string_lossy().starts_with('.') {
                    return Err(invalid.into());
                }
            }
            _ => {}
        }
    }
    Ok(path)
}

fn excluded(name: &str) -> bool {
    let stem = name.split('.').next().unwrap_or("");
    name.starts_with(['.', '~'])
        || name.chars().any(|c| c.is_control() || matches!(c, '\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}'))
        || matches!(
            stem,
            "key" | "keys" | "cert" | "certs" | "env" | "wallet" | "auth" | "passwd" | "cookies" | "id_rsa" | "id_dsa" | "id_ed25519" | "id_ecdsa"
        )
        || [
            "password",
            "credential",
            "token",
            "secret",
            "privatekey",
            "private-key",
            "private_key",
            "api_key",
            "api-key",
            "apikey",
            "密钥",
            "私钥",
            "密码",
            "凭据",
            "证书",
        ]
        .iter()
        .any(|s| name.contains(s))
        || matches!(
            name.rsplit('.').next().unwrap_or(""),
            "pem" | "pfx" | "p12" | "key" | "cer" | "crt" | "kdbx" | "ppk" | "jks" | "keystore" | "env" | "lnk" | "url"
        )
}

const ROWS: usize = 24;
const MAX_ENTRIES: usize = 8000;
const DEPTH: usize = 4;

#[cfg(test)]
fn find(folder: Folder, root: Option<&Path>, filter: &str) -> Result<String, String> {
    find_until(folder, root, &filter.into(), &AtomicBool::new(false))
}

#[cfg(test)]
fn find_until(folder: Folder, root: Option<&Path>, query: &Search, cancel: &AtomicBool) -> Result<String, String> {
    lookup(folder, root, query, cancel).map(|r| r.0)
}

pub(super) fn lookup(folder: Folder, root: Option<&Path>, query: &Search, cancel: &AtomicBool) -> Result<(String, pick::Rows), String> {
    if cancel.load(Ordering::Acquire) {
        return Err("已停止".into());
    }
    let dir = base(folder, root)?;
    for field in [&query.keyword, &query.extension] {
        if field.len() > 256 || field.contains(['/', '\\']) || field.chars().any(char::is_control) {
            return Err(label("请提供单个文件名、扩展名或关键词。", "Use a file name, extension or keyword.").into());
        }
    }
    let term = if query.exact {
        query.keyword.to_lowercase()
    } else {
        query.keyword.trim().trim_matches('*').to_lowercase()
    };
    let extension = if query.extension.is_empty() {
        String::new()
    } else {
        format!(".{}", query.extension.to_lowercase())
    };
    let now = std::time::SystemTime::now();
    let start = Instant::now();
    let mut total_bytes = 0u128;
    let mut todo = std::collections::VecDeque::from([(dir.clone(), 0)]);
    let mut rows = Vec::new();
    let (mut entries, mut matches, mut partial) = (0, 0, false);
    'lookup: while let Some((here, depth)) = todo.pop_front() {
        if cancel.load(Ordering::Acquire) {
            return Err("已停止".into());
        }
        if start.elapsed() >= Duration::from_secs(2) {
            partial = true;
            break;
        }
        if !here.symlink_metadata().is_ok_and(|m| !blocked(&m) && m.is_dir()) {
            partial = true;
            continue;
        }
        let Ok(list) = here.read_dir() else {
            if depth == 0 {
                return Err(label("无法读取目录。", "Cannot list this folder.").into());
            }
            partial = true;
            continue;
        };
        for item in list {
            if cancel.load(Ordering::Acquire) {
                return Err("已停止".into());
            }
            entries += 1;
            if entries > MAX_ENTRIES || start.elapsed() >= Duration::from_secs(2) {
                partial = true;
                break 'lookup;
            }
            let Ok(item) = item else {
                partial = true;
                continue;
            };
            let Ok(name) = item.file_name().into_string() else { continue };
            let name = name.to_lowercase();
            if excluded(&name) {
                continue;
            }
            let Ok(meta) = item.metadata() else {
                partial = true;
                continue;
            };
            if blocked(&meta) {
                continue;
            }
            if meta.is_dir() {
                if matches!(name.as_str(), "target" | "node_modules" | "__pycache__") {
                    continue;
                }
                if depth < DEPTH {
                    todo.push_back((item.path(), depth + 1))
                } else {
                    partial = true
                }
                continue;
            }
            let matched = if !query.exact {
                name.contains(&term)
            } else if extension.is_empty() {
                name.rsplit_once('.').map_or(name.as_str(), |(stem, _)| stem) == term
            } else {
                name == term
            };
            if !name.ends_with(&extension) || !matched || !meta.is_file() {
                continue;
            }
            let Ok(time) = meta.modified() else {
                partial = true;
                continue;
            };
            if !query.matches_time(time, now) {
                continue;
            }
            let file = item.path();
            let Ok(relative) = file.strip_prefix(&dir) else { continue };
            matches += 1;
            total_bytes += u128::from(meta.len());
            if query.count_only {
                continue;
            }
            let key = (
                std::cmp::Reverse(if query.largest { meta.len() } else { 0 }),
                std::cmp::Reverse(time),
                relative.to_path_buf(),
                meta.len(),
            );
            let index = rows.partition_point(|row| row < &key);
            if index < query.limit {
                rows.insert(index, key);
                rows.truncate(query.limit)
            }
        }
    }
    let mut text = format!("## {} · {} {}\n\n", folder.title(), matches, label("个匹配文件", "matching files"));
    let description = query.description();
    let size = |n: u128| match n {
        0..=1023 => format!("{n} B"),
        1024..=1_048_575 => format!("{:.1} KiB", n as f64 / 1024.0),
        1_048_576..=1_073_741_823 => format!("{:.2} MiB", n as f64 / 1_048_576.0),
        _ => format!("{:.2} GiB", n as f64 / 1_073_741_824.0),
    };
    let _ = write!(text, "{} **{}**", label("合计", "Total"), size(total_bytes));
    if !query.count_only && !query.extension.is_empty() && query.extension.bytes().all(|c| c.is_ascii_alphanumeric()) {
        let _ = write!(text, " · *.{}", query.extension);
    }
    if !description.is_empty() {
        let _ = write!(text, " · {description}");
    }
    if !rows.is_empty() && rows.len() < matches {
        let _ = write!(text, " · {} {}", label("显示前", "Showing top"), rows.len());
    }
    text.push_str("\n\n");
    let mut displayed = pick::Rows::new(folder, dir);
    if !rows.is_empty() {
        text.push_str(label("| # · 相对路径 | 大小 | 修改时间 |\n", "| # · Relative path | Size | Modified |\n"));
        text.push_str("|---|---|---|\n");
        for (index, (_, std::cmp::Reverse(time), relative, bytes)) in rows.into_iter().enumerate() {
            if cancel.load(Ordering::Acquire) {
                return Err("已停止".into());
            }
            let path = relative.to_string_lossy().replace('\\', "/").replace('|', "｜").replace('`', "ˋ");
            let date = search::local_date(time).map(|time| time.format("%Y-%m-%d %H:%M").to_string()).unwrap_or_else(|| "—".into());
            let _ = writeln!(text, "| {} · `{path}` | {} | {date} |", index + 1, size(bytes.into()));
            displayed.add(relative, time, bytes);
        }
    }
    if partial {
        text.push_str(label("\n> 只统计已查到的文件，部分目录未查完。", "\n> Partial results. Some directories could not be fully checked."));
    }
    text.push_str(label("\n> 已跳过隐藏项、敏感文件和链接。", "\n> Hidden entries, sensitive names and links are skipped."));
    Ok((text, displayed))
}

pub(super) fn open(folder: Folder, root: Option<&Path>, cancel: &AtomicBool) -> Result<String, String> {
    let dir = base(folder, root)?;
    let failure = label("无法打开目录。", "Cannot open this folder.");
    #[cfg(windows)]
    let exe = known(&windows::Win32::UI::Shell::FOLDERID_Windows).ok_or(failure)?.join("explorer.exe");
    #[cfg(target_os = "macos")]
    let exe = "/usr/bin/open";
    #[cfg(all(not(windows), not(target_os = "macos")))]
    let exe = "/usr/bin/xdg-open";
    // Absolute executable, one validated directory, no shell or user-supplied options.
    if cancel.load(Ordering::Acquire) {
        return Err("已停止".into());
    }
    let mut child = Command::new(exe).arg(dir).spawn().map_err(|_| failure)?;
    std::thread::spawn(move || {
        let _ = child.wait();
    });
    Ok(format!("{} · {}", folder.title(), label("已请求系统打开文件夹。", "Requested the folder in your file manager.")))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture() -> tempfile::TempDir {
        tempfile::Builder::new().prefix("filetest-").tempdir().unwrap()
    }

    #[test]
    fn only_matching_metadata_is_returned() {
        let temp = fixture();
        let dir = temp.path();
        fs::create_dir(dir.join("板卡")).unwrap();
        fs::write(dir.join("板卡/串口.LOG"), b"DO NOT SHOW").unwrap();
        for path in ["serial.log.bak", "secret.log", "密码.log", ".hidden.log", "id_ed25519.log", "serial.pem"] {
            fs::write(dir.join(path), b"private").unwrap();
        }
        let output = find(Folder::Project, Some(dir), "*.log").unwrap();
        assert!(output.contains("板卡/串口.LOG") && output.contains("11 B"));
        assert_eq!(output.matches(" B |").count(), 1);
        assert!(!output.contains("DO NOT SHOW") && !output.contains(&*dir.to_string_lossy()));
        assert!(find(Folder::Project, Some(dir), "串口").unwrap().contains("串口.LOG"));
        assert!(find(Folder::Project, Some(dir), "../*.log").is_err());
        assert!(find(Folder::Project, None, "").is_err());
        assert!(open(Folder::Project, Some(&dir.join("板卡/串口.LOG")), &AtomicBool::new(false)).is_err());
    }

    #[test]
    fn filename_and_type_must_both_match_before_counting() {
        let temp = fixture();
        let dir = temp.path();
        for name in ["STM32-revB.BIN", "esp32.bin", "stm32.bin.old", "STM32.txt", "private-key-stm32.bin"] {
            fs::write(dir.join(name), b"test").unwrap();
        }
        let mut query = Search::from("*.bin");
        query.keyword = "STM32".into();
        let report = find_until(Folder::Project, Some(dir), &query, &AtomicBool::new(false)).unwrap();
        assert!(report.contains("4 B") && report.contains("STM32-revB.BIN"));
        for ignored in ["esp32.bin", "stm32.bin.old", "STM32.txt", "private-key-stm32.bin"] {
            assert!(!report.contains(ignored));
        }
        query.keyword = "../".into();
        assert!(find_until(Folder::Project, Some(dir), &query, &AtomicBool::new(false)).is_err());
    }

    #[test]
    fn totals_include_every_match_but_summary_does_not_reveal_names() {
        let temp = fixture();
        let dir = temp.path();
        for (name, n) in [("board.bin", 1024), ("tiny.bin", 128), ("old.bin", 896), ("private-key.bin", 8192), ("image.bin.bak", 4096)] {
            let file = fs::File::create(dir.join(name)).unwrap();
            file.set_len(n).unwrap();
            file.set_modified(std::time::UNIX_EPOCH + Duration::from_secs(1_700_000_000 - n)).unwrap();
        }
        let query = Search::request("列出最大的 2 个 BIN", "*.bin".into());
        let false_flag = AtomicBool::new(false);
        let report = find_until(Folder::Project, Some(dir), &query, &false_flag).unwrap();
        assert!(report.contains("2.0 KiB") && report.contains("1.0 KiB"));
        assert!(report.find("board.bin").unwrap() < report.find("old.bin").unwrap());
        assert!(!report.contains("tiny.bin") && !report.contains("private-key") && !report.contains(".bak"));
        let summary = find_until(Folder::Project, Some(dir), &query.refine("总大小").unwrap(), &false_flag).unwrap();
        assert!(summary.contains("2.0 KiB") && !summary.contains(".bin") && !summary.contains('|'));
        let cancelled = AtomicBool::new(true);
        assert!(find_until(Folder::Project, Some(dir), &query, &cancelled).is_err());
        assert!(open(Folder::Project, Some(dir), &cancelled).is_err());
    }

    #[test]
    fn bounded_newest_first_and_depth() {
        let temp = fixture();
        let dir = temp.path();
        for i in 0..ROWS + 5 {
            let file = fs::File::create(dir.join(format!("data-{i:02}.bin"))).unwrap();
            file.set_modified(std::time::UNIX_EPOCH + Duration::from_secs(1_700_000_000 + i as u64 * 120)).unwrap();
        }
        let deep = dir.join("a/b/c/d/e");
        fs::create_dir_all(&deep).unwrap();
        fs::write(deep.join("too-deep.bin"), b"").unwrap();
        let output = find(Folder::Project, Some(dir), "").unwrap();
        assert_eq!(output.matches(" B |").count(), ROWS);
        assert!(!output.contains("too-deep.bin") && !output.contains("data-00.bin"));
        assert!(output.find("data-28.bin").unwrap() < output.find("data-27.bin").unwrap());
    }

    #[cfg(unix)]
    #[test]
    fn reject_symlinks_in_tree_and_root() {
        let a = fixture();
        let b = fixture();
        fs::create_dir(b.path().join("data")).unwrap();
        let file = b.path().join("data/external.log");
        fs::write(&file, b"").unwrap();
        let alias = a.path().join("link");
        std::os::unix::fs::symlink(b.path(), &alias).unwrap();
        std::os::unix::fs::symlink(file, a.path().join("shortcut.log")).unwrap();
        assert!(!find(Folder::Project, Some(a.path()), "").unwrap().contains(".log"));
        assert!(find(Folder::Project, Some(&alias.join("data")), "").is_err());
        assert!(open(Folder::Project, Some(&alias), &AtomicBool::new(false)).is_err());
    }
}
