//! Read-only observations from an already recorded, directional text
//! stream. No payload survives a row. Pairing is an estimate, never a
//! verdict that a modem worked or the transport lost bytes.
use super::evidence;
use crate::logbuf::Dir;
use std::fmt::Write;

#[derive(Default)]
pub(super) struct Trace {
    commands: u64,
    ok: u64,
    errors: u64,
    outstanding: u64,
    last_tx: Option<u64>,
    last_error: Option<u64>,
    single: Option<Pending>,
    ambiguous: u64,
    slowest: Option<(i64, u64, u64)>,
    missing_csq: u64,
    csq_row: Option<u64>,
    numeric: bool,
}

struct Pending {
    tx: u64,
    time: i64,
    csq: bool,
    sample: bool,
    switch: Option<bool>,
}

fn command(s: &str) -> bool {
    let Some(suffix) = s.get(2..).filter(|_| s[..2].eq_ignore_ascii_case("at")) else { return false };
    suffix.is_empty()
        || matches!(suffix.as_bytes()[0], b'+' | b'^' | b'&' | b'%' | b'#' | b'$')
        || ["i", "z", "e0", "e1", "q0", "q1", "v0", "v1", "h", "h0"].iter().any(|q| suffix.eq_ignore_ascii_case(q))
}

impl Trace {
    pub fn add(&mut self, row: u64, time: i64, dir: Dir, text: &str) {
        let text = text.trim();
        if text.is_empty() || text.contains(['\n', '\r']) {
            return;
        }
        if dir == Dir::Tx {
            if !command(text) {
                return;
            }
            self.commands += 1;
            self.outstanding += 1;
            self.last_tx = Some(row);
            if self.outstanding == 1 {
                self.single = Some(Pending {
                    tx: row,
                    time,
                    csq: text.eq_ignore_ascii_case("AT+CSQ"),
                    sample: false,
                    switch: if text.eq_ignore_ascii_case("ATV0") {
                        Some(true)
                    } else if text.eq_ignore_ascii_case("ATV1") || text.eq_ignore_ascii_case("ATZ") {
                        Some(false)
                    } else {
                        None
                    },
                });
            } else {
                // An extra TX before the final line makes attribution
                // ambiguous. Wait for the entire batch to drain.
                self.ambiguous += 1 + u64::from(self.single.take().is_some());
            }
            return;
        }
        if dir != Dir::Rx || self.outstanding == 0 {
            return;
        }
        if let Some(pending) = self.single.as_mut() {
            if pending.csq && text.starts_with("+CSQ:") && evidence::csq_with_level(text).is_some() {
                pending.sample = true;
            }
        }
        // A plain number is a data line in the default mode. Only a
        // visible, unambiguous ATV0 enables numeric result recognition.
        let numeric = self.numeric || self.single.as_ref().is_some_and(|p| p.switch == Some(true));
        let success = text.eq_ignore_ascii_case("OK") || numeric && text == "0";
        if success {
            self.ok += 1;
        } else if numeric && matches!(text, "3" | "4" | "6" | "7" | "8")
            || ["ERROR", "NO CARRIER", "NO ANSWER", "NO DIALTONE", "BUSY"].iter().any(|v| text.eq_ignore_ascii_case(v))
            || text.get(..11).is_some_and(|p| p.eq_ignore_ascii_case("+CME ERROR:") || p.eq_ignore_ascii_case("+CMS ERROR:"))
        {
            self.errors += 1;
            self.last_error = Some(row);
        } else {
            return;
        }
        self.outstanding -= 1;
        if let Some(sent) = self.single.take() {
            if success {
                if let Some(numeric) = sent.switch {
                    self.numeric = numeric;
                }
            }
            if sent.csq && success && !sent.sample {
                self.missing_csq += 1;
                self.csq_row = Some(sent.tx);
            }
            if let Some(ms) = time.checked_sub(sent.time).filter(|&ms| ms >= 0) {
                if self.slowest.is_none_or(|(old, ..)| ms > old) {
                    self.slowest = Some((ms, sent.tx, row));
                }
            }
        }
    }
    pub fn compare(&self) -> [u64; 4] {
        [self.commands, self.errors, self.outstanding, self.missing_csq]
    }
    pub fn anchor(&self) -> Option<u64> {
        self.csq_row
            .or(self.last_error)
            .or(self.last_tx.filter(|_| self.outstanding != 0))
            .or(self.slowest.map(|g| g.2))
            .or(self.last_tx)
    }
    pub fn write(&self, out: &mut String, zh: bool, explicit: bool) {
        let lang = |a: &'static str, b: &'static str| if zh { a } else { b };
        if self.commands == 0 {
            if explicit {
                out.push_str(lang("- 没有识别到已发送的 AT 文本指令。\n", "- No supported text AT transmissions were detected.\n"));
            }
            return;
        }
        let _ = writeln!(
            out,
            "- AT TX {} · OK {} · {} {} · {} {}",
            self.commands,
            self.ok,
            lang("失败", "Failures"),
            self.errors,
            lang("未见结束行", "No final line"),
            self.outstanding
        );
        if let Some((ms, a, b)) = self.slowest {
            let _ = writeln!(out, "- {} · {ms} ms (L{} → L{})", lang("最长 AT 应答估时", "Longest estimated AT response"), a + 1, b + 1);
        }
        if self.ambiguous > 0 {
            let _ = writeln!(out, "- {} · {}", lang("连续发送，未估算耗时", "Overlapping requests excluded from timing"), self.ambiguous);
        }
        if let Some(row) = self.csq_row {
            let _ = writeln!(
                out,
                "- AT+CSQ · {} {} (L{})",
                lang("收到 OK 未见有效信号行", "OK without a valid signal row"),
                self.missing_csq,
                row + 1
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn numeric_rows_need_an_observed_successful_mode_change() {
        let mut trace = Trace::default();
        for (i, (dir, text)) in [
            (Dir::Tx, "AT+CIMI"),
            (Dir::Rx, "0"),
            (Dir::Rx, "4"),
            (Dir::Rx, "OK"),
            (Dir::Tx, "ATV0"),
            (Dir::Rx, "ERROR"),
            (Dir::Tx, "AT"),
            (Dir::Rx, "4"),
            (Dir::Rx, "OK"),
            (Dir::Tx, "ATV0"),
            (Dir::Rx, "0"),
            (Dir::Tx, "AT+CSQ"),
            (Dir::Rx, "+CSQ: 27,99"),
            (Dir::Rx, "0"),
            (Dir::Tx, "ATI"),
            (Dir::Rx, "4"),
            (Dir::Tx, "ATV1"),
            (Dir::Rx, "OK"),
            (Dir::Tx, "AT"),
            (Dir::Rx, "0"),
        ]
        .into_iter()
        .enumerate()
        {
            trace.add(i as u64, i as i64, dir, text);
        }
        assert_eq!(trace.compare(), [8, 2, 1, 0]);
        assert_eq!(trace.ok, 5);
        assert!(!trace.numeric);
        assert_eq!(trace.ambiguous, 0);
    }
    #[test]
    fn at_trace_pairs_only_one_unambiguous_tx_and_visible_rx_final() {
        let mut s = Trace::default();
        for (index, (time, dir, text)) in [
            (0, Dir::Rx, "OK"),
            (0, Dir::Tx, "attention"),
            (10, Dir::Tx, "at+CSQ\r\n"),
            (15, Dir::Rx, "AT+CSQ"),
            (17, Dir::Rx, "+CSQ: 27,99"),
            (31, Dir::Rx, "OK"),
            (50, Dir::Tx, "AT+CSQ"),
            (60, Dir::Rx2, "+CSQ: 27,99"),
            (61, Dir::Sys, "OK"),
            (83, Dir::Rx, "OK"),
            (93, Dir::Tx, "ATI"),
            (99, Dir::Rx, "+CMS ERROR: 12"),
            (100, Dir::Tx, "AT+PIN=private"),
            (105, Dir::Tx, "AT"),
            (147, Dir::Rx, "ERROR"),
            (1000, Dir::Rx, "OK"),
            (1100, Dir::Tx, "AT"),
            (1010, Dir::Rx, "OK"),
            (1150, Dir::Tx, "ATZ"),
        ]
        .into_iter()
        .enumerate()
        {
            s.add(index as u64, time, dir, text);
        }
        assert_eq!((s.commands, s.ok, s.errors, s.outstanding, s.ambiguous), (7, 4, 2, 1, 2));
        assert_eq!(s.slowest, Some((33, 6, 9)));
        assert_eq!(s.missing_csq, 1);
        assert_eq!(s.anchor(), Some(6));
        let mut report = String::new();
        s.write(&mut report, false, true);
        assert!(report.contains("L7 → L10") && !report.contains("private") && !report.contains("PIN"));
    }
}
