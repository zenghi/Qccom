//! Git 数据：调用系统里的 git 命令行（体积为零、兼容所有仓库特性），解析成界面要的结构。
//! 全部在后台线程里跑，界面不会卡。

use crate::i18n::{t, tf};
use std::path::{Path, PathBuf};
use std::process::Command;

pub fn git(root: &Path, args: &[&str]) -> Result<String, String> {
    git_with_input(root, args, None)
}

pub(crate) fn git_with_input(root: &Path, args: &[&str], input: Option<&[u8]>) -> Result<String, String> {
    let mut c = Command::new("git");
    c.env("GIT_TERMINAL_PROMPT", "0"); // 需要密码时直接失败，不要卡住等输入
    if args.first() == Some(&"status") {
        c.env("GIT_OPTIONAL_LOCKS", "0");
    }
    c.arg("-C").arg(root).args(["-c", "core.quotepath=off", "-c", "color.ui=never"]).args(args);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        c.creation_flags(0x0800_0000); // CREATE_NO_WINDOW：不弹黑框
    }
    let out = if let Some(input) = input {
        use std::io::Write;
        use std::process::Stdio;
        c.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().and_then(|mut child| {
            // Read Git's output while writing the editor snapshot: neither pipe can block the other.
            let mut pipe = child.stdin.take().unwrap();
            std::thread::scope(|scope| {
                let writer = scope.spawn(move || pipe.write_all(input));
                let out = child.wait_with_output()?;
                let written = writer.join().unwrap();
                if out.status.success() {
                    written?;
                }
                Ok(out)
            })
        })
    } else {
        c.output()
    }
    .map_err(|e| {
        if e.kind() == std::io::ErrorKind::NotFound {
            t("没有找到 git 命令。请先安装 Git（https://git-scm.com），安装后重启本程序").to_string()
        } else {
            e.to_string()
        }
    })?;
    if out.status.success() {
        Ok(String::from_utf8_lossy(&out.stdout).into_owned())
    } else {
        let e = String::from_utf8_lossy(&out.stderr).trim().to_string();
        Err(if e.is_empty() { tf("git {} 失败", &[&args.first().unwrap_or(&"")]) } else { e })
    }
}

pub fn find_root(dir: &Path) -> Result<PathBuf, String> {
    let s = git(dir, &["rev-parse", "--show-toplevel"])?;
    Ok(PathBuf::from(s.trim_end_matches(['\r', '\n'])))
}

#[derive(Clone, Debug, Default)]
pub struct Branch {
    /// 显示名 main / origin/main / v1.0
    pub name: String,
    pub refname: String,
    pub kind: RefKind,
    pub head: bool,
    pub hash: String,
    pub upstream: String,
    pub upstream_ref: String,
    pub worktree: String,
    pub ahead: u32,
    pub behind: u32,
    pub gone: bool,
    pub time: i64,
    pub subject: String,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum RefKind {
    #[default]
    Local,
    Remote,
    Tag,
}

pub fn branches(root: &Path) -> Result<Vec<Branch>, String> {
    let fmt = "--format=%(refname)%00%(symref)%00%(HEAD)%00%(objectname)%00%(upstream:short)%00%(upstream:track)%00%(committerdate:raw)%00%(contents:subject)%00%(upstream)";
    let list = |format: &str| git(root, &["for-each-ref", format, "--sort=-committerdate", "refs/heads", "refs/remotes", "refs/tags"]);
    let mut occupied = std::collections::HashMap::new();
    let out = match list(&format!("{fmt}%00%(worktreepath)")) {
        Ok(out) => out,
        Err(_) => {
            // Git before 2.23 lacks the worktreepath atom.
            let out = list(fmt)?;
            // Refs remain usable if this Git lacks porcelain worktree listing.
            // Checkout itself enforces worktree ownership.
            let trees = git(root, &["worktree", "list", "--porcelain"]).unwrap_or_default();
            for record in trees.split("\n\n") {
                let mut lines = record.lines();
                if let Some(path) = lines.next().and_then(|s| s.strip_prefix("worktree ")) {
                    if let Some(branch) = lines.find_map(|s| s.strip_prefix("branch ")) {
                        occupied.insert(branch.to_owned(), path.to_owned());
                    }
                }
            }
            out
        }
    };
    let mut v = vec![];
    for l in out.lines() {
        let f: Vec<&str> = l.split('\0').collect();
        if f.len() < 9 || !f[1].is_empty() {
            continue;
        }
        let (kind, name) = if let Some(n) = f[0].strip_prefix("refs/heads/") {
            (RefKind::Local, n)
        } else if let Some(n) = f[0].strip_prefix("refs/tags/") {
            (RefKind::Tag, n)
        } else if let Some(n) = f[0].strip_prefix("refs/remotes/") {
            (RefKind::Remote, n)
        } else {
            continue;
        };
        let (ahead, behind, gone) = parse_track(f[5]);
        v.push(Branch {
            name: name.into(),
            refname: f[0].into(),
            kind,
            head: f[2] == "*",
            hash: f[3].into(),
            upstream: f[4].into(),
            upstream_ref: f[8].into(),
            worktree: f.get(9).map(|s| s.to_string()).or_else(|| occupied.remove(f[0])).unwrap_or_default(),
            ahead,
            behind,
            gone,
            time: f[6].split_whitespace().next().and_then(|seconds| seconds.parse().ok()).unwrap_or(0),
            subject: f[7].into(),
        });
    }
    Ok(v)
}

pub fn detach_args(revision: &str) -> Vec<String> {
    // The revision expression cannot also name a local branch. Classic checkout
    // otherwise prefers refs/heads/<argument> even when --detach is explicit.
    vec!["checkout".into(), "--no-overwrite-ignore".into(), "--detach".into(), format!("{revision}^{{commit}}"), "--".into()]
}

pub fn switch_args(b: &Branch, branches: &[Branch]) -> (Vec<String>, String) {
    branch_checkout_args(b, branches, false)
}

pub fn switch_args_at_tip(b: &Branch, branches: &[Branch]) -> (Vec<String>, String) {
    branch_checkout_args(b, branches, true)
}

fn branch_checkout_args(b: &Branch, branches: &[Branch], require_tip: bool) -> (Vec<String>, String) {
    let local_switch = |name: &str| (vec!["checkout".into(), "--no-overwrite-ignore".into(), "--no-guess".into(), name.into(), "--".into()], name.into());
    match b.kind {
        RefKind::Local => local_switch(&b.name),
        RefKind::Tag => (detach_args(&b.refname), b.name.clone()),
        RefKind::Remote => {
            let local = b.name.split_once('/').map_or(b.name.as_str(), |(_, branch)| branch);
            let locals = || branches.iter().filter(|x| x.kind == RefKind::Local);
            if let Some(tracker) = locals()
                .filter(|x| x.upstream_ref == b.refname && (!require_tip || x.hash == b.hash))
                .min_by_key(|x| (!x.head && !x.worktree.is_empty(), !x.head, x.name != local))
            {
                return local_switch(&tracker.name);
            }
            let available = |name: &str| {
                !name.starts_with('-')
                    && name != "@"
                    && name != "HEAD"
                    && !locals().any(|x| x.name == name || x.name.strip_prefix(name).is_some_and(|s| s.starts_with('/')) || name.strip_prefix(x.name.as_str()).is_some_and(|s| s.starts_with('/')))
            };
            let target = if available(local) {
                local.to_string()
            } else {
                // A same-name local branch may track another remote. Don't switch to it or reset it.
                let base = b.name.replace('/', "-");
                let base = if base.starts_with('-') { format!("remote{base}") } else { base };
                (1..).map(|i| if i == 1 { base.clone() } else { format!("{base}-{i}") }).find(|n| available(n)).unwrap()
            };
            (
                vec![
                    "checkout".into(),
                    "--no-overwrite-ignore".into(),
                    "-b".into(),
                    target.clone(),
                    "--track".into(),
                    b.refname.clone(),
                    "--".into(),
                ],
                target,
            )
        }
    }
}

/// Git protects worktree changes, but cannot see unsaved editor buffers.
pub fn switch(root: &Path, args: &[&str], unsaved: &[PathBuf]) -> Result<String, String> {
    checkout(root, args, unsaved, None)
}

pub fn switch_at_tip(root: &Path, args: &[&str], unsaved: &[PathBuf], expected_tip: &str) -> Result<String, String> {
    checkout(root, args, unsaved, Some(expected_tip))
}

fn checkout(root: &Path, args: &[&str], unsaved: &[PathBuf], expected_tip: Option<&str>) -> Result<String, String> {
    let target = match args {
        ["checkout", "--no-overwrite-ignore", "--no-guess", name, "--"] => {
            if name.starts_with('-') || matches!(*name, "@" | "HEAD") {
                return Err(tf("无法安全切换到分支 {}", &[name]));
            }
            let full = format!("refs/heads/{name}");
            git(root, &["show-ref", "--verify", "--quiet", &full])?;
            full
        }
        ["checkout", "--no-overwrite-ignore", "--detach", revision, "--"] if !revision.starts_with('-') => revision.to_string(),
        ["checkout", "--no-overwrite-ignore", "-b", _, "--track", remote, "--"] if remote.starts_with("refs/remotes/") => {
            let shadow = format!("refs/heads/{remote}");
            if git(root, &["for-each-ref", "--count=1", "--format=%(refname)", &shadow])?.trim_end() == shadow {
                return Err(tf("无法安全切换到分支 {}", &[remote]));
            }
            remote.to_string()
        }
        _ => return Err(t("缺少目标分支").to_string()),
    };
    // Classic checkout can clear a resolved but unfinished merge or interrupt a
    // rebase. These markers are per worktree, including for linked worktrees.
    let git_dir = git(root, &["rev-parse", "--git-dir"])?;
    let git_dir = root.join(git_dir.trim_end_matches(['\r', '\n']));
    for marker in ["MERGE_HEAD", "CHERRY_PICK_HEAD", "REVERT_HEAD", "sequencer", "rebase-merge", "rebase-apply", "BISECT_LOG"] {
        if git_dir.join(marker).try_exists().map_err(|err| err.to_string())? {
            return Err(tf("请先完成或中止当前 Git 操作（{}）", &[&marker]));
        }
    }
    let paths: Vec<_> = unsaved.iter().filter_map(|p| p.strip_prefix(root).ok()).collect();
    if !paths.is_empty() {
        let mut diff = vec!["--literal-pathspecs", "diff", "--cached", "--no-renames", "--name-only", "-z", &target, "--"];
        for path in &paths {
            diff.push(path.to_str().ok_or_else(|| t("请先保存未保存的文件"))?);
        }
        let changed = git(root, &diff)?;
        if !changed.is_empty() {
            let files = changed.trim_end_matches('\0').replace('\0', ", ");
            return Err(format!("{}\n{}", tf("目标版本会更改尚未保存的文件：{}", &[&files]), t("请先保存未保存的文件")));
        }
    }
    if let Some(expected) = expected_tip {
        let actual = git(root, &["rev-parse", "--verify", &format!("{target}^{{commit}}")])?;
        if actual.trim_end() != expected {
            return Err(t("分支位置已更改，请刷新后重试").to_owned());
        }
    }
    git(root, args)
}

/// "[ahead 2, behind 1]" / "[gone]"
fn parse_track(s: &str) -> (u32, u32, bool) {
    let num = |k: &str| s.find(k).and_then(|i| s[i + k.len()..].split(|c: char| !c.is_ascii_digit()).next()?.parse().ok()).unwrap_or(0);
    (num("ahead "), num("behind "), s.contains("gone"))
}

#[derive(Clone, Debug, Default)]
pub struct Commit {
    pub hash: String,
    pub parents: Vec<String>,
    pub author: String,
    pub email: String,
    pub time: i64,
    pub refs: Vec<String>,
    pub subject: String,
}

/// Inline form shared by the list and timeline. Preserve legacy unquoted
/// multi-word author and literal path searches when used on their own.
#[derive(Default, Clone, Debug, PartialEq)]
pub(crate) struct HistoryFilter {
    pub message: String,
    pub author: String,
    pub path: String,
    pub since: String,
    pub until: String,
}

impl HistoryFilter {
    pub fn parse(input: &str) -> Self {
        let mut out = Self::default();
        let fields = ["author:", "path:", "since:", "until:", "msg:"];
        let mut rest = input.trim();
        if !rest.split_whitespace().any(|word| fields.iter().any(|p| word.starts_with(p))) {
            out.message = rest.into();
            return out;
        }
        while !rest.is_empty() {
            let field = fields.iter().copied().find(|p| rest.starts_with(p));
            if let Some(prefix) = field {
                rest = rest[prefix.len()..].trim_start();
            }
            let (value, tail) = if let Some(quoted) = rest.strip_prefix('"') {
                quoted.split_once('"').unwrap_or((quoted, ""))
            } else if matches!(field, Some("path:" | "author:")) && out == Self::default() && !rest.split_whitespace().any(|word| fields.iter().any(|p| word.starts_with(p))) {
                (rest, "")
            } else {
                rest.split_once(char::is_whitespace).unwrap_or((rest, ""))
            };
            match field {
                Some("author:") => out.author = value.into(),
                Some("path:") => out.path = value.into(),
                Some("since:") => out.since = value.into(),
                Some("until:") => out.until = value.into(),
                _ => {
                    if !out.message.is_empty() {
                        out.message.push(' ');
                    }
                    out.message.push_str(value);
                }
            }
            rest = tail.trim_start();
        }
        out
    }

    pub fn query(&self) -> String {
        let mut tokens = Vec::new();
        for (prefix, value) in [("msg", &self.message), ("author", &self.author), ("path", &self.path), ("since", &self.since), ("until", &self.until)] {
            let v = value.trim();
            if !v.is_empty() {
                tokens.push(if v.contains(char::is_whitespace) { format!("{prefix}:\"{v}\"") } else { format!("{prefix}:{v}") });
            }
        }
        tokens.join(" ")
    }

    pub fn dates(&self) -> Result<(), String> {
        let parse = |s: &str| {
            if s.is_empty() {
                return Ok(None);
            }
            chrono::NaiveDate::parse_from_str(s, "%Y-%m-%d")
                .ok()
                .filter(|d| d.to_string() == s)
                .map(Some)
                .ok_or_else(|| t("请使用有效日期 YYYY-MM-DD"))
        };
        let (from, to) = (parse(&self.since)?, parse(&self.until)?);
        if from.zip(to).is_some_and(|(a, b)| a > b) {
            return Err(t("开始日期不能晚于结束日期").to_owned());
        }
        Ok(())
    }
}

/// scope 为 None 时看所有分支，否则只看某个引用能到达的提交
pub fn log(root: &Path, scope: Option<&str>, limit: usize, grep: &str) -> Result<Vec<Commit>, String> {
    let n = format!("-n{limit}");
    let mut args = vec!["log", "--date-order", "--format=%H%x00%P%x00%an%x00%ae%x00%at%x00%D%x00%s", n.as_str()];
    let filter = HistoryFilter::parse(grep);
    filter.dates()?;
    let mut options = vec![];
    if !filter.author.is_empty() {
        args.extend(["-i", "--fixed-strings"]);
        options.push(format!("--author={}", filter.author));
    }
    if !filter.message.is_empty() {
        args.push("-i");
        options.push(format!("--grep={}", filter.message));
    }
    if !filter.since.is_empty() {
        options.push(format!("--since={}T00:00:00", filter.since));
    }
    if !filter.until.is_empty() {
        options.push(format!("--until={}T23:59:59", filter.until));
    }
    args.extend(options.iter().map(String::as_str));
    match scope {
        Some(s) => args.push(s),
        None => args.extend(["--branches", "--remotes", "--tags", "HEAD"]),
    }
    // Match the repository path literally, including spaces, leading dashes and brackets.
    let spec;
    if !filter.path.is_empty() {
        spec = format!(":(literal){}", filter.path.replace('\\', "/"));
        args.extend(["--", spec.as_str()]);
    }
    let out = git(root, &args)?;
    Ok(out
        .lines()
        .filter_map(|l| {
            let f: Vec<&str> = l.splitn(7, '\0').collect();
            (f.len() == 7).then(|| Commit {
                hash: f[0].into(),
                parents: f[1].split_whitespace().map(String::from).collect(),
                author: f[2].into(),
                email: f[3].into(),
                time: f[4].parse().unwrap_or(0),
                refs: f[5].split(", ").filter(|s| !s.is_empty()).map(String::from).collect(),
                subject: f[6].into(),
            })
        })
        .collect())
}

// ---------------------------------------------------------------- 提交图谱

#[derive(Clone, Debug, Default)]
pub struct GraphRow {
    pub lane: usize,
    /// Ordered lanes in use across this row.
    pub pass: Vec<usize>,
    pub into: Vec<usize>,
    /// The k-th line starts here, aims at out[k], and ends at parents[k].
    pub out: Vec<usize>,
    pub parents: Vec<usize>,
    pub width: usize,
    /// An omitted parent is a boundary, not a connection to the next result.
    pub missing: usize,
    pub first_parent: bool,
    pub tag: bool,
}

/// Assign lanes in Git's --date-order. The primary path stays on lane zero,
/// even when a newer topic branch reaches one of its ancestors first.
pub fn graph(commits: &[Commit]) -> Vec<GraphRow> {
    let tip = commits.iter().position(|c| c.refs.iter().any(|r| r == "HEAD" || r.starts_with("HEAD -> ")));
    graph_with_tip(commits, tip)
}

pub(crate) fn graph_with_tip(commits: &[Commit], mut tip: Option<usize>) -> Vec<GraphRow> {
    use std::collections::HashMap;
    let ids: HashMap<&str, usize> = commits.iter().enumerate().map(|(i, c)| (c.hash.as_str(), i)).collect();
    let mut main = vec![false; commits.len()];

    while let Some(i) = tip {
        main[i] = true;
        tip = commits[i].parents.first().and_then(|p| ids.get(p.as_str()).copied()).filter(|&j| j > i);
    }
    let mut lanes: Vec<Option<usize>> = vec![];
    let mut rows = Vec::with_capacity(commits.len());
    let mut reserved = main.contains(&true);
    for (i, c) in commits.iter().enumerate() {
        let mut row = GraphRow {
            first_parent: main[i],
            tag: c.refs.iter().any(|r| r.starts_with("tag: ")),
            ..GraphRow::default()
        };
        for (l, target) in lanes.iter_mut().enumerate() {
            if *target == Some(i) {
                row.into.push(l);
                *target = None;
            } else if target.is_some() {
                row.pass.push(l);
            }
        }
        let free = |lanes: &[Option<usize>], reserve: bool| {
            lanes
                .iter()
                .enumerate()
                .skip(usize::from(reserve))
                .find_map(|(l, slot)| slot.is_none().then_some(l))
                .unwrap_or_else(|| lanes.len().max(usize::from(reserve)))
        };
        row.lane = if main[i] { 0 } else { row.into.first().copied().unwrap_or_else(|| free(&lanes, reserved)) };
        if lanes.len() <= row.lane {
            lanes.resize(row.lane + 1, None);
        }
        // Branches with filtered-out parents must not squat on a lane for
        // the rest of the log. The continuation marker can resolve on paging.
        for (k, parent) in c.parents.iter().enumerate() {
            let Some(j) = ids.get(parent.as_str()).copied().filter(|&j| j > i) else {
                row.missing += 1;
                continue;
            };
            let l = if main[i] && k == 0 {
                0
            } else if let Some(existing) = lanes.iter().position(|&target| target == Some(j)) {
                existing
            } else if k == 0 {
                row.lane
            } else {
                free(&lanes, reserved)
            };
            if l == lanes.len() {
                lanes.push(None);
            }
            lanes[l] = Some(j);
            row.out.push(l);
            row.parents.push(j);
        }
        if main[i] && lanes[0].is_none() {
            reserved = false;
        }
        while lanes.last() == Some(&None) {
            lanes.pop();
        }
        row.width = lanes.len().max(row.lane + 1).max(row.pass.iter().chain(&row.into).max().map_or(0, |m| m + 1));
        rows.push(row);
    }
    rows
}
// ---------------------------------------------------------------- 提交详情 / 差异

#[derive(Clone, Debug, Default, PartialEq)]
pub struct FileChange {
    pub status: char,
    pub path: String,
    pub old_path: Option<String>,
    pub adds: Option<u32>,
    pub dels: Option<u32>,
}

#[derive(Clone, Debug, Default)]
pub struct CommitInfo {
    pub body: String,
    pub files: Vec<FileChange>,
}

pub fn commit_info(root: &Path, hash: &str) -> Result<CommitInfo, String> {
    let body = git(root, &["show", "-s", "--format=%B", hash])?;
    // --root 让第一个提交也能列出文件；-m --first-parent 让合并提交和第一个父亲比较
    let ns = git(root, &["show", "--format=", "--numstat", "-M", "--first-parent", "-m", hash])?;
    let st = git(root, &["show", "--format=", "--name-status", "-M", "--first-parent", "-m", hash])?;
    let mut files: Vec<FileChange> = st
        .lines()
        .filter_map(|l| {
            let f: Vec<&str> = l.split('\t').collect();
            let s = f.first()?.chars().next()?;
            Some(if f.len() >= 3 {
                FileChange {
                    status: s,
                    path: f[2].into(),
                    old_path: Some(f[1].into()),
                    ..Default::default()
                }
            } else {
                FileChange {
                    status: s,
                    path: f.get(1)?.to_string(),
                    ..Default::default()
                }
            })
        })
        .collect();
    for l in ns.lines() {
        let f: Vec<&str> = l.split('\t').collect();
        if f.len() < 3 {
            continue;
        }
        // 改名时 numstat 的路径是 "a => b" 或 "dir/{a => b}"
        let p = f[2];
        if let Some(fc) = files.iter_mut().find(|fc| fc.path == p || (p.contains("=>") && p.ends_with(fc.path.rsplit('/').next().unwrap_or("")))) {
            fc.adds = f[0].parse().ok();
            fc.dels = f[1].parse().ok();
        }
    }
    Ok(CommitInfo { body: body.trim().into(), files })
}

/// Net changes between two immutable snapshots. Binary files have no line counts.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ComparedFiles {
    pub files: Vec<FileChange>,
    pub adds: u64,
    pub dels: u64,
}

pub fn compare_commits(root: &Path, from: &str, to: &str) -> Result<(String, ComparedFiles), String> {
    // Resolve the shortcut just once. Later file opens must use this same tree,
    // even when a checkout happens in a different application.
    let target = if to == "HEAD" {
        git(root, &["rev-parse", "--verify", "HEAD^{commit}"])?.trim().to_owned()
    } else {
        to.to_owned()
    };
    let raw = git(root, &["diff", "--no-ext-diff", "--no-textconv", "--raw", "--numstat", "-z", "-M", from, &target, "--"])?;
    let result = parse_comparison(&raw).ok_or_else(|| t("无法解析 Git 提交差异").to_owned())?;
    Ok((target, result))
}

// --raw --numstat -z emits the status records first and the statistics in
// matching order. Keep tab/newline in paths and check both names on renames.
fn parse_comparison(raw: &str) -> Option<ComparedFiles> {
    let mut fields = raw.split_terminator('\0').peekable();
    let mut result = ComparedFiles::default();
    while fields.peek().is_some_and(|s| s.starts_with(':')) {
        let status = fields.next()?.split_ascii_whitespace().last()?.chars().next()?;
        let old_path = if matches!(status, 'R' | 'C') { Some(fields.next()?.to_owned()) } else { None };
        let path = fields.next()?.to_owned();
        result.files.push(FileChange {
            status,
            old_path,
            path,
            ..Default::default()
        });
    }
    for file in &mut result.files {
        let mut record = fields.next()?.splitn(3, '\t');
        let (adds, dels, path) = (record.next()?, record.next()?, record.next()?);
        let path = if path.is_empty() {
            if Some(fields.next()?) != file.old_path.as_deref() {
                return None;
            }
            fields.next()?
        } else {
            path
        };
        if path != file.path {
            return None;
        }
        if (adds, dels) != ("-", "-") {
            let (a, d) = (adds.parse::<u32>().ok()?, dels.parse::<u32>().ok()?);
            file.adds = Some(a);
            file.dels = Some(d);
            result.adds += u64::from(a);
            result.dels += u64::from(d);
        }
    }
    fields.next().is_none().then_some(result)
}

pub fn comparison_diff(root: &Path, from: &str, to: &str, file: &FileChange) -> Result<String, String> {
    let mut args = vec!["--literal-pathspecs", "diff", "--no-ext-diff", "--no-textconv", "-M", "-U3", from, to, "--"];
    if let Some(old) = &file.old_path {
        args.push(old);
    }
    args.push(&file.path);
    git(root, &args)
}

pub fn commit_diff(root: &Path, hash: &str, path: &str) -> Result<String, String> {
    git(root, &["--literal-pathspecs", "show", "--root", "--format=", "-M", "--first-parent", "-m", "-U3", hash, "--", path])
}

#[derive(Clone, Debug, Default)]
pub struct Status {
    pub branch: String,
    pub files: Vec<StatusFile>,
}

#[derive(Clone, Debug)]
pub struct StatusFile {
    /// 暂存区状态、工作区状态（porcelain 的 XY）
    pub x: char,
    pub y: char,
    pub path: String,
}

pub fn status(root: &Path) -> Result<Status, String> {
    let out = git(root, &["status", "--porcelain", "-z", "-b", "-uall"])?;
    Ok(parse_status(&out))
}

fn parse_status(out: &str) -> Status {
    let mut s = Status::default();
    let mut entries = out.split_terminator('\0');
    while let Some(l) = entries.next() {
        if let Some(b) = l.strip_prefix("## ") {
            s.branch = b.into();
            continue;
        }
        let mut ch = l.chars();
        let (Some(x), Some(y)) = (ch.next(), ch.next()) else { continue };
        let Some(p) = l.get(3..) else { continue };
        // In -z mode rename/copy destinations come first. Names are literal
        // even when they contain quotes, newlines or the text " -> ".
        if matches!(x, 'R' | 'C') || matches!(y, 'R' | 'C') {
            entries.next();
        }
        s.files.push(StatusFile { x, y, path: p.into() });
    }
    s
}

pub fn worktree_diff(root: &Path, f: &StatusFile) -> Result<(String, usize), String> {
    if f.x == '?' {
        // 未跟踪文件：显示全部内容为新增
        let text = crate::cindex::read_text(&root.join(&f.path)).unwrap_or_else(|| t("（二进制文件）").into());
        let mut d = tf("@@ -0,0 +1,{} @@ 新文件\n", &[&text.lines().count()]);
        for l in text.lines().take(5000) {
            d.push('+');
            d.push_str(l);
            d.push('\n');
        }
        return Ok((d, 0));
    }
    let staged = git(root, &["--literal-pathspecs", "diff", "--cached", "-M", "--", &f.path])?;
    let work = git(root, &["--literal-pathspecs", "diff", "-M", "--", &f.path])?;
    let staged_hunks = staged.lines().filter(|line| line.starts_with("@@")).count();
    Ok((format!("{staged}{work}"), staged_hunks))
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum DiffKind {
    Ctx,
    Add,
    Del,
    Hunk,
    Meta,
}

#[derive(Clone, Debug)]
pub struct DiffLine {
    pub kind: DiffKind,
    pub old: Option<u32>,
    pub new: Option<u32>,
    pub text: String,
}

pub fn parse_diff(d: &str) -> Vec<DiffLine> {
    let mut v = vec![];
    let (mut o, mut n) = (0u32, 0u32);
    let mut in_hunk = false;
    for l in d.lines() {
        if l.starts_with("diff --git") {
            in_hunk = false;
        }
        if l.starts_with("@@") {
            in_hunk = true;
            // @@ -12,7 +12,8 @@ fn foo
            let num = |pfx: char| {
                l.split_whitespace()
                    .find(|w| w.starts_with(pfx))
                    .and_then(|w| w[1..].split(',').next()?.parse::<u32>().ok())
                    .unwrap_or(1)
            };
            o = num('-');
            n = num('+');
            v.push(DiffLine {
                kind: DiffKind::Hunk,
                old: None,
                new: None,
                text: l.into(),
            });
        } else if l.starts_with("diff --git")
            || l.starts_with("index ")
            || (!in_hunk && (l.starts_with("--- ") || l.starts_with("+++ ")))
            || l.starts_with("new file")
            || l.starts_with("deleted file")
            || l.starts_with("similarity")
            || l.starts_with("rename ")
            || l.starts_with("old mode")
            || l.starts_with("new mode")
        {
            if l.starts_with("diff --git") && !v.is_empty() {
                v.push(DiffLine {
                    kind: DiffKind::Meta,
                    old: None,
                    new: None,
                    text: String::new(),
                });
            }
            if l.starts_with("rename") || l.starts_with("new file") || l.starts_with("deleted file") {
                v.push(DiffLine {
                    kind: DiffKind::Meta,
                    old: None,
                    new: None,
                    text: l.into(),
                });
            }
        } else if l.starts_with("Binary files") {
            v.push(DiffLine {
                kind: DiffKind::Meta,
                old: None,
                new: None,
                text: t("二进制文件，不显示差异").into(),
            });
        } else if let Some(t) = l.strip_prefix('+') {
            v.push(DiffLine {
                kind: DiffKind::Add,
                old: None,
                new: Some(n),
                text: t.into(),
            });
            n += 1;
        } else if let Some(t) = l.strip_prefix('-') {
            v.push(DiffLine {
                kind: DiffKind::Del,
                old: Some(o),
                new: None,
                text: t.into(),
            });
            o += 1;
        } else if l.starts_with('\\') {
            // \ No newline at end of file
        } else {
            v.push(DiffLine {
                kind: DiffKind::Ctx,
                old: Some(o),
                new: Some(n),
                text: l.strip_prefix(' ').unwrap_or(l).into(),
            });
            o += 1;
            n += 1;
        }
    }
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn status_tracks_literal_new_names_after_external_renames() {
        let s = parse_status("## main\0R  serial -> driver[1].c\0before.c\0?? a\nb.c\0 M other.c\0");
        assert_eq!(s.branch, "main");
        assert_eq!(s.files.len(), 3);
        assert_eq!(s.files[0].path, "serial -> driver[1].c");
        assert_eq!(s.files[1].path, "a\nb.c");
        assert_eq!(s.files[2].path, "other.c");
    }

    fn c(h: &str, p: &[&str]) -> Commit {
        Commit {
            hash: h.into(),
            parents: p.iter().map(|s| s.to_string()).collect(),
            ..Default::default()
        }
    }

    #[test]
    fn graph_merge() {
        // m 合并了 a 和 f；f 从 b 分出来
        let cs = vec![c("m", &["a", "f"]), c("f", &["b"]), c("a", &["b"]), c("b", &[])];
        let g = graph(&cs);
        assert_eq!(g[0].lane, 0);
        assert_eq!(g[0].out, vec![0, 1]);
        assert_eq!(g[1].lane, 1);
        assert_eq!(g[1].pass, vec![0]);
        assert_eq!(g[2].lane, 0);
        // a 的父亲 b 已经在车道 1 上等着，a 斜着连过去
        assert_eq!(g[2].out, vec![1]);
        assert_eq!(g[3].lane, 1);
    }

    #[test]
    fn primary_chain_is_not_displaced_by_newer_topic_commits() {
        let mut cs = vec![c("tip", &["base"]), c("head", &["main", "topic"]), c("topic", &["base"]), c("main", &["base"]), c("base", &[])];
        cs[1].refs.push("HEAD -> main".into());
        let rows = graph(&cs);
        assert_ne!(rows[0].lane, 0);
        for i in [1, 3, 4] {
            assert!(rows[i].first_parent);
            assert_eq!(rows[i].lane, 0);
        }
        assert_eq!(rows[1].parents, vec![3, 2]);
        assert!(rows[4].into.len() > 1);
        assert!(rows[4].into.contains(&0));
    }

    #[test]
    fn filtered_or_paged_out_parents_do_not_create_false_tracks() {
        let cs: Vec<_> = (0..3000).map(|i| c(&format!("hit{i}"), &[&format!("omitted{i}")])).collect();
        let rows = graph(&cs);
        assert!(rows.iter().all(|r| r.width == 1 && r.missing == 1 && r.into.is_empty() && r.out.is_empty() && r.pass.is_empty()));
        let full = graph(&[c("hit", &["omitted"]), c("omitted", &[])]);
        assert_eq!((full[0].missing, full[0].parents.as_slice()), (0, &[1][..]));
    }

    #[test]
    fn all_parallel_routes_arrive_at_their_true_parent() {
        for n in [32, 64, 83] {
            let mut cs = vec![c("merge", &[])];
            cs[0].refs.push("HEAD -> main".into());
            for i in 0..n {
                let name = format!("branch-{i}");
                cs[0].parents.push(name.clone());
                cs.push(c(&name, &["base"]));
            }
            cs.push(c("base", &[]));
            let rows = graph(&cs);
            assert_eq!(rows[0].width, n);
            assert_eq!(rows[0].out, (0..n).collect::<Vec<_>>());
            assert_eq!(rows[0].parents, (1..=n).collect::<Vec<_>>());
            for (i, row) in rows.iter().enumerate() {
                assert!(!row.pass.contains(&row.lane));
                assert_eq!(row.missing, 0);
                assert_eq!(row.parents.len(), cs[i].parents.len());
                for (&j, &l) in row.parents.iter().zip(&row.out) {
                    assert!(rows[j].into.contains(&l));
                    assert!(rows[i + 1..j].iter().all(|r| r.pass.contains(&l)));
                }
            }
        }
    }

    #[test]
    fn track() {
        assert_eq!(parse_track("[ahead 2, behind 13]"), (2, 13, false));
        assert_eq!(parse_track("[behind 1]"), (0, 1, false));
        assert_eq!(parse_track("[gone]"), (0, 0, true));
    }

    #[test]
    fn blame_traces_renamed_files_and_unsaved_lines_without_writing() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        let run = |args: &[&str]| git(root, args).unwrap();
        run(&["init", "-q"]);
        run(&["config", "user.name", "Tester"]);
        run(&["config", "user.email", "tester@example.invalid"]);
        run(&["config", "core.autocrlf", "false"]);
        let old = "src/uart [0].c";
        let current = "src/uart driver.c";
        std::fs::create_dir(root.join("src")).unwrap();
        std::fs::write(root.join(old), "first\nsecond\n").unwrap();
        std::fs::write(root.join("src/uart 0.c"), "not this file\n").unwrap();
        run(&["add", "."]);
        run(&["commit", "-qm", "initial"]);
        let first = run(&["rev-parse", "HEAD"]);
        run(&["mv", old, current]);
        run(&["commit", "-qm", "rename"]);
        let file = root.join(current);
        std::fs::write(&file, "first\nsecond\nstaged\n").unwrap();
        run(&["add", "."]);
        std::fs::write(&file, "first\nsecond\nworking\n").unwrap();
        let snapshot = || (run(&["rev-parse", "HEAD"]), run(&["diff", "--cached"]), run(&["diff"]));
        let before = snapshot();
        let contents = b"unsaved\nfirst\nsecond\nworking\n";
        let target = trace_blame(&file, 2, contents).unwrap();
        assert_eq!(target.root.canonicalize().unwrap(), root.canonicalize().unwrap());
        assert_eq!(target.commit.hash, first.trim());
        assert_eq!(target.path, old);
        assert_eq!(target.current_path, file);
        assert_eq!((target.line, target.current_line), (2, 2));
        let patch = commit_diff(&target.root, &target.commit.hash, &target.path).unwrap();
        assert!(patch.contains("+second") && !patch.contains("not this file"));
        assert_eq!(trace_blame(&file, 0, contents).unwrap_err(), t("此行尚未提交，暂无可追溯的提交"));
        assert_eq!(snapshot(), before);
    }

    #[test]
    fn history_filters_support_author_and_literal_paths() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        let run = |args: &[&str]| git(root, args).unwrap();
        run(&["init", "-q"]);
        run(&["config", "user.name", "Demo Engineer"]);
        run(&["config", "user.email", "demo@example.invalid"]);
        for file in ["uart[0].c", "uart0.c"] {
            std::fs::write(root.join(file), "new\n").unwrap();
            run(&["add", "."]);
            run(&["commit", "-qm", file]);
        }
        let search = |q: &str| log(root, Some("HEAD"), 50, q).unwrap();
        assert_eq!(search("author:demo engineer").len(), 2);
        assert!(search("author:Tester").is_empty());
        assert_eq!(search("path:uart[0].c").len(), 1);
        assert_eq!(search("path:uart[0].c")[0].subject, "uart[0].c");
        assert_eq!(search("uart0").len(), 1);
    }

    #[test]
    fn combined_history_filters_keep_true_parents_and_validate_dates() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let run = |args: &[&str]| git(root, args).unwrap();
        run(&["init", "-q"]);
        run(&["config", "user.name", "Demo Engineer"]);
        run(&["config", "user.email", "demo@example.invalid"]);
        for (name, msg) in [("uart [0].c", "repair one"), ("other.c", "repair two"), ("uart [0].c", "repair three")] {
            std::fs::write(root.join(name), msg).unwrap();
            run(&["add", "."]);
            run(&["commit", "-qm", msg]);
        }
        let q = r#"repair author:"Demo Engineer" path:"uart [0].c" since:2001-01-01 until:2099-12-31"#;
        let filter = HistoryFilter::parse(q);
        assert_eq!(HistoryFilter::parse(&filter.query()), filter);
        let find = |q: &str| log(root, Some("HEAD"), 50, q);
        let rows = find(q).unwrap();
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].parents[0], run(&["rev-parse", "HEAD^"]).trim());
        assert_eq!(graph(&rows)[0].missing, 1);
        assert!(find("repair author:other").unwrap().is_empty());
        assert!(find("author:Demo repair path:other.c").unwrap().len() == 1);
        assert!(find("until:2001-01-01").unwrap().is_empty());
        assert!(find("since:2099-01-01").unwrap().is_empty());
        assert!(find("since:2025-02-29").is_err());
        assert!(find("since:2026-01-02 until:2026-01-01").is_err());
    }

    #[test]
    fn comparison_preserves_control_characters_and_rejects_mismatched_stats() {
        let raw = ":100644 100644 abc def R090\0src/x\t1\0new/x\n1\x002\t1\t\0src/x\t1\0new/x\n1\0";
        let result = parse_comparison(raw).unwrap();
        assert_eq!(result.files[0].old_path.as_deref(), Some("src/x\t1"));
        assert_eq!(result.files[0].path, "new/x\n1");
        assert_eq!((result.adds, result.dels), (2, 1));
        assert!(parse_comparison(":100644 100644 abc def M\0a\x001\t0\tb\0").is_none());
    }

    #[test]
    fn comparing_snapshots_is_read_only_and_uses_fixed_endpoints() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let run = |args: &[&str]| git(root, args).unwrap();
        run(&["init", "-q"]);
        run(&["config", "user.name", "Tester"]);
        run(&["config", "user.email", "tester@example.invalid"]);
        run(&["config", "core.autocrlf", "false"]);
        let write = |path: &str, text: &str| std::fs::write(root.join(path), text).unwrap();
        write("old.c", "before\n");
        write("renamed.c", "unchanged\n");
        write("uart[0].c", "base\n");
        write("uart0.c", "separate\n");
        run(&["add", "."]);
        run(&["commit", "-qm", "base"]);
        let a = run(&["rev-parse", "HEAD"]).trim().to_owned();
        run(&["mv", "renamed.c", "new name.c"]);
        run(&["rm", "old.c"]);
        write("new.c", "new\n");
        write("uart[0].c", "second\n");
        write("uart0.c", "unrelated\n");
        write("binary.dat", "\0\u{1}");
        run(&["add", "."]);
        run(&["commit", "-qm", "target"]);
        let b = run(&["rev-parse", "HEAD"]).trim().to_owned();
        write("uart[0].c", "staged\n");
        run(&["add", "uart*"]);
        write("uart[0].c", "working copy\n");
        let before = run(&["status", "--porcelain", "-b"]);
        let (resolved, changes) = compare_commits(root, &a, "HEAD").unwrap();
        assert_eq!(resolved, b);
        assert_eq!((changes.files.len(), changes.adds, changes.dels), (6, 3, 3));
        let file = |name: &str| changes.files.iter().find(|f| f.path == name).unwrap();
        assert_eq!(file("binary.dat").adds, None);
        assert_eq!(file("new name.c").old_path.as_deref(), Some("renamed.c"));
        let diff = |name: &str| comparison_diff(root, &a, &resolved, file(name)).unwrap();
        assert!(diff("new name.c").contains("rename from renamed.c"));
        assert!(diff("old.c").contains("-before"));
        assert!(diff("new.c").contains("+new"));
        assert_eq!(compare_commits(root, &b, &b).unwrap().1, ComparedFiles::default());
        assert_eq!(run(&["status", "--porcelain", "-b"]), before);
        assert_eq!(run(&["show", ":uart[0].c"]), "staged\n");
        assert_eq!(std::fs::read_to_string(root.join("uart[0].c")).unwrap(), "working copy\n");
        run(&["commit", "-qm", "move HEAD"]);
        let patch = diff("uart[0].c");
        assert!(patch.contains("+second") && !patch.contains("unrelated") && !patch.contains("staged"));
    }

    #[test]
    fn diff_numbers() {
        let markers = parse_diff("@@ -1 +1 @@\n--- old\n+++ new\n");
        assert!(markers[1].kind == DiffKind::Del && markers[2].kind == DiffKind::Add);
        let d = parse_diff("diff --git a/x b/x\n--- a/x\n+++ b/x\n@@ -10,3 +10,4 @@ fn\n ctx\n-old\n+new\n+more\n ctx2\n");
        let add: Vec<_> = d.iter().filter(|l| l.kind == DiffKind::Add).map(|l| l.new.unwrap()).collect();
        assert_eq!(add, vec![11, 12]);
        assert_eq!(d.iter().find(|l| l.kind == DiffKind::Del).unwrap().old, Some(11));
    }

    #[test]
    fn switch_protects_ignored_files_buffers_and_other_worktrees() {
        let repo = tempfile::tempdir().unwrap();
        let root = repo.path();
        let run = |args: &[&str]| git(root, args).unwrap();
        run(&["init", "-q"]);
        run(&["symbolic-ref", "HEAD", "refs/heads/main"]);
        run(&["config", "user.name", "Tester"]);
        run(&["config", "user.email", "tester@example.invalid"]);
        std::fs::write(root.join(".gitignore"), "board.local\n").unwrap();
        std::fs::write(root.join("main.c"), "base").unwrap();
        run(&["add", "."]);
        run(&["commit", "-qm", "base"]);
        run(&["checkout", "-qb", "topic"]);
        std::fs::write(root.join("main.c"), "topic").unwrap();
        std::fs::write(root.join("board.local"), "tracked").unwrap();
        run(&["add", "-f", "board.local"]);
        run(&["commit", "-qam", "topic"]);
        run(&["checkout", "-q", "main"]);
        let refs = branches(root).unwrap();
        let topic = refs.iter().find(|b| b.name == "topic").unwrap();
        let (args, _) = switch_args(topic, &refs);
        let args: Vec<_> = args.iter().map(String::as_str).collect();
        assert!(switch(root, &args, &[root.join("main.c")]).unwrap_err().contains("main.c"));
        assert_eq!(run(&["symbolic-ref", "--short", "HEAD"]).trim(), "main");
        std::fs::write(root.join("board.local"), "local settings").unwrap();
        assert!(switch(root, &args, &[]).is_err());
        assert_eq!(std::fs::read(root.join("board.local")).unwrap(), b"local settings");
        std::fs::remove_file(root.join("board.local")).unwrap();
        std::fs::write(root.join("main.c"), "on disk changes").unwrap();
        assert!(switch(root, &args, &[]).is_err());
        assert_eq!(std::fs::read(root.join("main.c")).unwrap(), b"on disk changes");
        std::fs::write(root.join("main.c"), "base").unwrap();
        let other = tempfile::tempdir().unwrap();
        run(&["worktree", "add", other.path().to_str().unwrap(), "topic"]);
        assert!(switch(root, &args, &[]).is_err());
        run(&["remote", "add", "origin", "."]);
        run(&["update-ref", "refs/remotes/origin/topic", "refs/heads/topic"]);
        run(&["branch", "--set-upstream-to=origin/topic", "topic"]);
        run(&["branch", "--track", "available", "origin/topic"]);
        let refs = branches(root).unwrap();
        let remote = refs.iter().find(|b| b.name == "origin/topic").unwrap();
        let (args, target) = switch_args(remote, &refs);
        assert_eq!(target, "available");
        std::fs::write(root.join(".gitignore"), "board.local\nlocal.log\n").unwrap();
        switch(root, &args.iter().map(String::as_str).collect::<Vec<_>>(), &[root.join(".gitignore")]).unwrap();
        assert_eq!(run(&["symbolic-ref", "--short", "HEAD"]).trim(), "available");
        assert_eq!(std::fs::read_to_string(root.join(".gitignore")).unwrap(), "board.local\nlocal.log\n");
    }

    #[cfg(unix)]
    #[test]
    fn checkout_without_switch_or_worktree_atom() {
        use std::os::unix::fs::PermissionsExt;
        let bin = tempfile::tempdir().unwrap();
        let shim = bin.path().join("git");
        std::fs::write(
            &shim,
            r#"#!/bin/sh
for arg in "$@"; do
  case "$arg" in
    switch|*'%(worktreepath)'*) echo "unsupported by old Git: $arg" >&2; exit 1 ;;
  esac
done
PATH="$QCCOM_TEST_REAL_PATH" exec git "$@"
"#,
        )
        .unwrap();
        std::fs::set_permissions(&shim, std::fs::Permissions::from_mode(0o755)).unwrap();
        let real_path = std::env::var_os("PATH").unwrap();
        let path = std::env::join_paths(std::iter::once(bin.path().to_owned()).chain(std::env::split_paths(&real_path))).unwrap();
        for test in ["real_repo", "switch_protects_ignored_files_buffers_and_other_worktrees"] {
            let output = Command::new(std::env::current_exe().unwrap())
                .args(["--exact", &format!("git::tests::{test}"), "--nocapture"])
                .env("PATH", &path)
                .env("QCCOM_TEST_REAL_PATH", &real_path)
                .output()
                .unwrap();
            assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
            assert!(String::from_utf8_lossy(&output.stdout).contains("1 passed"));
        }
    }

    #[test]
    fn real_repo() {
        // 在临时目录建一个小仓库，确认整套命令能跑通
        let dir = std::env::temp_dir().join(format!("qccom-git-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let run = |a: &[&str]| git(&dir, a).unwrap();
        if git(&dir, &["init", "-q"]).is_err() {
            return; // 没装 git 的环境跳过
        }
        run(&["symbolic-ref", "HEAD", "refs/heads/main"]);
        run(&["config", "user.email", "t@t"]);
        run(&["config", "user.name", "tester"]);
        std::fs::write(dir.join("a.c"), "int a;\n").unwrap();
        run(&["add", "."]);
        run(&["commit", "-q", "-m", "first"]);
        run(&["checkout", "-q", "-b", "dev"]);
        std::fs::write(dir.join("a.c"), "int a;\nint b;\n").unwrap();
        run(&["commit", "-q", "-am", "second"]);
        std::fs::write(dir.join("new.txt"), "x\n").unwrap();
        let bs = branches(&dir).unwrap();
        assert!(bs.iter().any(|b| b.name == "dev" && b.head));
        let l = log(&dir, None, 100, "").unwrap();
        assert_eq!(l.len(), 2);
        assert!(l[0].refs.iter().any(|r| r.contains("dev")));
        let info = commit_info(&dir, &l[0].hash).unwrap();
        assert_eq!(info.files[0].path, "a.c");
        assert_eq!(info.files[0].adds, Some(1));
        let st = status(&dir).unwrap();
        assert!(st.files.iter().any(|f| f.path == "new.txt" && f.x == '?'));

        assert_eq!(bs.iter().find(|b| b.head).unwrap().time, l[0].time);
        run(&["tag", "dev", "main"]);
        run(&["branch", "refs/tags/dev", "refs/heads/dev"]);
        run(&["branch", "feature/HEAD", "main"]);
        run(&["remote", "add", "origin", "."]);
        run(&["update-ref", "refs/remotes/origin/dev", "main"]);
        run(&["symbolic-ref", "refs/remotes/origin/HEAD", "refs/remotes/origin/dev"]);
        let checkout = |kind, name| {
            let branches = branches(&dir).unwrap();
            let b = branches.iter().find(|b| b.kind == kind && b.name == name).unwrap();
            let (args, target) = switch_args(b, &branches);
            switch(&dir, &args.iter().map(String::as_str).collect::<Vec<_>>(), &[]).unwrap();
            target
        };
        assert_eq!(checkout(RefKind::Tag, "dev"), "dev");
        assert!(git(&dir, &["symbolic-ref", "-q", "HEAD"]).is_err());
        assert_eq!(run(&["rev-parse", "HEAD"]), run(&["rev-parse", "refs/tags/dev"]));
        checkout(RefKind::Local, "dev");
        assert_eq!(run(&["symbolic-ref", "HEAD"]).trim(), "refs/heads/dev");
        checkout(RefKind::Local, "feature/HEAD");
        assert_eq!(run(&["symbolic-ref", "HEAD"]).trim(), "refs/heads/feature/HEAD");
        assert_eq!(checkout(RefKind::Remote, "origin/dev"), "origin-dev");
        assert_eq!(run(&["rev-parse", "--symbolic-full-name", "@{upstream}"]).trim(), "refs/remotes/origin/dev");
        checkout(RefKind::Local, "main");
        assert_eq!(checkout(RefKind::Remote, "origin/dev"), "origin-dev");
        assert_eq!(std::fs::read_to_string(dir.join("new.txt")).unwrap(), "x\n");
        // History checkout must land on the selected commit even if a tracker diverged.
        run(&["update-ref", "refs/remotes/origin/dev", "refs/heads/dev"]);
        let refs = branches(&dir).unwrap();
        let remote = refs.iter().find(|b| b.name == "origin/dev").unwrap();
        let (args, target) = switch_args_at_tip(remote, &refs);
        assert_eq!(target, "origin-dev-2");
        let args: Vec<_> = args.iter().map(String::as_str).collect();
        assert!(switch_at_tip(&dir, &args, &[], l[1].hash.as_str()).is_err());
        assert_eq!(run(&["symbolic-ref", "HEAD"]).trim(), "refs/heads/origin-dev");
        switch_at_tip(&dir, &args, &[], &remote.hash).unwrap();
        assert_eq!(run(&["rev-parse", "HEAD"]).trim(), remote.hash);
        let args = detach_args(&l[1].hash);
        let args: Vec<_> = args.iter().map(String::as_str).collect();
        let marker = dir.join(".git/MERGE_HEAD");
        std::fs::write(&marker, &l[1].hash).unwrap();
        assert!(switch(&dir, &args, &[]).is_err());
        assert!(marker.is_file());
        std::fs::remove_file(marker).unwrap();
        switch(&dir, &args, &[]).unwrap();
        assert!(git(&dir, &["symbolic-ref", "-q", "HEAD"]).is_err());
        assert_eq!(run(&["rev-parse", "HEAD"]).trim(), l[1].hash);
        let _ = std::fs::remove_dir_all(&dir);
    }
}

// ------------------------------------------------------------ 编辑器行标记 / 行内 blame

/// 文件在 HEAD 里的内容（没提交过、不在仓库里时返回 None）
pub fn head_text(file: &Path) -> Option<String> {
    let dir = file.parent()?;
    let name = file.file_name()?.to_string_lossy();
    let out = git(dir, &["show", &format!("HEAD:./{name}")]).ok()?;
    Some(out.replace("\r\n", "\n"))
}

/// 新旧文本按行比较，得到编辑器行号栏的改动标记：(起始行, 结束行（含）, 'A' 新增 / 'M' 修改 / 'D' 删除)
pub fn line_marks(old: &str, new: &str) -> Vec<(usize, usize, char)> {
    use std::hash::{Hash, Hasher};
    let h = |l: &str| {
        let mut s = std::collections::hash_map::DefaultHasher::new();
        l.hash(&mut s);
        s.finish()
    };
    let a: Vec<u64> = old.split('\n').map(h).collect();
    let b: Vec<u64> = new.split('\n').map(h).collect();
    let mut out = vec![];
    for (os, ol, ns, nl) in diff_hunks(&a, &b) {
        let _ = os;
        if ol == 0 {
            out.push((ns, ns + nl - 1, 'A'));
        } else if nl == 0 {
            out.push((ns.min(b.len().saturating_sub(1)), ns.min(b.len().saturating_sub(1)), 'D'));
        } else {
            out.push((ns, ns + nl - 1, 'M'));
        }
    }
    out
}

/// Myers 差分，返回 (旧起点, 旧行数, 新起点, 新行数) 的列表。改动太多时整段算一处
pub fn diff_hunks(a: &[u64], b: &[u64]) -> Vec<(usize, usize, usize, usize)> {
    // 先去掉相同的头尾，大部分情况剩下的很短
    let pre = a.iter().zip(b).take_while(|(x, y)| x == y).count();
    let suf = a[pre..].iter().rev().zip(b[pre..].iter().rev()).take_while(|(x, y)| x == y).count();
    let (a2, b2) = (&a[pre..a.len() - suf], &b[pre..b.len() - suf]);
    if a2.is_empty() && b2.is_empty() {
        return vec![];
    }
    let (n, m) = (a2.len() as isize, b2.len() as isize);
    let max = (n + m) as usize;
    let limit = max.min(3000);
    let off = max as isize + 1;
    let mut v = vec![0isize; 2 * max + 3];
    let mut trace: Vec<Vec<isize>> = vec![];
    let mut found = false;
    'outer: for d in 0..=limit as isize {
        trace.push(v.clone());
        let mut k = -d;
        while k <= d {
            let i = (k + off) as usize;
            let mut x = if k == -d || (k != d && v[i - 1] < v[i + 1]) { v[i + 1] } else { v[i - 1] + 1 };
            let mut y = x - k;
            while x < n && y < m && a2[x as usize] == b2[y as usize] {
                x += 1;
                y += 1;
            }
            v[i] = x;
            if x >= n && y >= m {
                found = true;
                break 'outer;
            }
            k += 2;
        }
    }
    if !found {
        return vec![(pre, a2.len(), pre, b2.len())];
    }
    // 回溯出逐行的操作
    let (mut x, mut y) = (n, m);
    let mut ops: Vec<(isize, isize, bool)> = vec![]; // (x, y, 是删除) 记下每个非对角步
    for d in (1..trace.len() as isize).rev() {
        let v = &trace[d as usize];
        let k = x - y;
        let i = (k + off) as usize;
        let prev_k = if k == -d || (k != d && v[i - 1] < v[i + 1]) { k + 1 } else { k - 1 };
        let px = v[(prev_k + off) as usize];
        let py = px - prev_k;
        while x > px && y > py && x > 0 && y > 0 {
            x -= 1;
            y -= 1;
        }
        if prev_k == k + 1 {
            ops.push((px, py, false)); // 插入 b[py]
        } else {
            ops.push((px, py, true)); // 删除 a[px]
        }
        x = px;
        y = py;
    }
    ops.reverse();
    // 相邻的操作合成块
    let mut hunks: Vec<(usize, usize, usize, usize)> = vec![];
    for (x, y, del) in ops {
        let (x, y) = (x as usize + pre, y as usize + pre);
        let (dl, il) = if del { (1, 0) } else { (0, 1) };
        if let Some(h) = hunks.last_mut() {
            if h.0 + h.1 == x && h.2 + h.3 == y {
                h.1 += dl;
                h.3 += il;
                continue;
            }
        }
        hunks.push((x, dl, y, il));
    }
    hunks
}

fn is_commit_id(id: &str) -> bool {
    matches!(id.len(), 40 | 64) && id.bytes().all(|b| b.is_ascii_hexdigit())
}

#[derive(Debug)]
pub struct BlameTarget {
    pub root: PathBuf,
    pub commit: Commit,
    /// Repository-relative path and 1-based line as of the originating commit.
    pub path: String,
    pub line: u32,
    /// The editor may have moved the line or renamed the file since then.
    pub current_path: PathBuf,
    pub current_line: usize,
}

/// Resolve against the exact editor snapshot without saving, staging or switching branches.
pub fn trace_blame(file: &Path, line: usize, contents: &[u8]) -> Result<BlameTarget, String> {
    let missing = t("无法定位此行的 Git 提交");
    let dir = file.parent().ok_or(missing)?;
    let name = file.file_name().and_then(|n| n.to_str()).ok_or(missing)?;
    let root = find_root(dir)?;
    let range = format!("{0},{0}", line + 1);
    let out = git_with_input(dir, &["blame", "--line-porcelain", "-L", &range, "--contents", "-", "--", name], Some(contents))?;
    let mut lines = out.lines();
    let mut header = lines.next().ok_or(missing)?.split_whitespace();
    let hash = header.next().filter(|h| is_commit_id(h)).ok_or(missing)?;
    if hash.bytes().all(|b| b == b'0') {
        return Err(t("此行尚未提交，暂无可追溯的提交").into());
    }
    let original = header.next().and_then(|n| n.parse::<u32>().ok()).filter(|&n| n > 0).ok_or(missing)?;
    let path = lines.find_map(|s| s.strip_prefix("filename ")).ok_or(missing)?;
    let path = if path.starts_with('"') {
        serde_json::from_str(path).map_err(|_| missing)?
    } else {
        path.to_string()
    };
    let commit = log(&root, Some(hash), 1, "")?.into_iter().next().filter(|c| c.hash == hash).ok_or(missing)?;
    Ok(BlameTarget {
        root,
        commit,
        path,
        line: original,
        current_path: file.to_owned(),
        current_line: line,
    })
}

#[derive(Clone)]
pub struct BlameLine {
    pub author: String,
    pub time: i64,
    pub summary: String,
    pub hash: String,
}

/// 整个文件的 blame（磁盘上的版本），按行
pub fn blame(file: &Path) -> Result<Vec<Option<std::sync::Arc<BlameLine>>>, String> {
    let dir = file.parent().ok_or("")?;
    let name = file.file_name().ok_or("")?.to_string_lossy().to_string();
    let out = git(dir, &["blame", "--porcelain", "--", &name])?;
    let mut info: std::collections::HashMap<String, std::sync::Arc<BlameLine>> = Default::default();
    let mut lines = vec![];
    let mut cur: Option<(String, BlameLine)> = None;
    for l in out.lines() {
        if let Some(rest) = l.strip_prefix('\t') {
            let _ = rest;
            if let Some((h, b)) = cur.take() {
                let e = info.entry(h.clone()).or_insert_with(|| std::sync::Arc::new(b)).clone();
                lines.push((!h.bytes().all(|b| b == b'0')).then_some(e));
            }
            continue;
        }
        let mut it = l.splitn(2, ' ');
        let (k, v) = (it.next().unwrap_or(""), it.next().unwrap_or(""));
        if is_commit_id(k) {
            let known = info.get(k).map(|b| (**b).clone());
            cur = Some((
                k.to_string(),
                known.unwrap_or(BlameLine {
                    author: String::new(),
                    time: 0,
                    summary: String::new(),
                    hash: k[..8].to_string(),
                }),
            ));
        } else if let Some((_, b)) = cur.as_mut() {
            match k {
                "author" => b.author = v.to_string(),
                "author-time" => b.time = v.parse().unwrap_or(0),
                "summary" => b.summary = v.to_string(),
                _ => {}
            }
        }
    }
    Ok(lines)
}

#[cfg(test)]
mod diff_tests {
    use super::*;

    #[test]
    fn marks() {
        assert!(line_marks("a\nb\nc", "a\nb\nc").is_empty());
        assert_eq!(line_marks("a\nb\nc", "a\nx\nb\nc"), vec![(1, 1, 'A')]);
        assert_eq!(line_marks("a\nb\nc", "a\nB\nc"), vec![(1, 1, 'M')]);
        assert_eq!(line_marks("a\nb\nc\nd", "a\nd"), vec![(1, 1, 'D')]);
        let old: String = (0..200).map(|i| format!("l{i}\n")).collect();
        let new = old.replace("l5\n", "L5\n").replace("l150\n", "l150\nnew\n");
        assert_eq!(line_marks(&old, &new), vec![(5, 5, 'M'), (151, 151, 'A')]);
    }
}
