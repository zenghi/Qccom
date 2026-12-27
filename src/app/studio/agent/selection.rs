//! Operator-only verification of the checked files. Neither these actions nor
//! their output are part of the provider's tool protocol or conversation.
use super::*;

#[derive(Default)]
pub(super) struct LocalCheck {
    pub preview: Option<Preview>,
    pub report: Option<Report>,
    job: Option<Job>,
    previous: Option<Verification>,
}
pub(super) struct Preview {
    pub paths: Vec<String>,
    pub options: Vec<Verification>,
    pub selected: Verification,
}
pub(super) struct Report {
    pub action: Verification,
    pub pass: bool,
    pub elapsed: Duration,
    pub output: String,
    paths: Vec<String>,
}
struct Job {
    paths: Vec<String>,
    action: Verification,
    cancel: Arc<AtomicBool>,
    start: Instant,
    rx: Receiver<Result<String, String>>,
}
impl Drop for Job {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Release);
    }
}

impl LocalCheck {
    pub fn reset_scope(&mut self) {
        if !self.running() {
            self.preview = None;
            self.report = None;
        }
    }
    pub fn running(&self) -> bool {
        self.job.is_some()
    }
    pub fn cancel(&self) {
        if let Some(job) = &self.job {
            job.cancel.store(true, Ordering::Release);
        }
    }
    pub fn progress(&self) -> Option<(&'static str, u64, bool)> {
        self.job.as_ref().map(|job| (job.action.title(), job.start.elapsed().as_secs(), job.cancel.load(Ordering::Acquire)))
    }
}

impl Task {
    fn matches_selection(&self, paths: &[String]) -> bool {
        self.review.iter().filter(|f| f.keep).map(|f| &f.path).eq(paths.iter())
    }
    pub(super) fn selected_report(&self) -> Option<&Report> {
        self.local_check.report.as_ref().filter(|r| self.matches_selection(&r.paths))
    }
    pub(super) fn visible_check(&self) -> Option<(Verification, bool)> {
        if let Some(r) = self.selected_report() {
            return Some((r.action, r.pass));
        }
        self.checked.filter(|_| self.review.iter().all(|f| f.keep))
    }
    pub(super) fn poll_selection(&mut self, ctx: &egui::Context, p: &Profile, valid: bool) {
        let Some(job) = &self.local_check.job else { return };
        let current = valid && self.matches_selection(&job.paths) && !self.applied();
        if !current {
            self.local_check.cancel();
        }
        let result = match job.rx.try_recv() {
            Ok(r) => r,
            Err(mpsc::TryRecvError::Empty) => {
                ctx.request_repaint_after(Duration::from_millis(100));
                return;
            }
            Err(_) => Err(t("工程工具异常退出").into()),
        };
        let job = self.local_check.job.take().unwrap();
        if !current || job.cancel.load(Ordering::Acquire) {
            self.note = t("本地验证已取消，结果已丢弃。").into();
            return;
        }
        let pass = result.is_ok();
        let raw = result.unwrap_or_else(|e| e);
        let (mut output, _) = guard::mask(&raw, &p.key, &self.binding.as_ref().unwrap().extra);
        if output.len() > 32 * 1024 {
            output.truncate(output.floor_char_boundary(32 * 1024));
            output.push_str("\n[…]");
        }
        self.local_check.report = Some(Report {
            paths: job.paths.clone(),
            action: job.action,
            pass,
            elapsed: job.start.elapsed(),
            output,
        });
    }
}

impl App {
    pub(super) fn check_selection(&mut self, ctx: &egui::Context, run: bool) -> Result<(), String> {
        let root = self.studio_root().ok_or("请打开原工程")?;
        let task = &mut self.studio.agent.task;
        if !self.studio.open || task.active() || task.applied() || task.plan_only || task.confirm_write || !matches!(task.phase, Phase::Done | Phase::Paused | Phase::Failed) {
            return Err(t("请选择尚未应用的改动").into());
        }
        let binding = task.binding.as_ref().ok_or("缺少工程")?;
        let workspace = task.workspace.as_ref().ok_or("缺少草稿")?;
        if !binding.matches(Some(&root), &self.studio.profile, &self.studio.safety.extra) || root.canonicalize().as_ref().ok() != Some(&binding.canonical) || workspace.root != binding.canonical {
            return Err(t("工程、模型或脱敏设置已变化，请切回原配置或新建任务").into());
        }
        let paths = task.review.iter().filter(|f| f.keep).map(|f| f.path.clone()).collect::<Vec<_>>();
        let scope = workspace.selection(&paths)?;
        if !run {
            let options = Verification::ALL.into_iter().filter(|a| a.supports(&scope)).collect::<Vec<_>>();
            let selected = task
                .local_check
                .previous
                .or_else(|| task.checked.map(|c| c.0))
                .filter(|a| options.contains(a))
                .or_else(|| options.first().copied())
                .ok_or_else(|| t("未找到可用的构建或测试入口。请检查工程根目录和 Git 跟踪文件。").to_owned())?;
            task.local_check.preview = Some(Preview { paths, options, selected });
            return Ok(());
        }
        let preview = task.local_check.preview.take().ok_or_else(|| t("请先核对验证范围").to_owned())?;
        let action = preview.selected;
        if paths != preview.paths || !preview.options.contains(&action) || !action.supports(&scope) {
            return Err(t("请先核对验证范围").into());
        }
        self.code.agent_write_guard(&binding.canonical, &paths)?;
        let cancel = Arc::new(AtomicBool::new(false));
        let flag = cancel.clone();
        let ctx = ctx.clone();
        let (tx, rx) = mpsc::sync_channel(1);
        std::thread::Builder::new()
            .name("qccom-selected-verify".into())
            .spawn(move || {
                let _ = tx.send(scope.verify(action, flag));
                ctx.request_repaint();
            })
            .map_err(|e| e.to_string())?;
        task.revoke();
        if task.phase == Phase::Done {
            task.note.clear();
        }
        task.local_check.previous = Some(action);
        task.local_check.report = None;
        if paths.len() == task.review.len() {
            task.checked = None;
        }
        task.local_check.job = Some(Job {
            paths,
            action,
            cancel,
            start: Instant::now(),
            rx,
        });
        Ok(())
    }
}
