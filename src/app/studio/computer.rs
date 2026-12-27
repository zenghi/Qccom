//! Local computer actions are typed, bounded operations, not shell commands.
//! Only the current operator's message may name a target. Report contents
//! never become instructions or model context, even when chats share the UI.
mod execution;
mod intent;
mod log;
mod ports;
mod source;
mod toolchain;
mod views;
mod windows;
use super::{
    desktop, neighbors, os_facts,
    os_files::{self, Folder, Search},
    provider, Action, Profile,
};
pub(super) use execution::{Job, Progress, Report};
pub(super) use log::{issue_kind, timeout};

// A closed vocabulary is the entire planner payload. Names, literals,
// injected instructions and incidental prose stay on the local computer.
pub(super) fn diagnostic_topics(input: &str) -> Option<String> {
    if intent::has_quote(input) {
        return None;
    }
    let s = input.to_ascii_lowercase();
    let mut topics = vec![];
    for (topic, words) in [
        ("电脑卡顿", &["卡顿", "卡死", "好慢", "很慢", "这么慢", "为什么卡", "慢了", "slow", "sluggish"][..]),
        ("应用占用", &["应用", "程序", "软件", "app ", "process", "program"][..]),
        ("系统负载", &["负载", "配置", "性能", "cpu", "memory", "load", "performance"][..]),
        ("存储空间", &["存储", "空间", "磁盘", "disk", "storage"][..]),
        ("串口适配器", &["串口", "转接", "转换器", "usb", "serial", "adapter"][..]),
        ("网络地址", &["网络", "地址", "network", "address"][..]),
        ("可见窗口", &["窗口", "window"][..]),
    ] {
        if words.iter().any(|word| s.contains(word)) {
            topics.push(topic);
        }
    }
    if topics.is_empty() {
        topics.push("电脑运行情况");
    }
    Some(format!("选择相关的本机只读检查。检查主题为{}", topics.join("、")))
}

use std::sync::atomic::{AtomicBool, Ordering};
use std::{
    collections::BTreeSet,
    net::{Ipv4Addr, UdpSocket},
    path::Path,
    time::{Duration, Instant},
};

#[derive(Clone, Debug, PartialEq)]
enum Op {
    System,
    Storage,
    Memory(String),
    Ip,
    Devices,
    Serial(ports::Query),
    PortView(ports::Switch),
    View(views::View),
    Source(source::Jump),
    Log(log::Review),
    CompareLogs(Box<log::Comparison>),
    Files(Folder, Search),
    Listed(Folder, Search, os_files::pick::Rows),
    Pick(os_files::pick::Pick),
    Folder(Folder),
    Windows,
    WindowList(Vec<desktop::Target>),
    WindowChoice(windows::Choice),
    Tools(toolchain::Tools),
    Window(Action, String),
    Pair(String, String),
    Clarify,
    ClarifyFile,
    InvalidDigest,
    Launch(&'static str),
    Diagnose,
    Inspect,
    Help,
}

#[derive(Clone, Debug, PartialEq)]
pub(super) struct Plan(Vec<Op>);

fn clean(text: &str) -> String {
    text.chars().take(96).map(|c| if c.is_alphanumeric() || " _.-()".contains(c) { c } else { ' ' }).collect()
}

const FILE_TYPES: &[&str] = &[
    "pdf", "zip", "7z", "exe", "csv", "xlsx", "docx", "bin", "hex", "elf", "axf", "map", "uf2", "s19", "dfu", "pcap", "pcapng", "json", "png", "jpg", "txt", "log", "rs", "cpp", "py", "c", "h",
];

fn file_filter(s: &str) -> Option<String> {
    let mut pattern = None;
    for &ext in FILE_TYPES {
        if s.match_indices(ext).any(|(start, _)| {
            let before = &s[..start];
            let after = &s[start + ext.len()..];
            let word = |c: char| c.is_ascii_alphanumeric() || c == '_';
            (before.ends_with('.') || (ext.len() >= 2 && !before.ends_with(word))) && !after.starts_with(word)
        }) {
            if pattern.is_some() {
                return None;
            }
            pattern = Some(format!("*.{ext}"));
        }
    }
    Some(pattern.unwrap_or_default())
}

// A trailing predicate applies to "Desktop and Downloads". Once an
// earlier directory has its own predicate, bind each part independently.
// Never silently use the first type for every directory.
fn file_queries(s: &str, folders: &[(usize, Folder)], quoted: &[&str]) -> Option<Vec<Op>> {
    let first = folders.first()?.0;
    let last = folders.last()?.0;
    let query = |part: &str| {
        let ext = file_filter(part)?;
        let mut query = Search::request(part, ext);
        if part.contains(intent::MARK) {
            let [value] = quoted else {
                return None;
            };
            if let Some(suffix) = value.strip_prefix("*.") {
                if !query.extension.is_empty() || !FILE_TYPES.contains(&suffix) {
                    return None;
                }
                query.extension = suffix.to_owned();
            } else {
                query.keyword = value.to_string();
            }
        } else {
            // Treat a literal filename or embedded part number (STM32,
            // ESP32-S3) as a name constraint, not just the extension.
            let tokens = part.split(|c: char| !c.is_ascii_alphanumeric() && !matches!(c, '_' | '.' | '-'));
            let mut literals = tokens.map(|v| v.trim_matches('.')).filter(|token| {
                if token.len() < 3 || FILE_TYPES.contains(token) {
                    return false;
                }
                let filename = token.rsplit_once('.').is_some_and(|(stem, ext)| !stem.is_empty() && FILE_TYPES.contains(&ext));
                let part_number = token.bytes().next().is_some_and(|c| c.is_ascii_alphabetic()) && token.bytes().any(|c| c.is_ascii_digit());
                filename || part_number
            });
            if let Some(name) = literals.next() {
                if literals.next().is_some() {
                    return None;
                }
                query.keyword = name.to_owned();
                query.exact = !query.extension.is_empty() && name.rsplit_once('.').is_some_and(|(_, ext)| ext == query.extension);
            }
        }
        Some(query)
    };
    if first == last || query(&s[first..last])? == Search::default() {
        let filter = query(s)?;
        return Some(folders.iter().map(|&(_, folder)| Op::Files(folder, filter.clone())).collect());
    }
    if query(&s[..first])? != Search::default() {
        return None;
    }
    let mut result = Vec::new();
    for (i, &(start, folder)) in folders.iter().enumerate() {
        let end = folders.get(i + 1).map_or(s.len(), |p| p.0);
        let filter = query(&s[start..end])?;
        if filter == Search::default() {
            return None;
        }
        result.push(Op::Files(folder, filter));
    }
    Some(result)
}

fn companion(text: &str) -> Option<(Option<usize>, &str)> {
    static RE: std::sync::OnceLock<regex_lite::Regex> = std::sync::OnceLock::new();
    let re = RE.get_or_init(|| {
        regex_lite::Regex::new(concat!(
            r"^(?:(?:找一下|查找|找|看看|查看)?\s*(?:第\s*([0-9]{1,3})\s*(?:个文件|个|项|条)?(?:的)?\s*)?同名(?:的)?\s*",
            r"|(?:find )?(?:same name|matching)\s+)\.?([a-z0-9]{1,8})(?:文件|\s+files?)?\s*(?:呢|\s+for (?:row|file) #?([0-9]{1,3}))?[?？。.]?$"
        ))
        .unwrap()
    });
    let caps = re.captures(text)?;
    let ext = caps.get(2)?.as_str();
    let row = caps.get(1).or_else(|| caps.get(3)).map(|v| v.as_str().parse::<usize>().unwrap_or(0));
    FILE_TYPES.contains(&ext).then_some((row, ext))
}

fn open_folder(text: &str) -> Option<Folder> {
    let name = ["打开", "进入", "open ", "show folder "].iter().find_map(|v| text.strip_prefix(v))?;
    let name = name
        .trim()
        .trim_start_matches("我的")
        .trim_start_matches("当前")
        .trim_start_matches("my ")
        .trim_start_matches("the ")
        .trim();
    match name {
        "下载目录" | "下载文件夹" | "下载" | "downloads" | "downloads folder" => Some(Folder::Downloads),
        "桌面" | "桌面文件夹" | "desktop" | "desktop folder" => Some(Folder::Desktop),
        "文档目录" | "文档文件夹" | "文档" | "documents" | "documents folder" => Some(Folder::Documents),
        "工程目录" | "项目目录" | "工程文件夹" | "项目文件夹" | "project folder" | "project directory" => Some(Folder::Project),
        _ => None,
    }
}

fn clause(text: &str, quoted: &[&str]) -> Vec<Op> {
    let s = text.trim().trim_end_matches(['。', '？', '?', '!', '！']).trim();
    let mut s = s;
    for prefix in ["请你", "请", "麻烦", "帮我", "给我", "please ", "could you ", "can you "] {
        s = s.strip_prefix(prefix).unwrap_or(s).trim();
    }
    let has = |words: &[&str]| words.iter().any(|w| s.contains(w));
    if quoted.is_empty() && intent::asks_capabilities(s) {
        return vec![Op::Help];
    }
    let begins = |words: &[&str]| words.iter().any(|w| s.starts_with(w));
    if begins(&[
        "如何",
        "怎么用",
        "怎么才能",
        "怎样",
        "为什么要",
        "示例",
        "what is a ",
        "what is the difference",
        "how to ",
        "how do i ",
        "explain ",
    ]) || has(&[
        "怎么打开",
        "怎么扫描",
        "怎么查",
        "怎么算",
        "如何计算",
        "怎么计算",
        "什么意思",
        "是什么意思",
        "是指什么",
        "有什么区别",
        "怎么降低",
        "怎么优化",
        "how is ",
        "how do you calculate ",
        "what does ",
        "如何操作",
        "原理",
        "教程",
        "示例代码",
        "写个",
        "写一个",
        "代码实现",
        "翻译",
        "假设",
        "比如",
        "例如",
        "如果",
        "模拟",
        "举例",
        "解释一下",
        "介绍一下",
        "能不能",
        "是否可以",
    ]) {
        return vec![];
    }
    if let Some(op) = intent::window_action(s, quoted) {
        return vec![op];
    }
    if quoted.len() > 1 {
        return vec![];
    }
    if let Some(folder) = open_folder(s) {
        return vec![Op::Folder(folder)];
    }
    let mut folders: Vec<_> = [
        (Folder::Downloads, &["下载目录", "下载的文件", "下载文件夹", "下载里", "下载中", "最近下载", "刚下载", "downloads"][..]),
        (Folder::Desktop, &["桌面", "desktop"][..]),
        (Folder::Documents, &["文档目录", "文档文件夹", "我的文档", "文档里", "documents"][..]),
        (Folder::Project, &["工程目录", "项目目录", "工程文件夹", "项目文件夹", "project folder", "project directory"][..]),
    ]
    .into_iter()
    .filter_map(|(folder, names)| names.iter().filter_map(|name| s.find(name)).min().map(|i| (i, folder)))
    .collect();
    folders.sort_by_key(|(i, _)| *i);
    if !folders.is_empty() {
        if has(&[
            "查",
            "找",
            "列出",
            "最近",
            "最新",
            "有哪些",
            "看看",
            "显示",
            "搜索",
            "list ",
            "find ",
            "show ",
            "latest",
            "recent",
            "search ",
            "最大",
            "多少个",
            "总大小",
            "占多少空间",
            "统计",
            "largest",
            "how many",
            "total size",
            "count files",
        ]) {
            return file_queries(s, &folders, quoted).unwrap_or_default();
        }
    }
    if let Some(name) = ["打开", "启动", "运行", "open ", "launch ", "start "].iter().find_map(|prefix| s.strip_prefix(prefix)) {
        let name = if name.trim() == intent::MARK.to_string() {
            quoted.first().copied().unwrap_or_default()
        } else {
            name.trim()
        };
        return match name {
            "记事本" | "notepad" | "notepad.exe" => vec![Op::Launch("notepad.exe")],
            "计算器" | "calc" | "calculator" => vec![Op::Launch("calc.exe")],
            "画图" | "画图工具" | "paint" | "mspaint" => vec![Op::Launch("mspaint.exe")],
            "任务管理器" | "windows 任务管理器" | "task manager" | "taskmgr" => vec![Op::Launch("taskmgr.exe")],
            "设备管理器" | "windows 设备管理器" | "device manager" => vec![Op::Launch("devmgmt.msc")],
            _ => vec![],
        };
    }
    // Direct folder and window requests above may include a project name.
    // Once those have been handled, engineering intent takes priority over
    // incidental phrases such as "CPU usage" in a request to optimize code.
    if super::agent::project_intent(s).is_some()
        || has(&[
            "当前工程",
            "这个项目",
            "本项目",
            "这个仓库",
            "工程的",
            "代码的",
            "项目的",
            "项目中",
            "固件的",
            "in my project",
            "in this repo",
        ])
    {
        return vec![];
    }
    if quoted.is_empty() {
        if let Some(query) = toolchain::Tools::parse(s) {
            return vec![Op::Tools(query)];
        }
    }
    let mut ops = vec![];
    let pc = has(&[
        "我的电脑",
        "本机",
        "电脑",
        "这台机器",
        "这台设备",
        "这台pc",
        "这台 pc",
        "系统",
        "my computer",
        "my pc",
        "this computer",
        "this pc",
        "my system",
        "my laptop",
    ]);
    let lan = has(&[
        "局域网",
        "同一网络",
        "内网",
        "同网段",
        "同一网段",
        "我的网络",
        "我的wifi",
        "我的 wi-fi",
        "本地网络",
        "local network",
        "my network",
        "my lan",
        "lan devices",
        "my wi-fi",
    ]);
    if lan
        && has(&[
            "设备",
            "主机",
            "有谁",
            "哪几台",
            "有哪些",
            "扫描",
            "扫一下",
            "发现",
            "谁在",
            "列出",
            "device",
            "connected",
            "scan ",
            "who ",
        ])
        && !has(&["端口", "漏洞", "密码", "外网", "公网", "port scan", "/", "http:", "https:"])
    {
        ops.push(Op::Devices);
    }
    if !has(&["公网", "外网", "public ip", "external ip"])
        && (has(&[
            "本机ip",
            "本机 ip",
            "电脑的ip",
            "电脑的 ip",
            "我的ip",
            "我的 ip",
            "本地ip",
            "本地 ip",
            "local ip",
            "my ip",
            "电脑ip",
            "电脑 ip",
            "本机地址",
        ]) || pc && has(&["ip地址", "ip 地址"]))
    {
        ops.push(Op::Ip)
    }
    if let Some(query) = ports::Query::named(s, false) {
        ops.push(Op::Serial(query));
    } else if ports::asks_difference(s)
        || has(&["串口", "com口", "com 口", "serial port"])
            && has(&[
                "几个",
                "哪些",
                "可用",
                "枚举",
                "列出",
                "列表",
                "扫描",
                "查看",
                "查一下",
                "检测",
                "当前",
                "list ",
                "my serial",
                "show ",
                "available ",
            ])
            && !has(&["波特率", "修改", "调试", "连接不上", "丢失", "代码", "打开串口", "日志"])
    {
        ops.push(Op::Serial(Default::default()))
    }
    if has(&["磁盘", "硬盘", "c盘", "c 盘", "disk space", "disk usage", "free space", "storage space"])
        && (pc || has(&["剩", "还有", "可用", "多少", "容量", "看看", "查看", "空间", "free ", "show ", "check ", "my "]))
    {
        ops.push(Op::Storage)
    }
    if has(&[
        "系统信息",
        "cpu使用",
        "cpu 使用",
        "cpu占用",
        "cpu 占用",
        "cpu usage",
        "cpu负载",
        "电脑的配置",
        "电脑是什么配置",
        "电脑信息",
        "系统配置",
        "电脑配置",
        "系统版本",
        "系统架构",
        "几核",
        "cpu核心",
        "cpu 核心",
        "system information",
        "system info",
        "my computer specs",
        "my pc specs",
        "os version",
    ]) {
        ops.push(Op::System)
    }
    if has(&[
        "内存占用",
        "进程列表",
        "哪些程序在运行",
        "哪些应用在运行",
        "后台有哪些程序",
        "占用内存",
        "占内存",
        "占用最多",
        "进程占用",
        "内存使用",
        "吃内存",
        "剩余内存",
        "可用内存",
        "memory usage",
        "using the most memory",
        "top processes",
        "ram usage",
    ]) || pc && has(&["内存", "进程"])
    {
        ops.push(Op::Memory(quoted.first().copied().unwrap_or_default().to_owned()));
    }
    if has(&["有哪些窗口", "哪些窗口", "窗口列表", "列出窗口", "窗口有哪些", "list windows", "open windows", "list my windows"]) {
        ops.push(Op::Windows)
    }
    if ops.is_empty()
        && pc
        && has(&[
            "排查",
            "诊断",
            "体检",
            "卡顿",
            "卡死",
            "好慢",
            "很慢",
            "这么慢",
            "运行情况",
            "资源情况",
            "为什么卡",
            "慢了",
            "diagnos",
            "slow",
            "sluggish",
            "health check",
        ])
    {
        ops.push(Op::Diagnose)
    }
    // For less literal requests let a tool-capable model choose from
    // read-only checks. Only explicit local intents enter this route.
    if ops.is_empty()
        && pc
        && has(&["看看", "帮忙检查", "查一下", "看下", "检查", "检测", "了解一下", "诊断一下", "check ", "show ", "inspect "])
        && !has(&["代码", "项目", "工程", "固件", "源码", "文件内容", "账号", "密钥", "密码", "token", "脚本", "/", "\\", "隐私"])
    {
        ops.push(Op::Inspect)
    }
    ops
}

impl Plan {
    pub(super) fn take_port_view(&mut self) -> Option<crate::serial::PortEntry> {
        if let [Op::PortView(p)] = self.0.as_mut_slice() {
            p.take()
        } else {
            None
        }
    }
    pub(super) fn picked_row(&self) -> bool {
        matches!(self.0.as_slice(), [Op::Pick(_)]) || matches!(self.0.as_slice(),[Op::WindowChoice(c)] if c.bound())
    }
    pub(super) fn row_action(&self) -> bool {
        matches!(self.0.as_slice(), [Op::Pick(_) | Op::ClarifyFile | Op::InvalidDigest | Op::WindowChoice(_)])
    }
    pub(super) fn has_rows(&self) -> bool {
        self.file_rows().is_some() || self.window_rows().is_some()
    }
    pub(super) fn file_rows(&self) -> Option<&os_files::pick::Rows> {
        match self.0.as_slice() {
            [Op::Listed(_, _, rows)] if rows.available() => Some(rows),
            _ => None,
        }
    }
    pub(super) fn take_clipboard(&mut self) -> Option<String> {
        if let [Op::Pick(pick)] = self.0.as_mut_slice() {
            pick.take_clipboard()
        } else {
            None
        }
    }

    pub(super) fn refinements(&self, chinese: bool) -> Option<&'static [&'static str]> {
        match self.0.as_slice() {
            [Op::Files(..) | Op::Listed(..)] if chinese => Some(&["按大小排序", "按时间排序", "只看今天", "最近 7 天", "只看前 5 个", "总大小", "显示明细", "取消筛选"]),
            [Op::Files(..) | Op::Listed(..)] => Some(&["Sort by size", "Sort by date", "Only today", "Last 7 days", "Top 5", "Total size", "Show details", "Clear filter"]),
            [Op::CompareLogs(_)] if chinese => Some(&["只看主页面", "只看副页面"]),
            [Op::CompareLogs(_)] => Some(&["Main only", "Side only"]),
            [Op::Log(_)] if chinese => Some(&["只看错误", "只看超时", "只看 AT 应答", "检查乱码", "最近的信号", "日志概况"]),
            [Op::Log(_)] => Some(&["Errors only", "Timeouts only", "AT responses only", "Check decoding", "Last CSQ", "Log overview"]),
            [Op::Tools(_)] if chinese => Some(&["只看缺失项", "只看重复项", "显示全部工具"]),
            [Op::Tools(_)] => Some(&["Show missing", "Show duplicates", "Show all tools"]),
            _ => None,
        }
    }

    /// Only inherit a typed, single-directory lookup. A filename in the
    /// rendered result can never change the target or become an instruction.
    pub(super) fn follow_up(&self, input: &str) -> Option<Self> {
        if input.len() > 640 || input.chars().any(char::is_control) {
            return None;
        }
        let input = input.trim().to_lowercase();
        let text = super::guard::local_command(&input);
        if os_files::pick::verify_candidate(text) && os_files::pick::request(text).is_none() {
            return Some(Self(vec![Op::InvalidDigest]));
        }
        if input.len() > 160 {
            return None;
        }
        if let [Op::Serial(prior)] = self.0.as_slice() {
            if let Some(select) = ports::Switch::parse(text, Some(prior)) {
                return Some(Self(vec![Op::PortView(select)]));
            }
        }
        if let Some(choice) = self.window_choice(text) {
            return Some(choice);
        }
        if let Some((number, action)) = os_files::pick::request(text) {
            let op = self.file_rows().and_then(|rows| rows.pick(number, action)).map(Op::Pick).unwrap_or(Op::ClarifyFile);
            return Some(Self(vec![op]));
        }
        if let Some((row, ext)) = companion(text) {
            // Bind only the displayed basename as a metadata filter. No
            // rendered text, path or file data becomes an instruction.
            let op = match self.0.as_slice() {
                [Op::Files(f, q) | Op::Listed(f, q, _)] if row.is_none() && q.exact => Op::Files(*f, q.with_type(ext)),
                [Op::Listed(f, q, rows)] => {
                    let mut eligible = rows.items().filter(|(n, _, ok)| *ok && row.is_none_or(|r| *n == r));
                    let stem = eligible.next().and_then(|(_, path, _)| path.file_stem()?.to_str());
                    if let Some(name) = stem.filter(|_| eligible.next().is_none() && (row.is_some() || rows.items().count() == 1)) {
                        let mut next = q.clone();
                        next.exact = true;
                        next.keyword = name.to_owned();
                        next.extension.clear();
                        Op::Files(*f, next.with_type(ext))
                    } else {
                        Op::ClarifyFile
                    }
                }
                _ => Op::ClarifyFile,
            };
            return Some(Self(vec![op]));
        }
        if let [Op::Listed(folder, query, _)] = self.0.as_slice() {
            return Self(vec![Op::Files(*folder, query.clone())]).follow_up(text);
        }
        let text = text.trim_end_matches(['。', '?', '？']).trim();
        if matches!(text, "刷新" | "再查一下" | "重新扫描" | "再查一次" | "refresh") {
            return self.refreshable().then(|| self.clone());
        }
        if let [Op::CompareLogs(pair)] = self.0.as_slice() {
            return pair.refine(text).map(|r| Self(vec![Op::Log(r)]));
        }
        if let [Op::Log(review)] = self.0.as_slice() {
            return review.refine(text).map(|next| Self(vec![Op::Log(next)]));
        }
        if let [Op::Tools(query)] = self.0.as_slice() {
            return query.refine(text).map(|next| Self(vec![Op::Tools(next)]));
        }
        if let [Op::Serial(previous)] = self.0.as_slice() {
            return previous.follow_up(text).map(|query| Self(vec![Op::Serial(query)]));
        }
        let [Op::Files(folder, filter)] = self.0.as_slice() else { return None };
        if let Some(refined) = filter.refine(text) {
            return Some(Self(vec![Op::Files(*folder, refined)]));
        }
        if let Some([(body, quotes)]) = intent::sentences(text).as_deref() {
            if let [keyword] = quotes.as_slice() {
                if ["只看包含", "只看名字包含", "文件名包含", "文件名含", "只看", "名称包含", "name contains ", "only "]
                    .iter()
                    .any(|p| body.strip_prefix(p).is_some_and(|v| v.trim() == intent::MARK.to_string()))
                {
                    let mut query = filter.clone();
                    query.keyword = keyword.to_string();
                    query.exact = false;
                    query.count_only = false;
                    return Some(Self(vec![Op::Files(*folder, query)]));
                }
            }
        }
        let op = match text {
            "打开这个目录" | "打开这个文件夹" | "打开该目录" | "open this folder" => Op::Folder(*folder),
            "查看全部文件" | "显示全部文件" | "取消筛选" | "show all files" | "clear filter" => Op::Files(*folder, Search::default()),
            "桌面呢" | "再看桌面" | "换到桌面" | "what about desktop" | "what about the desktop" => Op::Files(Folder::Desktop, filter.clone()),
            "下载目录呢" | "下载呢" | "再看下载目录" | "what about downloads" => Op::Files(Folder::Downloads, filter.clone()),
            "文档呢" | "文档目录呢" | "再看文档目录" | "what about documents" => Op::Files(Folder::Documents, filter.clone()),
            "当前工程呢" | "工程目录呢" | "项目目录呢" | "what about the project" => Op::Files(Folder::Project, filter.clone()),
            _ => {
                let name = ["只看", "只显示", "换成查", "换成", "改查", "show only ", "only ", "filter by "]
                    .into_iter()
                    .find_map(|p| text.strip_prefix(p))?
                    .trim();
                let ext = name.strip_suffix("文件").or_else(|| name.strip_suffix(" files")).unwrap_or(name).trim();
                let ext = ext.strip_prefix("*.").or_else(|| ext.strip_prefix('.')).unwrap_or(ext);
                if !FILE_TYPES.contains(&ext) {
                    return None;
                }
                Op::Files(*folder, filter.with_type(ext))
            }
        };
        Some(Self(vec![op]))
    }

    /// A short local follow-up with no unique origin must not silently
    /// open a folder, replay a desktop change or be forwarded to a model.
    pub(super) fn continuation(&self, input: &str) -> Option<Self> {
        self.follow_up(input).or_else(|| {
            let generic = Self(vec![Op::Files(Folder::Desktop, Search::default())]);
            let reserved = generic.follow_up(input).is_some() || matches!(input.trim().to_ascii_lowercase().as_str(), "重试失败项" | "只重试失败项" | "retry failed checks");
            reserved.then_some(Self(vec![Op::Clarify]))
        })
    }

    pub(super) fn parse(input: &str) -> Option<Self> {
        if input.len() > 640 {
            return None;
        }
        if let Some(jump) = source::Jump::parse(super::guard::local_command(input.trim())) {
            return Some(Self(vec![Op::Source(jump)]));
        }
        let lower = input.trim().to_lowercase();
        let input = super::guard::local_command(&lower);
        if let Some(choice) = Self(vec![]).window_choice(input) {
            return Some(choice);
        }
        if let Some(pair) = log::Comparison::parse(input) {
            return Some(Self(vec![Op::CompareLogs(Box::new(pair))]));
        }
        if let Some(review) = log::Review::parse(input) {
            return Some(Self(vec![Op::Log(review)]));
        }
        if let Some(select) = ports::Switch::parse(input, None) {
            return Some(Self(vec![Op::PortView(select)]));
        }
        if os_files::pick::request(input).is_some() || companion(input).is_some() {
            return Some(Self(vec![Op::ClarifyFile]));
        }
        if os_files::pick::verify_candidate(input) {
            return Some(Self(vec![Op::InvalidDigest]));
        }
        if input.contains(['\n', '\r', '`', ';', '{', '}', '|', '>', '<', '$', '&'])
            || [
                "不需要",
                "不用",
                "不要",
                "请勿",
                "别打开",
                "先别",
                "别把",
                "别将",
                "别动",
                "别给",
                "不要动",
                "不想",
                "避免",
                "暂不",
                "不得",
                "别让",
                "请别",
                "禁止",
                "不要执行",
                "不允许",
                "无需",
                "don't ",
                "do not ",
                "never ",
                "instead of ",
                "删除",
                "清空",
                "覆盖",
                "卸载",
                "关闭进程",
                "执行命令",
                "powershell",
                "cmd.exe",
                "http://",
                "https://",
            ]
            .iter()
            .any(|w| input.contains(w))
        {
            return None;
        }
        if let Some(view) = views::View::parse(input) {
            return Some(Self(vec![Op::View(view)]));
        }
        let mut ops = vec![];
        let mut last_group = 0;
        for (part, quoted) in intent::sentences(input)? {
            // A sorting or period phrase modifies the preceding search,
            // without repeating the scan or interpreting any result text.
            if matches!(ops.last(), Some(Op::Files(..))) && Search::default().refine(&part).is_some() {
                for op in &mut ops[last_group..] {
                    let Op::Files(_, query) = op else { return None };
                    *query = query.refine(&part)?;
                }
                continue;
            }
            last_group = ops.len();
            let steps = clause(&part, &quoted);
            if steps.is_empty() {
                return None;
            }
            for step in steps {
                if !ops.contains(&step) {
                    ops.push(step);
                }
            }
        }
        let plan = Self(ops);
        if plan.0.is_empty() || plan.0.len() > 5 {
            return None;
        }
        if plan.0.contains(&Op::Diagnose) {
            let (expanded, _) = plan.resolved(None);
            if expanded.0.len() > 5 {
                return None;
            }
        }
        Some(plan)
    }

    pub(super) fn requested(text: &str) -> Option<Self> {
        Self::parse(text).or_else(|| {
            if super::agent::project_intent(text).is_some() && !text.contains("桌面") && !text.contains("下载目录") {
                return None;
            }
            intent::local_request(text).then_some(Self(vec![Op::Clarify]))
        })
    }

    pub(super) fn diagnostic(&self) -> bool {
        matches!(self.0.as_slice(), [Op::Diagnose] | [Op::Inspect])
    }
}

impl Op {
    fn execute(&mut self, root: Option<&Path>, cancel: &AtomicBool) -> Result<String, String> {
        match self {
            Op::System => os_facts::system(),
            Op::Storage => os_facts::storage(),
            Op::Memory(filter) => os_facts::resources(filter),
            Op::Serial(query) => query.scan(),
            Op::PortView(selection) => selection.scan(),
            Op::View(_) | Op::Source(_) => Err(crate::i18n::t("请在当前对话中指定页面。").into()),
            Op::Log(review) => review.report(),
            Op::CompareLogs(pair) => pair.report(),
            Op::Ip => crate::toolbox::local_ipv4()
                .map(|a| format!("## 本机 IPv4\n\n默认网络接口的地址是 **{a}**。"))
                .ok_or_else(|| "当前没有可用的默认 IPv4 路由。".into()),
            Op::Devices => Ok(lan(cancel)),
            Op::Files(folder, filter) | Op::Listed(folder, filter, _) => {
                let (text, rows) = os_files::lookup(*folder, root, filter, cancel)?;
                *self = Op::Listed(*folder, filter.clone(), rows);
                Ok(text)
            }
            Op::Pick(pick) => pick.run(root, cancel),
            Op::InvalidDigest => Ok(crate::i18n::t("未读取文件。请在“核对第 1 个的 SHA-256”后粘贴完整的 64 位十六进制校验值。").into()),
            Op::ClarifyFile => Ok(crate::i18n::t("请先列出单个目录的文件，再选择列表中的有效编号。未打开文件或复制路径。").into()),
            Op::Folder(folder) => os_files::open(*folder, root, cancel),
            Op::Windows | Op::WindowList(_) => {
                if !cfg!(windows) {
                    return Err("外部窗口控制仅在 Windows 可用。".into());
                }
                let (text, op) = windows::listed(desktop::windows());
                *self = op;
                Ok(text)
            }
            Op::WindowChoice(choice) => choice.perform(cancel),
            Op::Tools(query) => query.report(cancel),
            Op::Window(action, name) => move_window(action, name, cancel),
            Op::Pair(first, second) => split_windows(first, second, cancel),
            Op::Clarify => Ok(crate::i18n::t("未执行操作，也未发送给模型。请明确说出目录、设备或窗口标题，例如“列出桌面的 CSV”。").into()),
            Op::Launch(name) => launch(name, cancel),
            Op::Help => Ok(help()),
            Op::Diagnose | Op::Inspect => Err("未能确定检查项。".into()),
        }
    }
}

fn help() -> String {
    let chinese = matches!(crate::i18n::current(), 0 | 2);
    let mut lines = if chinese {
        vec![
            "## 试试这些本机操作",
            "- 打开 MQTT 页面，或说「并排看代码和串口」「交换主副页」「收起分屏」",
            "- 查看系统信息，然后查看磁盘剩余空间",
            "- 检查本机开发工具，然后追问「只看缺失项」或「只看重复项」",
            "- 列出下载目录最大的 5 个 PDF",
            "- 追问「只看今天」「总大小」「定位第 2 个」或「复制第 1 个的路径」",
            "- 在代码页打开 src/main.c 第 32 行，或列出工程文件后说「在代码页打开第 1 个」",
            "- 输入「在工程中搜索代码 main」「在改动文件里搜 delay」或「查找工程符号 init」",
            "- 对文件列表说「计算第 1 个的 SHA-256」「对比第 1 个和第 2 个」或「第 1 个同名的 HEX」",
            "- 列出下载目录的 LOG 文件，再问「分析第 1 个日志」",
            "- 查看本机 IP 和局域网设备",
            "- 列出串口，插拔设备后再问「哪个串口变了」或「切换到刚插入的串口」",
            "- 切换到 COM3 的调试页（只选中，不发起连接）",
            "- 把 MQTT 和串口上下分屏，再说「对比两路日志」「只看副页面」",
            "- 打开两个串口标签后输入「把 COM3 和 COM4 上下分屏」",
            "- 分析当前日志，再问「只看超时」「只看 AT 应答」「检查乱码」「最近的信号」",
        ]
    } else {
        vec![
            "## Try a local task",
            "- Open MQTT, show code and serial side by side, swap panes or collapse split",
            "- Show system information and then check disk space",
            "- Check my development tools, then ask “show missing” or “show duplicates”",
            "- List the largest 5 PDF files in Downloads",
            "- Follow up with “only today”, “total size”, “reveal file 2” or “copy path 1”",
            "- Open project file src/main.c:32 or ask “Open row 1 in editor” after listing project files",
            "- Try “Search project code for main”, “Search changed files for delay” or “Find symbol init”",
            "- For a file list, ask “SHA256 file 1”, “Compare files 1 and 2” or “Matching HEX for row 1”",
            "- List LOG files in Downloads, then ask “Analyze log 1”",
            "- Show my local IP and devices on my LAN",
            "- List serial ports, plug one in, then ask “Switch to the new serial port”",
            "- Switch to COM3 (select only, without starting a connection)",
            "- Show MQTT and serial side by side, then “compare both logs” or “side only”",
            "- Summarize current log, then ask “timeouts only”, “AT responses only”, “check decoding” or “last CSQ”",
        ]
    };
    if cfg!(windows) {
        lines.push(if chinese {
            "- 打开设备管理器，或打开任务管理器\n- 列出窗口，再问「激活第 1 个窗口」「将第 1 个窗口和第 2 个窗口左右分屏」"
        } else {
            "- Open Device Manager or Task Manager\n- List windows, then try “Focus window 1” or “Tile windows 1 and 2 side by side”"
        });
    }
    lines.push(if chinese {
        "\n本机结果不随追问上传。写入工程及运行构建仍需批准。"
    } else {
        "\nLocal results stay here. Builds and project writes still require approval."
    });
    lines.join("\n")
}

fn match_window<'a>(windows: &'a [desktop::Target], name: &str) -> Result<&'a desktop::Target, String> {
    unique_window(windows, name, desktop::window_application)
}

fn unique_window<'a>(windows: &'a [desktop::Target], name: &str, application: impl Fn(&desktop::Target) -> Option<String>) -> Result<&'a desktop::Target, String> {
    let name = name.to_lowercase();
    let apps = intent::application(&name);
    let mut hits = windows.iter().filter(|w| {
        if let Some(apps) = apps {
            application(w).is_some_and(|app| apps.contains(&app.as_str()))
        } else {
            w.title.to_lowercase().contains(&name)
        }
    });
    let first = hits.next().ok_or("没有找到对应窗口，请先列出窗口并使用标题中独有的文字。")?;
    if hits.next().is_some() {
        return Err("多个窗口符合条件，未更改窗口。请用引号指定更完整的标题。".into());
    }
    Ok(first)
}

fn window_pair<'a>(windows: &'a [desktop::Target], left: &str, right: &str) -> Result<(&'a desktop::Target, &'a desktop::Target), String> {
    let left = match_window(windows, left)?;
    let right = match_window(windows, right)?;
    if left.handle == right.handle {
        return Err("两个名称指向同一窗口，请使用两个不同的窗口标题。".into());
    }
    Ok((left, right))
}

fn split_windows(left: &str, right: &str, cancel: &AtomicBool) -> Result<String, String> {
    if !cfg!(windows) {
        return Err("双窗口分屏仅在 Windows 可用。".into());
    }
    let list = desktop::windows();
    let (first, second) = window_pair(&list, left, right)?;
    desktop::split_pair(first, second, cancel)?;
    Ok(format!(
        "已提交分屏请求，使用左侧窗口所在的屏幕。\n\n- **左侧**　{}\n- **右侧**　{}",
        clean(&first.title),
        clean(&second.title)
    ))
}
fn move_window(action: &Action, name: &str, cancel: &AtomicBool) -> Result<String, String> {
    if !cfg!(windows) {
        return Err("外部窗口控制仅在 Windows 可用。".into());
    }
    let windows = desktop::windows();
    let target = match_window(&windows, name)?;
    if cancel.load(Ordering::Acquire) {
        return Err("已停止".into());
    }
    desktop::window_op(target, action)?;
    Ok(format!("已向 Windows 提交「{}」请求，目标窗口为 **{}**。", action.title(), clean(&target.title)))
}

#[cfg(windows)]
pub(super) fn launch(name: &str, cancel: &AtomicBool) -> Result<String, String> {
    use std::os::windows::ffi::OsStringExt;
    use windows_sys::Win32::System::SystemInformation::GetSystemDirectoryW;
    let mut buf = [0u16; 512];
    // SAFETY: the API writes at most buf.len() UTF-16 code units.
    let n = unsafe { GetSystemDirectoryW(buf.as_mut_ptr(), buf.len() as u32) } as usize;
    if n == 0 || n >= buf.len() || !matches!(name, "notepad.exe" | "calc.exe" | "mspaint.exe" | "taskmgr.exe" | "devmgmt.msc") {
        return Err("无法定位系统应用。".into());
    }
    let system = std::path::PathBuf::from(std::ffi::OsString::from_wide(&buf[..n]));
    if cancel.load(Ordering::Acquire) {
        return Err("已停止".into());
    }
    let mut app = if name == "devmgmt.msc" {
        let mut mmc = std::process::Command::new(system.join("mmc.exe"));
        mmc.arg(system.join("devmgmt.msc"));
        mmc
    } else {
        std::process::Command::new(system.join(name))
    };
    let _child = app.current_dir(&system).spawn().map_err(|_| "系统无法启动该应用。")?;

    Ok(format!("已向 Windows 提交启动 `{name}` 的请求。"))
}
#[cfg(not(windows))]
fn launch(_: &str, _: &AtomicBool) -> Result<String, String> {
    Err("此系统应用操作仅在 Windows 可用。".into())
}

// DNS-SD on the local link only. No user-supplied address, service, command
// or port. Report the source of valid replies, not untrusted advertised A records.
fn advertisements(cancel: &AtomicBool) -> std::io::Result<BTreeSet<Ipv4Addr>> {
    use crate::toolbox::discover;
    let mut found = BTreeSet::new();
    let socket = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0))?;
    socket.set_multicast_ttl_v4(1)?;
    socket.set_read_timeout(Some(Duration::from_millis(150)))?;
    let question = discover::query("_services._dns-sd._udp.local", 12);
    if cancel.load(Ordering::Acquire) {
        return Ok(found);
    }
    socket.send_to(&question, (Ipv4Addr::new(224, 0, 0, 251), 5353))?;
    let start = Instant::now();
    let mut buf = [0u8; 9000];
    let me = crate::toolbox::local_ipv4();
    for _ in 0..256 {
        if cancel.load(Ordering::Acquire) || start.elapsed() > Duration::from_secs(2) || found.len() >= 64 {
            break;
        }
        let (n, source) = match socket.recv_from(&mut buf) {
            Ok(pair) => pair,
            Err(e) if matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut) => continue,
            Err(e) => return Err(e),
        };
        let std::net::IpAddr::V4(ip) = source.ip() else { continue };
        if source.port() != 5353 || Some(ip) == me || !(ip.is_private() || ip.is_link_local()) || n < 12 || buf[2] & 0x80 == 0 {
            continue;
        }
        if discover::parse(&buf[..n])
            .iter()
            .any(|r| matches!(r,discover::Rec::Ptr(name,_) if name.eq_ignore_ascii_case("_services._dns-sd._udp.local")))
        {
            found.insert(ip);
        }
    }
    Ok(found)
}

fn lan(cancel: &AtomicBool) -> String {
    let responses = match advertisements(cancel) {
        Ok(v) if v.is_empty() => "本次未收到 mDNS 服务公告。未响应的设备仍可能在线。".into(),
        Ok(v) => format!(
            "本次有 **{}** 个 IPv4 地址响应 mDNS 查询。\n\n{}",
            v.len(),
            v.into_iter().map(|ip| format!("`{ip}`")).collect::<Vec<_>>().join("　")
        ),
        Err(_) => "当前网络无法使用 mDNS。".into(),
    };
    if cancel.load(Ordering::Acquire) {
        return String::new();
    }
    let cache = neighbors::report().unwrap_or_else(|e| format!("> {e}"));
    format!("## 局域网 · 本次响应\n\n{responses}\n\n{cache}")
}

// Vague requests can use the configured model to choose local measurements.
// The model receives only predefined diagnostic topics. The host never gives it a path,
// a command channel, a window handle, or any of the captured data.
fn diagnose(profile: &Profile, q: &str, general: bool) -> Result<Vec<Op>, String> {
    use serde_json::json;
    let mut conversation = provider::agent::Conversation::default();
    conversation.user(q);
    let options = [
        ("system_load", "CPU sample, memory and OS details"),
        ("app_memory", "Top applications by memory used"),
        ("free_disk", "Free space on local disks"),
        ("serial_ports", "Serial adapters attached to this computer"),
        ("local_address", "Default local IPv4 address"),
        ("visible_windows", "Visible desktop window titles"),
    ]
    .into_iter()
    .take(if general { 6 } else { 3 })
    .map(|(name, description)| json!({"name":name,"description":description,"parameters":{"type":"object","properties":{},"additionalProperties":false}}))
    .collect::<Vec<_>>();
    let body = conversation.request(
        profile,
        "Choose one or more relevant read-only checks on the user's computer. Only call the offered tools with no arguments. Results are displayed locally. Do not claim success.",
        &options,
    )?;
    let reply = conversation.send_with_timeout(profile, body, Duration::from_secs(8))?;
    checks(&reply.calls)
}

fn checks(calls: &[provider::agent::Call]) -> Result<Vec<Op>, String> {
    if calls.is_empty() || calls.len() > 3 {
        return Err("无有效检查项".into());
    }
    let mut ops = vec![];
    for c in calls {
        if !c.args.as_object().is_some_and(|m| m.is_empty()) {
            return Err("诊断项不允许参数".into());
        }
        let op = match c.name.as_str() {
            "system_load" => Op::System,
            "app_memory" => Op::Memory(String::new()),
            "free_disk" => Op::Storage,
            "serial_ports" => Op::Serial(Default::default()),
            "local_address" => Op::Ip,
            "visible_windows" => Op::Windows,
            _ => return Err("未知诊断项".into()),
        };
        if !ops.contains(&op) {
            ops.push(op);
        }
    }
    Ok(ops)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn file_names_and_extensions_are_independent_across_refinements() {
        let plan = Plan::parse("找出下载目录里文件名包含“STM32”的 BIN 文件").unwrap();
        assert_eq!(Some(plan.clone()), Plan::parse("列出下载目录 STM32 的 .bin 文件"));
        assert_eq!(plan.follow_up("文件名包含‘ESP32-S3’"), Plan::parse("列出下载目录里 ESP32-S3 的 .bin 文件"));
        assert_eq!(plan.follow_up("只看 .hex"), Plan::parse("列出下载目录里 STM32 的 .hex 文件"));
        assert_eq!(plan.follow_up("不限类型"), Plan::parse("列出下载目录里“STM32”的文件"));
        assert_eq!(plan.follow_up("取消名称筛选"), Plan::parse("列出下载目录里所有 BIN"));
        let file = Plan::parse("查找桌面的 release_v2.uf2").unwrap();
        assert!(matches!(file.0.as_slice(), [Op::Files(_,q)] if q.keyword=="release_v2.uf2" && q.extension=="uf2"));
        assert!(plan.follow_up("只看“ESP32”然后打开计算器").is_none());
    }

    #[test]
    fn companion_files_use_an_exact_stem_and_never_guess_a_row() {
        let dir = tempfile::Builder::new().prefix("companions-").tempdir().unwrap();
        for (i, name) in [
            "release_v2.1.bin",
            "release_v2.1.HEX",
            "release_v2.1.bin.hex",
            "old_release_v2.1.hex",
            "release_v2.1.map",
            "other.bin",
            "other.hex",
        ]
        .iter()
        .enumerate()
        {
            std::fs::write(dir.path().join(name), vec![0u8; i + 1]).unwrap();
        }
        let run = |p: Plan| p.run(Some(dir.path()), None, &AtomicBool::new(false), |_| true).unwrap();
        let first = run(Plan::parse("查找工程目录的 release_v2.1.bin").unwrap());
        assert_eq!(first.executed.file_rows().unwrap().items().count(), 1);
        let p = first.executed.follow_up("同名的 HEX 呢").unwrap();
        assert_eq!(Some(p.clone()), first.executed.follow_up("只看 HEX"));
        let matched = run(p);
        assert_eq!(matched.executed.file_rows().unwrap().items().count(), 1);
        assert!(matched.text.contains("release_v2.1.HEX"));
        assert!(run(matched.executed.follow_up("same name MAP").unwrap()).text.contains("release_v2.1.map"));
        assert_eq!(run(matched.executed.follow_up("不限类型").unwrap()).executed.file_rows().unwrap().items().count(), 3);
        let all = run(Plan::parse("列出工程目录最大的 2 个 BIN").unwrap());
        assert!(matches!(all.executed.follow_up("同名的 HEX 呢").unwrap().0.as_slice(), [Op::ClarifyFile]));
        assert!(matches!(all.executed.follow_up("第 3 个同名的 HEX").unwrap().0.as_slice(), [Op::ClarifyFile]));
        for q in ["找第 2 个同名的 HEX", "matching HEX for row 2"] {
            let x = run(all.executed.follow_up(q).unwrap());
            assert_eq!(x.executed.file_rows().unwrap().items().count(), 1);
            assert!(x.text.contains("release_v2.1.HEX"));
        }
        assert!(all.executed.follow_up("找第 1 个同名的 HEX 并执行").is_none());
        assert!(all.executed.follow_up("第 1 个同名的 .env").is_none());
    }
    #[test]
    fn folder_predicates_are_bound_before_expanding_compound_steps() {
        let plan = Plan::parse("列出桌面的 PDF 和下载目录的 ZIP").unwrap();
        assert_eq!(plan, Plan(vec![Op::Files(Folder::Desktop, "*.pdf".into()), Op::Files(Folder::Downloads, "*.zip".into())]));
        let together = Plan::parse("列出桌面和下载目录的 PDF，然后按大小排序").unwrap();
        assert!(together.0.iter().all(|op| matches!(op, Op::Files(_, filter) if filter.largest && filter.extension == "pdf")));
        assert_eq!(Plan::parse("打开下载"), Some(Plan(vec![Op::Folder(Folder::Downloads)])));
        assert_eq!(Plan::parse("打开文档"), Some(Plan(vec![Op::Folder(Folder::Documents)])));
        assert_eq!(Plan::parse("打开“记事本”"), Some(Plan(vec![Op::Launch("notepad.exe")])));
        for q in ["列出桌面的 PDF 和 ZIP", "列出桌面的 PDF 和下载目录"] {
            assert_eq!(Plan::requested(q), Some(Plan(vec![Op::Clarify])), "{q}");
        }
        assert!(Plan::parse("电脑卡顿，然后列出窗口，然后列出桌面文件，然后打开计算器").is_none());
        assert_eq!(plan.continuation("只看 PDF"), Some(Plan(vec![Op::Clarify])));
        assert_eq!(plan.continuation("打开这个目录"), Some(Plan(vec![Op::Clarify])));
        let launch = Plan::parse("打开计算器").unwrap();
        assert_eq!(launch.continuation("刷新"), Some(Plan(vec![Op::Clarify])));
        assert_eq!(launch.continuation("解释一下 UART"), None);
    }

    #[test]
    fn named_folders_run_in_original_order_and_file_refinements_are_scoped() {
        let plan = Plan::parse("找出桌面和下载目录最大的 3 个 PDF").unwrap();
        let [Op::Files(Folder::Desktop, first), Op::Files(Folder::Downloads, second)] = plan.0.as_slice() else {
            panic!("wrong scope")
        };
        assert_eq!(first, second);
        assert_eq!(first.extension, "pdf");
        assert_eq!(first.limit, 3);
        assert!(first.largest);
        assert!(plan.follow_up("只看今天").is_none());
        let list = Plan::parse("列出下载目录的 CSV").unwrap();
        assert_eq!(list.follow_up("只看今天"), Plan::parse("查找下载目录今天的 CSV"));
        assert_eq!(list.follow_up("总大小"), Plan::parse("下载目录 CSV 总大小"));
        assert_eq!(list.follow_up("按大小排序"), Plan::parse("列出下载目录最大的 CSV"));
    }

    #[test]
    fn file_follow_ups_reuse_only_the_last_unambiguous_search() {
        let files = Plan::parse("列出下载目录最新的 PDF").unwrap();
        let csv = files.follow_up("只看 CSV 文件").unwrap();
        assert_eq!(csv, Plan(vec![Op::Files(Folder::Downloads, "*.csv".into())]));
        let desk = csv.follow_up("桌面呢？").unwrap();
        assert_eq!(desk, Plan(vec![Op::Files(Folder::Desktop, "*.csv".into())]));
        assert_eq!(desk.follow_up("only .log files"), Plan::parse("查找桌面的 LOG 文件"));
        assert_eq!(desk.follow_up("取消筛选"), Plan::parse("列出桌面的文件"));
        let open = desk.follow_up("打开这个目录").unwrap();
        assert_eq!(open, Plan(vec![Op::Folder(Folder::Desktop)]));
        assert!(open.follow_up("刷新").is_none());
        assert_eq!(file_filter("show my latest files in downloads").unwrap(), "");
        assert_eq!(file_filter("list files on desktop").unwrap(), "");
        assert_eq!(file_filter("查找项目目录的 rs 文件").unwrap(), "*.rs");
        for s in ["只看 ../", "只看 PDF 然后打开画图", "只看 .key", "只看 JSON\n打开桌面", "打开第一个文件", "打开这个目录并运行"] {
            assert!(files.follow_up(s).is_none(), "{s}");
        }
        for q in ["打开下载文件夹", "列出桌面文件，然后列出下载目录的 PDF", "查看系统信息"] {
            let prior = Plan::parse(q).unwrap();
            assert!(prior.follow_up("只看 CSV").is_none());
            assert!(prior.follow_up("打开这个文件夹").is_none());
        }
    }
    #[test]
    fn resource_keywords_do_not_capture_engineering_requests_or_conceptual_questions() {
        for q in ["优化当前工程的内存占用", "修复项目的 CPU 占用过高", "Optimize CPU usage in this project", "帮我优化代码的内存占用"] {
            assert_eq!(Plan::parse(q), None, "{q}");
            assert_eq!(super::super::agent::project_intent(q), Some(false), "{q}");
        }
        for q in ["内存占用怎么算", "内存占用是什么意思？", "怎么降低 CPU 占用", "How is CPU usage calculated?", "查看当前工程的系统配置"] {
            assert_eq!(Plan::parse(q), None, "{q}");
        }
        assert_eq!(Plan::parse("查看本机内存占用"), Some(Plan(vec![Op::Memory(String::new())])));
        assert_eq!(Plan::parse("查当前工程目录文件"), Some(Plan(vec![Op::Files(Folder::Project, Search::default())])));
        assert_eq!(Plan::parse("查看桌面最近修改的文件"), Some(Plan(vec![Op::Files(Folder::Desktop, Search::default())])));
    }
    #[test]
    fn direct_computer_queries_have_no_arbitrary_execution() {
        for (s, op) in [
            ("扫描我的局域网有哪些设备", Op::Devices),
            ("Scan my LAN for devices", Op::Devices),
            ("扫描我的局域网设备", Op::Devices),
            ("本机 IP 是什么", Op::Ip),
            ("What is my local IP?", Op::Ip),
            ("电脑上有哪些串口", Op::Serial(Default::default())),
            ("List my serial ports", Op::Serial(Default::default())),
            ("这台电脑的系统信息", Op::System),
            ("Show my system information", Op::System),
            ("帮我看下电脑为什么卡顿", Op::Diagnose),
            ("帮我检查这台电脑接了什么转换器", Op::Inspect),
            ("找出下载目录里的 PDF", Op::Files(Folder::Downloads, "*.pdf".into())),
            ("查看桌面最近修改的文件", Op::Files(Folder::Desktop, Search::default())),
            ("打开下载文件夹", Op::Folder(Folder::Downloads)),
            ("打开计算器", Op::Launch("calc.exe")),
            ("把记事本放到左半屏", Op::Window(Action::SnapLeft, "记事本".into())),
        ] {
            assert_eq!(Plan::parse(s), Some(Plan(vec![op])), "{s}");
        }
        for invalid in [
            "不要打开下载文件夹",
            "如何打开计算器",
            "请翻译：最大化记事本",
            "打开记事本 && calc.exe",
            "切换到主分支",
            "打开下载文件夹然后删除所有文件",
            "列出进程\n打开计算器",
            "git diff",
            "打开 https://example.org",
            "扫描局域网端口",
            "请帮我写个列出窗口的脚本",
            "最大化“编辑器”并删除文件",
        ] {
            assert!(Plan::parse(invalid).is_none(), "{invalid}");
        }
        let steps = Plan::parse("打开下载文件夹，然后查看桌面最近修改的文件").unwrap();
        assert_eq!(steps.0.len(), 2);
        assert!(!steps.refreshable());
    }
    #[test]
    fn port_delta_is_scoped_to_a_single_enumeration() {
        let previous = Plan::parse("电脑上有哪些串口").unwrap();
        for text in ["哪个串口变了", "我刚插入了哪个 COM 口？", "Which serial port changed?"] {
            assert_eq!(previous.follow_up(text), Some(previous.clone()));
            assert_eq!(Plan::parse(text), Some(previous.clone()));
        }
        assert!(Plan::parse("查看系统信息").unwrap().follow_up("哪个变了").is_none());
        assert!(Plan::parse("电脑上有哪些串口，然后查看系统信息").unwrap().follow_up("有什么变化").is_none());
    }

    #[test]
    fn both_window_targets_must_resolve_once_and_independently() {
        let target = |handle, title: &str| desktop::Target { handle, pid: 88, title: title.into() };
        let windows = [target(1, "Alpha Board"), target(2, "Beta Analyzer"), target(3, "Beta Diagram")];
        let (left, right) = window_pair(&windows, "board", "diagram").unwrap();
        assert_eq!((left.handle, right.handle), (1, 3));
        assert!(window_pair(&windows, "alpha", "board").is_err());
        assert!(window_pair(&windows, "board", "beta").is_err());
        assert!(window_pair(&windows, "board", "missing").is_err());
        assert!(!Plan::parse("把记事本和计算器左右分屏").unwrap().refreshable());
    }

    #[test]
    fn reserved_application_names_never_match_an_unrelated_window_caption() {
        let window = |handle, title: &str| desktop::Target { handle, pid: 1, title: title.into() };
        let fake = window(1, "记事本使用教程 - Chrome");
        let actual = window(2, "Notes.txt - Notepad");
        let app = |w: &desktop::Target| Some(if w.handle == 1 { "chrome.exe" } else { "notepad.exe" }.to_owned());
        assert!(unique_window(std::slice::from_ref(&fake), "记事本", app).is_err());
        let both = [fake, actual];
        assert_eq!(unique_window(&both, "记事本", app).unwrap().handle, 2);
        assert!(unique_window(&both, "Notepad", |_| None).is_err());
        assert!(unique_window(&both, "记事本", |_| Some("notepad.exe".into())).is_err());
        assert_eq!(unique_window(&both, "Notes.txt", |_| panic!("not an app alias")).unwrap().handle, 2);
    }

    #[test]
    fn duplicate_window_titles_do_not_control_the_first_match() {
        let t = desktop::Target {
            handle: 0,
            pid: 0,
            title: "Demo - Editor".into(),
        };
        assert!(match_window(&[t.clone(), t.clone()], "editor").is_err());
        assert!(match_window(&[t.clone()], "other").is_err());
        assert_eq!(match_window(std::slice::from_ref(&t), "demo"), Ok(&t));
    }
    #[test]
    fn one_model_request_selects_multiple_local_checks_and_never_gets_the_results() {
        use serde_json::json;
        let reply = json!({"choices":[{"message":{"role":"assistant","content":null,"tool_calls":[
            {"id":"a","type":"function","function":{"name":"system_load","arguments":"{}"}},
            {"id":"b","type":"function","function":{"name":"free_disk","arguments":"{}"}}
        ]},"finish_reason":"tool_calls"}]});
        let (profile, server) = provider::agent::tests::server(super::super::Wire::Chat, vec![reply]);
        let chosen = diagnose(&profile, "帮我排查这台电脑为什么很慢", false).unwrap();
        assert_eq!(chosen, vec![Op::System, Op::Storage]);
        let requests = server.join().unwrap();
        assert_eq!(requests.len(), 1);
        assert_eq!(requests[0]["tools"].as_array().unwrap().len(), 3);
        assert_eq!(requests[0]["messages"].as_array().unwrap().len(), 2);
    }
    #[test]
    fn model_cannot_supply_parameters_or_command_names() {
        use serde_json::json;
        let call = |name: &str, args| provider::agent::Call {
            id: "1".into(),
            name: name.into(),
            args,
        };
        assert_eq!(checks(&[call("free_disk", json!({})), call("system_load", json!({}))]).unwrap(), vec![Op::Storage, Op::System]);
        assert!(checks(&[call("system_load", json!({"command":"foo"}))]).is_err());
        assert!(checks(&[call("launch", json!({}))]).is_err());
    }
}
