//! All searches are local and bounded; Git never receives a log as a shell fragment.
use super::*;
use std::{
    io::Read,
    path::Path,
    process::{Command, Stdio},
};
#[derive(Default)]
pub(super) struct Hits {
    pub files: Vec<(String, usize, String)>,
    pub changes: Vec<(String, String, String)>,
    pub note: String,
}
pub(super) fn terms(source: &str) -> Vec<String> {
    let mut list = Vec::new();
    if let Some((_, _, name, _)) = work::src_ref(source) {
        list.push(name);
    }
    let mut words: Vec<&str> = source
        .split(|c: char| !c.is_alphanumeric() && !"_/-+".contains(c))
        .filter(|t| {
            t.len() > 2
                && t.len() <= 90
                && t.chars().any(char::is_alphabetic)
                && !matches!(
                    t.to_ascii_lowercase().as_str(),
                    "error" | "warn" | "info" | "debug" | "err" | "inf" | "dbg" | "wrn" | "the" | "and" | "log"
                )
        })
        .take(100)
        .collect();
    words.sort_by_key(|v| std::cmp::Reverse((v.contains(['_', '/']), v.len())));
    for word in words {
        if !list.iter().any(|s| s == word) {
            list.push(word.to_owned());
        }
        if list.len() == 8 {
            break;
        }
    }
    list
}
fn git(root: &Path, args: &[&str]) -> Result<String, String> {
    let mut cmd = Command::new("git");
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000);
    }
    let mut child = cmd
        .current_dir(root)
        .args(["-c", "core.quotepath=false", "--no-pager"])
        .args(args)
        .env("GIT_TERMINAL_PROMPT", "0")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| e.to_string())?;
    let mut bytes = Vec::new();
    let read = child.stdout.take().unwrap().take(256 * 1024).read_to_end(&mut bytes);
    if bytes.len() == 256 * 1024 || read.is_err() {
        let _ = child.kill();
    }
    let status = child.wait().map_err(|e| e.to_string())?;
    read.map_err(|e| e.to_string())?;
    if !status.success() && bytes.is_empty() && status.code() != Some(1) {
        return Err("请确认当前文件夹是 Git 工程，且已有提交".into());
    }
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}
pub(super) fn scan(root: &Path, term: &str) -> Result<Hits, String> {
    let term = term.trim();
    if term.chars().any(char::is_control) || term.is_empty() || term.len() > 256 {
        return Err("输入单行短语、函数、地址或 Topic".into());
    }
    let mut results = Hits::default();
    let matches = git(root, &["grep", "-I", "-i", "-n", "-F", "--no-textconv", "-e", term, "--", "."])?;
    for l in matches.lines().take(60) {
        let mut s = l.splitn(3, ':');
        if let (Some(file), Some(line), Some(text)) = (s.next(), s.next().and_then(|x| x.parse::<usize>().ok()), s.next()) {
            results.files.push((file.to_string(), line, text.trim().chars().take(220).collect()));
        }
    }
    let changes = git(
        root,
        &["log", "--max-count=8", "--format=%H%x00%s", "--no-textconv", "--no-ext-diff", "-i", "-S", term, "HEAD", "--", "."],
    )?;
    let mut found = Vec::new();
    if let Some((file, line, _)) = results.files.first() {
        let range = format!("{line},+1");
        if let Ok(blame) = git(root, &["blame", "--line-porcelain", "-L", &range, "--", file]) {
            if let Some(hash) = blame.split_whitespace().next().filter(|h| h.chars().any(|c| c != '0')) {
                let title = blame.lines().find_map(|s| s.strip_prefix("summary ")).unwrap_or("");
                found.push((hash.to_string(), format!("首条命中行 · {title}")));
            }
        }
    }
    found.extend(changes.lines().filter_map(|v| v.split_once('\0')).map(|(a, b)| (a.to_owned(), b.to_owned())));
    for (hash, s) in found {
        if !matches!(hash.len(), 40 | 64) || !hash.bytes().all(|x| x.is_ascii_hexdigit()) || results.changes.iter().any(|v| v.0 == hash) {
            continue;
        }
        let version = if results.changes.len() < 4 {
            git(root, &["describe", "--tags", "--contains", &hash]).unwrap_or_default().trim().to_owned()
        } else {
            String::new()
        };
        results.changes.push((hash, s.chars().take(180).collect(), version));
    }
    results.note = format!("{} 个代码位置 · {} 条相关提交", results.files.len(), results.changes.len());
    Ok(results)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn trace_exact_evidence() {
        let dir = tempfile::tempdir().unwrap();
        let r = dir.path();
        std::fs::write(r.join("test main.c"), "void sample(){\n  warn(\"MQTT timeout\");\n}\n").unwrap();
        for args in [
            &["init", "-q"][..],
            &["add", "."],
            &["-c", "user.name=QA", "-c", "user.email=test@example.test", "commit", "-qm", "add retry"],
            &["tag", "v1.0.0"],
        ] {
            assert!(Command::new("git").args(args).current_dir(r).status().unwrap().success());
        }
        let found = scan(r, "MQTT timeout").unwrap();
        assert_eq!(found.files[0].1, 2);
        assert_eq!(found.changes.len(), 1);
        assert!(found.changes[0].2.starts_with("v1.0.0"));
        assert!(terms("[ERR] MQTT timeout retry_delay_ms").contains(&"retry_delay_ms".into()));
        assert!(scan(r, "-h").unwrap().files.is_empty());
    }
}
