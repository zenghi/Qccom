//! Window positions in a result list are not Win32 handles and have no
//! meaning after refresh. Retain the exact targets shown in a single list.
use super::{clean, desktop, Action, Op, Plan};
use crate::i18n::t;
use std::{
    fmt::Write,
    sync::{
        atomic::{AtomicBool, Ordering},
        OnceLock,
    },
};

#[derive(Clone, Debug, PartialEq)]
pub(super) enum Choice {
    Move(Action, desktop::Target),
    Pair(desktop::Target, desktop::Target),
    Missing,
}
enum Request {
    Move(Action, usize),
    Pair(usize, usize),
}

fn parse(text: &str) -> Option<Request> {
    if text.len() > 160 || text.chars().any(char::is_control) || !(text.contains("窗口") || text.contains("window")) {
        return None;
    }
    static ONE: OnceLock<regex_lite::Regex> = OnceLock::new();
    static PAIR: OnceLock<regex_lite::Regex> = OnceLock::new();
    let one = ONE.get_or_init(|| {
        regex_lite::Regex::new(concat!(
            r"^(?:请帮我|请|帮我|please\s+)?\s*(?:",
            r"(?:把|将)?\s*(激活|切换到|切到|聚焦|最大化|最小化|还原|恢复|靠左|靠右)?\s*第\s*([0-9一二三四五六七八九十]{1,3})\s*个?窗口\s*(最大化|最小化|还原|恢复|靠左|靠右|放到左边|放到右边)?",
            r"|(focus|activate|restore|maximize|minimize|snap)\s+window\s+#?([0-9]{1,3})(?:\s+(left|right))?",
            r")\s*[。.]?$"
        ))
        .unwrap()
    });
    let pair = PAIR.get_or_init(|| {
        regex_lite::Regex::new(concat!(
            r"^(?:请帮我|请|帮我|please\s+)?\s*(?:",
            r"(?:把|将)?\s*第\s*([0-9一二三四五六七八九十]{1,3})\s*个?(?:窗口)?\s*(?:和|与|跟)\s*第?\s*([0-9一二三四五六七八九十]{1,3})\s*个?窗口\s*(?:左右分屏|左右排列|并排显示|分屏)",
            r"|(?:tile|split)\s+windows?\s+#?([0-9]{1,3})\s+and\s+(?:window\s+)?#?([0-9]{1,3})(?:\s+side by side)?",
            r")\s*[。.]?$"
        ))
        .unwrap()
    });
    let number = crate::app::studio::os_files::pick::ordinal;
    if let Some(c) = pair.captures(text) {
        let first = if c.get(1).is_some() { 1 } else { 3 };
        return Some(Request::Pair(number(c.get(first)?.as_str()), number(c.get(first + 1)?.as_str())));
    }
    let c = one.captures(text)?;
    let word = |i| c.get(i).map(|v| v.as_str());
    let (action, n) = if let Some(n) = word(2) {
        let act = match (word(1), word(3)) {
            (Some(a), None) | (None, Some(a)) => a,
            _ => return None,
        };
        (act, n)
    } else {
        let act = match (word(4)?, word(6)) {
            ("snap", Some(a)) => a,
            ("snap", None) | (_, Some(_)) => return None,
            (a, None) => a,
        };
        (act, word(5)?)
    };
    let action = match action {
        "激活" | "切换到" | "切到" | "聚焦" | "focus" | "activate" => Action::Focus,
        "最小化" | "minimize" => Action::Minimize,
        "最大化" | "maximize" => Action::Maximize,
        "还原" | "恢复" | "restore" => Action::Restore,
        "靠左" | "放到左边" | "left" => Action::SnapLeft,
        "靠右" | "放到右边" | "right" => Action::SnapRight,
        _ => return None,
    };
    Some(Request::Move(action, number(n)))
}

pub(super) fn listed(mut targets: Vec<desktop::Target>) -> (String, Op) {
    let mut out = format!("## {} · {}\n\n", t("窗口列表"), targets.len());
    targets.truncate(36);
    for (i, w) in targets.iter().enumerate() {
        let _ = writeln!(out, "- **#{}**  {}", i + 1, clean(&w.title));
    }
    if !targets.is_empty() {
        let _ = writeln!(out, "\n> {}", t("按编号操作，例如“激活第 1 个窗口”。标题变化后请刷新列表。"));
    }
    (out, Op::WindowList(targets))
}

impl Plan {
    pub(in crate::app::studio) fn window_rows(&self) -> Option<&[desktop::Target]> {
        match self.0.as_slice() {
            [Op::WindowList(rows)] if !rows.is_empty() => Some(rows),
            _ => None,
        }
    }
    pub(super) fn window_choice(&self, text: &str) -> Option<Self> {
        let request = parse(text)?;
        let find = |n: usize| self.window_rows()?.get(n.checked_sub(1)?).cloned();
        let choice = match request {
            Request::Move(a, n) => find(n).map(|w| Choice::Move(a, w)),
            Request::Pair(l, r) => find(l).zip(find(r)).filter(|(a, b)| a.handle != b.handle).map(|(a, b)| Choice::Pair(a, b)),
        }
        .unwrap_or(Choice::Missing);
        Some(Self(vec![Op::WindowChoice(choice)]))
    }
}

impl Choice {
    pub(super) fn bound(&self) -> bool {
        !matches!(self, Self::Missing)
    }
    fn valid(&self, list: &[desktop::Target]) -> bool {
        let unchanged = |w: &desktop::Target| w.handle != 0 && w.pid != 0 && list.iter().find(|x| x.handle == w.handle) == Some(w);
        match self {
            Self::Move(a, w) => a.window() && unchanged(w),
            Self::Pair(l, r) => l.handle != r.handle && unchanged(l) && unchanged(r),
            Self::Missing => false,
        }
    }
    pub(super) fn perform(&self, cancel: &AtomicBool) -> Result<String, String> {
        if !self.bound() {
            return Err(t("请先列出窗口，再选择有效编号。分屏需要两个不同窗口。").into());
        }
        if cancel.load(Ordering::Acquire) {
            return Err(t("已停止").into());
        }
        if !self.valid(&desktop::windows()) {
            return Err(t("窗口已关闭或标题已改变，请重新选择").into());
        }
        if cancel.load(Ordering::Acquire) {
            return Err(t("已停止").into());
        }
        // The Win32 implementation validates the actual handle, process
        // and caption again immediately before each requested operation.
        match self {
            Self::Move(a, w) => {
                desktop::window_op(w, a)?;
                Ok(format!("{} · {} · {}", t("已提交窗口调整请求"), a.title(), clean(&w.title)))
            }
            Self::Pair(l, r) => {
                desktop::split_pair(l, r, cancel)?;
                Ok(format!("{} · {} | {}", t("已提交窗口调整请求"), clean(&l.title), clean(&r.title)))
            }
            Self::Missing => unreachable!(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn target(handle: isize) -> desktop::Target {
        desktop::Target {
            handle,
            pid: 55,
            title: "Test `activate window 5`".into(),
        }
    }
    #[test]
    fn only_exact_windows_system_tools_and_never_arbitrary_mmc_arguments() {
        for (s, app) in [("打开设备管理器", "devmgmt.msc"), ("open device manager", "devmgmt.msc"), ("启动任务管理器", "taskmgr.exe")] {
            let plan = Plan::parse(s).unwrap();
            assert_eq!(plan.0, [Op::Launch(app)]);
            assert!(!plan.refreshable());
        }
        for s in [
            "打开设备管理器并禁用设备",
            "open device manager other.msc",
            "不要打开任务管理器",
            "打开 mmc.exe",
            "怎么打开设备管理器",
            "open task manager /x",
        ] {
            assert!(!Plan::parse(s).is_some_and(|p| p.0.iter().any(|o| matches!(o, Op::Launch(_)))), "{s}");
        }
    }

    #[test]
    fn numbers_bind_to_the_original_targets_and_never_follow_a_z_order_change() {
        let (text, op) = listed(vec![target(90), target(77), target(4)]);
        let plan = Plan(vec![op]);
        assert!(text.contains("#2") && !text.contains('`'));
        assert!(plan.refreshable());
        for (s, expected) in [
            ("激活第二个窗口", Choice::Move(Action::Focus, target(77))),
            ("把第 1 个窗口靠左", Choice::Move(Action::SnapLeft, target(90))),
            ("snap window #3 right", Choice::Move(Action::SnapRight, target(4))),
            ("Restore window 2", Choice::Move(Action::Restore, target(77))),
            ("将第 2 个窗口和第 1 个窗口左右分屏", Choice::Pair(target(77), target(90))),
            ("Tile windows 1 and 3 side by side", Choice::Pair(target(90), target(4))),
        ] {
            let choice = plan.follow_up(s).unwrap();
            assert!(choice.picked_row() && !choice.refreshable());
            assert_eq!(choice.0, [Op::WindowChoice(expected.clone())]);
            assert!(expected.valid(&[target(4), target(77), target(90)]));
            assert!(!expected.valid(&[]));
            assert!(!expected.valid(&[target(4), target(77), target(90)].map(|v| desktop::Target { pid: 999, ..v })));
            assert!(!expected.valid(&[target(4), target(77), target(90)].map(|v| desktop::Target { title: "changed".into(), ..v })));
            assert!(expected.perform(&AtomicBool::new(true)).is_err());
            assert_eq!(Plan::parse(s).unwrap().0, [Op::WindowChoice(Choice::Missing)]);
        }
        for s in [
            "激活第0个窗口",
            "第1和第1个窗口分屏",
            "关闭第1个窗口",
            "最小化第2个窗口然后打开",
            "不要激活第1个窗口",
            "“激活第1个窗口”",
            "focus window 1;calc",
            "restore window 1 left",
        ] {
            assert!(!plan.follow_up(s).is_some_and(|p| p.picked_row()), "{s}");
        }
        assert_eq!(plan.resolved(None).0, Plan(vec![Op::Windows]));
    }
}
