//! Read-only project tools. The index is frozen by Workspace. Search sees the
//! draft, while Git always reports actual worktree / index changes.
use super::workspace::{self, Workspace};
use serde::Deserialize;
use serde_json::{json, Value};
use std::{
    io::Read,
    path::Path,
    process::{Command, Stdio},
    sync::atomic::{AtomicBool, Ordering},
    time::{Duration, Instant},
};

const PAGE: usize = 8 * 1024;
const DEADLINE: Duration = Duration::from_secs(8);

pub(super) fn tools() -> Vec<Value> {
    let tool = |name: &str, description: &str, properties: Value, required: &[&str]| {
        json!({"name":name,"description":description,"parameters":{
            "type":"object","properties":properties,"required":required,"additionalProperties":false
        }})
    };
    let filters = json!({
        "prefix":{"type":"string","description":"Project-relative directory, e.g. src/net. Omit for project root."},
        "filename":{"type":"string","description":"Literal case-insensitive filename substring, e.g. .rs"},
        "offset":{"type":"integer","minimum":0,"description":"Skip this many results when continuing a page."}
    });
    let mut search = filters.clone();
    search["query"] = json!({"type":"string","description":"Single-line literal, no regex."});
    search["case_sensitive"] = json!({"type":"boolean","description":"Match case. Default false (ASCII)."});
    let path = json!({"type":"string","description":"Exact tracked source path returned by list_files."});
    vec![
        tool("rank_sources", "Locate likely implementations and tests from 1–6 literal symbols, error strings or log fragments. Ranks tracked source and drafts by coverage, rarity and nearby matches, ASCII case-insensitive. Returns file and first line per term, not proof. Confirm with read_file.",json!({
            "terms":{"type":"array","minItems":1,"maxItems":6,"items":{"type":"string","maxLength":128}},
            "prefix":filters["prefix"]
        }), &["terms"]),
        tool("list_files", "List permitted Git-tracked source files and new drafts, in project-relative order.", filters, &[]),
        tool(
            "search_code",
            "Search source including draft edits. Results are path:line (1-based). Call read_file before editing.",
            search,
            &["query"],
        ),
        tool(
            "git_changes",
            "List permitted tracked Git status (XY) and unsaved drafts (AI). With path, show disk diff against index. For drafts use read_file.",
            json!({
                "path":path,"staged":{"type":"boolean","description":"With path, true compares HEAD to the index."}
            }),
            &[],
        ),
        tool("git_history", "Recent commit IDs, dates and subjects. Optionally limit to one file.", json!({"path":path}), &[]),
    ]
}

#[derive(Deserialize, Default)]
#[serde(default, deny_unknown_fields)]
struct Filter {
    prefix: String,
    filename: String,
    offset: usize,
    query: Option<String>,
    case_sensitive: bool,
}

fn single_line(s: &str) -> bool {
    s.len() <= 256 && !s.chars().any(char::is_control)
}

fn check(cancel: &AtomicBool) -> Result<(), String> {
    if cancel.load(Ordering::Acquire) {
        return Err("已取消工程检索".into());
    }
    Ok(())
}

/// Return locations rather than snippets. Tool output can be inspected before
/// disclosure and an actual read is still required to authorize a draft edit.
fn rank(ws: &Workspace, args: &Value, cancel: &AtomicBool) -> Result<String, String> {
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Query {
        terms: Vec<String>,
        #[serde(default)]
        prefix: String,
    }
    let query: Query = serde_json::from_value(args.clone()).map_err(|_| "Expected terms and optional directory prefix")?;
    let dir = query.prefix.trim_end_matches('/');
    if !single_line(&query.prefix) || query.prefix.starts_with('/') || !matches!(dir, "" | ".") && dir.split('/').any(|s| s.is_empty() || s.starts_with('.') || s.contains(['\\', ':'])) {
        return Err("Use a repository-relative directory prefix".into());
    }
    if !(1..=6).contains(&query.terms.len()) || query.terms.iter().any(|s| !single_line(s) || s.trim().is_empty() || s.chars().count() > 128) {
        return Err("Provide 1 to 6 specific single-line terms of 1 to 128 characters".into());
    }
    let prefix = if matches!(dir, "" | ".") { String::new() } else { format!("{dir}/") };
    let mut terms = Vec::new();
    for s in query.terms {
        let value = s.trim().to_ascii_lowercase();
        if !terms.contains(&value) {
            terms.push(value);
        }
    }
    let finders: Vec<_> = terms.iter().map(|s| memchr::memmem::Finder::new(s.as_bytes())).collect();
    let mut freq = [0usize; 6];
    let mut candidates = Vec::new();
    let (mut seen, mut bytes, mut skipped) = (0usize, 0usize, 0usize);
    let start = Instant::now();
    let mut partial = false;
    for path in ws.paths().filter(|p| p.starts_with(&prefix)) {
        check(cancel)?;
        if bytes >= 64 * 1024 * 1024 || start.elapsed() > DEADLINE {
            partial = true;
            break;
        }
        let Ok(source) = ws.inspect(path) else {
            skipped += 1;
            continue;
        };
        seen += 1;
        bytes += source.len();
        let lower = source.to_ascii_lowercase();
        let mut lines = [0usize; 6];
        for (i, f) in finders.iter().enumerate() {
            if let Some(at) = f.find(lower.as_bytes()) {
                freq[i] += 1;
                lines[i] = memchr::memchr_iter(b'\n', &lower.as_bytes()[..at]).count() + 1;
            }
        }
        if lines.iter().any(|&line| line > 0) {
            candidates.push((path, lines));
        }
    }
    // Repeated matches of one term in a generated file never multiply its score.
    // The logarithmic rarity bonus breaks ties without dominating coverage.
    let score = |lines: &[usize; 6]| {
        let mut score = 0usize;
        for (i, &line) in lines.iter().enumerate().filter(|(_, n)| **n != 0) {
            score += 32 + (seen / freq[i]).ilog2().min(12) as usize;
            if lines[..i].iter().any(|&n| n > 0 && line.abs_diff(n) <= 12) {
                score += 5;
            }
        }
        score
    };
    candidates.sort_by_cached_key(|(path, lines)| (std::cmp::Reverse(score(lines)), *path));
    let mut out = format!(
        "{} candidates in {seen} files, {skipped} skipped. First lines by term (1-based). Verify with read_file.\n",
        candidates.len()
    );
    if partial {
        out.push_str("Partial scan. Narrow the directory prefix.\n");
    }
    for (path, lines) in candidates.into_iter().take(12) {
        let mut row = format!("{path}  ");
        for (i, n) in lines.iter().enumerate().filter(|(_, n)| **n != 0) {
            row.push_str(&format!("{}=L{n}  ", terms[i]));
        }
        if out.len() + row.len() + 1 > PAGE {
            break;
        }
        out.push_str(&row);
        out.push('\n');
    }
    Ok(out)
}

fn lookup(ws: &Workspace, search: bool, args: &Value, cancel: &AtomicBool) -> Result<String, String> {
    let f: Filter = serde_json::from_value(args.clone()).map_err(|_| "请核对检索参数")?;
    let dir = f.prefix.strip_suffix('/').unwrap_or(&f.prefix);
    if !single_line(&f.prefix)
        || !single_line(&f.filename)
        || f.filename.contains(['/', '\\'])
        || f.prefix.starts_with('/')
        || !dir.is_empty() && dir != "." && dir.split('/').any(|s| s.is_empty() || s.starts_with('.') || s.contains(['\\', ':']))
        || f.offset > 100_000
    {
        return Err("请使用工程内的目录前缀或文件名片段，offset 上限为 100000".into());
    }
    let prefix = if matches!(dir, "" | ".") { String::new() } else { format!("{dir}/") };
    let filename = f.filename.to_ascii_lowercase();
    let query = f.query.unwrap_or_default();
    if search && (!single_line(&query) || query.trim().is_empty()) || !search && (args.get("query").is_some() || args.get("case_sensitive").is_some()) {
        return Err("search_code 需要 256 字节以内的单行 query，list_files 只接受 prefix、filename 和 offset".into());
    }
    let needle = if f.case_sensitive { query } else { query.to_ascii_lowercase() };
    let matcher = memchr::memmem::Finder::new(needle.as_bytes());
    let (mut count, mut skipped, mut bytes) = (0usize, 0usize, 0usize);
    let mut out = String::new();
    let start = Instant::now();
    let mut emit = |item: &str| {
        if count >= f.offset {
            if out.len() + item.len() + 1 > PAGE {
                out.push_str(&format!("[更多结果 · offset={count}]"));
                return false;
            }
            out.push_str(item);
            out.push('\n');
        }
        count += 1;
        true
    };
    'paths: for path in ws.paths() {
        check(cancel)?;
        if !path.starts_with(&prefix) || !path.rsplit('/').next().unwrap_or_default().to_ascii_lowercase().contains(&filename) {
            continue;
        }
        if !search {
            if !emit(path) {
                break;
            }
            continue;
        }
        if bytes >= 64 * 1024 * 1024 || start.elapsed() > DEADLINE {
            out.push_str("[只完成部分检索，请用 prefix 或 filename 缩小范围]");
            break;
        }
        let Ok(source) = ws.inspect(path) else {
            skipped += 1;
            continue;
        };
        bytes += source.len();
        let folded;
        let hay = if f.case_sensitive {
            &source
        } else {
            folded = source.to_ascii_lowercase();
            &folded
        };
        if matcher.find(hay.as_bytes()).is_none() {
            continue;
        }
        for (n, (original, line)) in source.lines().zip(hay.lines()).enumerate() {
            if matcher.find(line.as_bytes()).is_some() {
                // Avoid returning a clipped line that could also split a credential.
                let snippet = if original.len() > 1024 { "[长行，使用 read_file 查看]" } else { original.trim() };
                if !emit(&format!("{path}:{}  {snippet}", n + 1)) {
                    break 'paths;
                }
            }
        }
    }
    if out.is_empty() {
        out.push_str("本页无匹配项");
    }
    if skipped != 0 {
        out.push_str(&format!("\n[跳过 {skipped} 个不可读取或不支持的文件]"));
    }
    Ok(out)
}

// Avoid git helpers, hooks, network fetches and unbounded output. Git can
// otherwise invoke clean filters even for status. Disable configured drivers
// on the command line before inspecting the worktree.
fn git(root: &Path, args: &[&str], cancel: &AtomicBool) -> Result<String, String> {
    check(cancel)?;
    let mut cmd = Command::new("git");
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    cmd.arg("-C").arg(root).args([
        "--no-pager",
        "--literal-pathspecs",
        "-c",
        "core.fsmonitor=false",
        "-c",
        "log.showSignature=false",
        "-c",
        "status.renames=false",
        "-c",
        "core.quotepath=false",
    ]);
    if matches!(args[0], "status" | "diff") {
        let keys = git(root, &["config", "--null", "--name-only", "--get-regexp", r"^filter\..*\.(clean|process|required)$"], cancel)?;
        if keys.len() > 8192 {
            return Err("Git 过滤器配置过长，已停止读取".into());
        }
        for key in keys.split('\0').filter(|k| !k.is_empty()) {
            if !key.starts_with("filter.") || key.contains('=') || key.chars().any(char::is_control) {
                return Err("无法安全禁用 Git 过滤器".into());
            }
            cmd.arg("-c").arg(format!("{key}="));
        }
    }
    let mut child = cmd
        .args(args)
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_OPTIONAL_LOCKS", "0")
        .env("GIT_NO_LAZY_FETCH", "1")
        .env("GIT_ALLOW_PROTOCOL", "")
        .env_remove("QCCOM_AI_API_KEY")
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .stdout(Stdio::piped())
        .spawn()
        .map_err(|_| "无法启动 Git")?;
    let cap = 2 * 1024 * 1024;
    let mut pipe = child.stdout.take().unwrap().take(cap + 1);
    let reader = std::thread::spawn(move || {
        let mut data = Vec::new();
        pipe.read_to_end(&mut data).map(|_| data)
    });
    let start = Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(s)) => break s,
            Ok(None) if start.elapsed() < DEADLINE && !cancel.load(Ordering::Acquire) => std::thread::sleep(Duration::from_millis(12)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return Err("Git 查询已取消或超时".into());
            }
        }
    };
    check(cancel)?;
    // An unexpected descendant holding the pipe must not block the task.
    while !reader.is_finished() {
        check(cancel)?;
        if start.elapsed() >= DEADLINE {
            return Err("读取 Git 输出超时".into());
        }
        std::thread::sleep(Duration::from_millis(4));
    }
    let bytes = reader.join().ok().and_then(Result::ok).ok_or("无法读取 Git 输出")?;
    if bytes.len() as u64 > cap {
        return Err("Git 输出超出 2 MiB 上限，请改用文件检索".into());
    }
    if !status.success() && !(args[0] == "config" && status.code() == Some(1) && bytes.is_empty()) {
        return Err("Git 查询失败，请核对工程和提交历史".into());
    }
    String::from_utf8(bytes).map_err(|_| "Git 输出不是 UTF-8 文本".to_string())
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct GitArgs {
    path: Option<String>,
    staged: Option<bool>,
}

fn git_info(ws: &Workspace, history: bool, args: &Value, cancel: &AtomicBool) -> Result<String, String> {
    let options: GitArgs = serde_json::from_value(args.clone()).map_err(|_| "请核对 Git 查询参数")?;
    if (history || options.path.is_none()) && args.get("staged").is_some() {
        return Err("只有查询指定文件的差异时可用 staged".into());
    }
    let path = options.path.as_deref();
    if args.get("path").is_some_and(Value::is_null) || args.get("staged").is_some_and(Value::is_null) {
        return Err("请填写正确的参数值".into());
    }
    if let Some(p) = path {
        if !workspace::allowed(p) || !ws.paths().any(|v| v == p) {
            return Err("仅可查询 list_files 中的源文件".into());
        }
    }
    let root = &ws.root;
    let mut out = if history {
        git(
            root,
            &[
                "log",
                "--max-count=12",
                "--no-notes",
                "--no-patch",
                "--no-color",
                "--no-textconv",
                "--no-ext-diff",
                "--no-renames",
                "--format=%h %cs %s",
                "--",
                path.unwrap_or("."),
            ],
            cancel,
        )?
    } else if let Some(p) = path {
        ws.inspect_disk(p)?;
        let mut cmd = vec![
            "diff",
            "--relative",
            "--no-color",
            "--no-textconv",
            "--no-ext-diff",
            "--no-renames",
            "--ignore-submodules=all",
            "--unified=2",
        ];
        if options.staged.unwrap_or(false) {
            cmd.push("--cached");
        }
        cmd.extend(["--", p]);
        git(root, &cmd, cancel)?
    } else {
        let raw = git(root, &["status", "--porcelain=v1", "-z", "--untracked-files=no", "--ignore-submodules=all", "--", "."], cancel)?;
        let mut out = String::new();
        for change in ws.changes() {
            out.push_str(&format!("AI {}\n", change.path));
        }
        // Porcelain uses repository-root paths even when a subdirectory
        // is the only folder approved for the task.
        let prefix = git(root, &["rev-parse", "--show-prefix"], cancel)?;
        let prefix = prefix.trim_end_matches(['\r', '\n']);
        for row in raw.split_terminator('\0') {
            let Some((xy, tail)) = row.split_at_checked(2) else { continue };
            if let Some(p) = tail.strip_prefix(' ').and_then(|s| s.strip_prefix(prefix)).filter(|p| workspace::allowed(p)) {
                out.push_str(&format!("{xy} {p}\n"));
            }
        }
        out
    };
    if out.is_empty() {
        return Ok("指定范围内没有可显示的记录".into());
    }
    if out.len() > PAGE {
        out.truncate(out[..out.floor_char_boundary(PAGE)].rfind('\n').unwrap_or(0));
        out.push_str("\n[输出已截断]");
    }
    Ok(out)
}

pub(super) fn run(workspace: &Workspace, name: &str, args: &Value, cancel: &AtomicBool) -> Result<String, String> {
    check(cancel)?;
    if !args.is_object() {
        return Err("工具参数须为对象".into());
    }
    match name {
        "rank_sources" => rank(workspace, args, cancel),
        "list_files" | "search_code" => lookup(workspace, name == "search_code", args, cancel),
        "git_changes" | "git_history" => git_info(workspace, name == "git_history", args, cancel),
        _ => Err("未知的工程检索工具".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn fixture() -> tempfile::TempDir {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        fs::create_dir(root.join("src")).unwrap();
        fs::write(root.join("src/main.c"), "// 设备\nint retry_ms = 60;\n").unwrap();
        fs::write(root.join("src/demo.h"), "#define RETRY_MS 1\n").unwrap();
        fs::write(root.join("src/secrets.h"), "// retry_ms forbidden\n").unwrap();
        for args in [
            &["init", "-q"][..],
            &["add", "."],
            &["-c", "user.name=QA", "-c", "user.email=qa@example.test", "commit", "-qm", "track retry"],
        ] {
            crate::git::git(root, args).unwrap();
        }
        fs::write(root.join("src/local.c"), "// retry_ms untracked\n").unwrap();
        tmp
    }

    #[test]
    fn ranks_discriminative_sources_above_common_hits_and_tracks_drafts() {
        let tmp = fixture();
        let mut ws = Workspace::new(tmp.path()).unwrap();
        let c = AtomicBool::new(false);
        let q = json!({"terms":["RETRY_MS","设备","retry_ms"]});
        let out = run(&ws, "rank_sources", &q, &c).unwrap();
        assert!(out.lines().nth(1).unwrap().starts_with("src/main.c  retry_ms=L2  设备=L1"), "{out}");
        assert!(!out.contains("local.c") && !out.contains("secrets.h") && !out.contains("60"));
        assert!(ws.edit("src/main.c", "60", "61").is_err());
        ws.read("src/main.c").unwrap();
        ws.edit("src/main.c", "设备", "模块").unwrap();
        ws.create("src/test.c", "int test_retry_ms; // 设备").unwrap();
        assert!(run(&ws, "rank_sources", &q, &c).unwrap().lines().nth(1).unwrap().starts_with("src/test.c"));
        assert!(run(&ws, "rank_sources", &json!({"terms":["模块"],"prefix":"other"}), &c).unwrap().starts_with("0 candidates"));
        for q in [
            json!({"terms":[]}),
            json!({"terms":["a"],"prefix":"../"}),
            json!({"terms":["a\nb"]}),
            json!({"terms":["a"],"cmd":"any"}),
        ] {
            assert!(run(&ws, "rank_sources", &q, &c).is_err());
        }
        c.store(true, Ordering::Release);
        assert!(run(&ws, "rank_sources", &q, &c).is_err());
    }

    #[test]
    fn scoped_lookup_is_literal_and_observes_drafts_without_granting_edits() {
        let tmp = fixture();
        let mut ws = Workspace::new(tmp.path()).unwrap();
        let c = AtomicBool::new(false);
        let names = run(&ws, "list_files", &json!({"prefix":"src/","filename":".C"}), &c).unwrap();
        assert_eq!(names, "src/main.c\n");
        assert_eq!(run(&ws, "search_code", &json!({"query":"RETRY_MS","offset":1}), &c).unwrap(), "src/main.c:2  int retry_ms = 60;\n");
        assert!(!run(&ws, "search_code", &json!({"query":"retry.*"}), &c).unwrap().contains("src/"));
        assert!(ws.edit("src/main.c", "60", "70").is_err());
        ws.read("src/main.c").unwrap();
        ws.edit("src/main.c", "60", "70").unwrap();
        assert!(run(&ws, "search_code", &json!({"query":"70"}), &c).unwrap().contains("src/main.c:2"));
        ws.create("src/test.c", "int test_retry_ms = 35;\n").unwrap();
        assert!(run(&ws, "search_code", &json!({"query":"test_retry_ms"}), &c).unwrap().contains("src/test.c:1"));
        assert!(run(&ws, "git_changes", &json!({"path":"src/test.c"}), &c).is_err());
        assert!(run(&ws, "git_changes", &json!({}), &c).unwrap().contains("AI src/main.c"));
        assert!(run(&ws, "list_files", &json!({"prefix":"../"}), &c).is_err());
        assert!(run(&ws, "git_history", &json!({"path":"src/secrets.h"}), &c).is_err());
        assert!(run(&ws, "git_changes", &json!({"path":":(glob)*"}), &c).is_err());
        assert!(run(&ws, "git_changes", &json!({"command":"test"}), &c).is_err());
        c.store(true, Ordering::Release);
        assert!(run(&ws, "search_code", &json!({"query":"retry_ms"}), &c).is_err());
    }

    #[test]
    fn search_paginates_without_cutting_unicode_or_leaking_ignored_sources() {
        let tmp = fixture();
        let ws = Workspace::new(tmp.path()).unwrap();
        let c = AtomicBool::new(false);
        fs::write(tmp.path().join("src/main.c"), "// 中文测试 retry_ms\n".repeat(800)).unwrap();
        let page = run(&ws, "search_code", &json!({"query":"中文测试"}), &c).unwrap();
        let index = page.lines().count() - 1;
        assert!(page.len() < PAGE + 80 && page.ends_with(&format!("offset={index}]")));
        let next = run(&ws, "search_code", &json!({"query":"中文测试","offset":index}), &c).unwrap();
        assert!(next.starts_with(&format!("src/main.c:{}  // 中文测试", index + 1)));
        assert!(!run(&ws, "search_code", &json!({"query":"RETRY_MS","case_sensitive":true,"filename":"main.c"}), &c)
            .unwrap()
            .contains("src/"));
    }

    #[test]
    fn stale_draft_cannot_authorize_a_changed_disk_target() {
        let tmp = fixture();
        let mut ws = Workspace::new(tmp.path()).unwrap();
        ws.read("src/main.c").unwrap();
        fs::write(tmp.path().join("src/main.c"), b"not text\0").unwrap();
        assert!(run(&ws, "git_changes", &json!({"path":"src/main.c"}), &AtomicBool::new(false)).is_err());
    }

    #[test]
    fn git_queries_distinguish_staged_from_disk_and_skip_configured_helpers() {
        let tmp = fixture();
        let root = tmp.path();
        fs::write(root.join("src/main.c"), "int staged_value = 7;\n").unwrap();
        crate::git::git(root, &["add", "src/main.c"]).unwrap();
        fs::write(root.join("src/main.c"), "int disk_value = 123;\n").unwrap();
        fs::write(root.join("src/secrets.h"), "hidden update\n").unwrap();
        fs::write(root.join(".gitattributes"), "*.c filter=test diff=test\n").unwrap();
        for key in ["filter.test.clean", "diff.test.textconv", "diff.external"] {
            crate::git::git(root, &["config", key, "echo unsafe > helper-ran"]).unwrap();
        }
        crate::git::git(root, &["config", "filter.test.required", "true"]).unwrap();
        let ws = Workspace::new(&root.join("src")).unwrap();
        let c = AtomicBool::new(false);
        let status = run(&ws, "git_changes", &json!({}), &c).unwrap();
        assert_eq!(status, "MM main.c\n");
        let diff = run(&ws, "git_changes", &json!({"path":"main.c"}), &c).unwrap();
        assert!(diff.contains("main.c") && !diff.contains("src/main.c"));
        assert!(diff.contains("+int disk_value") && diff.contains("-int staged_value"), "{diff}");
        let staged = run(&ws, "git_changes", &json!({"path":"main.c","staged":true}), &c).unwrap();
        assert!(staged.contains("+int staged_value") && !staged.contains("disk_value"));
        assert!(run(&ws, "git_history", &json!({"path":"main.c"}), &c).unwrap().contains("track retry"));
        assert!(!root.join("helper-ran").exists() && !root.join("src/helper-ran").exists());
    }
}
