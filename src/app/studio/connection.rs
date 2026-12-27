//! Model settings are a local edit transaction. A test runs against its own
//! snapshot, never against an active task or the ordinary question channel.
use super::*;
use catalog::Role;
use provider::{Probe, Probes};

mod catalog;
mod form;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Test {
    List,
    Check(Probe),
}
struct Job {
    test: Test,
    target: Option<(Role, provider::ProbeId)>,
    started: Instant,
    rx: Receiver<Result<Vec<String>, provider::RequestError>>,
}
#[derive(Clone, Copy, PartialEq, Default)]
enum Group {
    #[default]
    All,
    Cloud,
    Local,
    Custom,
}
#[derive(Default)]
struct Browser {
    group: Group,
    query: String,
    open: bool,
}
pub(super) struct Setup {
    back: Tab,
    browser: Browser,
    draft: Profile,
    drafts: std::collections::HashMap<String, (Profile, bool, Probes)>,
    remember: bool,
    generation: u128,
    confirm_clear: bool,
    focus_key: bool,
    reveal: bool,
    models: Vec<String>,
    search: String,
    picking: bool,
    saved_hits: Vec<String>,
    catalog: bool,
    probes: Probes,
    job: Option<Job>,
    check_role: Role,
    feedback: Option<(bool, String)>,
    reload: bool,
}
impl Setup {
    fn new(st: &Studio, back: Tab) -> Self {
        Self {
            back,
            draft: st.profile.clone(),
            drafts: Default::default(),
            remember: st.remember,
            generation: uuid::Uuid::new_v4().as_u128(),
            job: None,
            check_role: Role::Main,
            probes: st.probes.clone(),
            models: vec![],
            browser: Browser::default(),
            confirm_clear: false,
            focus_key: st.profile.key.is_empty() && st.profile.validate_address() == Ok(false),
            reveal: false,
            picking: false,
            saved_hits: Vec::new(),
            catalog: false,
            search: String::new(),
            feedback: None,
            reload: false,
        }
    }
    fn invalidate(&mut self, source_changed: bool) {
        self.job = None;
        self.feedback = None;
        self.confirm_clear = false;
        if !source_changed {
            self.probes.retain_routes(&self.draft);
        } else {
            self.probes = Default::default();
            self.check_role = Role::Main;
            self.models.clear();
            self.saved_hits.clear();
            if !self.catalog {
                self.search.clear();
            }
            self.picking = false;
        }
    }
    fn replace(&mut self, p: Profile, remember: bool) {
        self.catalog = false;
        self.invalidate(true);
        self.draft = p;
        self.remember = remember;
        self.browser.open = false;
        self.generation = uuid::Uuid::new_v4().as_u128();
        self.reveal = false;
        self.focus_key = false;
        self.reload = false;
    }
    fn select(&mut self, st: &Studio, index: usize) {
        self.browser.open = false;
        let name = PROVIDERS[index].0;
        if self.draft.name != name {
            self.drafts.insert(self.draft.name.clone(), (self.draft.clone(), self.remember, self.probes.clone()));
            if let Some((p, remember, probes)) = self.drafts.remove(name) {
                self.replace(p, remember);
                self.probes = probes;
            } else if name == st.profile.name {
                self.replace(st.profile.clone(), st.remember);
                self.probes = st.probes.clone();
            } else {
                let (p, remember) = st.saved.get(name).unwrap_or_else(|| (Profile::preset(index), false));
                self.replace(p, remember);
            }
        }
        let q = self.browser.query.trim().to_lowercase();
        self.saved_hits.clear();
        if !q.is_empty() {
            // A preset default is not a saved deployment. Never reuse
            // saved IDs after editing a custom service address.
            for id in st.saved.models_at(&self.draft) {
                if provider::valid_deployment(id, &self.draft.key) && catalog::matches((id, catalog::deployment_alias(id)), &q) && !self.saved_hits.iter().any(|hit| hit == id) {
                    self.saved_hits.push(id.to_owned());
                }
            }
        }
        if !self.saved_hits.is_empty() {
            self.catalog = false;
            self.picking = false;
            self.search.clear();
        } else if !q.is_empty() && catalog::items(name).any(|e| catalog::matches(e, &q)) {
            self.catalog = true;
            self.picking = false;
            self.search = q;
        }
    }
    fn change_address(&mut self) {
        self.draft.change_host();
        self.draft.recent.clear();
        self.draft.quick_model.clear();
        self.draft.review_model.clear();
        self.generation = uuid::Uuid::new_v4().as_u128();
        self.reveal = false;
        self.remember = false;
        self.invalidate(true);
    }
    fn fail(&mut self, msg: impl Into<String>) {
        let msg = msg.into();
        self.reload |= msg == t("连接已在其他窗口更改，请重新载入");
        self.feedback = Some((false, msg));
    }
    fn check_profile(&self, role: Role) -> Profile {
        let mut profile = self.draft.clone();
        let id = role.current(&self.draft).trim();
        if !id.is_empty() {
            profile.model = id.to_owned();
        }
        profile
    }
    fn start(&mut self, ctx: &egui::Context, test: Test, private: bool) {
        self.start_for(ctx, test, private, Role::Main);
    }
    fn start_for(&mut self, ctx: &egui::Context, test: Test, private: bool, role: Role) {
        if self.job.is_some() {
            return;
        }
        if let Err(e) = self.draft.validate(test == Test::List) {
            self.focus_key = self.draft.key.is_empty() && self.draft.validate_address() == Ok(false);
            self.fail(e);
            return;
        }
        if private && self.draft.validate_address() != Ok(true) {
            self.fail(t("此工程只允许本机请求"));
            return;
        }
        let (tx, rx) = mpsc::sync_channel(1);
        let ctx = ctx.clone();
        let mut p = self.check_profile(role);
        let target = (test != Test::List).then(|| (role, Probes::identity(&p)));
        let start = std::thread::Builder::new().name("qccom-model-check".into()).spawn(move || {
            let probe = match test {
                Test::List => None,
                Test::Check(what) => Some(what),
            };
            p.stream = probe == Some(Probe::Stream);
            let prompt = if probe == Some(Probe::Tool) { "Call qccom_ping once." } else { "Reply OK." };
            let answer = p.perform_checked(prompt, test == Test::List, probe, &mut provider::Usage::default(), |_| true);
            let _ = tx.send(answer);
            ctx.request_repaint();
        });
        if start.is_err() {
            self.fail(t("无法启动连接测试"));
            return;
        }
        self.feedback = None;
        self.job = Some(Job {
            test,
            target,
            started: Instant::now(),
            rx,
        });
    }
    fn poll(&mut self, ctx: &egui::Context) {
        let Some(job) = &self.job else { return };
        let result = match job.rx.try_recv() {
            Ok(result) => result,
            Err(mpsc::TryRecvError::Empty) => {
                ctx.request_repaint_after(Duration::from_millis(150));
                return;
            }
            Err(_) => Err(t("检测已中断").into()),
        };
        let job = self.job.take().unwrap();
        let role = job.target.as_ref().map_or(Role::Main, |(r, _)| *r);
        let profile = self.check_profile(role);
        if job.target.is_some_and(|(_, bound)| bound != Probes::identity(&profile)) {
            self.feedback = None;
            return;
        }
        match (job.test, result) {
            (Test::List, Ok(mut models)) => {
                models.sort_unstable();
                models.dedup();
                self.models = models;
                self.saved_hits.clear();
                self.picking = true;
                self.catalog = false;
                self.search.clear();
                self.feedback = Some((true, tf("已读取 {} 个模型", &[&self.models.len()])));
            }
            (Test::List, Err(e)) => self.fail(e.message),
            (Test::Check(kind), Err(error)) if !error.incompatible && kind != Probe::Text => {
                self.fail(format!("{} · {}", error.message, t("本次未确认能力，保留原检测状态。")));
            }
            (Test::Check(kind), result) => {
                let msg = match kind {
                    Probe::Text => t("对话连接正常"),
                    Probe::Tool => t("工具调用可用"),
                    Probe::Stream => t("流式输出可用"),
                };
                match &result {
                    Ok(_) => self.feedback = Some((true, format!("{msg}  ·  {} ms", job.started.elapsed().as_millis()))),
                    Err(e) => self.fail(e.message.clone()),
                }
                if kind == Probe::Stream && result.is_err() && self.draft.model.trim() == profile.model.trim() {
                    self.draft.stream = false;
                }
                self.probes.record(&profile, kind, result.map(|_| ()).map_err(|e| e.message));
            }
        }
        if job.test != Test::List {
            if let Some((_, message)) = &mut self.feedback {
                *message = format!("{} · {}", role.label(), message);
            }
        }
    }
    fn effective_draft(&self) -> Profile {
        let mut draft = self.draft.clone();
        // A model may be reassigned with the advanced panel collapsed.
        // Normalize at the save boundary, independently of UI rendering.
        if self.probes.unsupported(&draft, Probe::Stream) {
            draft.stream = false;
        }
        draft
    }
    fn commit(&self, st: &mut Studio, root: Option<&std::path::Path>) -> Result<(), String> {
        if self.job.is_some() || st.in_flight.is_some() {
            return Err(t("请先结束当前请求").into());
        }
        let profile = self.effective_draft();
        profile.validate(false)?;
        st.saved.save(&profile, self.remember)?;
        let mut recovered = false;
        if st.profile.key != self.draft.key {
            recovered = st.recover_failed_question(&profile, root);
            st.retire_active_key();
        }
        st.profile = st.saved.get(&profile.name).map(|v| v.0).unwrap_or(profile);
        st.profile.key = self.draft.key.clone();
        st.remember = self.remember;
        st.probes = self.probes.clone();
        st.safety.preview = None;
        st.safety.approval = false;
        st.pending = None;
        st.tab = self.back;
        st.note = if recovered {
            t("已保存配置并恢复脱敏问题，请检查后发送。")
        } else {
            t("已保存服务配置")
        }
        .into();
        Ok(())
    }
    fn clear_key(&mut self, st: &mut Studio) -> Result<(), String> {
        if st.in_flight.is_some() && st.profile.name == self.draft.name {
            return Err(t("请先结束当前请求").into());
        }
        st.saved.clear(&self.draft.name)?;
        if st.profile.name == self.draft.name {
            st.retire_active_key();
            st.profile.change_host();
            st.probes = Default::default();
            st.safety.preview = None;
            st.safety.approval = false;
            st.remember = false;
        }
        self.drafts.remove(&self.draft.name);
        self.draft.change_host();
        self.generation = uuid::Uuid::new_v4().as_u128();
        self.remember = false;
        self.reveal = false;
        self.invalidate(true);
        self.feedback = Some((true, t("密钥已清除").into()));
        Ok(())
    }
}
impl Studio {
    // A provider change must not turn a previously masked credential into
    // plain text in a pending question or in a paused project draft.
    fn retire_active_key(&mut self) {
        let old = &self.profile.key;
        if old.is_empty() {
            self.ask.reset_credential_context();
            return;
        }
        let scrub = |s: &mut String| {
            if s.contains(old) {
                *s = s.replace(old, "[已隐藏]");
            }
        };
        scrub(&mut self.input);
        if let Some((text, _, safety)) = &mut self.last_draft {
            scrub(text);
            safety.preview = None;
            safety.approval = false;
        }
        self.agent.retire_key(old);
        self.ask.reset_credential_context();
    }
}
impl App {
    pub(super) fn open_agent_project(&mut self) {
        self.code.pick_project();
        self.ctx.request_repaint();
    }
    pub(super) fn open_connection(&mut self) {
        let st = &mut self.studio;
        if st.tab != Tab::Models {
            st.setup = Some(Setup::new(st, st.tab));
            st.pending = None;
            st.tab = Tab::Models;
        }
    }
    pub(super) fn exit_connection(&mut self) {
        let st = &mut self.studio;
        if let Some(s) = st.setup.take() {
            if st.tab == Tab::Models {
                st.tab = s.back;
            }
        }
    }
}
#[cfg(test)]
mod tests;
