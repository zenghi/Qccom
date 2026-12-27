//! A file follow-up changes a typed query, never a path or executable.
//! Keep relative time periods in the plan so a refresh crosses midnight correctly.
use super::{label, ROWS};
use chrono::{DateTime, Local};
use std::time::{Duration, SystemTime};

#[derive(Debug, Default, Clone, Copy, PartialEq)]
enum Period {
    #[default]
    Any,
    Today,
    Yesterday,
    Day,
    Week,
}

#[derive(Debug, Clone, PartialEq)]
pub(in crate::app::studio) struct Search {
    pub keyword: String,
    pub exact: bool,
    pub extension: String,
    period: Period,
    pub largest: bool,
    pub limit: usize,
    pub count_only: bool,
}

impl Default for Search {
    fn default() -> Self {
        Self {
            keyword: String::new(),
            exact: false,
            extension: String::new(),
            period: Period::Any,
            largest: false,
            limit: ROWS,
            count_only: false,
        }
    }
}

impl From<&str> for Search {
    fn from(pattern: &str) -> Self {
        if let Some(ext) = pattern.strip_prefix("*.") {
            Self {
                extension: ext.to_owned(),
                ..Self::default()
            }
        } else {
            Self {
                keyword: pattern.to_owned(),
                ..Self::default()
            }
        }
    }
}

fn period(text: &str) -> Option<Period> {
    let has = |words: &[&str]| words.iter().any(|word| text.contains(word));
    if has(&["今天", "今日", "today"]) {
        Some(Period::Today)
    } else if has(&["昨天", "昨日", "yesterday"]) {
        Some(Period::Yesterday)
    } else if has(&["24小时", "24 小时", "24 hours", "last day"]) {
        Some(Period::Day)
    } else if has(&["7天", "7 天", "七天", "最近一周", "近一周", "7 days", "past week"]) {
        Some(Period::Week)
    } else {
        None
    }
}

fn leading_limit(text: &str) -> Option<(usize, &str)> {
    let text = text.trim_start();
    let n = text.bytes().take_while(u8::is_ascii_digit).count();
    if n == 0 || n > 3 {
        return None;
    }
    let rows = text[..n].parse::<usize>().ok()?;
    if rows == 0 {
        return None;
    }
    let tail = text[n..].trim_start();
    if tail.starts_with("天") || tail.starts_with("小时") || tail.starts_with("days") || tail.starts_with("hours") {
        return None;
    }
    Some((rows.min(ROWS), tail))
}

fn top_n(text: &str) -> Option<usize> {
    for prefix in ["前", "最新的", "最大的", "最大", "最新", "最近", "top ", "largest ", "latest ", "newest "] {
        if let Some((_, rest)) = text.split_once(prefix) {
            if let Some((n, tail)) = leading_limit(rest) {
                if prefix.is_ascii() || tail.starts_with(['个', '项', '份', '条']) {
                    return Some(n);
                }
            }
        }
    }
    None
}

impl Search {
    pub(in crate::app::studio) fn request(text: &str, pattern: String) -> Self {
        let has = |words: &[&str]| words.iter().any(|word| text.contains(word));
        Self {
            period: period(text).unwrap_or_default(),
            largest: has(&["最大", "从大到小", "按大小", "largest", "by size", "biggest"]),
            limit: top_n(text).unwrap_or(ROWS),
            count_only: has(&["多少个", "多少份", "总大小", "总共多大", "占多少空间", "只统计", "how many", "total size", "count files"]),
            ..Self::from(pattern.as_str())
        }
    }

    pub(in crate::app::studio) fn with_type(&self, ext: &str) -> Self {
        let mut next = self.clone();
        if self.exact {
            // Keep the basename (including version dots) while replacing
            // only the final extension. A quoted substring is never edited.
            if !self.extension.is_empty() {
                if let Some((stem, _)) = self.keyword.rsplit_once('.') {
                    next.keyword = stem.to_owned();
                }
            }
            if !ext.is_empty() {
                next.keyword.push('.');
                next.keyword.push_str(ext);
            }
        }
        next.extension = ext.to_owned();
        next.count_only = false;
        next
    }

    pub(in crate::app::studio) fn refine(&self, text: &str) -> Option<Self> {
        let mut next = self.clone();
        next.count_only = false;
        match text {
            "按大小排序" | "从大到小" | "最大的呢" | "最大的" | "按大小" | "sort by size" | "largest first" => next.largest = true,
            "按时间排序" | "按修改时间" | "最新的呢" | "从新到旧" | "newest first" | "sort by date" => next.largest = false,
            "只看今天" | "今天的呢" | "今天呢" | "today" | "only today" | "today only" => next.period = Period::Today,
            "只看昨天" | "昨天的呢" | "昨天呢" | "yesterday" | "only yesterday" => next.period = Period::Yesterday,
            "最近24小时" | "最近 24 小时" | "过去24小时" | "last 24 hours" => next.period = Period::Day,
            "最近7天" | "最近 7 天" | "最近一周" | "近一周" | "last 7 days" | "past week" => next.period = Period::Week,
            "取消名称筛选" | "清除名称" | "clear name" => {
                next.keyword.clear();
                next.exact = false;
            }
            "不限类型" | "全部类型" | "all types" => return Some(self.with_type("")),
            "不限时间" | "全部时间" | "all dates" => next.period = Period::Any,
            "有多少个" | "多少个" | "一共多少个" | "统计一下" | "总共多大" | "占多少空间" | "总大小" | "只看统计" | "how many" | "how many files" | "total size" => {
                next.count_only = true
            }
            "显示明细" | "展开明细" | "查看列表" | "show details" | "list them" => {}
            _ => {
                let (prefix, rest) = ["只看前", "前", "只显示前", "最大的", "最新的", "top ", "largest ", "newest "]
                    .iter()
                    .find_map(|p| text.strip_prefix(p).map(|tail| (*p, tail)))?;
                let (limit, tail) = leading_limit(rest)?;
                if !matches!(tail, "" | "个" | "项" | "份" | "条" | "个文件" | "files") {
                    return None;
                }
                next.limit = limit;
                if matches!(prefix, "最大的" | "largest ") {
                    next.largest = true;
                }
                if matches!(prefix, "最新的" | "newest ") {
                    next.largest = false;
                }
            }
        }
        Some(next)
    }

    pub(super) fn matches_time(&self, time: SystemTime, now: SystemTime) -> bool {
        match self.period {
            Period::Any => true,
            Period::Day | Period::Week => {
                let days = if self.period == Period::Day { 1 } else { 7 };
                now.duration_since(time).is_ok_and(|age| age <= Duration::from_secs(86400 * days))
            }
            Period::Today | Period::Yesterday => {
                let Some(date) = local_date(time) else { return false };
                let Some(now) = local_date(now) else { return false };
                let target = if self.period == Period::Today { Some(now.date_naive()) } else { now.date_naive().pred_opt() };
                Some(date.date_naive()) == target
            }
        }
    }

    pub(super) fn description(&self) -> String {
        let mut parts = Vec::new();
        match self.period {
            Period::Any => {}
            Period::Today => parts.push(label("今天", "Today")),
            Period::Yesterday => parts.push(label("昨天", "Yesterday")),
            Period::Week => parts.push(label("最近 7 天", "Last 7 days")),
            Period::Day => parts.push(label("最近 24 小时", "Last 24 hours")),
        }
        if self.exact {
            parts.push(label("同名匹配", "Exact basename"));
        } else if !self.keyword.is_empty() {
            parts.push(label("按名称筛选", "Name filter"));
        }
        if !self.count_only {
            parts.push(if self.largest {
                label("从大到小", "Largest first")
            } else {
                label("从新到旧", "Newest first")
            });
        }
        parts.join(" · ")
    }
}

pub(super) fn local_date(time: SystemTime) -> Option<DateTime<Local>> {
    let seconds = match time.duration_since(std::time::UNIX_EPOCH) {
        Ok(t) => i64::try_from(t.as_secs()).ok()?,
        Err(e) => {
            let d = e.duration();
            let n = i64::try_from(d.as_secs()).ok()?;
            (-n).checked_sub(i64::from(d.subsec_nanos() != 0))?
        }
    };
    chrono::DateTime::from_timestamp(seconds, 0).map(|utc| utc.with_timezone(&Local))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn typed_narrowing_retains_original_scope_and_never_parses_an_action() {
        let query = Search::request("列出下载目录最近7天最大的 3 个 PDF", "*.pdf".into());
        assert!(query.largest && query.limit == 3 && query.period == Period::Week);
        let count = query.refine("一共多少个").unwrap();
        assert!(count.count_only);
        let results = count.refine("只看前 2 个").unwrap();
        assert_eq!(results, Search { limit: 2, ..query.clone() });
        assert_eq!(query.refine("newest 999").unwrap().limit, ROWS);
        assert!(!query.refine("按时间排序").unwrap().largest);
        assert_eq!(query.refine("只看今天").unwrap().extension, "pdf");
        for text in ["前 10 个然后打开", "最大的是谁", "只看前 0 个", "top 1;open", "largest 2 and then launch"] {
            assert!(query.refine(text).is_none(), "{text}");
        }
    }

    #[test]
    fn calendar_dates_and_rolling_periods_use_the_time_of_each_search() {
        let now = std::time::UNIX_EPOCH + Duration::from_secs(1_800_000_000);
        let day = Duration::from_secs(86400);
        let recent = Search::request("查最近 24 小时的 BIN", String::new());
        assert!(recent.matches_time(now - day, now));
        assert!(!recent.matches_time(now - day - Duration::from_secs(1), now));
        assert!(!recent.matches_time(now + day, now));
        assert_eq!(recent.limit, ROWS);
        let today = recent.refine("只看今天").unwrap();
        assert!(today.matches_time(now, now));
        assert!(!today.matches_time(now, now + day + day));
        let week = Search::request("list the largest 5 files in the past week", String::new());
        assert_eq!(week.limit, 5);
        assert!(week.matches_time(now - day * 7, now));
        assert!(!week.matches_time(now - day * 8, now));
        assert_eq!(top_n("下载目录最近7天的日志"), None);
    }
}
