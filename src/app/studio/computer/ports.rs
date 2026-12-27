//! Compare successful enumerations, never port handles. A snapshot lives
//! only with the previous local plan. Failed or cancelled polls cannot
//! replace it and no serial adapter is opened by a comparison.
mod selection;
use super::clean;
use crate::{i18n::t, serial::PortEntry};
pub(super) use selection::Switch;
use std::{fmt::Write, sync::Arc};

const MAX_PORTS: usize = 128;

#[derive(Clone, Debug, PartialEq)]
pub(super) struct Snapshot(Arc<[(String, String)]>);

#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Query {
    focus: Option<String>,
    baseline: Option<Snapshot>,
    focused: Option<PortEntry>,
    inserted: Option<PortEntry>,
    ambiguous: bool,
}

impl Query {
    pub(super) fn named(text: &str, follow_up: bool) -> Option<Self> {
        // Require a complete, positive presence question and a single COM
        // number. Never take a port name from an answer or log line.
        let mut s = text.trim().trim_end_matches(['?', '？', '。']).trim();
        for prefix in [
            "请",
            "帮我",
            "给我",
            "看看",
            "看下",
            "看一下",
            "检查一下",
            "检查",
            "查一下",
            "查看",
            "检测",
            "本机的",
            "本机",
            "电脑上的",
            "串口",
            "please ",
            "check ",
            "is ",
        ] {
            s = s.strip_prefix(prefix).unwrap_or(s).trim();
        }
        let tail = s.strip_prefix("com")?.trim_start();
        let n = tail.bytes().take_while(u8::is_ascii_digit).count();
        if n == 0 || n > 4 || tail.starts_with('0') {
            return None;
        }
        let number = tail[..n].parse::<u16>().ok()?;
        let rest = tail[n..].trim();
        let question = matches!(
            rest,
            "在吗"
                | "还在吗"
                | "还在不在"
                | "存在吗"
                | "是否存在"
                | "能看到吗"
                | "有没有"
                | "能检测到吗"
                | "掉了吗"
                | "消失了吗"
                | "不见了"
                | "找不到了"
                | "是哪个设备"
                | "是什么设备"
                | "对应哪个设备"
                | "的设备描述"
                | "被占用了吗"
                | "被谁占用"
                | "被占用吗"
                | "是否被占用"
                | "是否还在"
                | "是否在线"
                | "在线吗"
                | "在不在"
                | "available"
                | "present"
                | "still present"
                | "connected"
                | "in use"
                | "busy"
        );
        if !question && !(rest.is_empty() && (follow_up || text.trim() != s)) && !(follow_up && rest == "呢") {
            return None;
        }
        Some(Self {
            focus: Some(format!("COM{number}")),
            ..Default::default()
        })
    }

    pub(super) fn follow_up(&self, text: &str) -> Option<Self> {
        if let Some(mut q) = Self::named(text, true) {
            q.baseline.clone_from(&self.baseline);
            return Some(q);
        }
        if self.focus.is_some() && matches!(text, "还在吗" | "再查这个端口" | "still there") {
            return Some(self.clone());
        }
        if matches!(text, "有什么变化" | "有变化吗" | "哪个变了" | "多了哪个" | "少了哪个" | "全部串口" | "what changed" | "all ports") || asks_difference(text) {
            return Some(Self {
                focus: None,
                baseline: self.baseline.clone(),
                ..Default::default()
            });
        }
        None
    }

    pub(super) fn scan(&mut self) -> Result<String, String> {
        let list = crate::serial::try_scan_ports().map_err(|_| t("系统无法枚举串口，请检查驱动与设备连接。"))?;
        Ok(self.report(list))
    }

    fn report(&mut self, list: Vec<PortEntry>) -> String {
        self.remember_targets(&list);
        let baseline = &mut self.baseline;
        let count = list.len();
        let mut ports = Vec::with_capacity(count.min(MAX_PORTS));
        let mut complete = count <= MAX_PORTS;
        for entry in list.into_iter().take(MAX_PORTS) {
            let name = entry.name.chars().filter(|c| c.is_alphanumeric() || "/_-. ".contains(*c)).take(64).collect::<String>();
            if name.is_empty() || name != entry.name || ports.iter().any(|(id, _): &(String, String)| id.eq_ignore_ascii_case(&name)) {
                complete = false;
            }
            ports.push((name, clean(&entry.desc)));
        }
        let mut text = String::new();
        if let Some(focus) = self.focus.as_deref() {
            let found = ports.iter().find(|(name, _)| name.eq_ignore_ascii_case(focus));
            let title = if found.is_some() {
                t("已检测到")
            } else if complete {
                t("本次未检测到")
            } else {
                t("未能确认")
            };
            let _ = writeln!(text, "## {focus} · {title}\n");
            if let Some((_, desc)) = found {
                if !desc.trim().is_empty() {
                    let _ = writeln!(text, "{desc}\n");
                }
                let _ = writeln!(text, "> {}\n", t("仅核对了系统端口列表，未打开串口。无法据此判断是否被占用或设备能否应答。"));
            } else if complete {
                let _ = writeln!(text, "> {}\n", t("请检查供电、数据线和驱动，重新插拔后点刷新。"));
            }
        }
        let _ = writeln!(text, "## {} · {count}\n", t("本机串口"));
        if !complete {
            *baseline = None;
            let _ = writeln!(text, "> {}\n", t("端口过多或名称不完整，本次只列出前 128 项，不比较变化。"));
        } else if let Some(Snapshot(prev)) = baseline.as_ref() {
            let added: Vec<_> = ports.iter().filter(|(name, _)| !prev.iter().any(|(old, _)| old == name)).collect();
            let missing: Vec<_> = prev.iter().filter(|(name, _)| !ports.iter().any(|(new, _)| new == name)).collect();
            let changed: Vec<_> = ports.iter().filter(|(name, desc)| prev.iter().any(|(old, before)| old == name && before != desc)).collect();
            // Only a unique before/after description can suggest a possible
            // renumbering. It never authorizes a port switch or connection.
            for (old, desc) in &missing {
                if desc.trim().is_empty() || prev.iter().filter(|(_, d)| d == desc).count() != 1 || ports.iter().filter(|(_, d)| d == desc).count() != 1 {
                    continue;
                }
                if let Some((new, _)) = added.iter().find(|(_, d)| d == desc) {
                    let _ = writeln!(text, "> `{old}` → `{new}`　{}\n", t("端口描述相同，可能更换了编号。请核对设备身份，未切换串口。"));
                }
            }
            if added.is_empty() && missing.is_empty() && changed.is_empty() {
                let _ = writeln!(text, "> {}\n", t("与上次相比，端口和描述没有变化。"));
            } else {
                for (title, values) in [(t("新增端口"), added), (t("未再检测到"), missing), (t("描述变化"), changed)] {
                    if values.is_empty() {
                        continue;
                    }
                    let names = values.iter().map(|(name, _)| format!("`{name}`")).collect::<Vec<_>>().join(" · ");
                    let _ = writeln!(text, "- **{title}**　{names}");
                }
                text.push('\n');
            }
        } else {
            let _ = writeln!(text, "> {}\n", t("已记录当前端口。插拔设备后点刷新，或问“哪个串口变了”。"));
        }
        if !ports.is_empty() {
            let _ = writeln!(text, "| {} | {} |\n|---|---|", t("端口"), t("设备描述"));
            for (name, desc) in &ports {
                let _ = writeln!(text, "| `{name}` | {} |", if desc.trim().is_empty() { "—" } else { desc.as_str() });
            }
        } else {
            text.push_str(t("当前没有检测到串口。"));
        }
        if complete {
            *baseline = Some(Snapshot(ports.into()));
        }
        text
    }
}

#[cfg(test)]
fn compare(baseline: &mut Option<Snapshot>, list: Vec<PortEntry>) -> String {
    let mut query = Query {
        baseline: baseline.take(),
        ..Default::default()
    };
    let text = query.report(list);
    *baseline = query.baseline;
    text
}

pub(super) fn asks_difference(text: &str) -> bool {
    let s = text.trim().trim_end_matches(['。', '？', '?']).trim();
    let changes = [
        "新增",
        "刚插",
        "插入",
        "新插",
        "拔掉",
        "拔出",
        "掉了",
        "新接",
        "多了",
        "少了",
        "变了",
        "变化",
        "消失",
        "不见",
        "changed",
        "plugged",
        "unplugged",
        "new serial",
        "disappeared",
    ];
    ["串口", "com口", "com 口", "serial port"].iter().any(|token| s.contains(token))
        && changes.iter().any(|word| s.contains(word))
        && ["哪个", "哪一个", "哪些", "看看", "对比", "查一下", "对照", "有没", "列出", "几个", "which", "what", "show "]
            .iter()
            .any(|word| s.contains(word))
        && ![
            "怎么",
            "为什么",
            "如何",
            "示例",
            "日志",
            "工程",
            "代码",
            "脚本",
            "程序",
            "驱动",
            "波特率",
            "规则",
            "打开",
            "连接",
            "固件",
            "删除",
            "别",
            "不要",
            "解释",
            " and ",
            "how ",
            "why ",
        ]
        .iter()
        .any(|word| s.contains(word))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn port(name: &str, desc: &str) -> PortEntry {
        PortEntry { name: name.into(), desc: desc.into() }
    }
    #[test]
    fn named_checks_only_report_enumeration_and_never_claim_exclusive_access() {
        use super::super::Plan;
        let mut query = Query::named("帮我检查本机 com37 还在吗", false).unwrap();
        let first = query.report(vec![port("COM370", "other")]);
        assert!(first.starts_with(&format!("## COM37 · {}\n\n", t("本次未检测到"))));
        assert!(!first.contains("\\n"));
        let found = query.report(vec![port("COM37", "USB-Serial")]);
        assert!(found.contains(t("已检测到")) && found.contains("USB-Serial"));
        let mut next = query.follow_up("com39呢").unwrap();
        let moved = next.report(vec![port("COM39", "USB-Serial")]);
        assert!(moved.contains("`COM37` → `COM39`"));
        assert!(next.follow_up("哪个串口变了").unwrap().focus.is_none());
        let mut q = Query::default();
        q.report(vec![port("COM1", "same"), port("COM2", "same")]);
        assert!(!q.report(vec![port("COM3", "same")]).contains('→'));
        for text in ["COM37 还在吗？", "检查 COM3", "COM4被谁占用", "COM1对应哪个设备", "Is COM32 still present?"] {
            assert!(
                matches!(Plan::parse(text).map(|p|p.0),Some(v) if matches!(v.as_slice(),[super::super::Op::Serial(q)] if q.focus.is_some())),
                "{text}"
            );
        }
        for text in ["COM0在吗", "COM3 与 COM4 在吗", "com12345在吗", "打开 COM3", "COM3发送AT", "COM37 115200", "为什么 COM3 找不到", "COM3"] {
            assert!(Query::named(&text.to_lowercase(), false).is_none(), "{text}");
        }
    }

    #[test]
    fn reordering_is_not_a_change_and_empty_is_a_valid_snapshot() {
        let mut sample = None;
        let a = port("COM3", "CH340");
        let b = port("COM11", "FTDI");
        let first = compare(&mut sample, vec![a.clone(), b.clone()]);
        let stable = compare(&mut sample, vec![b.clone(), a.clone()]);
        assert!(first.contains(t("已记录当前端口。插拔设备后点刷新，或问“哪个串口变了”。")));
        assert!(stable.contains(t("与上次相比，端口和描述没有变化。")));
        let unplugged = compare(&mut sample, vec![]);
        assert!(unplugged.contains(t("未再检测到")) && unplugged.contains("COM11") && unplugged.contains("COM3"));
        let added = compare(&mut sample, vec![a]);
        assert!(added.contains(t("新增端口")) && !added.contains("COM11"));
    }
    #[test]
    fn changes_and_descriptions_are_plain_display_data_only() {
        let mut sample = None;
        compare(&mut sample, vec![port("COM1", "a"), port("COM2", "b")]);
        let report = compare(&mut sample, vec![port("COM1", "new\n```qccom | link"), port("COM3", "")]);
        assert!(report.contains(t("描述变化")) && report.contains(t("新增端口")) && report.contains(t("未再检测到")));
        assert!(!report.contains("```") && !report.contains("| link"));
        let large = (0..129).map(|n| port(&format!("COM{n}"), "x")).collect();
        let overflow = compare(&mut sample, large);
        assert!(!overflow.contains(t("未再检测到")) && sample.is_none());
    }
    #[test]
    fn differences_are_requested_explicitly() {
        for q in ["哪个串口变了", "我刚插入了哪个 com 口", "which serial port changed?"] {
            assert!(asks_difference(q), "{q}");
        }
        for q in ["哪个串口掉了怎么重新连接", "帮我写个脚本看看串口变化", "如何获取新增的串口", "which serial port should i use"] {
            assert!(!asks_difference(q), "{q}");
        }
    }
}
