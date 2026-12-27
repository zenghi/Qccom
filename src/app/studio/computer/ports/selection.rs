//! A switch is navigation only. Resolve an exact COM name or one new
//! adapter against a previous complete enumeration, then check again
//! against the application's own port list before changing the view.
use super::*;
use regex_lite::Regex;
use std::sync::OnceLock;

#[derive(Clone, Debug, PartialEq)]
enum Selector {
    Named(String),
    Known(PortEntry),
    Inserted(Snapshot),
    Unclear,
}

#[derive(Clone, Debug, PartialEq)]
pub(in crate::app::studio::computer) struct Switch {
    target: Selector,
    checked: Option<PortEntry>,
}

fn com(name: &str) -> bool {
    name.to_ascii_uppercase()
        .strip_prefix("COM")
        .is_some_and(|n| (1..=4).contains(&n.len()) && !n.starts_with('0') && n.bytes().all(|b| b.is_ascii_digit()))
}

impl Switch {
    pub(in crate::app::studio::computer) fn parse(text: &str, prior: Option<&Query>) -> Option<Self> {
        if text.len() > 128 || text.chars().any(char::is_control) {
            return None;
        }
        static GRAMMAR: OnceLock<Regex> = OnceLock::new();
        let re = GRAMMAR.get_or_init(|| {
            Regex::new(concat!(
                r"(?i)^(?:请帮我|帮我|请|please\s+)?\s*(?:切换到|切到|选中|选择|转到|switch\s+to\s+|select\s+)",
                r"\s*(?:(?:串口|serial\s+port)\s*)?",
                r"(com\s*[1-9][0-9]{0,3}|刚插入的串口|刚插的串口|新插入的串口|新增串口|新串口|刚插的那个|这个串口|这个端口|the\s+new\s+serial\s+port|this\s+port)",
                r"(?:\s*(?:的)?(?:串口调试页|调试页面|调试页|调试界面|调试))?[。.]?$"
            ))
            .unwrap()
        });
        let cap = re.captures(text.trim())?;
        let name = cap.get(1)?.as_str().to_ascii_lowercase();
        let target = if name.starts_with("com") {
            Selector::Named(name.split_whitespace().collect::<String>().to_ascii_uppercase())
        } else if let Some(q) = prior.filter(|q| q.baseline.is_some()) {
            if name.starts_with("这个") || name.starts_with("this") {
                q.focused.clone().map(Selector::Known).unwrap_or(Selector::Unclear)
            } else if let Some(new) = q.inserted.clone() {
                Selector::Known(new)
            } else if q.ambiguous {
                Selector::Unclear
            } else {
                Selector::Inserted(q.baseline.clone().unwrap())
            }
        } else {
            Selector::Unclear
        };
        Some(Self { target, checked: None })
    }
    pub(in crate::app::studio::computer) fn scan(&mut self) -> Result<String, String> {
        self.checked = None;
        if self.target == Selector::Unclear {
            return Err(unclear().into());
        }
        let list = crate::serial::try_scan_ports().map_err(|_| t("系统无法枚举串口，请检查驱动与设备连接。"))?;
        self.resolve(&list)
    }
    fn resolve(&mut self, list: &[PortEntry]) -> Result<String, String> {
        self.checked = None;
        if list.len() > MAX_PORTS || list.iter().enumerate().any(|(i, p)| !valid(p) || list[..i].iter().any(|q| q.name.eq_ignore_ascii_case(&p.name))) {
            return Err(unclear().into());
        }
        let target = match &self.target {
            Selector::Known(want) => list.iter().find(|entry| *entry == want),
            Selector::Named(name) => list.iter().find(|entry| entry.name.eq_ignore_ascii_case(name)),
            Selector::Inserted(Snapshot(previous)) => {
                let mut added = list.iter().filter(|p| !previous.iter().any(|(name, _)| name.eq_ignore_ascii_case(&p.name)));
                let first = added.next();
                if added.next().is_some() {
                    return Err(unclear().into());
                }
                first
            }
            Selector::Unclear => None,
        }
        .filter(|p| com(&p.name))
        .ok_or_else(|| t("未找到唯一匹配的 COM 口，请刷新串口列表后按编号选择。"))?;
        self.checked = Some(target.clone());
        Ok(format!("**{}** · {}", target.name, t("已检测到")))
    }
    pub(in crate::app::studio::computer) fn take(&mut self) -> Option<PortEntry> {
        self.checked.take()
    }
}

fn unclear() -> &'static str {
    t("请先列出串口，再插入一台设备。也可以直接说“切换到 COM3”。未切换或连接。")
}
fn valid(p: &PortEntry) -> bool {
    !p.name.is_empty() && p.name.len() <= 64 && p.name.chars().all(|c| c.is_alphanumeric() || "/_-. ".contains(c)) && p.desc.len() <= 512
}

impl Query {
    // Save original descriptions solely for equality checks, never display
    // them unsanitized or reinterpret them as device names.
    pub(super) fn remember_targets(&mut self, list: &[PortEntry]) {
        self.focused = None;
        self.inserted = None;
        self.ambiguous = false;
        if list.len() > MAX_PORTS || list.iter().any(|p| !valid(p)) {
            self.ambiguous = true;
            return;
        }
        self.focused = list
            .iter()
            .find(|p| com(&p.name) && self.focus.as_ref().map_or(list.len() == 1, |name| name.eq_ignore_ascii_case(&p.name)))
            .cloned();
        if let Some(Snapshot(previous)) = &self.baseline {
            let mut added = list.iter().filter(|p| !previous.iter().any(|(name, _)| name.eq_ignore_ascii_case(&p.name)));
            if let Some(first) = added.next() {
                if added.next().is_some() || !com(&first.name) {
                    self.ambiguous = true;
                } else {
                    self.inserted = Some(first.clone());
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn port(n: &str, d: &str) -> PortEntry {
        PortEntry { name: n.into(), desc: d.into() }
    }
    #[test]
    fn explicit_navigation_never_infers_open_or_transmit() {
        for s in ["切换到 COM3", "选择串口com 3", "帮我切换到COM3的调试页", "switch to serial port COM3", "select com3"] {
            let mut r = Switch::parse(s, None).unwrap();
            let dest = port("COM3", "CH340");
            assert!(r.resolve(std::slice::from_ref(&dest)).is_ok());
            assert_eq!(r.take(), Some(dest));
            assert_eq!(r.take(), None);
            assert!(r.resolve(&[port("COM3", "USB"), port("com3", "other")]).is_err());
        }
        for s in [
            "不要切换到 COM3",
            "切换到 COM3？",
            "示例：切换到COM3",
            "连接 COM3",
            "打开 COM3",
            "切换到 COM0",
            "切到COM2并发送AT",
            "切到COM3;ls",
            "切到 COM1 或 COM2",
            "切到COM03",
            "切到/dev/ttyUSB0",
            "切换到COM3，115200",
        ] {
            assert!(Switch::parse(s, None).is_none(), "{s}");
        }
    }
    #[test]
    fn only_one_new_com_is_eligible_and_replaced_device_is_rejected() {
        let mut q = Query::default();
        let a = port("COM1", "原端口");
        let b = port("COM8", "新端口");
        let c = port("COM9", "新端口");
        let s = "切换到刚插入的串口";
        assert!(Switch::parse(s, None).unwrap().resolve(std::slice::from_ref(&a)).is_err());
        q.report(vec![a.clone()]);
        let list = [a.clone(), b.clone()];
        let mut first = Switch::parse(s, Some(&q)).unwrap();
        first.resolve(&list).unwrap();
        assert_eq!(first.take(), Some(b.clone()));
        assert!(first.resolve(&[a.clone(), b.clone(), c.clone()]).is_err());
        q.report(list.to_vec());
        let mut next = Switch::parse("切到刚插的那个", Some(&q)).unwrap();
        next.resolve(&list).unwrap();
        assert_eq!(next.take(), Some(b.clone()));
        assert!(next.resolve(&[a.clone(), port("COM8", "changed")]).is_err());
        assert!(next.take().is_none());
        assert!(Switch::parse("切换到这个串口", Some(&q)).unwrap().resolve(&list).is_err());
        q.report(vec![a.clone()]);
        q.report(vec![a, b, c]);
        assert!(Switch::parse(s, Some(&q)).unwrap().resolve(&list).is_err());
    }
}
