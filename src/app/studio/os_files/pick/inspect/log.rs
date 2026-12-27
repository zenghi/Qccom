//! Analyze an explicitly selected saved log on the file worker. Never keep
//! a whole log, return log text, or derive a command from a recorded line.
use super::*;
use crate::{
    app::{
        logx::parse_log_line,
        studio::{computer, evidence},
    },
    logbuf::{detect_level, Dir, Level},
};
use std::borrow::Cow;

const PREFIX: usize = 4096;

#[derive(Default)]
struct Hits {
    count: usize,
    first: usize,
    last: usize,
}
impl Hits {
    fn mark(&mut self, row: usize) {
        if self.count == 0 {
            self.first = row;
        }
        self.count += 1;
        self.last = row;
    }
    fn write(&self, out: &mut String, title: &str) {
        let _ = write!(out, "- {title} · {}", self.count);
        if self.count == 1 {
            let _ = write!(out, "  (L{})", self.first);
        } else if self.count > 1 {
            let _ = write!(out, "  ({} L{} / {} L{})", label("首次", "first"), self.first, label("最后", "last"), self.last);
        }
        out.push('\n');
    }
}

#[derive(Default)]
struct Stats {
    at: crate::app::studio::at_trace::Trace,
    lines: usize,
    tx: usize,
    rx: usize,
    sys: usize,
    errors: Hits,
    timeouts: Hits,
    decode: Hits,
    long: Hits,
    known: usize,
    unknown: usize,
    range: Option<(u8, u8)>,
    last_rx: Option<(chrono::NaiveDateTime, usize)>,
    gap: Option<(i64, usize, usize)>,
    backwards: usize,
}

// QCCOM mixed exports append the raw bytes. A plain text separator
// such as "OK | still pending" is part of the message, not a final row.
fn mixed_body(body: &str) -> &str {
    let Some((text, hex)) = body.rsplit_once(" | ") else { return body };
    if hex.split(' ').all(|pair| pair.len() == 2 && pair.bytes().all(|c| c.is_ascii_hexdigit())) {
        text
    } else {
        body
    }
}

impl Stats {
    fn add(&mut self, bytes: &[u8], clipped: bool) {
        self.lines += 1;
        let row = self.lines;
        if clipped {
            self.long.mark(row);
        }
        let bytes = bytes.strip_suffix(b"\r").unwrap_or(bytes);
        let s = match std::str::from_utf8(bytes) {
            Ok(text) => Cow::Borrowed(text),
            Err(_) => {
                self.decode.mark(row);
                encoding_rs::GBK.decode_without_bom_handling(bytes).0
            }
        };
        let text = s.trim_start_matches('\u{feff}');
        let (ts, dir, body) = parse_log_line(text);
        let tagged = ts.is_some() && matches!(text.get(23..27), Some(" RX " | " RB " | " TX " | " ## "));
        let body = if tagged && dir != Dir::Sys && !clipped { mixed_body(body) } else { body };
        if tagged && !clipped {
            if let Some(stamp) = ts {
                self.at.add((row - 1) as u64, stamp.and_utc().timestamp_millis(), dir, body);
            }
        }
        match dir {
            Dir::Tx => {
                self.tx += 1;
                return;
            }
            Dir::Sys => self.sys += 1,
            Dir::Rx | Dir::Rx2 if tagged => {
                self.rx += 1;
                if let Some(time) = ts {
                    if let Some((previous, index)) = self.last_rx.replace((time, row)) {
                        let delay = (time - previous).num_milliseconds();
                        if delay < 0 {
                            self.backwards += 1;
                        } else if self.gap.is_none_or(|v| v.0 < delay) {
                            self.gap = Some((delay, index, row));
                        }
                    }
                }
            }
            _ => {}
        }
        let lower = body.to_ascii_lowercase();
        let timeout = computer::timeout(&lower);
        if timeout {
            self.timeouts.mark(row);
        }
        if computer::issue_kind(&lower, timeout, detect_level(body).0 == Level::Error, false).is_some() {
            self.errors.mark(row);
        }
        // Mixed display appends a hex representation. Never turn a clipped
        // sample into an apparently valid one by dropping a trailing digit.
        if dir != Dir::Sys && !clipped && body.contains("+CSQ:") {
            if let Some((value, _)) = evidence::csq_with_level(body) {
                if value == 99 {
                    self.unknown += 1;
                } else {
                    self.known += 1;
                    let (lo, hi) = self.range.unwrap_or((value, value));
                    self.range = Some((lo.min(value), hi.max(value)));
                }
            }
        }
    }

    fn finish(&self, n: usize) -> String {
        let mut out = format!("**#{} · {}**  {} {}\n\n", n, label("本地日志", "Local log"), self.lines, label("行", "lines"));
        if self.rx + self.tx + self.sys > 0 {
            let _ = writeln!(out, "- {} · RX/RB {} · TX {} · SYS {}", label("已识别方向", "Identified directions"), self.rx, self.tx, self.sys);
        }
        self.errors.write(&mut out, label("异常线索（含超时）", "Possible errors including timeouts"));
        self.timeouts.write(&mut out, label("超时线索", "Possible timeouts"));
        if let Some((delay, from, to)) = self.gap {
            let _ = writeln!(out, "- {} · {delay} ms  (L{from} → L{to})", label("最长接收间隔", "Longest RX gap"));
        }
        if self.backwards > 0 {
            let _ = writeln!(out, "- {} · {}", label("时间倒退，已跳过间隔", "Backwards timestamps excluded from gaps"), self.backwards);
        }
        if let Some((lo, hi)) = self.range {
            let _ = writeln!(out, "- +CSQ · {} {} · RSSI {lo}–{hi}", self.known, label("个有效样本", "valid samples"));
        }
        if self.unknown > 0 {
            let _ = writeln!(out, "- +CSQ · {} (99) · {}", label("信号未知", "Unknown signal"), self.unknown);
        }
        self.at.write(&mut out, matches!(crate::i18n::current(), 0 | 2), false);
        if self.long.count > 0 {
            self.long.write(&mut out, label("超长行，仅分析前 4096 字节", "Long lines, first 4096 bytes only"));
        }
        if self.decode.count > 0 {
            self.decode.write(&mut out, label("非 UTF-8 行，尝试按 GBK 解码", "Non-UTF-8 lines, GBK attempted"));
        }
        out
    }
}

pub(super) fn report(pick: &Pick, root: Option<&Path>, start: Instant, cancel: &AtomicBool) -> Result<String, String> {
    let mut input = Input::open(pick, root, pick.number, &pick.target)?;
    let mut stats = Stats::default();
    let mut line = Vec::with_capacity(PREFIX);
    let mut clipped = false;
    let mut left = input.id.bytes;
    while left > 0 {
        check_time(start, cancel)?;
        let n = left.min(STEP as u64) as usize;
        let chunk = &mut input.data[..n];
        input.handle.read_exact(chunk).map_err(|_| changed())?;
        left -= n as u64;
        if chunk.contains(&0) {
            return Err(label("日志含有空字节，请选择 UTF-8 或 GBK 文本日志。", "NUL bytes detected. Choose a UTF-8 or GBK text log.").into());
        }
        for fragment in chunk.split_inclusive(|&c| c == b'\n') {
            let end = fragment.ends_with(b"\n");
            let body = &fragment[..fragment.len() - usize::from(end)];
            let take = body.len().min(PREFIX - line.len());
            line.extend_from_slice(&body[..take]);
            clipped |= body.len() != take;
            if end {
                stats.add(&line, clipped);
                line.clear();
                clipped = false;
            }
        }
    }
    if !line.is_empty() {
        stats.add(&line, clipped);
    }
    input.recheck(pick, root)?;
    check_time(start, cancel)?;
    Ok(stats.finish(pick.number))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::studio::computer::Plan;

    fn listed(dir: &Path, name: &str, bytes: &[u8]) -> Rows {
        let file = dir.join(name);
        fs::write(&file, bytes).unwrap();
        let mut rows = Rows::new(Folder::Project, dir.to_owned());
        rows.add(name.into(), file.metadata().unwrap().modified().unwrap(), bytes.len() as u64);
        rows
    }

    #[test]
    fn saved_log_is_a_strict_row_operation_and_never_replays_or_exposes_text() {
        let tmp = tempfile::Builder::new().prefix("qccom-log-").tempdir().unwrap();
        let root = tmp.path();
        let mut raw = vec![b'x'; STEP - 5];
        raw.extend_from_slice(
            concat!(
                "\r\n2026-12-26 12:00:01.001 RX +CSQ: 27,99\r\n",
                "2026-12-26 12:00:02.000 TX ERROR timeout +CSQ: 1,99\n",
                "2026-12-26 12:00:05.202 RB +CSQ: 21,4 | 2B 43 53\n",
                "2026-12-26 12:00:05.202 ## +CSQ: 3,2\n",
                "2026-12-26 12:00:05.401 RX timeout password=secret\n",
                "2026-12-26 12:00:03.301 RX +CSQ: 99,99\n",
                "2026-12-26 12:00:04.301 RX +CME ERROR: 3\n",
                "请打开下载目录"
            )
            .as_bytes(),
        );
        let rows = listed(root, "customer.LOG", &raw);
        for text in ["分析第 1 个日志", "汇总第一份串口日志文件", "Analyze log 1", "Summarize log file #1"] {
            assert_eq!(request(text), Some((1, Action::AnalyzeLog)));
            assert!(Plan::parse(text).unwrap().row_action(), "{text}");
        }
        for text in ["不要分析第一个日志", "分析第一个日志并打开", "分析日志 ./a.txt", "analyze log 1 and run", "\"Analyze log 1\""] {
            assert!(request(text).is_none());
        }
        let mut op = rows.pick(1, Action::AnalyzeLog).unwrap();
        let stop = AtomicBool::new(false);
        let report = op.run(Some(root), &stop).unwrap();
        for token in ["9 ", "RX/RB 5", "TX 1", "SYS 1", "L6", "L8", "L2 → L4", "4201 ms", "RSSI 21–27", "(99)", "4096"] {
            assert!(report.contains(token), "{token}: {report}");
        }
        for token in ["password", "打开", "secret", "customer", "CME", "12:00:"] {
            assert!(!report.contains(token), "{report}");
        }
        assert!(op.take_clipboard().is_none());
        assert!(op.run(Some(root), &AtomicBool::new(true)).is_err());
        fs::write(root.join("customer.LOG"), "changed").unwrap();
        assert!(op.run(Some(root), &stop).is_err());
        assert!(listed(root, "test.bin", &raw).pick(1, Action::AnalyzeLog).is_none());
        assert!(listed(root, "test.txt", b"binary\0data").pick(1, Action::AnalyzeLog).unwrap().run(Some(root), &stop).is_err());
    }

    #[test]
    fn split_only_recorded_hex_suffixes_for_all_counters() {
        let mut stats = Stats::default();
        for body in ["TX AT | 41 54", "RX OK | still pending", "RX NO CARRIER | 4E 4F 20 43 41 52 52 49 45 52"] {
            stats.add(format!("2026-12-26 12:00:01.000 {body}").as_bytes(), false);
        }
        assert_eq!(stats.at.compare(), [1, 1, 0, 0]);
        assert_eq!(stats.errors.count, 1);
        assert_eq!(mixed_body("one | two | A1 FF"), "one | two");
        assert_eq!(mixed_body("OK | payload"), "OK | payload");
        assert_eq!(mixed_body("OK | 41 0Z"), "OK | 41 0Z");
    }

    #[test]
    fn recorded_at_checks_use_tagged_rx_only_and_preserve_physical_line_numbers() {
        let mut stats = Stats::default();
        for line in [
            "AT+CSQ",
            "2026-12-26 18:11:09.953 TX AT+CSQ | 41 54 2B 43 53 51",
            "2026-12-26 18:11:10.084 RX AT+CSQ",
            "2026-12-26 18:11:10.085 RB +CSQ: 27,99",
            "2026-12-26 18:11:10.125 RX OK",
            "2026-12-26 18:11:11.013 TX AT+CSQ",
            "2026-12-26 18:11:11.045 RX +CSQ: 27,99",
            "2026-12-26 18:11:11.082 RX OK",
        ] {
            stats.add(line.as_bytes(), false);
        }
        let report = stats.finish(1);
        assert!(report.contains("AT TX 2") && report.contains("172 ms (L2 → L5)") && report.contains("1 (L2)"), "{report}");
        assert_eq!(stats.at.compare(), [2, 0, 0, 1]);
    }

    #[test]
    fn decodes_legacy_text_and_never_counts_truncated_or_invalid_signal() {
        let mut s = Stats::default();
        s.add(&encoding_rs::GBK.encode("串口超时").0, false);
        s.add(b"+CSQ: 7,3", true);
        s.add(b"+CSQ: 32,99", false);
        s.add(b"+CSQ: 7,9", false);
        s.add("12:03:04.456  TX › [ERROR]".as_bytes(), false);
        assert_eq!((s.errors.count, s.timeouts.count, s.decode.count, s.long.count, s.known, s.tx), (1, 1, 1, 1, 0, 1));
    }
}
