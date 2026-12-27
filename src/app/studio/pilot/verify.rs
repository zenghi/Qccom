//! Classify native evidence separately from the model's explanation.
//! A repaint, caret movement or different focus alone cannot prove a click succeeded.
use super::*;

#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub(super) enum Evidence {
    #[default]
    None,
    Readback,
    Changed,
    Uncertain,
}

fn control_changes(before: &Snapshot, after: &Snapshot) -> bool {
    let state = |c: &Control| (c.role.clone(), c.name.clone(), c.enabled, c.writable, c.clickable);
    before.controls.iter().map(state).ne(after.controls.iter().map(state))
}
pub(super) fn observed(step: &Step, before: &[Snapshot], after: &[Snapshot]) -> Evidence {
    let Some((old, new)) = before.get(step.window).zip(after.get(step.window)) else {
        return Evidence::Uncertain;
    };
    match step.input {
        // The Windows backend only reports success after checking these postconditions.
        Input::Type(_) | Input::Fill(_) => Evidence::Readback,
        Input::Focus => {
            if new.controls.iter().any(|c| c.key == step.control.key && c.focused) {
                Evidence::Readback
            } else {
                Evidence::Uncertain
            }
        }
        _ if control_changes(old, new) => Evidence::Changed,
        _ => Evidence::Uncertain,
    }
}

#[derive(Default)]
pub(super) struct Checks {
    pub(super) last: Evidence,
    pub(super) rescans: u8,
    pub(super) unverified: usize,
    pub(super) sent: Vec<Step>,
    pub(super) corrective: bool,
}

impl Checks {
    pub(super) fn record(&mut self, step: &Step, before: &[Snapshot], after: &[Snapshot]) {
        self.last = observed(step, before, after);
        self.rescans = 0;
        if self.last == Evidence::Uncertain {
            self.unverified += 1;
        }
        self.sent.push(step.clone());
    }

    pub(super) fn recheck(&mut self, before: &[Snapshot], after: &[Snapshot]) {
        let Some(step) = self.sent.last() else { return };
        if self.last == Evidence::Uncertain {
            self.last = observed(step, before, after);
            if self.last != Evidence::Uncertain {
                self.unverified = self.unverified.saturating_sub(1);
            }
        }
    }

    // Even if the model alternates between windows, a previously dispatched action
    // never gets a second automatic click or text grant under the same instruction.
    pub(super) fn repeated(&self, next: &Step) -> bool {
        let same = |s: &Step| s.window == next.window && s.control.key == next.control.key && s.input == next.input;
        if matches!(next.input, Input::Click | Input::Fill(_) | Input::Type(_)) && self.sent.iter().any(same) {
            return true;
        }
        let n = self.sent.len();
        (1..=3).any(|period| n + 1 >= 3 * period && same(&self.sent[n - period]) && self.sent[n + 1 - 3 * period..].iter().zip(&self.sent[n + 1 - 2 * period..]).all(|(a, b)| a == b))
    }

    pub(super) fn missing_action(&self, goal: &str) -> bool {
        let Some(s) = intent::action_words(goal) else { return false };
        let needs_input = ["输入", "填写", "键入", "填入", "写入", "type ", "fill "].iter().any(|v| s.contains(v));
        let needs_click = ["点击", "单击", "click "].iter().any(|v| s.contains(v));
        !intent::read_only(goal)
            && ((needs_input && !self.sent.iter().any(|s| matches!(s.input, Input::Fill(_) | Input::Type(_)))) || (needs_click && !self.sent.iter().any(|s| s.input == Input::Click)))
    }
    pub(super) fn summary(&self, goal: &str, claim: &str) -> String {
        if self.unverified > 0 {
            return format!("仍有 {} 步未能从窗口确认结果。请核对目标窗口，未重复执行。", self.unverified);
        }
        if self.missing_action(goal) {
            return "没有观察到所要求的操作，无法确认完成。".into();
        }
        if claim.trim().is_empty() {
            return "模型未提供可复核的结果。".into();
        }
        format!("{} · {claim}", t("模型结论"))
    }
}
