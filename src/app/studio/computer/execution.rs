//! Local execution is owned by the active chat turn. Dropping the handle
//! invalidates the remaining steps even if a provider response arrives later.
use super::{diagnose, Op, Plan, Profile};
use crate::i18n::{t, tf};
use std::{
    fmt::Write,
    path::Path,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
};

#[derive(Default)]
pub(in crate::app::studio) struct Job {
    flag: Arc<AtomicBool>,
    pub refreshing: bool,
    pub row_action: bool,
}

impl Job {
    pub(in crate::app::studio) fn new(refreshing: bool) -> Self {
        Self {
            refreshing,
            row_action: false,
            flag: Arc::default(),
        }
    }

    pub(in crate::app::studio) fn cancellation(&self) -> Arc<AtomicBool> {
        self.flag.clone()
    }
}

impl Drop for Job {
    fn drop(&mut self) {
        self.flag.store(true, Ordering::Release);
    }
}

pub(in crate::app::studio) struct Progress {
    pub label: String,
    pub completed: String,
}

pub(in crate::app::studio) struct Report {
    pub text: String,
    pub executed: Plan,
    pub retry: Option<Plan>,
}

impl Op {
    fn label(&self) -> &'static str {
        match self {
            Self::System => t("系统负载"),
            Self::Tools(_) => t("开发工具"),
            Self::Storage => t("磁盘空间"),
            Self::Memory(_) => t("应用内存"),
            Self::Serial(_) => t("串口"),
            Self::PortView(_) => t("选择串口"),
            Self::View(_) | Self::Source(_) => t("工作区"),
            Self::Log(_) => t("日志概况"),
            Self::CompareLogs(_) => t("对比两路日志"),
            Self::Ip => t("本机地址"),
            Self::Devices => t("设备发现"),
            Self::Files(..) | Self::Listed(..) => t("查找文件"),
            Self::Pick(p) => p.label(),
            Self::Folder(_) => t("打开文件夹"),
            Self::Windows | Self::WindowList(_) => t("窗口列表"),
            Self::Window(..) | Self::Pair(..) | Self::WindowChoice(_) => t("调整窗口"),
            Self::Launch(_) => t("启动应用"),
            Self::Help | Self::Clarify | Self::ClarifyFile | Self::InvalidDigest => t("帮助"),
            Self::Diagnose | Self::Inspect => t("AI 选择检查项"),
        }
    }

    fn changes_desktop(&self) -> bool {
        matches!(
            self,
            Self::Launch(_) | Self::Window(..) | Self::Pair(..) | Self::WindowChoice(_) | Self::Folder(_) | Self::Pick(_) | Self::PortView(_) | Self::View(_) | Self::Source(_)
        )
    }
}

impl Plan {
    pub(in crate::app::studio) fn refreshable(&self) -> bool {
        !self.0.is_empty()
            && self
                .0
                .iter()
                .all(|op| !op.changes_desktop() && !matches!(op, Op::Diagnose | Op::Inspect | Op::Help | Op::Clarify | Op::ClarifyFile | Op::InvalidDigest))
    }

    /// Preserve the concrete checks (including their order) for a local refresh.
    /// No prompt is resubmitted when refreshing or retrying a failed check.
    pub(super) fn resolved(&self, chosen: Option<Vec<Op>>) -> (Plan, &'static str) {
        if let Some(checks) = chosen {
            return (Plan(checks), t("模型已选择检查项，检查结果只在本机显示。"));
        }
        let mut ops = Vec::new();
        let mut intro = "";
        for op in &self.0 {
            let extra = match op {
                Op::WindowList(_) => vec![Op::Windows],
                Op::Listed(folder, filter, _) => vec![Op::Files(*folder, filter.clone())],
                Op::Diagnose => {
                    intro = t("已使用本机常规检查。");
                    vec![Op::System, Op::Memory(String::new()), Op::Storage]
                }
                Op::Inspect => {
                    intro = t("没有匹配的检查项。请按下方示例描述需求。");
                    vec![Op::Help]
                }
                _ => vec![op.clone()],
            };
            for step in extra {
                if !ops.contains(&step) {
                    ops.push(step);
                }
            }
        }
        (Plan(ops), intro)
    }

    pub(in crate::app::studio) fn run(&self, root: Option<&Path>, planner: Option<(Profile, String)>, cancel: &AtomicBool, mut publish: impl FnMut(Progress) -> bool) -> Option<Report> {
        let chosen = if let Some((profile, q)) = planner.filter(|_| self.diagnostic()) {
            if cancel.load(Ordering::Acquire)
                || !publish(Progress {
                    label: t("AI 选择检查项").into(),
                    completed: String::new(),
                })
                || cancel.load(Ordering::Acquire)
            {
                return None;
            }
            diagnose(&profile, &q, self.0 == [Op::Inspect]).ok()
        } else {
            None
        };
        let (resolved, intro) = self.resolved(chosen);
        resolved.execute(intro, cancel, publish, |op| op.execute(root, cancel))
    }

    fn execute(mut self, intro: &str, cancel: &AtomicBool, mut publish: impl FnMut(Progress) -> bool, mut perform: impl FnMut(&mut Op) -> Result<String, String>) -> Option<Report> {
        let mut text = String::new();
        if !intro.is_empty() {
            let _ = writeln!(text, "{intro}\n");
        }
        let total = self.0.len();
        let mut failed = Vec::new();
        let mut skipped = 0;
        for (i, op) in self.0.iter_mut().enumerate() {
            // After a failed prerequisite, don't open an app or move a
            // window. Independent reads can still give useful evidence.
            if !failed.is_empty() && op.changes_desktop() {
                skipped = total - i;
                break;
            }
            let progress = Progress {
                label: format!("{} / {total}  ·  {}", i + 1, op.label()),
                completed: text.clone(),
            };
            if cancel.load(Ordering::Acquire) || !publish(progress) || cancel.load(Ordering::Acquire) {
                return None;
            }
            let value = perform(op);
            if cancel.load(Ordering::Acquire) {
                return None;
            }
            match value {
                Ok(report) => {
                    text.push_str(report.trim_end());
                    text.push_str("\n\n");
                }
                Err(e) => {
                    let _ = writeln!(text, "> {} · {}　{e}\n", t("未完成"), op.label());
                    failed.push(op.clone());
                }
            }
        }
        if skipped > 0 {
            let _ = writeln!(text, "> {}", tf("前一步未成功，余下 {} 步未执行。", &[&skipped]));
        }
        if total > 1 {
            let _ = writeln!(text, "**{}**", tf("已完成 {} / {} 步", &[&(total - failed.len() - skipped), &total]));
        }
        // The retry affordance must not replay a launch, a window operation
        // or a dependent sequence. A retry is its own, visible local turn.
        let retry = (!failed.is_empty() && self.refreshable()).then_some(Plan(failed));
        Some(Report { text, executed: self, retry })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::studio::os_files::Folder;

    #[test]
    fn stopping_during_one_step_cancels_the_remaining_desktop_operations() {
        let job = Job::default();
        let cancel = job.cancellation();
        let mut holder = Some(job);
        let mut called = Vec::new();
        let result = Plan(vec![Op::System, Op::Folder(Folder::Downloads), Op::Launch("calc.exe")]).execute(
            "",
            &cancel,
            |_| true,
            |step| {
                called.push(step.clone());
                drop(holder.take());
                Ok("too late".into())
            },
        );
        assert!(result.is_none());
        assert_eq!(called, [Op::System]);
    }

    #[test]
    fn disconnected_or_cancelled_progress_must_not_invoke_os() {
        for mode in 0..3 {
            let job = Job::default();
            let cancel = job.cancellation();
            let mut handle = Some(job);
            if mode == 0 {
                drop(handle.take());
            }
            let plan = Plan(vec![Op::Launch("notepad.exe")]);
            let result = plan.execute(
                "",
                &cancel,
                |_| {
                    if mode == 1 {
                        drop(handle.take());
                    }
                    mode != 2
                },
                |_| panic!("stale command"),
            );
            assert!(result.is_none());
        }
    }

    #[test]
    fn independent_failures_keep_successes_and_retry_only_missing_reads() {
        let mut events = Vec::new();
        let plan = Plan(vec![Op::Serial(Default::default()), Op::Storage, Op::System]);
        let run = plan
            .clone()
            .execute(
                "",
                &AtomicBool::new(false),
                |step| {
                    events.push((step.label, step.completed));
                    true
                },
                |op| match op {
                    Op::Storage => Err("fixture unavailable".into()),
                    Op::Serial(_) => Ok("ports".into()),
                    Op::System => Ok("sample".into()),
                    _ => unreachable!(),
                },
            )
            .unwrap();
        assert_eq!(events.len(), 3);
        assert!(events[1].0.starts_with("2 / 3") && events[1].1.contains("ports"));
        assert!(events[2].1.contains("fixture unavailable"));
        assert!(run.text.contains("sample") && run.text.contains("2 / 3"));
        assert_eq!(run.retry, Some(Plan(vec![Op::Storage])));
        assert_eq!(run.executed, plan);
    }

    #[test]
    fn no_change_to_desktop_after_failure_and_no_replay() {
        let mut called = Vec::new();
        let run = Plan(vec![Op::Storage, Op::Launch("calc.exe"), Op::System])
            .execute(
                "",
                &AtomicBool::new(false),
                |_| true,
                |op| {
                    called.push(op.clone());
                    Err("missing".into())
                },
            )
            .unwrap();
        assert_eq!(called, [Op::Storage]);
        assert!(run.retry.is_none() && !run.executed.refreshable());
        assert!(run.text.contains("0 / 3"));
    }

    #[test]
    fn a_diagnostic_refresh_repeats_only_the_selected_checks() {
        let (chosen, _) = Plan(vec![Op::Inspect]).resolved(Some(vec![Op::Storage, Op::Serial(Default::default())]));
        assert!(chosen.refreshable());
        assert!(!chosen.diagnostic());
        assert_eq!(chosen.follow_up("刷新"), Some(chosen.clone()));
        let (fallback, _) = Plan(vec![Op::Storage, Op::Diagnose]).resolved(None);
        assert_eq!(fallback, Plan(vec![Op::Storage, Op::System, Op::Memory(String::new())]));
        assert!(!Plan(vec![Op::Inspect]).resolved(None).0.refreshable());
    }
}

#[cfg(test)]
mod file_result_tests {
    use super::*;
    use crate::app::studio::os_files::{Folder, Search};
    #[test]
    fn displayed_row_is_local_single_use_and_survives_filtering_only_as_a_new_list() {
        let dir = tempfile::Builder::new().prefix("file-pick-").tempdir().unwrap();
        let root = Some(dir.path());
        let stop = AtomicBool::new(false);
        let file = dir.path().join("定位第一项.log");
        std::fs::write(&file, "secret content").unwrap();
        let list = Plan(vec![Op::Files(Folder::Project, Search::default())]);
        let report = list.run(root, None, &stop, |_| true).unwrap();
        assert!(report.text.contains("定位第一项.log") && !report.text.contains("secret content"));
        assert!(report.executed.refreshable() && report.executed.file_rows().is_some());
        let action = report.executed.continuation("不要外发，复制第一项的路径").unwrap();
        assert!(!action.refreshable() && !action.diagnostic());
        let mut copied = action.run(root, None, &stop, |_| true).unwrap();
        assert!(copied.retry.is_none() && copied.executed.file_rows().is_none());
        assert_eq!(copied.executed.take_clipboard().as_deref(), file.to_str());
        assert!(copied.executed.take_clipboard().is_none());
        let refined = report.executed.continuation("按大小排序").unwrap();
        assert!(refined.refreshable() && refined.file_rows().is_none());
        let summary = report.executed.continuation("总大小").unwrap().run(root, None, &stop, |_| true).unwrap();
        assert!(summary.executed.file_rows().is_none());
        let ambiguous = Plan(vec![report.executed.0[0].clone(), Op::Storage]);
        let digest = report.executed.continuation("计算第 1 个的 SHA-256").unwrap();
        assert!(digest.picked_row() && !digest.refreshable());
        let checked = digest.run(root, None, &stop, |_| true).unwrap();
        assert!(checked.text.contains("SHA-256") && !checked.text.contains("secret content"));
        assert!(matches!(report.executed.follow_up("对比第1个和第2个").unwrap().0.as_slice(), [Op::ClarifyFile]));
        for plan in [&list, &copied.executed, &ambiguous, &summary.executed, &refined] {
            assert!(matches!(plan.continuation("计算第 1 个的 SHA-256").unwrap().0.as_slice(), [Op::ClarifyFile]));
            assert!(matches!(plan.continuation("定位第1个").unwrap().0.as_slice(), [Op::ClarifyFile]));
        }
        assert!(matches!(report.executed.follow_up("复制第2个的路径").unwrap().0.as_slice(), [Op::ClarifyFile]));
        assert!(matches!(Plan::parse("定位第2个").unwrap().0.as_slice(), [Op::ClarifyFile]));
        for q in [
            "定位第一项？",
            "不定位第一项",
            "不要复制第一项的路径",
            "翻译：定位第一项",
            "打开第二个并执行",
            "定位第一项，复制第一项的路径",
        ] {
            assert!(!report.executed.continuation(q).is_some_and(|v| v.0.iter().any(|o| matches!(o, Op::Pick(_)))), "{q}");
        }
        std::fs::remove_file(&file).unwrap();
        let refreshed = report.executed.run(root, None, &stop, |_| true).unwrap();
        assert!(refreshed.executed.file_rows().is_none());
        let mut stale = action.run(root, None, &stop, |_| true).unwrap();
        assert!(stale.retry.is_none() && stale.executed.take_clipboard().is_none());
    }
}
