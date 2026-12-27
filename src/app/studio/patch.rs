//! Multi-block review and local verification. Only explicit approval edits an
//! editor buffer. Commands see a disposable project copy, not a Git worktree.
use super::*;
use std::path::Path;
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc,
};
#[derive(Default)]
pub(super) struct Review {
    selection: Option<(String, String, String, PathBuf, PathBuf)>,
    path: String,
    version: String,
    blocks: Vec<(bool, String, String)>,
    confirm: Option<Action>,
    result: String,
    job: Option<desktop::Job>,
}
impl Review {
    pub fn check_origin(&self, root: Option<&Path>) -> Result<(), String> {
        if let Some((name, _, _, project, file)) = &self.selection {
            let here = root.and_then(|r| r.canonicalize().ok());
            if here.as_ref() != Some(project) || desktop::project_file(project, name).as_ref().ok() != Some(file) {
                return Err("选区所属工程或文件已改变，请重新选择代码".into());
            }
        }
        Ok(())
    }
    pub fn running(&self) -> bool {
        self.job.is_some()
    }
    pub fn clear_review(&mut self) {
        let selection = self.selection.take();
        *self = Self { selection, ..Default::default() };
    }
    pub fn poll(&mut self, ctx: &egui::Context) {
        if let Some(job) = self.job.as_ref() {
            match job.rx.try_recv() {
                Ok(Ok(msg)) => self.result = format!("临时副本检查完成\n{msg}"),
                Ok(Err(e)) => self.result = format!("检查未通过\n{e}"),
                Err(mpsc::TryRecvError::Empty) => {
                    ctx.request_repaint_after(Duration::from_millis(150));
                    return;
                }
                _ => self.result = "检查任务意外停止".into(),
            }
            self.job = None;
        }
    }
    fn blocks_for(&mut self, path: &str, actions: &[Action], version: &str) -> Result<(), String> {
        let mut blocks = vec![];
        for a in actions {
            if let Action::Replace { path: name, before, after } = a {
                if name != path {
                    continue;
                }
                if let Some((source, text, old, _, _)) = &self.selection {
                    if path != source || !text.contains(before) {
                        return Err("改动超出原始选区，请重新选取目标代码".into());
                    }
                    if old != version {
                        return Err("文件在提问后发生变化，请重新选取代码并按 Ctrl+I".into());
                    }
                }
                blocks.push((true, before.clone(), after.clone()));
            }
        }
        if blocks.is_empty() {
            return Err("没有匹配的改动".into());
        }
        self.path = path.to_owned();
        self.version = version.to_owned();
        self.blocks = blocks;
        self.confirm = None;
        self.result.clear();
        Ok(())
    }
    fn run(&mut self, root: PathBuf, data: Vec<u8>, a: Action) -> Result<(), String> {
        let path = self.path.clone();
        let (tx, rx) = mpsc::channel();
        let cancel = Arc::new(AtomicBool::new(false));
        let c = cancel.clone();
        std::thread::Builder::new()
            .name("qccom-copy-check".into())
            .spawn(move || {
                let result = copy_project(&root, &path, &data, &c).and_then(|dir| {
                    let digest = crate::history::store::hash_of(&data);
                    desktop::verification(a, dir.path(), c).map(|s| format!("{path} · {digest}\n{s}"))
                });
                let _ = tx.send(result);
            })
            .map_err(|e| e.to_string())?;
        self.result.clear();
        self.job = Some(desktop::Job { cancel, rx });
        Ok(())
    }
}

fn copy_project(root: &Path, target: &str, edited: &[u8], cancel: &AtomicBool) -> Result<tempfile::TempDir, String> {
    let root = root.canonicalize().map_err(|e| e.to_string())?;
    let mut target_seen = false;
    let source = desktop::project_file(&root, target)?;
    let list = crate::git::git(&root, &["ls-files", "-z", "--cached", "--", "."])?;
    let tmp = tempfile::Builder::new().prefix("qccom-check-").tempdir().map_err(|e| e.to_string())?;
    let mut total = 0u64;
    for (index, rel) in list.split('\0').filter(|s| !s.is_empty()).enumerate() {
        if cancel.load(Ordering::Acquire) {
            return Err("已取消".into());
        }
        if index >= 20000 {
            return Err("临时检查最多复制两万个跟踪文件".into());
        }
        let path = desktop::project_file(&root, rel)?;
        if root.join(rel) != path || std::fs::symlink_metadata(&path).map_err(|e| e.to_string())?.file_type().is_symlink() {
            return Err(format!("请先确认工程链接 {rel}"));
        }
        let size = path.metadata().map_err(|e| e.to_string())?.len();
        total = total.saturating_add(size);
        if total > 256 * 1024 * 1024 {
            return Err("临时检查的文件总量上限为 256 MiB".into());
        }
        let to = tmp.path().join(rel);
        std::fs::create_dir_all(to.parent().unwrap()).map_err(|e| e.to_string())?;
        if path == source {
            std::fs::write(to, edited).map_err(|e| e.to_string())?;
            target_seen = true;
        } else {
            std::fs::copy(path, to).map_err(|e| e.to_string())?;
        }
    }
    if !target_seen {
        return Err("临时检查要求目标文件已被 Git 跟踪".into());
    }
    Ok(tmp)
}
impl App {
    pub(in crate::app) fn inline_review(&mut self, path: String, text: String) {
        let version = self.studio_root().and_then(|root| {
            let project = root.canonicalize().ok()?;
            let file = desktop::project_file(&project, &path).ok()?;
            Some((self.code.assistant_version(&file).ok()?, project, file))
        });
        self.studio.open = true;
        self.studio.tab = Tab::Ask;
        let Some((version, project, file)) = version else {
            self.studio.note = "请打开工程内可编辑的目标文件".into();
            return;
        };
        if text.trim().is_empty() || text.len() > 72 * 1024 {
            self.studio.note = "请选取不超过 72 KiB 的代码".into();
            return;
        }
        if self.studio.in_flight.is_some() || self.studio.patch.job.is_some() {
            self.studio.note = "请先结束当前任务".into();
            return;
        }
        self.enforce_draft_policy();
        let local = self.draft_must_stay_local(true, false);
        let st = &mut self.studio;
        if !st.input.is_empty() {
            st.safety.preview = None;
            st.safety.approval = false;
            st.safety.reviewed = false;
            st.last_draft = Some((std::mem::take(&mut st.input), st.private_draft, std::mem::take(&mut st.safety)));
        }
        st.patch = Review {
            selection: Some((path.clone(), text.clone(), version, project, file)),
            ..Default::default()
        };
        st.actions.clear();
        st.pending = None;
        st.allow_plan = false;
        st.allow_edits = true;
        st.inline = true;
        st.private_draft = local;
        st.safety = guard::Safety {
            source: true,
            attached: vec![path.clone()],
            ..Default::default()
        };
        st.input = format!("请审查以下选区并给出必要的最小改动。只修改选区内唯一匹配的原文。\n文件 {path}\n\n{text}");
        st.output.clear();
        st.note = "已准备选区，请补充目标并预览请求".into();
    }
    fn prepare_review(&mut self, path: String) -> Result<(), String> {
        let root = self.studio_root().ok_or("请先打开工程")?;
        if self.studio.context.as_ref() != Some(&root) {
            return Err("原工程已切换，请重新请求".into());
        }
        self.studio.patch.check_origin(Some(&root))?;
        let file = desktop::project_file(&root, &path)?;
        let version = self.code.assistant_version(&file)?;
        self.studio.patch.blocks_for(&path, &self.studio.actions, &version)
    }
    fn execute_blocks(&mut self, check: Option<Action>) -> Result<(), String> {
        let root = self.studio_root().ok_or("请先打开工程")?;
        if self.studio.context.as_ref() != Some(&root) {
            return Err("原工程已切换".into());
        }
        let p = &mut self.studio.patch;
        p.check_origin(Some(&root))?;
        let path = desktop::project_file(&root, &p.path)?;
        let blocks = p.blocks.iter().filter(|x| x.0).map(|x| (x.1.clone(), x.2.clone())).collect::<Vec<_>>();
        let bytes = self.code.review_blocks(&path, &p.version, &blocks, check.is_none(), self.ctx.input(|i| i.time))?;
        if let Some(a) = check {
            p.run(root, bytes, a)?;
            self.studio.note = "正在临时副本中检查".into();
        } else {
            self.studio.note = format!("已应用 {} 处改动，可一次撤销", blocks.len());
            self.studio.actions.retain(|a| !matches!(a, Action::Replace{path,..} if path==&p.path));
            p.blocks.clear();
            self.goto_pane(Pane::Code);
            self.studio_reveal_project();
        }
        Ok(())
    }
    pub(super) fn review_ui(&mut self, ui: &mut egui::Ui) {
        eyebrow(ui, t("逐块审阅"), "Ctrl+I");
        ui.weak(t("选择编辑器内已打开的目标文件，勾选要保留的改动。应用时再次检查磁盘和草稿，可一次撤销。"));
        let mut files: Vec<String> = Vec::new();
        for a in &self.studio.actions {
            if let Action::Replace { path, .. } = a {
                if !files.contains(path) {
                    files.push(path.clone());
                }
            }
        }
        if files.is_empty() {
            ui.label(t("暂无补丁。在代码页选中内容，按 Ctrl+I 输入要求。"));
            if ui.button(t("返回 AI 助手")).clicked() {
                self.studio.tab = Tab::Ask;
            }
            return;
        }
        let mut choose = None;
        ui.horizontal_wrapped(|ui| {
            for file in &files {
                if ui.selectable_label(self.studio.patch.path == *file, file).clicked() {
                    choose = Some(file.clone());
                }
            }
        });
        if self.studio.patch.job.is_none() {
            if let Some(file) = choose.or_else(|| self.studio.patch.path.is_empty().then(|| files[0].clone())) {
                if let Err(e) = self.prepare_review(file.clone()) {
                    self.studio.note = e;
                    self.studio.patch.path = file;
                    self.studio.patch.blocks.clear();
                }
            }
            if !self.studio.inline && ui.small_button(t("重新比对当前文档")).clicked() {
                self.studio.note = self.prepare_review(self.studio.patch.path.clone()).map_or_else(|e| e, |_| "请重新核对差异".to_owned());
            }
        }
        let p = &mut self.studio.patch;
        if p.blocks.is_empty() {
            return;
        }
        let mut execute = None;
        let mut discard = false;
        ui.add_enabled_ui(p.job.is_none(), |ui| {
            for (i, (keep, before, after)) in p.blocks.iter_mut().enumerate() {
                ui.push_id(i, |ui| {
                    card(ui, |ui| {
                        if ui.checkbox(keep, format!("{}  /  {}", i + 1, p.path)).changed() {
                            p.confirm = None;
                            p.result.clear();
                        }
                        for (label, content, col) in [("−", before.as_str(), ERR()), ("+", after.as_str(), OK())] {
                            egui::Frame::new().fill(col.gamma_multiply(0.065)).inner_margin(6).show(ui, |ui| {
                                ui.set_min_width(ui.available_width());
                                ui.add(egui::Label::new(RichText::new(format!("{label} {content}")).monospace().color(col)).wrap().selectable(true));
                            });
                        }
                    });
                });
            }
            let count = p.blocks.iter().filter(|b| b.0).count();
            ui.horizontal_wrapped(|ui| {
                ui.label(format!("{} / {}", count, p.blocks.len()));
                if ui.small_button(t("全选")).clicked() {
                    for b in &mut p.blocks {
                        b.0 = true;
                    }
                    p.confirm = None;
                    p.result.clear();
                }
                if ui.button(t("放弃全部")).clicked() {
                    discard = true;
                }
            });
            if count > 0 {
                ui.weak(t("写入编辑器后沿用原来的自动保存设置。"));
                ui.horizontal_wrapped(|ui| {
                    if primary_button(ui, t("应用勾选改动")).clicked() {
                        execute = Some(None);
                    }
                    for action in [Action::Check, Action::Test, Action::Build] {
                        if ui.button(format!("临时副本 · {}", action.title())).clicked() {
                            p.confirm = Some(action);
                        }
                    }
                });
            }
            if let Some(action) = p.confirm.clone() {
                ui.colored_label(WARN(), t("仅复制 Git 跟踪文件和本次目标草稿。检查会执行工程程序，可能访问本机文件和网络，仅对可信工程运行。"));
                ui.monospace(self.studio.context.as_deref().unwrap_or(Path::new("")).display().to_string());
                ui.monospace(if action == Action::Build {
                    "cmake -S . -B build  →  cmake --build build"
                } else {
                    action.title()
                });
                ui.horizontal_wrapped(|ui| {
                    if ui.button(t("批准本次检查")).clicked() {
                        execute = Some(Some(action));
                        p.confirm = None;
                    }
                    if ui.button(t("取消")).clicked() {
                        p.confirm = None;
                    }
                });
            }
        });
        if let Some(job) = &p.job {
            ui.spinner();
            if ui.button(t("停止任务")).clicked() {
                job.cancel.store(true, Ordering::Release);
            }
        }
        if !p.result.is_empty() {
            ui.add(egui::Label::new(RichText::new(&p.result).monospace()).wrap().selectable(true));
            if ui.button(t("复制检查结果")).clicked() {
                ui.ctx().copy_text(p.result.clone());
            }
            if ui.button(t("自动复测")).clicked() {
                self.studio.tab = Tab::Retest;
            }
        }
        if discard {
            self.studio.actions.retain(|a| !matches!(a, Action::Replace { .. }));
            p.clear_review();
        }
        if let Some(check) = execute {
            if let Err(e) = self.execute_blocks(check) {
                self.studio.note = e;
            }
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn selection_cannot_move_to_an_identical_project_or_another_revision() {
        let repo = tempfile::tempdir().unwrap();
        let other = tempfile::tempdir().unwrap();
        for d in [repo.path(), other.path()] {
            std::fs::write(d.join("main.c"), "original").unwrap();
        }
        let mut p = Review {
            selection: Some((
                "main.c".into(),
                "original".into(),
                "v1".into(),
                repo.path().canonicalize().unwrap(),
                repo.path().join("main.c").canonicalize().unwrap(),
            )),
            ..Default::default()
        };
        assert!(p.check_origin(Some(repo.path())).is_ok());
        p.clear_review();
        assert!(p.check_origin(Some(other.path())).is_err());
        let edit = [Action::Replace {
            path: "main.c".into(),
            before: "original".into(),
            after: "new".into(),
        }];
        assert!(p.blocks_for("main.c", &edit, "v2").is_err());
        assert!(p.blocks_for("main.c", &edit, "v1").is_ok());
    }

    #[test]
    fn only_approved_target_changes_in_disposable_copy() {
        let repo = tempfile::tempdir().unwrap();
        let root = repo.path();
        crate::git::git(root, &["init", "-q"]).unwrap();
        std::fs::write(root.join("main.c"), "original").unwrap();
        std::fs::write(root.join("lib.h"), "base").unwrap();
        std::fs::write(root.join("secret"), "outside").unwrap();
        crate::git::git(root, &["add", "main.c", "lib.h"]).unwrap();
        let cancel = AtomicBool::new(false);
        let tmp = copy_project(root, "main.c", b"proposed", &cancel).unwrap();
        assert_eq!(std::fs::read(tmp.path().join("main.c")).unwrap(), b"proposed");
        assert_eq!(std::fs::read(root.join("main.c")).unwrap(), b"original");
        assert!(!tmp.path().join("secret").exists() && !tmp.path().join(".git").exists());
        cancel.store(true, Ordering::Release);
        assert!(copy_project(root, "main.c", b"skip", &cancel).is_err());
    }
}
