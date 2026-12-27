//! A desktop turn stays inside Ask. Window enumeration, selection and launch
//! decisions never call a provider or upload an inventory of unrelated windows.
use super::*;
use run::Scope;
#[cfg(windows)]
use run::Update;
use verify::{Checks, Evidence};
const TURN_LIMIT: usize = 32;

#[derive(Default)]
pub(super) enum Stage {
    #[default]
    Locating,
    Clarify(String),
    Permission,
    Running,
}
pub(super) struct Chat {
    pub(super) stage: Stage,
    pub(super) checks: Checks,
    pub(super) started: Instant,
    pub(super) local_step: bool,
    pub(super) grant: Option<Grant>,
    pub(super) remember: bool,
    pub(super) hint: String,
    pub(super) visual: bool,
}
impl Default for Chat {
    fn default() -> Self {
        Self {
            stage: Stage::Locating,
            checks: Checks::default(),
            started: Instant::now(),
            local_step: false,
            grant: None,
            remember: false,
            hint: String::new(),
            visual: false,
        }
    }
}

// Optional, in-memory text grant: exact same window(s), project, API origin,
// credential, redaction rules and model. Never includes screenshots.
pub(in crate::app::studio) struct Grant {
    scope: Scope,
    selected: Vec<Target>,
    created: Instant,
}
impl Grant {
    fn matches(&self, scope: &Scope, selected: &[Target]) -> bool {
        let mut current = scope.clone();
        current.draft.clear();
        self.created.elapsed() < Duration::from_secs(900) && self.scope == current && self.selected == selected
    }
}

fn wants_image(goal: &str, no_controls: bool) -> bool {
    let Some(s) = intent::action_words(goal) else { return false };
    (no_controls
        || ["看图", "图像", "截图", "屏幕", "画面", "视觉", "识别界面", "screenshot", "screen image", "visually", "current screen"]
            .iter()
            .any(|k| s.contains(k)))
        && ![
            "不要截图",
            "禁止截图",
            "不用截图",
            "不截图",
            "不要上传图",
            "不要发图",
            "仅用控件",
            "只用控件",
            "no screenshot",
            "without screenshot",
            "controls only",
        ]
        .iter()
        .any(|k| s.contains(k))
}

#[cfg(windows)]
fn enumerate(cancel: &AtomicBool) -> Result<Vec<(Target, String)>, String> {
    let mut windows = Vec::new();
    for target in desktop::windows() {
        run::check(cancel)?;
        if target::viable(&target) {
            if let Some(name) = desktop::window_application(&target) {
                windows.push((target, name));
            }
        }
    }
    Ok(windows)
}

#[cfg(windows)]
fn discover(goal: &str, hint: &str, cancel: &AtomicBool) -> Result<Update, String> {
    use windows_sys::Win32::UI::WindowsAndMessaging::IsIconic;
    let query = if hint.is_empty() { goal } else { hint };
    let mut windows = enumerate(cancel)?;
    let mut opened = false;
    if hint.is_empty() {
        if let Some(exe) = target::should_launch(goal, &windows) {
            if !matches!(exe, "notepad.exe" | "calc.exe" | "mspaint.exe") {
                return Err("不支持启动此应用".into());
            }
            computer::launch(exe, cancel)?;
            opened = true;
            for _ in 0..40 {
                run::check(cancel)?;
                std::thread::sleep(Duration::from_millis(150));
                windows = enumerate(cancel)?;
                if target::resolve(goal, &windows).is_ok() {
                    break;
                }
            }
        }
    }
    if !target::prioritize_foreground(&mut windows) && target::wants_current(query) {
        return Ok(Update::Clarify("没有可识别的前台窗口。".into()));
    }
    let found = if hint.is_empty() { target::resolve(goal, &windows) } else { target::resolve_hint(hint, &windows) };
    let targets = match found {
        Ok(v) if !v.is_empty() && v.len() <= MAX_WINDOWS => v,
        Err(reason) => return Ok(Update::Clarify(reason)),
        _ => return Ok(Update::Clarify("未能唯一确定任务窗口。".into())),
    };
    for target in &targets {
        run::check(cancel)?;
        // SAFETY: IsIconic only queries the OS. The restore path rechecks pid, title and HWND.
        if unsafe { IsIconic(target.handle as _) != 0 } {
            desktop::window_op(target, &Action::Restore)?;
            for _ in 0..10 {
                run::check(cancel)?;
                std::thread::sleep(Duration::from_millis(80));
                if unsafe { IsIconic(target.handle as _) == 0 } {
                    break;
                }
            }
        }
    }
    if opened {
        std::thread::sleep(Duration::from_millis(260));
    }
    let mut screens = run::read(&targets, None, cancel)?;
    // A just-launched app may expose its frame before its document.
    if opened && screens.iter().all(|s| !s.controls.iter().any(|c| c.writable || c.clickable)) {
        for _ in 0..3 {
            run::check(cancel)?;
            std::thread::sleep(Duration::from_millis(300));
            screens = run::read(&targets, None, cancel)?;
            if screens.iter().any(|s| s.controls.iter().any(|c| c.writable || c.clickable)) {
                break;
            }
        }
    }
    if wants_image(goal, screens[0].controls.is_empty()) {
        screens[0] = native::inspect(&targets[0], true, cancel)?;
    }
    Ok(Update::Found(targets, screens))
}

impl Pilot {
    pub(in crate::app::studio) fn in_chat(&self) -> bool {
        self.auto.is_some()
    }
    pub(super) fn limit(&self) -> usize {
        if self.in_chat() {
            TURN_LIMIT
        } else {
            MAX_STEPS
        }
    }
    pub(super) fn discover(&mut self) {
        if self.goal.trim().is_empty() {
            self.finish("请在桌面任务后说明想操作的软件和目标。");
            return;
        }
        #[cfg(windows)]
        {
            let Some(chat) = &mut self.auto else { return };
            chat.stage = Stage::Locating;
            let hint = chat.hint.trim().to_owned();
            let goal = self.goal.clone();
            self.spawn(t("正在定位任务窗口"), 38, move |cancel| run::with_desktop(cancel, || discover(&goal, &hint, cancel)));
        }
        #[cfg(not(windows))]
        self.finish(t("外部窗口控制仅在 Windows 可用"));
    }

    pub(super) fn found(&mut self, selected: Vec<Target>, screens: Vec<Snapshot>, p: &Profile, extra: &str) {
        if selected.is_empty() || screens.len() != selected.len() || selected.len() > MAX_WINDOWS {
            self.finish("未能验证任务窗口");
            return;
        }
        self.selected = selected;
        self.screens = screens;
        self.active = 0;
        self.picture = self.screens[0].jpeg.is_some();
        let Some(auto) = &mut self.auto else {
            return;
        };
        auto.stage = Stage::Running;
        auto.visual = self.picture;
        if !intent::read_only(&self.goal) {
            if let Some(step) = intent::local(&self.goal, &self.screens) {
                if let Input::Fill(text) | Input::Type(text) = &step.input {
                    if guard::mask(text, &p.key, extra).1 > 0 {
                        self.finish("输入包含敏感信息，请手动填写。");
                        return;
                    }
                }
                // Deterministic steps never overwrite an existing field.
                if !matches!(step.input, Input::Type(_)) {
                    self.turns = 1;
                    auto.local_step = true;
                    self.dispatch(Some(step), false);
                    return;
                }
            }
        }
        let local = match self.model_allowed(p) {
            Ok(v) => v,
            Err(e) => {
                self.finish(format!("{e}。请在 AI 模型设置中配置可用服务。"));
                return;
            }
        };
        if !local {
            let auto = self.auto.as_mut().unwrap();
            if self.picture || !self.scope.as_ref().is_some_and(|scope| auto.grant.as_ref().is_some_and(|g| g.matches(scope, &self.selected))) {
                auto.stage = Stage::Permission;
                return;
            }
            self.confirmed = true;
        }
        self.advance(p, extra);
    }

    pub(super) fn after_observation(&mut self, p: &Profile, extra: &str) {
        if let Some(auto) = &mut self.auto {
            if auto.checks.last == Evidence::Uncertain && auto.checks.rescans < 2 {
                auto.checks.rescans += 1;
                self.dispatch(None, p.validate_address() == Ok(true));
                return;
            }
            if auto.local_step {
                let result = match auto.checks.last {
                    Evidence::Readback => t("已执行并回读核对。"),
                    Evidence::Changed => t("已执行，观察到窗口内容变化。"),
                    _ => t("已提交操作，未观察到可验证的变化，未重复执行。"),
                };
                self.finish(result);
                return;
            }
        }
        self.advance(p, extra);
    }

    // Only the exact goal typed into the current composer can authorize local actions.
    pub(super) fn chat_decision(&mut self, step: Step, p: &Profile, extra: &str) {
        if intent::read_only(&self.goal) {
            self.finish("这是只读任务，已拦截模型提出的操作。");
            return;
        }
        // A single writable field across two applications alone does not
        // establish which application should receive the user's text.
        let allowed = intent::automatic(&self.goal, &step, &self.screens).filter(|s| {
            self.selected.len() == 1
                || (matches!(s.input, Input::Fill(_))
                    && self.selected.get(s.window).is_some_and(|w| {
                        let title = w.title.to_ascii_lowercase();
                        ["记事本", "notepad"].iter().any(|name| title == *name || title.ends_with(&format!(" - {name}")))
                    }))
        });
        let step = allowed.as_ref().unwrap_or(&step).clone();
        if let Input::Fill(text) | Input::Type(text) = &step.input {
            if guard::mask(text, &p.key, extra).1 > 0 {
                self.finish("输入包含敏感信息，请手动填写。");
                return;
            }
        }
        if self.auto.as_ref().is_some_and(|a| a.checks.repeated(&step)) {
            self.finish("检测到重复操作，已停止。请核对窗口结果。");
            return;
        }
        if allowed.is_some() {
            self.dispatch(Some(step), p.validate_address() == Ok(true));
        } else {
            self.pending = Some(step);
        }
    }
}

impl Pilot {
    fn authorize(&mut self, p: &Profile, extra: &str, images: bool) {
        if self.model_allowed(p) != Ok(false) || self.scope.is_none() || self.selected.is_empty() {
            self.finish("授权范围已变化，请重新发起任务。");
            return;
        }
        let Some(a) = self.auto.as_mut() else { return };
        if !matches!(a.stage, Stage::Permission) {
            return;
        }
        if !images {
            for screen in &mut self.screens {
                screen.jpeg = None;
            }
            self.texture = None;
            self.picture = false;
        }
        a.visual = self.picture && images;
        a.stage = Stage::Running;
        if a.remember && !images {
            let mut scope = self.scope.clone().unwrap();
            scope.draft.clear();
            a.grant = Some(Grant {
                scope,
                selected: self.selected.clone(),
                created: Instant::now(),
            });
        } else {
            a.grant = None;
        }
        self.confirmed = true;
        self.advance(p, extra);
    }

    fn inline_prompt(&mut self, ui: &mut egui::Ui, p: &Profile, extra: &str) {
        if self.pending.is_some() {
            self.review(ui, p);
            return;
        }
        let Some(a) = &mut self.auto else { return };
        match &a.stage {
            Stage::Clarify(reason) => {
                ui.label(reason);
                let resp = ui.add(
                    egui::TextEdit::singleline(&mut a.hint)
                        .desired_width(f32::INFINITY)
                        .char_limit(200)
                        .hint_text(t("补充应用名称或窗口标题，例如 测试记录.txt")),
                );
                let submit = resp.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
                if !a.hint.trim().is_empty() && (ui.button(t("继续识别")).clicked() || submit) {
                    self.discover();
                }
            }
            Stage::Permission => {
                ui.strong(format!("{}  ·  {}", p.name, p.model));
                ui.add(egui::Label::new(p.endpoint(false)).truncate()).on_hover_text(p.endpoint(false));
                ui.label(t("仅发送任务、目标窗口标题、控件描述和操作记录。文字按当前规则脱敏。"));
                if !self.picture {
                    ui.checkbox(&mut a.remember, t("助手保持打开时，相同窗口可复用文字授权 15 分钟"));
                } else {
                    ui.colored_label(WARN(), t("图像无法自动脱敏。允许后，本任务可连续发送 #1 窗口画面。"));
                    self.image(ui);
                }
                ui.horizontal_wrapped(|ui| {
                    if self.picture && ui.button(t("允许本次画面分析")).clicked() {
                        self.authorize(p, extra, true);
                    } else if ui.button(t("仅用控件继续")).clicked() {
                        self.authorize(p, extra, false);
                    }
                });
            }
            _ => {}
        }
    }
}

impl App {
    pub(in crate::app::studio) fn desktop_turn(&mut self, ui: &mut egui::Ui) {
        self.guard_pilot();
        if !self.studio.pilot.in_chat() {
            return;
        }
        let st = &mut self.studio;
        let p = &st.profile;
        let extra = &st.safety.extra;
        let task = &mut st.pilot;
        let mut stop = ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape));
        let area = ui.available_rect_before_wrap();
        ui.painter().rect_filled(area, 8., BG0());
        let pad = if area.width() < 400. { 8 } else { 14 };
        egui::Frame::new().inner_margin(pad).show(ui, |ui| {
            // Keep Stop reachable even when an approval contains long text or an image.
            ui.horizontal(|ui| {
                if task.job.is_some() {
                    ui.spinner();
                }
                ui.label(RichText::new(t("桌面任务")).color(ACCENT()).strong());
                if ui.available_width() > 160. {
                    ui.small(format!("{} / {}  ·  {} s", task.turns, task.limit(), task.auto.as_ref().unwrap().started.elapsed().as_secs()));
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    stop |= ui.button(RichText::new(t("停止任务")).color(WARN())).on_hover_text("Esc").clicked();
                });
            });
            if stop {
                task.finish(t("已停止"));
            }
            task.poll(p, extra);
            if task.completed() {
                return;
            }
            ui.separator();
            let stage = (task.turns, task.job.is_some(), task.pending.is_some());
            egui::ScrollArea::vertical().auto_shrink([false, false]).id_salt(("ask-desktop", stage)).show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                let goal = guard::mask(&task.goal, &p.key, extra).0;
                ask::chat_message(ui, true, &goal);
                for (i, w) in task.selected.iter().enumerate() {
                    let title = printable(&w.title, 180);
                    ui.add(egui::Label::new(RichText::new(format!("#{}  {}", i + 1, title)).color(TEXT2())).truncate()).on_hover_text(title);
                }
                ui.add_space(6.);
                egui::Frame::new().fill(BG2()).corner_radius(10.).inner_margin(10).show(ui, |ui| {
                    ui.set_min_width(ui.available_width());
                    if task.job.is_some() {
                        ui.label(&task.status);
                    } else {
                        task.inline_prompt(ui, p, extra);
                    }
                    if !task.history.is_empty() {
                        ui.separator();
                        ui.collapsing(format!("{} · {}", t("执行记录"), task.history.len()), |ui| {
                            for line in &task.history {
                                ui.label(guard::mask(line, &p.key, extra).0);
                            }
                        });
                    }
                });
            });
        });
        if self.studio.pilot.completed() {
            let mut task = std::mem::take(&mut self.studio.pilot);
            let mut a = task.auto.take().unwrap();
            if !stop {
                self.studio.desktop_grant = a.grant.take();
            }
            let root = self.studio_root();
            let goal = self.studio.input.clone();
            let receipt = task.result.take().unwrap_or_default();
            let info = task
                .selected
                .iter()
                .enumerate()
                .map(|(idx, w)| format!("#{}  {}", idx + 1, printable(&w.title, 150)))
                .chain(task.history)
                .collect::<Vec<_>>()
                .join("\n");
            self.studio.record_pilot(root, &goal, receipt);
            self.studio.desktop_details(&info);
            ui.ctx().request_repaint();
        } else {
            ui.ctx()
                .request_repaint_after(if self.studio.pilot.job.is_some() { Duration::from_millis(75) } else { Duration::from_secs(1) });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::super::tests::fixture;
    use super::*;
    #[test]
    fn grants_never_cover_a_different_window_provider_or_expired_session() {
        let mut app = fixture();
        let selected = vec![Target {
            handle: 55,
            pid: 6,
            title: "fixture".into(),
        }];
        let scope = app.pilot_scope();
        let mut grant = Grant {
            scope: scope.clone(),
            selected: selected.clone(),
            created: Instant::now(),
        };
        grant.scope.draft.clear();
        app.studio.input = "next question".into();
        assert!(grant.matches(&app.pilot_scope(), &selected));
        let mut other = selected.clone();
        other[0].title.push('2');
        assert!(!grant.matches(&scope, &other));
        app.studio.profile.key = "mock".into();
        assert!(!grant.matches(&app.pilot_scope(), &selected));
        grant.created -= Duration::from_secs(901);
        assert!(!grant.matches(&scope, &selected));
        app.studio.desktop_grant = Some(grant);
        app.studio.open = false;
        app.guard_pilot();
        assert!(app.studio.desktop_grant.is_none());
    }
    #[test]
    fn screen_capture_is_scoped_and_optional() {
        assert!(wants_image("识别当前屏幕", false));
        assert!(!wants_image("在记事本输入“识别屏幕”", false));
        assert!(!wants_image("只用控件读取当前窗口", true));
        assert!(!wants_image("在记事本输入文字", false));
        assert!(!wants_image("不要截图，识别屏幕", false));
        assert!(!wants_image("controls only", true));
    }
}
