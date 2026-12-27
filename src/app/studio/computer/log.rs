//! Bounded counters and links into the existing log. Only completed rows
//! are sampled. No raw message, device name or payload enters the plan.
use super::{Op, Plan};
use crate::{
    app::{studio::evidence, toolbox::Tool, work::Pane, App},
    history::store::hash_of,
    i18n::{current, t},
    logbuf::{Dir, Level, LogBuf},
    net::Transport,
};
use regex_lite::Regex;
use std::{fmt::Write, sync::OnceLock};

const ROWS: u64 = 300;
const PREFIX: usize = 512;

#[derive(Debug, Clone, PartialEq)]
struct Source {
    slot: usize,
    connection: u64,
    kind: Transport,
    fingerprint: String,
}
impl Source {
    fn current(app: &App) -> Self {
        let kind = app.s.transport;
        let binding = match kind {
            Transport::Serial => format!("{}|{}|{}", app.s.port, app.s.sniff_port, app.s.cfg.baud),
            _ => app.s.net.label(kind),
        };
        Self {
            slot: app.session_slot,
            connection: app.conn_gen,
            kind,
            fingerprint: hash_of(binding.as_bytes()),
        }
    }
}
#[derive(Debug, Clone, Copy, PartialEq)]
enum Focus {
    Overview,
    Errors,
    Timeouts,
    At,
    Signal,
    Decoding,
}
#[derive(Debug, Clone, Copy, PartialEq)]
enum Scope {
    Current,
    Main,
    Side,
    WebSocket,
    Serial,
    Mqtt,
    Tcp,
    Ble,
    Udp,
}
impl Scope {
    fn matches_pane(self, p: Pane) -> bool {
        matches!(
            (self, p),
            (Self::Serial, Pane::Debug | Pane::Serial(_))
                | (Self::Mqtt, Pane::Tool(Tool::Mqtt))
                | (Self::Tcp, Pane::Tool(Tool::Tcp))
                | (Self::Ble, Pane::Tool(Tool::Ble))
                | (Self::Udp, Pane::Tool(Tool::Udp))
                | (Self::WebSocket, Pane::Tool(Tool::Ws))
        )
    }
    // Resolve only a visible session. The old active log remains usable
    // on non-debug pages, never as a substitute for a named split pane.
    fn slot(self, app: &App) -> Result<usize, String> {
        let primary = app.main_pane();
        let side = app.side_pane();
        let slot = |page: Option<Pane>| page.and_then(|p| p.debug_session(app.selected_serial));
        let (a, b) = (slot(primary), slot(side));
        let selected = match self {
            Self::Main => a,
            Self::Side => b,
            Self::Current => if app.work.focus_side || app.work.side_maximized { b.or(a) } else { a.or(b) }.or(Some(app.session_slot)),
            _ if a.is_none() && b.is_none() => Some(app.session_slot),
            _ => {
                let a = slot(primary.filter(|&p| self.matches_pane(p)));
                let b = slot(side.filter(|&p| self.matches_pane(p)));
                if a.is_some() && b.is_some() && a != b {
                    return Err(t("两个页面都有这类日志，请指定“分析主页面日志”或“分析副页面日志”。").into());
                }
                a.or(b)
            }
        };
        selected
            .filter(|&n| n == app.session_slot || app.sessions.get(n).is_some_and(Option::is_some))
            .ok_or_else(|| t("请切到对应的调试会话，再分析日志。没有发送数据或读取其他会话。").into())
    }
    fn accepts(self, kind: Transport) -> bool {
        matches!(
            (self, kind),
            (Self::Current | Self::Main | Self::Side, _)
                | (Self::WebSocket, Transport::Ws)
                | (Self::Serial, Transport::Serial)
                | (Self::Mqtt, Transport::Mqtt)
                | (Self::Tcp, Transport::TcpClient | Transport::TcpServer)
                | (Self::Ble, Transport::Ble)
                | (Self::Udp, Transport::Udp)
        )
    }
}

fn transport_name(kind: Transport) -> &'static str {
    match kind {
        Transport::Serial => "Serial",
        Transport::TcpClient => "TCP Client",
        Transport::TcpServer => "TCP Server",
        Transport::Mqtt => "MQTT",
        Transport::Ble => "BLE",
        Transport::Udp => "UDP",
        Transport::Ws => "WebSocket",
    }
}

// These markers have no raw text. Keep the first failure and up to
// eleven recent ones so noisy repeated errors cannot hide the onset.
#[derive(Debug, Clone, PartialEq)]
struct Issue {
    row: u64,
    stamp: i64,
    kind: &'static str,
}

#[derive(Default)]
struct Levels {
    range: Option<(u8, u8)>,
    unknown: u64,
}
impl Levels {
    fn add(&mut self, value: u8) {
        if value == 99 {
            self.unknown += 1;
            return;
        }
        let (lo, hi) = self.range.get_or_insert((value, value));
        *lo = (*lo).min(value);
        *hi = (*hi).max(value);
    }
}

struct Counts {
    at: crate::app::studio::at_trace::Trace,
    rx: u64,
    tx: u64,
    errors: u64,
    timeouts: u64,
    recent_timeouts: Vec<Issue>,
    warn: u64,
    checks: u64,
    damaged: u64,
    samples: u64,
    levels: Levels,
    issues: Vec<Issue>,
    last_error: Option<u64>,
    last_bad: Option<u64>,
    last_signal: Option<u64>,
    last_rx: Option<u64>,
    signal: String,
    clipped: bool,
}

fn keep_issue(issues: &mut Vec<Issue>, row: u64, stamp: i64, kind: &'static str) {
    if issues.len() == 12 {
        issues.remove(1);
    }
    issues.push(Issue { row, stamp, kind });
}

pub(in crate::app::studio) fn timeout(lower: &str) -> bool {
    ["timeout", "timed out", "time out", "etimedout", "超时"].iter().any(|s| lower.contains(s))
}

pub(in crate::app::studio) fn issue_kind(lower: &str, timed_out: bool, is_error: bool, failed_check: bool) -> Option<&'static str> {
    if failed_check {
        Some("校验失败")
    } else if lower.contains("+cme error:") {
        Some("+CME ERROR")
    } else if lower.contains("+cms error:") {
        Some("+CMS ERROR")
    } else if lower.trim() == "no carrier" {
        Some("NO CARRIER")
    } else if timed_out {
        Some("超时")
    } else if is_error || matches!(lower.trim(), "error" | "fail") || ["failed", "失败", "报错", "错误"].iter().any(|s| lower.contains(s)) {
        Some("错误")
    } else {
        None
    }
}

fn counts(buf: &LogBuf, start: u64, end: u64) -> Counts {
    let mut rx = 0;
    let mut tx = 0;
    let mut at = crate::app::studio::at_trace::Trace::default();
    let mut errors = 0;
    let mut timeouts = 0;
    let mut recent_timeouts = Vec::new();
    let mut warn = 0;
    let mut checks = 0;
    let mut damaged = 0;
    let mut samples = 0;
    let mut levels = Levels::default();
    let mut issues = Vec::new();
    let mut last_error = None;
    let mut last_bad = None;
    let mut last_signal = None;
    let mut last_rx = None;
    let mut signal = String::new();
    let mut clipped = false;
    for id in start..end {
        let Some(line) = buf.get(id) else { continue };
        if line.plain.len() <= PREFIX {
            at.add(id, line.ts.timestamp_millis(), line.dir, &line.plain);
        } else {
            clipped = true;
        }
        match line.dir {
            Dir::Tx => {
                tx += 1;
                continue;
            }
            Dir::Rx | Dir::Rx2 => {
                rx += 1;
                last_rx = Some(id);
            }
            Dir::Sys => {}
        }
        let plain = &line.plain[..line.plain.floor_char_boundary(PREFIX.min(line.plain.len()))];
        clipped |= plain.len() != line.plain.len();
        if line.dir != Dir::Sys {
            if plain.contains('\u{fffd}') {
                damaged += 1;
                last_bad = Some(id);
            }
            if plain.contains("+CSQ:") {
                if let Some((level, s)) = evidence::csq_with_level(plain) {
                    levels.add(level);
                    samples += 1;
                    signal = s;
                    last_signal = Some(id);
                }
            }
        }
        if line.level == Level::Warn {
            warn += 1;
        }
        if line.check_ok == Some(false) {
            checks += 1;
        }
        let lower = plain.to_ascii_lowercase();
        let timed_out = timeout(&lower);
        if timed_out {
            timeouts += 1;
            keep_issue(&mut recent_timeouts, id, line.ts.timestamp_micros(), "超时");
        }
        let kind = issue_kind(&lower, timed_out, line.level == Level::Error, line.check_ok == Some(false));
        if let Some(kind) = kind {
            keep_issue(&mut issues, id, line.ts.timestamp_micros(), kind);
            errors += 1;
            last_error = Some(id);
        }
    }
    Counts {
        at,
        rx,
        tx,
        errors,
        timeouts,
        recent_timeouts,
        warn,
        checks,
        damaged,
        samples,
        levels,
        issues,
        last_error,
        last_bad,
        last_signal,
        last_rx,
        signal,
        clipped,
    }
}

#[derive(Debug, Clone, PartialEq)]
pub(super) struct Review {
    scope: Scope,
    focus: Focus,
    source: Option<Source>,
    anchor: Option<(u64, i64)>,
    issues: Vec<Issue>,
    text: String,
}

impl Review {
    pub(super) fn parse(text: &str) -> Option<Self> {
        if text.len() > 180 || text.chars().any(char::is_control) {
            return None;
        }
        static RE: OnceLock<Regex> = OnceLock::new();
        let re = RE.get_or_init(|| {
            Regex::new(concat!(
                r"(?i)^(?:请帮我|帮我|请)?(?:分析一下|分析下|分析|查一下|检查一下|检查|看看|查看|看下|统计一下|统计|汇总|总结一下|总结|排查一下|排查)?",
                r"(?:一下)?(?:(?:当前|最近|这段|这份)的?)?\s*(串口|mqtt|tcp|ble|udp|websocket|ws|主页面|副页面|主页|副页|主窗口|副窗口|调试|会话)?\s*(?:的)?(?:最近|当前)?",
                r"(?:接收|调试)?(?:日志|记录|数据)(?:中|里|里面|中的|里的)?(?:最近)?(?:有没有|有无|是否有|的)?",
                r"(错误|报错|异常|超时|错误和超时|at应答|at响应|at耗时|乱码|解码异常|信号|信号变化|信号范围|信号质量|信号强度|\+?csq|概况|摘要)?(?:吗)?[？?。]?$"
            ))
            .unwrap()
        });
        let compact = text.chars().filter(|c| !c.is_whitespace()).collect::<String>();
        let (scope, focus) = match text {
            "summarize current log" | "summarize the current log" | "check current logs" => (Scope::Current, Focus::Overview),
            "summarize main log" | "check main log" | "summarize the main log" => (Scope::Main, Focus::Overview),
            "summarize side log" | "check side log" | "summarize the side log" => (Scope::Side, Focus::Overview),
            "check mqtt logs" | "summarize mqtt logs" => (Scope::Mqtt, Focus::Overview),
            "check ble logs" | "summarize ble logs" => (Scope::Ble, Focus::Overview),
            "check tcp logs" | "summarize tcp logs" => (Scope::Tcp, Focus::Overview),
            "check udp logs" | "summarize udp logs" => (Scope::Udp, Focus::Overview),
            "check websocket logs" | "summarize websocket logs" => (Scope::WebSocket, Focus::Overview),
            "check serial logs" | "summarize serial logs" | "summarize the serial log" => (Scope::Serial, Focus::Overview),
            "show serial timeouts" | "check serial timeouts" => (Scope::Serial, Focus::Timeouts),
            "show recent serial errors" | "check serial errors" => (Scope::Serial, Focus::Errors),
            "show last csq" | "check serial signal" => (Scope::Serial, Focus::Signal),
            "check serial decoding" => (Scope::Serial, Focus::Decoding),
            "check serial at responses" | "show serial at timing" => (Scope::Serial, Focus::At),
            _ if matches!(compact.as_str(), "分析当前串口at应答" | "分析串口at应答" | "检查串口at响应" | "分析串口at耗时") => (Scope::Serial, Focus::At),
            _ => {
                let cap = re.captures(&compact)?;
                let scope = match cap.get(1).map(|m| m.as_str()) {
                    Some("主页面" | "主页" | "主窗口") => Scope::Main,
                    Some("副页面" | "副页" | "副窗口") => Scope::Side,
                    Some("websocket" | "ws") => Scope::WebSocket,
                    Some("串口") => Scope::Serial,
                    Some("mqtt") => Scope::Mqtt,
                    Some("tcp") => Scope::Tcp,
                    Some("ble") => Scope::Ble,
                    Some("udp") => Scope::Udp,
                    _ => Scope::Current,
                };
                // Never capture a generic programming or data-analysis question.
                if !compact.contains("日志") && !(scope == Scope::Serial && cap.get(2).is_some()) {
                    return None;
                }
                if cap.get(1).is_none() && !["当前", "最近", "这段", "这份"].iter().any(|s| compact.contains(s)) {
                    return None;
                }
                let focus = match cap.get(2).map(|m| m.as_str()) {
                    Some("乱码" | "解码异常") => Focus::Decoding,
                    Some("超时") => Focus::Timeouts,
                    Some("at应答" | "at响应" | "at耗时") => Focus::At,
                    Some("信号" | "信号变化" | "信号范围" | "信号质量" | "信号强度" | "+csq" | "csq") => Focus::Signal,
                    None | Some("概况" | "摘要") => Focus::Overview,
                    _ => Focus::Errors,
                };
                (scope, focus)
            }
        };
        Some(Self {
            scope,
            focus,
            source: None,
            anchor: None,
            issues: Vec::new(),
            text: String::new(),
        })
    }

    pub(super) fn refine(&self, text: &str) -> Option<Self> {
        let focus = match text {
            "只看at应答" | "只看 at 应答" | "只看 at应答" | "只看at响应" | "只看 at 响应" | "at耗时" | "at responses only" => Focus::At,
            "只看超时" | "查看超时" | "最近的超时" | "timeouts only" => Focus::Timeouts,
            "只看错误" | "只看异常" | "最近的错误" | "errors only" => Focus::Errors,
            "检查乱码" | "有乱码吗" | "解码异常" | "check decoding" => Focus::Decoding,
            "信号变化" | "信号范围" | "signal range" | "最近的信号" | "信号怎么样" | "只看信号" | "最近的csq" | "last csq" => Focus::Signal,
            "日志概况" | "显示概况" | "log overview" => Focus::Overview,
            _ => return None,
        };
        Some(Self {
            scope: self.scope,
            focus,
            source: self.source.clone(),
            anchor: None,
            issues: Vec::new(),
            text: String::new(),
        })
    }
    pub(super) fn report(&mut self) -> Result<String, String> {
        if self.source.is_none() || self.text.is_empty() {
            return Err(t("请先选择要分析的调试会话。").into());
        }
        Ok(std::mem::take(&mut self.text))
    }
    fn prepare(&mut self, app: &App) -> Result<(), String> {
        let source = Source::current(app);
        if !self.scope.accepts(source.kind) {
            return Err(t("请切到对应的调试会话，再分析日志。没有发送数据或读取其他会话。").into());
        }
        if self.source.as_ref().is_some_and(|before| *before != source) {
            return Err(t("调试会话已变化，请重新查询当前日志。").into());
        }
        let current = transport_name(source.kind);
        self.source = Some(source);
        self.summarize(&app.buf, current);
        Ok(())
    }
    fn summarize(&mut self, buf: &LogBuf, transport: &str) {
        let end = buf.completed_end();
        let start = end.saturating_sub(ROWS).max(buf.dropped);
        self.anchor = None;
        self.issues.clear();
        if start >= end {
            self.text = t("当前会话还没有完整的日志行，收到数据后可以刷新。").into();
            return;
        }
        let Counts {
            at,
            rx,
            tx,
            errors,
            timeouts,
            recent_timeouts,
            warn,
            checks,
            damaged,
            samples,
            levels,
            issues,
            last_error,
            last_bad,
            last_signal,
            last_rx,
            signal,
            clipped,
        } = counts(buf, start, end);
        let zh = matches!(current(), 0 | 2);
        let lang = |a: &'static str, b: &'static str| if zh { a } else { b };
        let mut out = format!("## {transport} · {}\n\n", lang("本机日志分析", "Local log review"));
        let _ = writeln!(out, "{} **{}–{end}** · RX {rx} · TX {tx} · SYS {}\n", lang("行", "Rows"), start + 1, end - start - rx - tx);
        if matches!(self.focus, Focus::Errors | Focus::Overview) {
            self.issues = issues;
            let _ = writeln!(
                out,
                "- {} **{errors}** · {} {warn} · {} {checks}",
                lang("错误或超时线索", "Possible errors or timeouts"),
                lang("告警", "Warnings"),
                lang("校验失败", "Failed checksums")
            );
        }
        if self.focus == Focus::Timeouts || timeouts > 0 && matches!(self.focus, Focus::Errors | Focus::Overview) {
            let _ = writeln!(out, "- {} **{timeouts}**", lang("含超时关键词的行", "Rows mentioning timeouts"));
            if self.focus == Focus::Timeouts {
                self.issues = recent_timeouts;
            }
        }
        if matches!(self.focus, Focus::Decoding | Focus::Overview) {
            let _ = writeln!(out, "- {} **{damaged}**", lang("含解码替代字符的接收行", "RX rows with replacement characters"));
            if damaged != 0 || self.focus == Focus::Decoding {
                let _ = writeln!(
                    out,
                    "  {}",
                    lang(
                        "请结合 HEX 原始字节、编码、波特率和设备重启时刻核对。仅凭替代字符不能判断丢包。",
                        "Compare HEX bytes, encoding, baud rate and restart times. Replacement characters cannot establish packet loss."
                    )
                );
            }
        }
        if self.focus == Focus::Signal || self.focus == Focus::Overview && samples > 0 {
            let _ = writeln!(
                out,
                "- +CSQ · {samples}  {}",
                if samples > 0 {
                    signal.as_str()
                } else {
                    lang("未找到有效的接收样本，未发送 AT 指令。", "No valid RX sample. No AT command was sent.")
                }
            );
            if samples > 1 {
                if let Some((lo, hi)) = levels.range {
                    let _ = writeln!(out, "- {} **{lo}–{hi}** · {} {}", lang("RSSI 原始值范围", "RSSI index range"), lang("未知", "Unknown"), levels.unknown);
                } else {
                    let _ = writeln!(out, "- {}", lang("所有 RSSI 样本均为 99，信号未知。", "All RSSI samples were 99. Signal strength is unknown."));
                }
            }
        }
        if matches!(self.focus, Focus::Overview | Focus::At) {
            at.write(&mut out, zh, self.focus == Focus::At);
        }
        let selected = match self.focus {
            Focus::At => at.anchor(),
            Focus::Errors => last_error,
            Focus::Timeouts => self.issues.last().map(|i| i.row),
            Focus::Decoding => last_bad,
            Focus::Signal => last_signal,
            Focus::Overview => last_error.or(last_bad).or(last_signal).or(last_rx),
        };
        if let Some((id, line)) = selected.and_then(|id| Some((id, buf.get(id)?))) {
            self.anchor = Some((id, line.ts.timestamp_micros()));
            let _ = writeln!(out, "\n{} **#{}** · {} · {:?}", lang("建议查看", "Inspect"), id + 1, line.ts.format("%H:%M:%S%.3f"), line.dir);
        }
        let _ = write!(
            out,
            "\n> {}",
            lang(
                "仅统计当前缓冲区最近 300 行完整日志，按行计数。发送行不参与异常或信号判断。",
                "Up to 300 completed buffer rows. Transmitted rows are excluded from error and signal checks."
            )
        );
        if clipped {
            out.push_str(lang(" 长行只检查前 512 字节。", " Only the first 512 bytes of long lines were checked."));
        }
        self.text = out;
    }
}

// A comparison binds both slots and both connection generations at once.
// Re-resolve them on refresh or drill-down, never across a pane swap.
#[derive(Debug, Clone, PartialEq, Default)]
pub(super) struct Comparison {
    sources: Option<[Source; 2]>,
    text: String,
}

impl Comparison {
    pub(super) fn parse(text: &str) -> Option<Self> {
        if text.len() > 128 || text.chars().any(char::is_control) {
            return None;
        }
        let text = text.trim_end_matches(['。', '?', '？', '.']).trim();
        if matches!(text, "compare both logs" | "compare the two logs" | "compare main and side logs" | "compare split logs") {
            return Some(Self::default());
        }
        let compact: String = text.chars().filter(|c| !c.is_whitespace()).collect();
        let body = ["请帮我", "帮我", "请"].iter().find_map(|s| compact.strip_prefix(s)).unwrap_or(&compact);
        let body = ["比较一下", "对比一下", "对比下", "比较下", "比较", "对比"].iter().find_map(|s| body.strip_prefix(s))?;
        let body = body.strip_suffix("日志")?.trim_end_matches('的');
        matches!(
            body,
            "主副页"
                | "主副页面"
                | "主副窗口"
                | "主页和副页"
                | "主页面和副页面"
                | "主窗口和副窗口"
                | "两路"
                | "两个窗口"
                | "两个页面"
                | "两个会话"
                | "分屏"
                | "这两路"
                | "两边"
        )
        .then(Self::default)
    }
    pub(super) fn slots(app: &App) -> Option<[usize; 2]> {
        let a = Scope::Main.slot(app).ok()?;
        let b = Scope::Side.slot(app).ok()?;
        (a != b).then_some([a, b])
    }
    fn prepare(&mut self, app: &mut App) -> Result<(), String> {
        let slots = Self::slots(app).ok_or_else(|| t("请先把两个不同的调试会话分屏，再对比两路日志。").to_owned())?;
        let gather = |app: &App| {
            let end = app.buf.completed_end();
            let start = end.saturating_sub(ROWS).max(app.buf.dropped);
            let c = counts(&app.buf, start, end);
            let stamp = |id| app.buf.get(id).map(|row| row.ts.format("%H:%M:%S%.3f").to_string());
            let last = c.last_rx.and_then(stamp);
            (Source::current(app), c, end.saturating_sub(start), last)
        };
        let [(a, main, na, at), (b, side, nb, bt)] = slots.map(|slot| app.with_session(slot, |s| gather(s)));
        let sources = [a, b];
        if self.sources.as_ref().is_some_and(|prior| prior != &sources) {
            return Err(t("调试会话已变化，请重新查询当前日志。").into());
        }
        let zh = matches!(current(), 0 | 2);
        let lang = |a: &'static str, b: &'static str| if zh { a } else { b };
        if na == 0 && nb == 0 {
            self.text = format!(
                "## {} · {}\n\n{}",
                transport_name(sources[0].kind),
                transport_name(sources[1].kind),
                lang(
                    "两个页面都还没有完整的日志行。接收数据后点刷新即可对比。",
                    "Both panes are waiting for complete log rows. Refresh after receiving data to compare them."
                )
            );
            self.sources = Some(sources);
            return Ok(());
        }
        let mut text = format!(
            "## {}\n\n| {} | {} | {} |\n| --- | --- | --- |\n",
            t("对比两路日志"),
            lang("页面", "Pane"),
            lang("主页面", "Main"),
            lang("副页面", "Side")
        );
        let _ = writeln!(text, "| {} | {} | {} |", lang("协议", "Protocol"), transport_name(sources[0].kind), transport_name(sources[1].kind));
        let _ = writeln!(text, "| {} | {na} | {nb} |", lang("完整行", "Rows"));
        let _ = writeln!(text, "| RX / TX | {} / {} | {} / {} |", main.rx, main.tx, side.rx, side.tx);
        let _ = writeln!(text, "| {} | {} | {} |", lang("最近接收", "Last RX"), at.as_deref().unwrap_or("—"), bt.as_deref().unwrap_or("—"));
        let _ = writeln!(text, "| {} | {} | {} |", lang("错误或超时线索", "Possible failures"), main.errors, side.errors);
        for (label, a, b) in [
            (lang("含超时关键词的行", "Rows mentioning timeouts"), main.timeouts, side.timeouts),
            (lang("告警", "Warnings"), main.warn, side.warn),
            (lang("校验失败", "Failed checksums"), main.checks, side.checks),
            (lang("含解码替代字符的接收行", "RX with replacement characters"), main.damaged, side.damaged),
        ] {
            if a != 0 || b != 0 {
                let _ = writeln!(text, "| {label} | {a} | {b} |");
            }
        }
        let names = [
            "AT TX",
            lang("AT 失败", "AT failures"),
            lang("AT 未见结束行", "AT without final row"),
            lang("CSQ 仅见 OK", "CSQ OK without signal"),
        ];
        for ((label, a), b) in names.into_iter().zip(main.at.compare()).zip(side.at.compare()) {
            if a != 0 || b != 0 {
                let _ = writeln!(text, "| {label} | {a} | {b} |");
            }
        }
        if main.samples + side.samples != 0 {
            let signal = |c: &Counts| if c.samples > 0 { c.signal.clone() } else { "—".into() };
            let _ = writeln!(text, "| +CSQ | {} | {} |", signal(&main), signal(&side));
        }
        let _ = write!(
            text,
            "\n> {}",
            lang(
                "每路各取最近 300 行完整日志，时间范围可能不同。仅凭行数差异不能判定丢包。",
                "Up to 300 complete rows per pane. Time intervals can differ. Row counts alone cannot establish packet loss."
            )
        );
        if main.clipped || side.clipped {
            text.push_str(lang(" 长行只检查前 512 字节。", " Only the first 512 bytes of long lines were checked."));
        }
        self.sources = Some(sources);
        self.text = text;
        Ok(())
    }
    pub(super) fn report(&mut self) -> Result<String, String> {
        if self.sources.is_none() || self.text.is_empty() {
            return Err(t("请先选择要分析的调试会话。").into());
        }
        Ok(std::mem::take(&mut self.text))
    }
    pub(super) fn refine(&self, text: &str) -> Option<Review> {
        let (i, scope) = match text {
            "只看主页面" | "只看主页" | "main only" => (0, Scope::Main),
            "只看副页面" | "只看副页" | "side only" => (1, Scope::Side),
            _ => return None,
        };
        Some(Review {
            scope,
            source: Some(self.sources.as_ref()?[i].clone()),
            focus: Focus::Overview,
            anchor: None,
            issues: Vec::new(),
            text: String::new(),
        })
    }
}

impl App {
    // The main session is temporarily installed while the assistant paints,
    // even when the operator was working in a different pane.
    pub(in crate::app::studio) fn studio_session(&self) -> Result<usize, String> {
        Scope::Current.slot(self)
    }

    pub(in crate::app::studio) fn recent_studio_log(&mut self, detailed: bool) -> Result<(String, String), String> {
        let slot = self.studio_session()?;
        self.with_session(slot, |a| {
            let label = if a.s.transport == Transport::Serial && !a.s.port.is_empty() {
                a.s.port.clone()
            } else {
                transport_name(a.s.transport).to_owned()
            };
            let (limit, chars) = if detailed { (64, 320) } else { (18, 360) };
            let mut text = String::new();
            for row in a.buf.lines.iter().skip(a.buf.lines.len().saturating_sub(limit)) {
                if !text.is_empty() {
                    text.push('\n');
                }
                let line = row.plain.chars().take(chars).collect::<String>();
                if detailed {
                    let signal = evidence::csq(&line).unwrap_or_default();
                    let _ = write!(text, "{}  {line}  {signal}", row.ts.format("%H:%M:%S%.3f"));
                } else {
                    text.push_str(&line);
                }
            }
            if text.trim().is_empty() {
                return Err(t("当前会话还没有日志").into());
            }
            Ok((label, text))
        })
    }
    pub(in crate::app::studio) fn inspect_studio_recent(&mut self) {
        let result = self.studio_session().and_then(|slot| {
            self.with_session(slot, |a| {
                let id = a.buf.total().checked_sub(1).filter(|&id| a.buf.get(id).is_some()).ok_or_else(|| t("当前会话还没有日志").to_owned())?;
                a.diagnose_row(id);
                Ok(())
            })
        });
        if let Err(e) = result {
            self.studio.note = e;
        }
    }
}

impl Plan {
    pub(in crate::app::studio) fn gather_workspace_log(&mut self, app: &mut App) -> Result<(), String> {
        if let [Op::CompareLogs(pair)] = self.0.as_mut_slice() {
            return pair.prepare(app);
        }
        let [Op::Log(review)] = self.0.as_slice() else { return Ok(()) };
        let slot = review.scope.slot(app)?;
        app.with_session(slot, |current| self.gather_log(current))
    }
    pub(in crate::app::studio) fn issues(&self) -> impl ExactSizeIterator<Item = (u64, &'static str)> + '_ {
        let issues = match self.0.as_slice() {
            [Op::Log(review)] => review.issues.as_slice(),
            _ => &[],
        };
        issues.iter().map(|issue| (issue.row, t(issue.kind)))
    }
    pub(in crate::app::studio) fn inspect_log_at(&self, app: &mut App, id: u64) -> bool {
        if self.log_anchor() == Some(id) {
            return self.inspect_workspace_log(app);
        }
        let [Op::Log(review)] = self.0.as_slice() else {
            return false;
        };
        let Some(issue) = review.issues.iter().find(|issue| issue.row == id) else {
            return false;
        };
        let mut selected = review.clone();
        selected.anchor = Some((id, issue.stamp));
        Plan(vec![Op::Log(selected)]).inspect_workspace_log(app)
    }
    pub(in crate::app::studio) fn inspect_workspace_log(&self, app: &mut App) -> bool {
        let [Op::Log(review)] = self.0.as_slice() else { return false };
        let (Ok(slot), Some(id)) = (review.scope.slot(app), self.log_anchor()) else { return false };
        app.with_session(slot, |current| {
            if !self.anchor_valid(current) {
                return false;
            }
            current.diagnose_row(id);
            true
        })
    }
    pub(in crate::app::studio) fn gather_log(&mut self, app: &App) -> Result<(), String> {
        if let [Op::Log(review)] = self.0.as_mut_slice() {
            review.prepare(app)?;
        }
        Ok(())
    }
    pub(in crate::app::studio) fn log_anchor(&self) -> Option<u64> {
        if let [Op::Log(review)] = self.0.as_slice() {
            review.anchor.map(|a| a.0)
        } else {
            None
        }
    }
    pub(in crate::app::studio) fn anchor_valid(&self, app: &App) -> bool {
        let [Op::Log(review)] = self.0.as_slice() else { return false };
        let Some((id, time)) = review.anchor else { return false };
        review.source.as_ref() == Some(&Source::current(app)) && app.buf.get(id).is_some_and(|l| l.ts.timestamp_micros() == time)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::logbuf::Encoding;
    use std::sync::atomic::AtomicBool;
    fn report(app: &App, mut plan: Plan) -> (String, Plan) {
        assert!(!plan.diagnostic());
        plan.gather_log(app).unwrap();
        let report = plan.run(None, None, &AtomicBool::new(false), |_| true).unwrap();
        assert!(report.retry.is_none());
        (report.text, report.executed)
    }
    #[test]
    fn missing_signal_row_points_to_at_request_without_echo_or_content_leaks() {
        let mut app = crate::app::studio::tests::fixture();
        app.s.port = "COM37".into();
        app.buf.clear();
        let offset = app.buf.total();
        for (dir, msg) in [(Dir::Tx, "AT+CSQ"), (Dir::Rx, "AT+CSQ"), (Dir::Rx, "OK"), (Dir::Tx, "AT+PIN=private"), (Dir::Rx, "ERROR")] {
            app.buf.push_line(dir, msg.as_bytes().to_vec(), Encoding::Utf8);
        }
        for text in ["分析串口 AT 应答", "查看当前串口日志的 AT 耗时", "Check serial AT responses"] {
            let (summary, plan) = report(&app, Plan::parse(text).unwrap());
            assert!(summary.contains("AT TX 2") && summary.contains("AT+CSQ") && !summary.contains("private"), "{text}: {summary}");
            assert_eq!(plan.log_anchor(), Some(offset));
            let (filtered, again) = report(&app, plan.follow_up("只看 AT 应答").unwrap());
            assert_eq!(again.log_anchor(), Some(offset));
            assert_eq!(summary, filtered);
        }
    }

    #[test]
    fn review_only_uses_completed_rows_does_not_copy_payloads_or_count_tx_as_rx() {
        let mut app = crate::app::studio::tests::fixture();
        app.s.port = "COM37".into();
        app.buf.clear();
        let first = app.buf.total();
        app.buf.push_line(Dir::Rx, b"+CSQ: 27,99".to_vec(), Encoding::Utf8);
        app.buf.push_line(Dir::Tx, b"+CSQ: 31,0".to_vec(), Encoding::Utf8);
        app.buf.push_line(Dir::Tx, b"ERROR".to_vec(), Encoding::Utf8);
        app.buf.push_line(Dir::Rx2, vec![0xff, 0xfe], Encoding::Utf8);
        app.buf.push_line(Dir::Rx, b"+CME ERROR: 42 client-private".to_vec(), Encoding::Utf8);
        app.buf.push_rx(b"+CSQ: 18,99", Encoding::Utf8);
        let before = app.buf.lines.iter().map(|l| l.raw.clone()).collect::<Vec<_>>();
        let total = app.buf.total();
        let (text, plan) = report(&app, Plan::parse("分析一下当前串口日志").unwrap());
        assert!(text.contains("RX 3") && text.contains("TX 2") && text.contains("-59 dBm"), "{text}");
        assert!(!text.contains("client-private") && !text.contains("COM37"));
        assert_eq!(plan.log_anchor(), Some(first + 4));
        assert!(plan.anchor_valid(&app));
        for (q, n) in [("只看错误", 4), ("检查乱码", 3), ("最近的信号", 0), ("last CSQ", 0)] {
            let (_, next) = report(&app, plan.follow_up(q).unwrap());
            assert_eq!(next.log_anchor(), Some(first + n), "{q}");
        }
        assert_eq!(app.buf.total(), total);
        assert_eq!(before, app.buf.lines.iter().map(|l| l.raw.clone()).collect::<Vec<_>>());
        assert!(app.buf.is_open(total - 1) && app.conn.is_none() && app.reconnect.is_none());
        app.s.port = "COM38".into();
        assert!(!plan.anchor_valid(&app));
        assert!(plan.follow_up("刷新").unwrap().gather_log(&app).is_err());
        app.s.port = "COM37".into();
        app.buf.clear();
        assert!(!plan.anchor_valid(&app));
        let (_, cleared) = report(&app, plan.follow_up("刷新").unwrap());
        assert!(cleared.log_anchor().is_none());
    }
    #[test]
    fn serial_issue_picker_preserves_onset_and_validates_rows_and_signal_range() {
        let mut app = crate::app::studio::tests::fixture();
        app.buf.clear();
        let start = app.buf.total();
        app.buf.push_line(Dir::Rx, b"+CME ERROR: 562 device-private".to_vec(), Encoding::Utf8);
        app.buf.push_line(Dir::Tx, b"ERROR".to_vec(), Encoding::Utf8);
        for i in 0..20 {
            app.buf.push_line(Dir::Rx, format!("timeout device-private {i}").into_bytes(), Encoding::Utf8);
        }
        for value in [27, 99, 8, 20] {
            app.buf.push_line(Dir::Rx, format!("+CSQ: {value},99").into_bytes(), Encoding::Utf8);
        }
        app.buf.push_line(Dir::Tx, b"+CSQ: 31,99".to_vec(), Encoding::Utf8);
        let (text, p) = report(&app, Plan::parse("分析串口日志").unwrap());
        assert!(text.contains("8–27") && !text.contains("device-private"));
        let issues = p.issues().collect::<Vec<_>>();
        assert_eq!(issues.len(), 12);
        assert_eq!(issues[0], (start, "+CME ERROR"));
        assert_eq!(issues[1].0, start + 11);
        assert_eq!(issues[11].0, start + 21);
        assert!(p.inspect_log_at(&mut app, start));
        assert!(!p.inspect_log_at(&mut app, start + 1));
        let (text, signals) = report(&app, p.follow_up("信号变化").unwrap());
        assert!(text.contains("8–27") && signals.issues().len() == 0);
        for q in ["分析当前串口日志信号范围", "查看串口日志信号变化"] {
            let (summary, direct) = report(&app, Plan::parse(q).unwrap());
            assert_eq!(summary, text);
            assert_eq!(direct.log_anchor(), signals.log_anchor());
            assert_eq!(direct.issues().len(), 0);
        }
        app.conn_gen += 1;
        assert!(!p.inspect_log_at(&mut app, start));
        assert!(app.conn.is_none() && app.reconnect.is_none());
    }
    #[test]
    fn timeout_queries_keep_their_own_positions_even_when_errors_are_more_recent() {
        let mut app = crate::app::studio::tests::fixture();
        app.buf.clear();
        let first = app.buf.total();
        for (dir, text) in [(Dir::Rx, "+CMS ERROR: 512 timeout"), (Dir::Tx, "timeout"), (Dir::Rx, "连接超时"), (Dir::Rx, "ETIMEDOUT")] {
            app.buf.push_line(dir, text.as_bytes().to_vec(), Encoding::Utf8);
        }
        for _ in 0..18 {
            app.buf.push_line(Dir::Rx, b"+CME ERROR: 10".to_vec(), Encoding::Utf8);
        }
        let (text, p) = report(&app, Plan::parse("检查当前串口日志有没有超时").unwrap());
        assert!(text.contains("**3**") && !text.contains("+CME"));
        assert_eq!(p.issues().map(|(id, _)| id).collect::<Vec<_>>(), vec![first, first + 2, first + 3]);
        let (_, all) = report(&app, p.follow_up("只看错误").unwrap());
        let (again, after) = report(&app, all.follow_up("只看超时").unwrap());
        assert_eq!(text, again);
        assert!(after.inspect_log_at(&mut app, first + 2));
        assert!(!after.inspect_log_at(&mut app, first + 4));
    }
    #[test]
    fn comparison_is_local_and_drills_down_into_the_exact_sessions() {
        let mut app = crate::app::studio::tests::fixture();
        app.s.port = "COM92".into();
        app.buf.clear();
        app.buf.push_line(Dir::Rx, b"+CSQ: 27,99".to_vec(), Encoding::Utf8);
        app.buf.push_line(Dir::Tx, b"ERROR".to_vec(), Encoding::Utf8);
        app.buf.push_rx(b"+CSQ: 18,99", Encoding::Utf8);
        let mut plan = Plan::parse("帮我对比一下主副页面的日志").unwrap();
        assert!(plan.gather_workspace_log(&mut app).is_err());
        app.goto_pane(Pane::Tool(Tool::Mqtt));
        app.buf.clear();
        app.buf.push_line(Dir::Rx, b"failed auth private payload".to_vec(), Encoding::Utf8);
        app.buf.push_line(Dir::Rx, b"private topic".to_vec(), Encoding::Utf8);
        app.open_side(Pane::Debug, None, true);
        let before = (app.session_slot, app.conn_gen, app.buf.total(), app.work.focus_side);
        plan.gather_workspace_log(&mut app).unwrap();
        let report = plan.run(None, None, &AtomicBool::new(false), |_| true).unwrap();
        assert!(report.retry.is_none());
        for text in ["MQTT", "Serial", "-59 dBm", "2 / 0 | 1 / 1", "| 1 | 0 |"] {
            assert!(report.text.contains(text), "{} {text}", report.text);
        }
        for text in ["private", "COM92", "-77 dBm"] {
            assert!(!report.text.contains(text));
        }
        let plan = report.executed;
        for (q, serial) in [("只看副页面", true), ("只看主页面", false), ("Side only", true), ("Main only", false)] {
            let mut single = plan.follow_up(q).unwrap();
            single.gather_workspace_log(&mut app).unwrap();
            assert!(single.log_anchor().is_some());
            let result = single.run(None, None, &AtomicBool::new(false), |_| true).unwrap();
            assert_eq!(result.text.contains("-59 dBm"), serial);
        }
        assert_eq!(before, (app.session_slot, app.conn_gen, app.buf.total(), app.work.focus_side));
        assert!(app.conn.is_none() && app.reconnect.is_none());
        assert!(plan.follow_up("刷新").unwrap().gather_workspace_log(&mut app).is_ok());
        app.conn_gen += 1;
        assert!(plan.follow_up("刷新").unwrap().gather_workspace_log(&mut app).is_err());
        assert!(plan.follow_up("只看主页面").unwrap().gather_workspace_log(&mut app).is_err());
        assert!(plan.follow_up("只看副页面").unwrap().gather_workspace_log(&mut app).is_ok());
    }
    #[test]
    fn log_comparison_requires_an_explicit_unquoted_request() {
        for text in ["请对比两路日志", "对比两边的日志", "比较这两路日志", "对比主窗口和副窗口的日志", "compare both logs"] {
            let p = Plan::parse(text).unwrap_or_else(|| panic!("{text}"));
            assert!(matches!(p.0.as_slice(), [Op::CompareLogs(_)]) && p.refreshable());
        }
        for text in [
            "不要对比两路日志",
            "翻译对比两路日志",
            "\"compare both logs\"",
            "对比两路日志然后切换到 COM5",
            "对比两个页面日志的方法",
            "对比两个文件",
        ] {
            assert!(!Plan::parse(text).is_some_and(|p| matches!(p.0.as_slice(), [Op::CompareLogs(_)])));
        }
    }
    #[test]
    fn split_log_scope_uses_the_visible_source_without_switching_or_sending() {
        let mut app = crate::app::studio::tests::fixture();
        app.s.port = "COM99".into();
        app.buf.push_line(Dir::Rx, b"+CSQ: 27,99".to_vec(), Encoding::Utf8);
        let serial = app.session_slot;
        app.goto_pane(Pane::Tool(Tool::Mqtt));
        app.buf.push_line(Dir::Rx, b"ERROR private-telemetry".to_vec(), Encoding::Utf8);
        app.open_side(Pane::Debug, None, true);
        let mqtt = app.session_slot;
        let before = (app.tx_bytes, app.rx_bytes, app.conn_gen, app.buf.total());
        for (q, serial_wanted) in [
            ("分析主页面日志", false),
            ("检查 MQTT 日志", false),
            ("Check side log", true),
            ("分析副页面日志", true),
            ("分析串口日志", true),
        ] {
            let mut plan = Plan::parse(q).unwrap();
            plan.gather_workspace_log(&mut app).unwrap();
            let report = plan.run(None, None, &AtomicBool::new(false), |_| true).unwrap();
            assert_eq!(report.text.contains("-59 dBm"), serial_wanted, "{q} {}", report.text);
            assert_eq!(report.text.contains("MQTT"), !serial_wanted);
            assert!(!report.text.contains("private-telemetry"));
            assert_eq!(app.session_slot, mqtt);
        }
        app.work.focus_side = true;
        assert_eq!(app.studio_session(), Ok(serial));
        for detailed in [false, true] {
            let (name, text) = app.recent_studio_log(detailed).unwrap();
            assert_eq!(name, "COM99");
            assert!(text.contains("+CSQ: 27,99") && !text.contains("private-telemetry"));
            assert_eq!(text.contains("-59 dBm"), detailed);
        }
        app.inspect_studio_recent();
        assert!(app.studio.evidence.has_rows());
        assert_eq!(app.session_slot, mqtt);
        let mut current = Plan::parse("分析当前日志").unwrap();
        current.gather_workspace_log(&mut app).unwrap();
        assert!(current.inspect_workspace_log(&mut app));
        assert_eq!(app.session_slot, mqtt);
        app.work.focus_side = false;
        assert_eq!(app.recent_studio_log(false).unwrap().0, "MQTT");
        assert!(!current.inspect_workspace_log(&mut app));
        assert!(current.gather_workspace_log(&mut app).is_err());
        app.work.focus_side = true;
        app.with_session(serial, |a| a.conn_gen += 1);
        assert!(!current.inspect_workspace_log(&mut app));
        assert_eq!(app.session_slot, mqtt);
        assert_eq!((app.tx_bytes, app.rx_bytes, app.conn_gen, app.buf.total()), before);
        assert!(app.conn.is_none() && app.reconnect.is_none());
    }
    #[test]
    fn two_visible_serial_sessions_require_a_pane_for_protocol_only_queries() {
        let mut app = crate::app::studio::tests::fixture();
        app.goto_pane(Pane::Debug);
        let slot = app.new_serial_log_slot();
        app.with_session(slot, |a| a.buf.push_line(Dir::Rx, b"ERROR".to_vec(), Encoding::Utf8));
        app.open_side(Pane::Serial(slot), None, true);
        assert!(Plan::parse("分析串口日志").unwrap().gather_workspace_log(&mut app).is_err());
        let mut plan = Plan::parse("分析副页日志").unwrap();
        plan.gather_workspace_log(&mut app).unwrap();
        assert!(plan.log_anchor().is_some());
        app.close_side();
        assert!(plan.gather_workspace_log(&mut app).is_err());
        assert!(!plan.inspect_workspace_log(&mut app));
    }
    #[test]
    fn rows_are_bounded_and_the_scope_never_falls_back_to_another_transport() {
        let mut app = crate::app::studio::tests::fixture();
        app.buf.push_line(Dir::Rx, b"+CSQ: 27,99".to_vec(), Encoding::Utf8);
        for _ in 0..ROWS {
            app.buf.push_line(Dir::Rx, b"OK".to_vec(), Encoding::Utf8);
        }
        let (text, p) = report(&app, Plan::parse("当前串口日志的信号质量").unwrap());
        assert!(!text.contains("-59 dBm") && text.contains("RX 300") && p.log_anchor().is_none());
        for q in ["分析当前 MQTT 日志", "查看 BLE 日志", "检查 TCP 日志", "分析udp日志"] {
            assert!(Plan::parse(q).unwrap().gather_log(&app).is_err(), "{q}");
        }
        for q in [
            "帮我检查当前串口数据有没有乱码",
            "最近的串口日志有没有错误",
            "分析当前日志",
            "统计一下调试日志",
            "summarize current log",
            "show recent serial errors",
        ] {
            assert!(matches!(Plan::parse(q).unwrap_or_else(|| panic!("{q}")).0.as_slice(), [Op::Log(_)]), "{q}");
        }
        for q in [
            "分析数据",
            "如何分析当前日志",
            "不要分析当前串口日志",
            "举例：分析当前日志",
            "把当前串口日志发给朋友",
            "分析当前日志并打开串口",
            "分析当前工程日志代码",
            "查看下载目录的日志文件",
        ] {
            assert!(!Plan::parse(q).is_some_and(|p| p.0.iter().any(|op| matches!(op, Op::Log(_)))), "{q}");
        }
    }
}
