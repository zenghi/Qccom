//! Each operation is scheduled by the foreground UI after a fresh scope check.
//! Workers can return data, never schedule their own next operation.
use super::*;

#[derive(Default)]
pub(in crate::app::studio) struct Pilot {
    pub(super) goal: String,
    pub(super) auto: Option<chat::Chat>,
    pub(super) filter: String,
    pub(super) available: Vec<Target>,
    pub(super) selected: Vec<Target>,
    pub(super) screens: Vec<Snapshot>,
    pub(super) active: usize,
    pub(super) picture: bool,
    pub(super) texture: Option<egui::TextureHandle>,
    pub(super) field: String,
    pub(super) picked: Option<usize>,
    pub(super) queue: VecDeque<Step>,
    pub(super) pending: Option<Step>,
    pub(super) history: Vec<String>,
    pub(super) status: String,
    pub(super) result: Option<String>,
    pub(super) job: Option<Job>,
    pub(super) scope: Option<Scope>,
    pub(super) manual: bool,
    pub(super) turns: usize,
    pub(super) waits: u8,
    pub(super) repairs: u8,
    pub(super) last: Option<Step>,
    pub(super) unchanged: bool,
    pub(super) confirmed: bool,
    pub(super) permits: Vec<Step>,
    #[cfg(test)]
    pub(super) driver: Option<fn(&[Snapshot], Option<&Step>) -> Result<Vec<Snapshot>, String>>,
}

#[derive(Clone, PartialEq, Eq)]
pub(super) struct Scope {
    pub(super) private: bool,
    root: Option<PathBuf>,
    provider: String,
    model: String,
    key: String,
    extra: String,
    pub(super) draft: String,
}
impl App {
    pub(super) fn pilot_scope(&self) -> Scope {
        let root = self.studio_root();
        let st = &self.studio;
        let p = &st.profile;
        Scope {
            private: st.private_draft || self.draft_must_stay_local(true, true) || root.as_deref().is_some_and(|p| self.ids_local_at(p)) || root.as_ref().is_some_and(|p| !p.exists()),
            root: root.map(|p| p.canonicalize().unwrap_or(p)),
            provider: format!("{}\n{}", p.name, p.base),
            model: p.model.clone(),
            key: hash_of(p.key.as_bytes()),
            extra: hash_of(st.safety.extra.as_bytes()),
            draft: hash_of(st.input.as_bytes()),
        }
    }
    pub(in crate::app::studio) fn guard_pilot(&mut self) {
        if !self.studio.open || self.studio.tab != Tab::Ask {
            self.studio.desktop_grant = None;
        }
        if let Some(scope) = &self.studio.pilot.scope {
            let tab = if self.studio.pilot.in_chat() { Tab::Ask } else { Tab::Pilot };
            if !self.studio.open
                || self.studio.tab != tab
                || self.studio.agent.running()
                || self.studio.in_flight.is_some()
                || self.studio.job.is_some()
                || self.studio.patch.running()
                || scope != &self.pilot_scope()
            {
                self.studio.pilot = Pilot::default();
                self.studio.note = t("已离开桌面任务或授权发生变化，后续操作已停止。").into();
            }
        }
    }
}

pub(super) struct Job {
    rx: Receiver<Result<Update, String>>,
    cancel: Arc<AtomicBool>,
    start: Instant,
    timeout: Duration,
}
impl Drop for Job {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Release);
    }
}
pub(super) enum Update {
    Preview(Vec<Snapshot>),
    Found(Vec<Target>, Vec<Snapshot>),
    Clarify(String),
    Reply(String),
    Observed(Vec<Target>, Vec<Snapshot>, Option<(Step, String)>),
}

// A stuck third-party window must never block egui or lead to unlimited workers.
#[cfg(windows)]
pub(super) fn with_desktop<T>(cancel: &AtomicBool, op: impl FnOnce() -> Result<T, String>) -> Result<T, String> {
    static BUSY: AtomicBool = AtomicBool::new(false);
    if BUSY.swap(true, Ordering::AcqRel) {
        return Err("上一次窗口调用尚未返回".into());
    }
    struct Release;
    impl Drop for Release {
        fn drop(&mut self) {
            BUSY.store(false, Ordering::Release);
        }
    }
    let _guard = Release;
    check(cancel)?;
    op()
}
pub(super) fn check(cancel: &AtomicBool) -> Result<(), String> {
    if cancel.load(Ordering::Acquire) {
        Err(t("已停止").into())
    } else {
        Ok(())
    }
}

#[cfg(windows)]
pub(super) fn read(targets: &[Target], picture: Option<usize>, cancel: &AtomicBool) -> Result<Vec<Snapshot>, String> {
    targets
        .iter()
        .enumerate()
        .map(|(i, t)| {
            check(cancel)?;
            native::inspect(t, picture == Some(i), cancel).map_err(|e| format!("#{} · {}", i + 1, e))
        })
        .collect()
}

impl Pilot {
    pub(in crate::app::studio) fn completed(&self) -> bool {
        self.result.is_some()
    }

    pub(super) fn clear_screens(&mut self) {
        self.screens.clear();
        self.texture = None;
        self.picked = None;
        self.field.clear();
        self.queue.clear();
        self.permits.clear();
        self.confirmed = false;
        self.history.clear();
        self.status.clear();
        self.active = 0;
    }
    pub(super) fn finish(&mut self, message: impl Into<String>) {
        self.job = None;
        self.pending = None;
        self.queue.clear();
        self.permits.clear();
        self.last = None;
        self.field.clear();
        self.status.clear();
        self.result = Some(message.into());
    }
    pub(super) fn spawn(&mut self, label: &str, seconds: u64, work: impl FnOnce(&AtomicBool) -> Result<Update, String> + Send + 'static) {
        if self.job.is_some() || self.result.is_some() {
            return;
        }
        let (tx, rx) = mpsc::sync_channel(1);
        let cancel = Arc::new(AtomicBool::new(false));
        let flag = cancel.clone();
        self.status = label.into();
        match std::thread::Builder::new().name("qccom-window-task".into()).spawn(move || {
            let _ = tx.send(check(&flag).and_then(|_| work(&flag)));
        }) {
            Ok(_) => {
                self.job = Some(Job {
                    rx,
                    cancel,
                    start: Instant::now(),
                    timeout: Duration::from_secs(seconds),
                })
            }
            Err(_) => self.finish("无法启动桌面任务"),
        }
    }
    pub(super) fn preview(&mut self) {
        self.clear_screens();
        if self.selected.is_empty() || self.selected.len() > MAX_WINDOWS {
            return;
        }
        #[cfg(windows)]
        {
            let targets = self.selected.clone();
            let picture = self.picture.then_some(0);
            self.spawn(t("识别控件"), 20, move |cancel| with_desktop(cancel, || read(&targets, picture, cancel).map(Update::Preview)));
        }
        #[cfg(not(windows))]
        self.finish(t("外部窗口控制仅在 Windows 可用"));
    }
    pub(super) fn poll(&mut self, profile: &Profile, extra: &str) {
        if self.auto.as_ref().is_some_and(|a| a.started.elapsed() >= Duration::from_secs(600)) && self.result.is_none() {
            self.finish("本轮桌面任务已到 10 分钟上限。请核对当前窗口。");
            return;
        }
        let Some(job) = &self.job else { return };
        let result = if job.start.elapsed() >= job.timeout {
            Err("等待超时，已停止后续操作。请核对窗口现状，勿重复提交。".to_owned())
        } else {
            match job.rx.try_recv() {
                Ok(r) => r,
                Err(mpsc::TryRecvError::Empty) => return,
                Err(_) => Err("桌面任务意外中断".into()),
            }
        };
        self.job = None;
        self.status.clear();
        match result {
            Err(e) => self.finish(guard::mask(&e, &profile.key, extra).0),
            Ok(Update::Found(targets, screens)) => self.found(targets, screens, profile, extra),
            Ok(Update::Clarify(msg)) => {
                if let Some(a) = &mut self.auto {
                    a.hint.clear();
                    a.stage = chat::Stage::Clarify(msg);
                }
            }
            Ok(Update::Preview(screens)) => self.screens = screens,
            Ok(Update::Reply(reply)) => self.received(profile, extra, &reply),
            Ok(Update::Observed(targets, screens, step)) => {
                self.selected = targets;
                self.observed(screens, step);
                self.after_observation(profile, extra);
            }
        }
    }

    pub(super) fn observed(&mut self, screens: Vec<Snapshot>, step: Option<(Step, String)>) {
        if let Some(auto) = &mut self.auto {
            match &step {
                Some((s, _)) => auto.checks.record(s, &self.screens, &screens),
                None => auto.checks.recheck(&self.screens, &screens),
            }
        }
        if let Some((step, receipt)) = step {
            self.unchanged = self
                .screens
                .get(step.window)
                .zip(screens.get(step.window))
                .is_none_or(|(old, new)| old.controls == new.controls && (old.jpeg.is_none() || new.jpeg.is_none() || old.jpeg == new.jpeg));
            let delta = if self.unchanged { "未观察到界面变化" } else { "已观察到界面变化" };
            self.history.push(format!("{} · {receipt} · {delta}", step.caption()));
            self.last = Some(step);
        } else {
            if self.last.as_ref().is_some_and(|s| self.screens.get(s.window) != screens.get(s.window)) {
                self.unchanged = false;
            }
            self.history.push("等待后已重新识别".into());
        }
        self.texture = None;
        self.picked = None;
        self.screens = screens;
    }

    pub(super) fn model_allowed(&self, p: &Profile) -> Result<bool, String> {
        p.validate(false)?;
        let local = p.validate_address()?;
        if !local && (self.scope.as_ref().is_none_or(|s| s.private) || guard::explicit_local(&self.goal)) {
            return Err(t("受限草稿只可使用本机模型").into());
        }
        Ok(local)
    }
    pub(super) fn advance(&mut self, p: &Profile, extra: &str) {
        if self.job.is_some() || self.pending.is_some() || self.result.is_some() {
            return;
        }
        if self.manual && self.queue.is_empty() {
            self.finish(t("步骤已运行，请核对窗口结果。"));
            return;
        }
        if self.turns >= self.limit() {
            self.finish("已到本次步骤上限，未继续执行");
            return;
        }
        if self.manual {
            if let Some(step) = self.queue.pop_front() {
                self.turns += 1;
                self.dispatch(Some(step), false);
            }
            return;
        }
        let local = match self.model_allowed(p) {
            Ok(l) => l,
            Err(e) => {
                self.finish(e);
                return;
            }
        };
        if !local && !self.confirmed {
            self.finish("尚未授权发送窗口信息");
            return;
        }
        if self.screens.is_empty() || self.screens.len() != self.selected.len() || self.goal.trim().is_empty() {
            self.finish("请先选择窗口并描述目标");
            return;
        }
        let picture = self
            .screens
            .get(self.active)
            .and_then(|s| s.jpeg.clone())
            .filter(|_| self.picture && (local || self.turns == 0 || self.auto.as_ref().is_some_and(|a| a.visual && self.confirmed && self.active == 0)));
        // Point proposals are valid only against the image attached to this
        // exact request. In particular a retry may now be text-only.
        for (index, screen) in self.screens.iter_mut().enumerate() {
            if picture.is_none() || index != self.active {
                screen.jpeg = None;
            }
        }
        let context = context(
            &self.goal,
            &self.selected,
            &self.screens,
            &self.history,
            self.limit() - self.turns,
            picture.as_ref().map(|_| self.active),
            |s| guard::mask(s, &p.key, extra).0,
        );
        self.turns += 1;
        let profile = p.clone();
        self.spawn(t("分析下一步"), 70, move |cancel| {
            provider::pilot::next(&profile, &context, picture.as_deref(), cancel).map(Update::Reply)
        });
    }
    pub(super) fn received(&mut self, p: &Profile, extra: &str, reply: &str) {
        match decode(reply, &self.screens) {
            Ok(Next::End(ok, msg)) => {
                if ok {
                    if let Some(auto) = &mut self.auto {
                        let summary = auto.checks.summary(&self.goal, &guard::mask(&msg, &p.key, extra).0);
                        if !auto.checks.corrective && auto.checks.missing_action(&self.goal) {
                            auto.checks.corrective = true;
                            self.history.push("尚未执行用户要求的操作。请根据当前控件继续，若无法完成请返回 blocked。".into());
                            self.advance(p, extra);
                        } else {
                            self.finish(summary);
                        }
                        return;
                    }
                }
                let label = if ok { t("模型结论") } else { t("任务受阻") };
                self.finish(format!("{label} · {}", guard::mask(&msg, &p.key, extra).0));
            }
            Ok(Next::Wait) if self.waits < 2 => {
                self.waits += 1;
                self.dispatch(None, p.validate_address() == Ok(true));
            }
            Ok(Next::Wait) => self.finish("连续等待未取得进展，已停止"),
            Err(e) if self.repairs == 0 && self.turns < self.limit() => {
                // One corrective turn for a malformed proposal. No OS action was issued.
                self.repairs += 1;
                self.history.push(format!("未执行 · {e}，请根据现有控件更正。"));
                self.advance(p, extra);
            }
            Err(e) => self.finish(e),
            Ok(Next::Act(step)) => {
                self.waits = 0;
                if self
                    .last
                    .as_ref()
                    .is_some_and(|last| last.window == step.window && last.control.key == step.control.key && last.input == step.input)
                    && self.unchanged
                {
                    self.finish("未看到上一次操作生效，已阻止重复执行。");
                    return;
                }
                if let Input::Type(text) = &step.input {
                    if guard::mask(text, &p.key, extra).1 > 0 {
                        self.finish("输入包含敏感信息，请手动填写。");
                        return;
                    }
                }
                self.active = step.window;
                self.texture = None;
                self.picked = self.screens[self.active].controls.iter().position(|c| c.key == step.control.key);
                if self.in_chat() {
                    self.chat_decision(step, p, extra);
                    return;
                }
                // A local one-use grant must match the entire original control including geometry.
                let permit = self.permits.iter().position(|s| s == &step && step.permittable());
                if let Some(idx) = permit {
                    self.permits.remove(idx);
                }
                if permit.is_some() || matches!(step.input, Input::Focus) || (matches!(step.input, Input::Key(_)) && step.control.focused && matches!(step.control.role.as_str(), "Edit" | "Document"))
                {
                    self.dispatch(Some(step), p.validate_address() == Ok(true));
                } else {
                    self.pending = Some(step);
                }
            }
        }
    }
    pub(super) fn dispatch(&mut self, step: Option<Step>, local: bool) {
        let step = match step.map(|s| s.resolve(&self.screens)).transpose() {
            Ok(step) => step,
            Err(e) => {
                self.finish(e);
                return;
            }
        };
        #[cfg(test)]
        if let Some(driver) = self.driver {
            let screens = self.screens.clone();
            let targets = self.selected.clone();
            self.spawn("fixture", 2, move |_| {
                let next = driver(&screens, step.as_ref())?;
                Ok(Update::Observed(targets, next, step.map(|s| (s, "fixture receipt".to_owned()))))
            });
            return;
        }
        #[cfg(windows)]
        {
            let mut targets = self.selected.clone();
            if let Some(s) = &step {
                self.active = s.window;
            }
            let picture = if self.picture && local {
                Some(self.active)
            } else if self.picture && self.confirmed && self.auto.as_ref().is_some_and(|a| a.visual) && self.active == 0 {
                Some(0)
            } else {
                None
            };
            let label = step.as_ref().map_or_else(|| t("识别控件").into(), Step::caption);
            self.spawn(&label, 25, move |cancel| {
                with_desktop(cancel, || {
                    let receipt = if let Some(step) = step {
                        let target = targets.get(step.window).ok_or("窗口不存在")?;
                        let msg = native::act(target, &step.control, &step.input, cancel)?;
                        Some((step, msg))
                    } else {
                        None
                    };
                    for _ in 0..if receipt.is_some() { 4 } else { 12 } {
                        check(cancel)?;
                        std::thread::sleep(Duration::from_millis(60));
                    }
                    if let Some((s, msg)) = &receipt {
                        if matches!(s.input, Input::Type(_) | Input::Fill(_)) {
                            targets[s.window] = native::follow_rename(&targets[s.window], cancel).map_err(|e| format!("{msg}。无法复核窗口，未重试。{e}"))?;
                        }
                    }
                    let screens = read(&targets, picture, cancel).map_err(|e| match &receipt {
                        Some((s, msg)) => format!("{} · {msg}。无法复核，未重试。{e}", s.caption()),
                        None => e,
                    })?;
                    Ok(Update::Observed(targets, screens, receipt))
                })
            });
        }
        #[cfg(not(windows))]
        {
            let _ = (step, local);
            self.finish(t("外部窗口控制仅在 Windows 可用"));
        }
    }
}
