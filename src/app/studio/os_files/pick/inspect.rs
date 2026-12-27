//! Explicit checks of previously listed files, on the local worker. No file
//! contents or paths are returned; the row numbers identify the inputs.
mod log;
use super::*;
use sha2::{Digest, Sha256};
use std::io::Read;

const MAX_BYTES: u64 = 128 * 1024 * 1024;
const STEP: usize = 64 * 1024;

pub(super) fn request(text: &str) -> Option<(usize, Action)> {
    static GRAMMAR: OnceLock<regex_lite::Regex> = OnceLock::new();
    let re=GRAMMAR.get_or_init(||regex_lite::Regex::new(concat!(
        r"(?i)^(?:请帮我|请|帮我|please\s+)?\s*(?:",
        r"(?:计算|查看|算一下|算一算|算下|算|查)?\s*第\s*([0-9一二三四五六七八九十]{1,3})\s*(?:个文件|个|条|项|行)?\s*的?\s*(?:sha-?256|哈希值|校验值)",
        r"|(?:calculate\s+|compute\s+|show\s+)?sha-?256\s+(?:of\s+|for\s+)?(?:file\s+|row\s+)?(#?[0-9]{1,3})",
        r"|(?:比较|对比|比对)(?:一下)?\s*第\s*([0-9一二三四五六七八九十]{1,3})\s*(?:个文件|个|项|行)?\s*(?:和|与|跟)\s*第?\s*([0-9一二三四五六七八九十]{1,3})\s*(?:个文件|个|项|行)?(?:的内容|是否相同|是否一致)?",
        r"|compare\s+(?:files?\s+|rows?\s+)?(#?[0-9]{1,3})\s+(?:and|with)\s+(?:file\s+|row\s+)?(#?[0-9]{1,3})",
        r"|(?:分析|统计|汇总|检查)(?:一下)?\s*第\s*([0-9一二三四五六七八九十]{1,3})\s*(?:个|条|项|份|行)?\s*(?:的)?(?:串口)?日志(?:文件)?",
        r"|(?:analy[sz]e|summari[sz]e|inspect)\s+(?:the\s+)?log\s+(?:file\s+|row\s+)?(#?[0-9]{1,3})",
        r")\s*[。.]?$"
    )).unwrap());
    static VERIFY: OnceLock<regex_lite::Regex> = OnceLock::new();
    let verify = VERIFY.get_or_init(|| {
        regex_lite::Regex::new(concat!(
            r"(?i)^(?:请帮我|请|帮我|please\s+)?\s*(?:",
            r"(?:核对|校验|验证|比对)(?:一下)?\s*第\s*([0-9一二三四五六七八九十]{1,3})\s*(?:个文件|个|项|行)?\s*的?\s*sha-?256",
            r"|(?:verify|check)\s+sha-?256\s+(?:(?:of|for)\s+)?(?:file\s+|row\s+)?(#?[0-9]{1,3})",
            r")(?:\s*[:：=]\s*|\s+(?:against\s+)?)([0-9a-fA-F]{64})\s*[。.]?$"
        ))
        .unwrap()
    });
    if let Some(cap) = verify.captures(text) {
        let n = ordinal(cap.get(1).or_else(|| cap.get(2))?.as_str());
        let mut expected = [0u8; 32];
        let hex = cap.get(3)?.as_str();
        for (i, v) in expected.iter_mut().enumerate() {
            *v = u8::from_str_radix(&hex[i * 2..i * 2 + 2], 16).ok()?;
        }
        return Some((n, Action::Verify(expected)));
    }
    let cap = re.captures(text)?;
    let number = |i| cap.get(i).map(|m| ordinal(m.as_str()));
    if let Some(n) = number(1).or_else(|| number(2)) {
        return Some((n, Action::Digest));
    }
    for i in [3, 5] {
        if let Some(n) = number(i) {
            return Some((n, Action::Compare(number(i + 1)?)));
        }
    }
    number(7).or_else(|| number(8)).map(|n| (n, Action::AnalyzeLog))
}

fn changed() -> String {
    label(
        "未能核对文件，文件可能已更改或不可读。请刷新列表后重试。",
        "Could not verify the file. It may have changed or be unreadable. Refresh the list and try again.",
    )
    .into()
}

fn check_time(start: Instant, cancel: &AtomicBool) -> Result<(), String> {
    if cancel.load(Ordering::Acquire) {
        return Err(label("已停止", "Stopped").into());
    }
    if start.elapsed() > Duration::from_secs(20) {
        return Err(label("读取耗时过长，未返回部分结果。", "Reading took too long. Partial results discarded.").into());
    }
    Ok(())
}

struct Input<'a> {
    number: usize,
    item: &'a Item,
    id: &'a Stamp,
    handle: fs::File,
    data: Vec<u8>,
    sha: Sha256,
}
impl<'a> Input<'a> {
    fn open(pick: &'a Pick, root: Option<&Path>, number: usize, item: &'a Item) -> Result<Self, String> {
        let id = item.id.as_ref().ok_or_else(changed)?;
        if id.bytes > MAX_BYTES {
            return Err(label("单个文件超过 128 MiB，请使用专用文件工具。", "The file exceeds 128 MiB. Use a dedicated file tool.").into());
        }
        let path = pick.checked_item(root, item).ok_or_else(changed)?;
        let mut options = fs::OpenOptions::new();
        options.read(true);
        #[cfg(target_os = "linux")]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
        }
        #[cfg(windows)]
        {
            use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
            use windows_sys::Win32::Storage::FileSystem::{FILE_ATTRIBUTE_OFFLINE, FILE_FLAG_OPEN_REPARSE_POINT};
            let metadata = path.symlink_metadata().map_err(|_| changed())?;
            if metadata.file_attributes() & FILE_ATTRIBUTE_OFFLINE != 0 {
                return Err(changed());
            }
            options.custom_flags(FILE_FLAG_OPEN_REPARSE_POINT);
        }
        let handle = options.open(&path).map_err(|_| changed())?;
        let reader = Self {
            number,
            item,
            id,
            handle,
            data: vec![0; STEP],
            sha: Sha256::new(),
        };
        reader.recheck(pick, root)?;
        Ok(reader)
    }
    fn recheck(&self, pick: &Pick, root: Option<&Path>) -> Result<(), String> {
        let attrs = self.handle.metadata().map_err(|_| changed())?;
        if file_stamp(&attrs, Some(&self.handle)).as_ref() != Some(self.id) || pick.checked_item(root, self.item).is_none() {
            return Err(changed());
        }
        Ok(())
    }
    fn read(&mut self, offset: u64) -> Result<&[u8], String> {
        let n = self.id.bytes.saturating_sub(offset).min(STEP as u64) as usize;
        let chunk = &mut self.data[..n];
        self.handle.read_exact(chunk).map_err(|_| changed())?;
        self.sha.update(&*chunk);
        Ok(chunk)
    }
    fn summary(self, report: &mut String) {
        let _ = writeln!(report, "**#{}** · {} B\n\n```SHA-256\n{:x}\n```\n", self.number, self.id.bytes, self.sha.finalize());
    }
}
impl Pick {
    pub(super) fn inspect(&self, root: Option<&Path>, cancel: &AtomicBool) -> Result<String, String> {
        let start = Instant::now();
        check_time(start, cancel)?;
        if self.action == Action::AnalyzeLog {
            if !self.target.is_log() {
                return Err(changed());
            }
            return log::report(self, root, start, cancel);
        }
        let mut a = Input::open(self, root, self.number, &self.target)?;
        let mut b = match (self.action, &self.other) {
            (Action::Compare(n), Some(item)) => Some(Input::open(self, root, n, item)?),
            (Action::Digest | Action::Verify(_), None) => None,
            _ => return Err(changed()),
        };
        let mut first = None;
        let mut different = 0u64;
        let mut offset = 0;
        let len = a.id.bytes.max(b.as_ref().map_or(0, |v| v.id.bytes));
        while offset < len {
            check_time(start, cancel)?;
            let left = a.read(offset)?;
            if let Some(input) = b.as_mut() {
                let right = input.read(offset)?;
                if left != right {
                    let common = left.len().min(right.len());
                    let mut mismatches = left[..common].iter().zip(right).enumerate().filter(|(_, (x, y))| x != y);
                    if let Some((index, _)) = mismatches.next() {
                        first.get_or_insert(offset + index as u64);
                        different += 1 + mismatches.count() as u64;
                    }
                    if left.len() != right.len() {
                        first.get_or_insert(offset + common as u64);
                        different += left.len().abs_diff(right.len()) as u64;
                    }
                }
            }
            offset += STEP as u64;
        }
        a.recheck(self, root)?;
        if let Some(input) = &b {
            input.recheck(self, root)?;
        }
        check_time(start, cancel)?;
        let mut report = String::new();
        if b.is_some() {
            if let Some(index) = first {
                let _ = writeln!(
                    report,
                    "**{}** · {different} B\n\n{} `0x{index:X}` ({index})\n",
                    label("不同字节数（含长度差）", "Differing bytes including extra data"),
                    label("首处偏移", "First offset")
                );
            } else {
                let _ = writeln!(report, "**{}**\n", label("两个文件逐字节相同。", "Files are byte-for-byte identical."));
            }
        }
        if let Action::Verify(expected) = self.action {
            let actual: [u8; 32] = a.sha.clone().finalize().into();
            let result = if actual == expected {
                label("SHA-256 一致", "SHA-256 matches")
            } else {
                label("SHA-256 不一致，请核对文件来源。", "SHA-256 mismatch. Check the file source.")
            };
            let _ = writeln!(report, "**{result}**\n");
        }
        a.summary(&mut report);
        if let Some(input) = b {
            input.summary(&mut report);
        }
        Ok(report)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::studio::computer::Plan;

    fn listed(d: &Path, left: &[u8], right: &[u8]) -> Rows {
        let mut rows = Rows::new(Folder::Project, d.to_owned());
        for (name, bytes) in [("board-v1.bin", left), ("board-v2.bin", right)] {
            let file = d.join(name);
            fs::write(&file, bytes).unwrap();
            rows.add(PathBuf::from(name), file.metadata().unwrap().modified().unwrap(), bytes.len() as u64);
        }
        rows
    }

    #[test]
    fn checks_use_exact_rows_without_revealing_paths_or_sending_contents() {
        let tmp = tempfile::Builder::new().prefix("qccom-inspect-").tempdir().unwrap();
        let root = tmp.path();
        let stop = AtomicBool::new(false);
        let data = vec![0x12; STEP + 5];
        let mut different = data.clone();
        different[STEP] = 0x13;
        different[STEP + 2] = 0x14;
        different.extend_from_slice(&[1, 2, 3]);
        let rows = listed(root, &data, &different);
        for (text, n, action) in [
            ("计算第一个文件的 SHA-256", 1, Action::Digest),
            ("第2个的哈希值", 2, Action::Digest),
            ("SHA256 for row #2", 2, Action::Digest),
            ("对比第1个和第2个", 1, Action::Compare(2)),
            ("Compare files 2 and 1", 2, Action::Compare(1)),
        ] {
            assert_eq!(super::request(text), Some((n, action)));
            assert!(!Plan::parse(text).unwrap().refreshable());
            let mut op = rows.pick(n, action).unwrap();
            let result = op.run(Some(root), &stop).unwrap();
            assert!(op.take_clipboard().is_none());
            assert!(!result.contains("board-v") && !result.contains("qccom-inspect-"));
            let bytes = if n == 1 { &data } else { &different };
            assert!(result.contains(&format!("{:x}", Sha256::digest(bytes))));
            if matches!(action, Action::Compare(_)) {
                assert!(result.contains("· 5 B") && result.contains("0x10000"));
            }
        }
        assert!(rows.pick(1, Action::Compare(1)).is_none() && rows.pick(1, Action::Compare(3)).is_none());
        let mut op = rows.pick(1, Action::Compare(2)).unwrap();
        assert!(op.run(Some(root), &AtomicBool::new(true)).is_err());
        fs::write(root.join("board-v2.bin"), "shorter").unwrap();
        assert!(op.run(Some(root), &stop).is_err());
        let rows = listed(root, &[], &[]);
        let result = rows.pick(1, Action::Compare(2)).unwrap().run(Some(root), &stop).unwrap();
        assert_eq!(result.matches("e3b0c44298fc1c14").count(), 2);
        assert!(!result.contains("0x"));
        let rows = listed(root, b"abc", b"abcXYZ");
        let report = rows.pick(1, Action::Compare(2)).unwrap().run(Some(root), &stop).unwrap();
        assert!(report.contains("0x3") && report.contains("· 3 B"));
    }
    #[test]
    fn verify_requires_explicit_and_exact_hex_and_shows_only_the_actual_hash() {
        let tmp = tempfile::Builder::new().prefix("qccom-verify-").tempdir().unwrap();
        let root = tmp.path();
        let rows = listed(root, b"abc", b"changed");
        let expected = format!("{:X}", Sha256::digest(b"abc"));
        for (input, ok) in [
            (format!("核对第一个文件的 SHA-256：{expected}"), true),
            (format!("校验第2个 SHA256 {expected}"), false),
            (format!("verify sha256 for row 2 against {expected}"), false),
            (format!("Check SHA-256 file #1: {expected}"), true),
        ] {
            let (n, action) = request(&input).unwrap();
            assert!(matches!(action, Action::Verify(_)));
            assert!(Plan::parse(&input).unwrap().row_action());
            let report = rows.pick(n, action).unwrap().run(Some(root), &AtomicBool::new(false)).unwrap();
            assert_eq!(report.contains(&expected.to_ascii_lowercase()), ok);
            assert_eq!(report.contains("不一致") || report.contains("mismatch"), !ok);
            assert!(!report.contains("board-v"));
        }
        for input in [
            format!("不要核对第1个SHA256 {expected}"),
            format!("check SHA-256 row 1: {}x", &expected[..63]),
            format!("check SHA-256 row 1: {expected}1"),
            format!("核对第一个SHA256 {expected} 并执行"),
        ] {
            assert!(request(&input).is_none());
        }
    }

    #[test]
    fn incomplete_checks_never_go_to_a_model_or_read_a_file() {
        let files = Plan::parse("列出下载目录的 BIN 文件").unwrap();
        for text in [
            "核对第1个的SHA256 abc",
            "Check SHA-256 row 1: 123",
            "请帮我验证第一项的 sha-256 = ",
            "verify sha256 for file 2 against invalid",
        ] {
            let plan = Plan::requested(text).unwrap();
            assert!(plan.row_action() && !plan.picked_row() && !plan.refreshable());
            assert_eq!(files.follow_up(text), Some(plan));
        }
        assert!(!Plan::requested("Explain how to check SHA-256").is_some_and(|p| p.row_action()));
    }

    #[test]
    fn inspect_never_accepts_paths_indirect_titles_or_links() {
        for s in [
            "不要计算第一个文件的SHA256",
            "比较第1个和第2个然后运行",
            "对比最新两个",
            "请对比 /any/path",
            "举例：对比第1个和第2个",
            "SHA256 file 1;cmd",
            "compare files 1 and 2?",
        ] {
            assert!(request(s).is_none(), "{s}");
        }
        let tmp = tempfile::Builder::new().prefix("qccom-inspect-").tempdir().unwrap();
        let root = tmp.path();
        let rows = listed(root, b"abc", b"abc");
        fs::hard_link(root.join("board-v1.bin"), root.join("extra.bin")).unwrap();
        let mut op = rows.pick(1, Action::Digest).unwrap();
        assert!(op.run(Some(root), &AtomicBool::new(false)).is_err());
        let mut op = rows.pick(2, Action::Digest).unwrap();
        op.target.id.as_mut().unwrap().bytes = MAX_BYTES + 1;
        assert!(op.run(Some(root), &AtomicBool::new(false)).unwrap_err().contains("128 MiB"));
    }
}
