//! Terminal snapshots retain their text. Comparison works with borrowed keys
//! and produces only indices into the two original snapshots.
use std::collections::HashMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Row {
    pub(super) a: Option<usize>,
    pub(super) b: Option<usize>,
    pub(super) changed: bool,
}

fn two(s: &[u8]) -> Option<u8> {
    let [a, b] = *s.first_chunk::<2>()?;
    (a.is_ascii_digit() && b.is_ascii_digit()).then(|| (a - b'0') * 10 + b - b'0')
}

// Accept only a complete wall-clock prefix, optionally dated or bracketed.
// Never strip uptime counters, bare timestamps, payload digits or embedded clocks.
fn timestamp_body(line: &str) -> Option<&str> {
    let bracket = line.starts_with('[');
    let mut s = &line.as_bytes()[usize::from(bracket)..];
    if matches!(s.get(4), Some(b'-' | b'/')) {
        let date = s.first_chunk::<11>()?;
        if date[4] != date[7] || !matches!(date[10], b' ' | b'T') {
            return None;
        }
        let year = u16::from(two(date)?) * 100 + u16::from(two(&date[2..])?);
        let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
        let days = match two(&date[5..])? {
            2 => {
                if leap {
                    29
                } else {
                    28
                }
            }
            4 | 6 | 9 | 11 => 30,
            1..=12 => 31,
            _ => return None,
        };
        if year == 0 || !(1..=days).contains(&two(&date[8..])?) {
            return None;
        }
        s = &s[11..];
    }
    let time = s.first_chunk::<8>()?;
    if time[2] != b':' || time[5] != b':' || two(time)? > 23 || two(&time[3..])? > 59 || two(&time[6..])? > 59 {
        return None;
    }
    s = &s[8..];
    if matches!(s.first(), Some(b'.' | b',')) {
        let count = s[1..].iter().take(10).take_while(|b| b.is_ascii_digit()).count();
        if !(1..=9).contains(&count) {
            return None;
        }
        s = &s[1 + count..];
    }
    match s.first() {
        Some(b'Z') => s = &s[1..],
        Some(b'+' | b'-') if s.get(3) == Some(&b':') && two(&s[1..])? <= 23 && two(&s[4..])? <= 59 => s = &s[6..],
        _ => {}
    }
    if bracket {
        s = s.strip_prefix(b"]")?;
    }
    if matches!(s.first(), Some(b' ' | b'\t')) {
        s = &s[1..];
    } else if !bracket {
        return None;
    }
    // All bytes consumed above are ASCII, so this is an original UTF-8 boundary.
    let body = &line[line.len() - s.len()..];
    (!body.trim_start().is_empty()).then_some(body)
}

pub(super) fn key(line: &str, ignore: bool) -> &str {
    if ignore {
        timestamp_body(line).unwrap_or(line)
    } else {
        line
    }
}

// Sample only if an unusually large capture contains a huge number of tiny
// lines. Check uniqueness on both complete sides, not just among samples.
const MAX_ANCHORS: usize = 8192;
const SMALL_GRID: usize = 256 * 1024;
const TOTAL_GRID: usize = 2 * 1024 * 1024;

fn anchors(a: &[String], b: &[String], ignore: bool) -> Vec<(usize, usize)> {
    let mut candidates = HashMap::new();
    let stride = a.len().div_ceil(MAX_ANCHORS).max(1);
    for (i, s) in a.iter().enumerate().step_by(stride) {
        let k = key(s, ignore);
        if !k.trim().is_empty() {
            candidates.insert(k, (i, None));
        }
    }
    for (i, s) in a.iter().enumerate() {
        let k = key(s, ignore);
        if candidates.get(k).is_some_and(|&(x, _)| x != i) {
            candidates.remove(k);
        }
    }
    for (j, s) in b.iter().enumerate() {
        let k = key(s, ignore);
        if let Some((_, pos)) = candidates.get_mut(k) {
            if pos.replace(j).is_some() {
                candidates.remove(k);
            }
        }
    }
    // A longest increasing subsequence of unique matches preserves both orders.
    let mut pairs: Vec<_> = candidates.into_values().filter_map(|(x, y)| Some((x, y?))).collect();
    pairs.sort_unstable();
    let mut tails: Vec<usize> = vec![];
    let mut previous = Vec::with_capacity(pairs.len());
    for (idx, &(_, y)) in pairs.iter().enumerate() {
        let at = tails.partition_point(|&p| pairs[p].1 < y);
        previous.push(if at == 0 { None } else { Some(tails[at - 1]) });
        if at == tails.len() {
            tails.push(idx);
        } else {
            tails[at] = idx;
        }
    }
    let mut chain = Vec::with_capacity(tails.len());
    let mut cur = tails.last().copied();
    while let Some(i) = cur {
        chain.push(pairs[i]);
        cur = previous[i];
    }
    chain.reverse();
    chain
}

// A replacement can have inserted warnings next to it. Compare short, borrowed
// signatures only to locate the gaps; equality still uses the full original key.
#[derive(Clone, Copy)]
struct Signature<'a> {
    prefix: &'a [u8],
    kind: &'a [u8],
    field: &'a [u8],
}

impl<'a> Signature<'a> {
    fn new(line: &'a String) -> Self {
        let bytes = key(line, true).as_bytes();
        let prefix = bytes[..bytes.len().min(96)].trim_ascii_start();
        let kind = prefix.split(u8::is_ascii_whitespace).next().unwrap_or_default();
        let field = prefix
            .iter()
            .position(|&b| matches!(b, b':' | b'='))
            .and_then(|end| prefix[..end].trim_ascii_end().rsplit(u8::is_ascii_whitespace).next())
            .unwrap_or_default();
        Self { prefix, kind, field }
    }

    fn affinity(self, other: Self) -> usize {
        let common = self.prefix.iter().zip(other.prefix).take_while(|(a, b)| a == b).count();
        let same_kind = !self.kind.is_empty() && self.kind == other.kind;
        let same_field = !self.field.is_empty() && self.field == other.field;
        common.saturating_sub(1) + 32 * usize::from(same_kind) + 160 * usize::from(same_field)
    }
}

struct Diff<'a> {
    a: &'a [String],
    b: &'a [String],
    ignore: bool,
    i: usize,
    j: usize,
    work: usize,
    rows: Vec<Row>,
}

impl Diff<'_> {
    fn equal(&self, i: usize, j: usize) -> bool {
        key(&self.a[i], self.ignore) == key(&self.b[j], self.ignore)
    }

    // Choose a monotone pairing from the shorter run into the longer one.
    // The DP column is the number of one-sided gaps used so far; ties pair
    // immediately. The same plan therefore works in either comparison direction.
    fn through(&mut self, x: usize, y: usize) {
        let n = x - self.i;
        let m = y - self.j;
        if n != m && n.min(m) > 0 && n.max(m) <= 64 {
            let stride = n.abs_diff(m) + 1;
            let cells = n.min(m) * stride;
            // One signature comparison costs more than an interned LCS cell.
            if cells * 32 <= self.work {
                self.work -= cells * 32;
                let a = &self.a[self.i..x];
                let b = &self.b[self.j..y];
                let (short, long) = if n < m { (a, b) } else { (b, a) };
                let long: Vec<_> = long.iter().map(Signature::new).collect();
                let mut best = vec![0; stride];
                let mut skip = vec![false; cells];
                for i in (0..short.len()).rev() {
                    let sig = Signature::new(&short[i]);
                    for k in (0..stride).rev() {
                        let paired = best[k] + sig.affinity(long[i + k]);
                        if k + 1 < stride && best[k + 1] > paired {
                            best[k] = best[k + 1];
                            skip[i * stride + k] = true;
                        } else {
                            best[k] = paired;
                        }
                    }
                }
                let mut k = 0;
                for i in 0..n.min(m) {
                    while skip[i * stride + k] {
                        self.emit(self.i + usize::from(n > m), self.j + usize::from(m > n));
                        k += 1;
                    }
                    self.emit(self.i + 1, self.j + 1);
                }
            }
        }
        self.emit(x, y);
    }

    fn emit(&mut self, x: usize, y: usize) {
        while self.i < x || self.j < y {
            let changed = self.i == x || self.j == y || !self.equal(self.i, self.j);
            self.rows.push(Row {
                a: (self.i < x).then_some(self.i),
                b: (self.j < y).then_some(self.j),
                changed,
            });
            self.i += usize::from(self.i < x);
            self.j += usize::from(self.j < y);
        }
    }

    fn trim_edges(&mut self, x: usize, y: usize) -> (usize, usize) {
        while self.i < x && self.j < y && self.equal(self.i, self.j) {
            self.through(self.i + 1, self.j + 1);
        }
        let (mut end_a, mut end_b) = (x, y);
        while self.i < end_a && self.j < end_b && self.equal(end_a - 1, end_b - 1) {
            end_a -= 1;
            end_b -= 1;
        }
        (end_a, end_b)
    }

    fn gap(&mut self, x: usize, y: usize) {
        let (end_a, end_b) = self.trim_edges(x, y);
        let n = end_a - self.i;
        let m = end_b - self.j;
        if n > 0 && m > 0 {
            let cells = (n + 1).saturating_mul(m + 1);
            if cells <= self.work.min(SMALL_GRID) && n.max(m) <= 2048 {
                self.work -= cells;
                self.exact(n, m);
            } else {
                self.resync(end_a, end_b);
            }
        }
        self.through(end_a, end_b);
        self.through(x, y);
    }

    // Exact LCS in small windows. Intern strings so long repeated terminal rows
    // are not rescanned at every grid cell. Nonblank matches break ties.
    fn exact(&mut self, n: usize, m: usize) {
        let (x, y) = (self.i, self.j);
        let mut ids = HashMap::new();
        let mut right = Vec::with_capacity(m);
        for row in &self.b[y..y + m] {
            let id = ids.len() + 1;
            right.push(*ids.entry(key(row, self.ignore)).or_insert(id));
        }
        let mut left = vec![0; n];
        let mut scores = vec![0_u32; (n + 1) * (m + 1)];
        for i in (0..n).rev() {
            let k = key(&self.a[x + i], self.ignore);
            let id = ids.get(k).copied().unwrap_or(0);
            left[i] = id;
            let weight = n.min(m) as u32 + 1 + u32::from(!k.trim().is_empty());
            for j in (0..m).rev() {
                let idx = i * (m + 1) + j;
                scores[idx] = if id == right[j] { scores[idx + m + 2] + weight } else { scores[idx + 1].max(scores[idx + m + 1]) };
            }
        }
        let (mut i, mut j) = (0, 0);
        while i < n && j < m {
            let idx = i * (m + 1) + j;
            if left[i] == right[j] {
                self.through(x + i, y + j);
                self.through(x + i + 1, y + j + 1);
                i += 1;
                j += 1;
            } else if scores[idx + 1] > scores[idx + m + 1] {
                j += 1;
            } else {
                i += 1;
            }
        }
    }

    // A huge window without unique landmarks (for example a repeated prompt)
    // uses bounded local resynchronization, never a quadratic matrix.
    fn resync(&mut self, x: usize, y: usize) {
        while self.i < x && self.j < y {
            let (i, j) = (self.i, self.j);
            let mut next = (i + 1, j + 1);
            if !self.equal(i, j) {
                // For repeated lines prefer a one-sided gap on the longer
                // side. Otherwise favor a replacement over a spurious shift.
                for d in 1..=12 {
                    let same = i + d < x && j + d < y && self.equal(i + d, j + d);
                    if i + d < x && (x - i > y - j || !same) && self.equal(i + d, j) {
                        next = (i + d, j);
                        break;
                    }
                    if j + d < y && (y - j > x - i || !same) && self.equal(i, j + d) {
                        next = (i, j + d);
                        break;
                    }
                    if same {
                        break;
                    }
                }
            }
            self.through(next.0, next.1);
        }
    }
}

pub(super) fn align(a: &[String], b: &[String], ignore_timestamps: bool) -> Vec<Row> {
    let mut diff = Diff {
        a,
        b,
        ignore: ignore_timestamps,
        i: 0,
        j: 0,
        work: TOTAL_GRID,
        rows: Vec::with_capacity(a.len().max(b.len())),
    };
    let (end_a, end_b) = diff.trim_edges(a.len(), b.len());
    let (start_a, start_b) = (diff.i, diff.j);
    let (n, m) = (end_a - start_a, end_b - start_b);
    if (n + 1).saturating_mul(m + 1) > SMALL_GRID && n > 0 && m > 0 {
        for (x, y) in anchors(&a[start_a..end_a], &b[start_b..end_b], ignore_timestamps) {
            let (x, y) = (x + start_a, y + start_b);
            diff.gap(x, y);
            diff.through(x + 1, y + 1);
        }
    }
    diff.gap(end_a, end_b);
    diff.through(a.len(), b.len());
    diff.rows
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lines(values: &[&str]) -> Vec<String> {
        values.iter().map(|&s| s.to_string()).collect()
    }

    fn check(a: &[String], b: &[String], ignore: bool) -> Vec<Row> {
        let rows = align(a, b, ignore);
        assert!(rows.iter().filter_map(|r| r.a).eq(0..a.len()));
        assert!(rows.iter().filter_map(|r| r.b).eq(0..b.len()));
        for row in &rows {
            assert!(row.a.is_some() || row.b.is_some());
            assert_eq!(
                row.changed,
                match (row.a, row.b) {
                    (Some(i), Some(j)) => key(&a[i], ignore) != key(&b[j], ignore),
                    _ => true,
                }
            );
        }
        rows
    }

    #[test]
    fn warning_next_to_changed_at_reply_is_not_the_replacement() {
        let a = lines(&["[10:42:01.120]  MODEM   +CPIN: READY", "[10:42:01.260]  MODEM   +CSQ: 27,99", "[10:42:01.351]  MODEM   +CREG: 0,1"]);
        let b = lines(&[
            "[11:07:12.120]  MODEM   +CPIN: READY",
            "[11:07:12.150]  WARN    antenna not detected",
            "[11:07:12.260]  MODEM   +CSQ: 7,99",
            "[11:07:12.351]  MODEM   +CREG: 0,1",
        ]);
        let rows = check(&a, &b, true);
        assert_eq!(
            rows,
            [
                Row {
                    a: Some(0),
                    b: Some(0),
                    changed: false
                },
                Row { a: None, b: Some(1), changed: true },
                Row {
                    a: Some(1),
                    b: Some(2),
                    changed: true
                },
                Row {
                    a: Some(2),
                    b: Some(3),
                    changed: false
                },
            ]
        );
        let reverse = check(&b, &a, true);
        assert_eq!(reverse, rows.iter().map(|r| Row { a: r.b, b: r.a, changed: r.changed }).collect::<Vec<_>>());
    }

    #[test]
    fn multiple_changes_choose_fields_over_shared_severity() {
        let a = lines(&["INFO speed=100", "INFO link=up", "INFO retry=0"]);
        let b = lines(&["INFO reason=timeout", "INFO speed=10", "INFO link=down", "WARN waiting", "INFO retry=1", "end"]);
        let rows = check(&a, &b, false);
        assert_eq!(rows.iter().map(|r| r.a).collect::<Vec<_>>(), [None, Some(0), Some(1), None, Some(2), None]);
        let reverse = check(&b, &a, false);
        assert_eq!(rows.iter().map(|r| r.a).collect::<Vec<_>>(), reverse.iter().map(|r| r.b).collect::<Vec<_>>());
    }

    #[test]
    fn insert_delete_edit_and_repeated_blank_lines() {
        let a = lines(&["Boot", "", "", "old", "ready", "gone", "Switch>"]);
        let b = lines(&["Boot", "added", "", "", "new", "ready", "Switch>"]);
        let rows = check(&a, &b, false);
        let edits = rows.iter().filter(|r| r.changed).map(|r| (r.a, r.b)).collect::<Vec<_>>();
        assert_eq!(edits, [(None, Some(1)), (Some(3), Some(4)), (Some(5), None)]);
        let blanks = lines(&["", "", ""]);
        assert_eq!(check(&[], &[], false), []);
        assert_eq!(check(&blanks, &[], true).len(), 3);
        assert_eq!(check(&[], &blanks, false).len(), 3);
        assert_eq!(check(&blanks, &blanks[..2], false).iter().filter(|r| r.changed).count(), 1);
    }

    #[test]
    fn only_a_real_leading_clock_with_payload_can_be_ignored() {
        for stamp in [
            "12:34:56 ",
            "[07:08:09.123]",
            "2024-02-29 23:59:59,000 ",
            "[2026/12/12 10:00:00] ",
            "2026-12-12T12:00:00.000003Z ",
            "2026-12-12T09:01:02+08:00\t",
        ] {
            let line = format!("{stamp}温度 42");
            assert_eq!(key(&line, true), "温度 42");
            assert_eq!(key(&line, false), line);
        }
        for body in [
            "",
            "+CSQ: 27,99",
            "4600123456789",
            "12:34:56",
            "12:34:56.456 ",
            "[12:34:56]",
            "5:34:56 log",
            "[123.456] log",
            "12:34:567",
            "payload 12:34:56 E",
            "2023-02-29 13:01:00 invalid",
            "[12:65:01] invalid",
            "13:15:60 invalid",
            "24:00:00 invalid",
            "12:10:10.1234567890 long",
            "中文:测试",
            "xx:xx:xx x",
            "[12:34:56 body",
            "12:34:56+08:",
        ] {
            assert_eq!(key(body, true), body);
        }
        assert_eq!(key("[11:59:10]   indented", true), "  indented");
    }

    #[test]
    fn ignore_clocks_preserves_original_text_and_at_payload_changes() {
        let a = lines(&["[01:00:00] +CSQ: 27,99", "[01:00:00] OK", "time 10:11:12", "460000000000001"]);
        let b = lines(&["[01:00:01] +CSQ: 28,99", "[01:00:01] OK", "time 10:11:13", "460000000000002"]);
        let source = (a.clone(), b.clone());
        assert!(check(&a, &b, false).iter().all(|r| r.changed));
        assert_eq!(check(&a, &b, true).iter().map(|r| r.changed).collect::<Vec<_>>(), [true, false, true, true]);
        assert_eq!((a, b), source);
    }

    #[test]
    fn long_captures_keep_anchors_and_resynchronize_repeated_prompts() {
        let a: Vec<_> = (0..30_000).map(|i| format!("line {i}")).collect();
        let mut b = a.clone();
        b[0] = "boot".into();
        b.insert(155, "new".into());
        b.remove(18_700);
        b[29_999] = "last".into();
        let rows = check(&a, &b, false);
        assert_eq!(rows.iter().filter(|r| r.changed).count(), 4);
        let a = vec!["Switch>".to_owned(); 16_000];
        let mut b = a.clone();
        b.insert(0, "status".into());
        b.push("complete".into());
        let rows = check(&a, &b, false);
        assert_eq!(rows.iter().filter(|r| r.changed).count(), 2);
        assert_eq!(check(&b, &a, false).iter().filter(|r| r.changed).count(), 2);
    }

    #[test]
    fn unrelated_and_single_extremely_long_rows_are_bounded() {
        let a = vec!["OFF".to_owned(); 25_000];
        let b = vec!["ON".to_owned(); 25_000];
        let rows = check(&a, &b, true);
        assert!(rows.iter().all(|row| row.changed && row.a == row.b));
        let a = ["x".repeat(4 * 1024 * 1024)];
        let b = ["y".repeat(4 * 1024 * 1024)];
        assert_eq!(
            check(&a, &b, false),
            [Row {
                a: Some(0),
                b: Some(0),
                changed: true
            }]
        );
    }
}
