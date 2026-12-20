//! Git reflog and linked worktrees. Opening a project is always an explicit user action.
use super::*;

mod store;
use store::{Draft, Plan, Row, Snapshot};

enum Reply {
    Loaded(Snapshot),
    Preview(Plan),
    Created(String),
    Open(PathBuf),
}

pub(super) struct Panel {
    root: PathBuf,
    ctx: egui::Context,
    task: Option<Receiver<Result<Reply, String>>>,
    writing: bool,
    changed: bool,
    data: Snapshot,
    query: String,
    matches: Vec<usize>,
    selected: Option<usize>,
    draft: Draft,
    plan: Option<Plan>,
    notice: Option<Result<String, String>>,
}

impl Panel {
    pub(super) fn new(root: PathBuf, worktrees: bool, ctx: egui::Context) -> Self {
        let destination = worktrees.then(|| sibling(&root));
        let mut panel = Self {
            root,
            ctx,
            task: None,
            writing: false,
            changed: false,
            data: Snapshot::default(),
            query: String::new(),
            matches: vec![],
            selected: None,
            draft: Draft {
                source: "HEAD".into(),
                branch: String::new(),
                destination,
            },
            plan: None,
            notice: None,
        };
        panel.load();
        panel
    }

    pub(super) fn with_source(mut self, hash: Option<String>) -> Self {
        if self.draft.destination.is_some() {
            if let Some(hash) = hash {
                self.draft.source = hash;
            }
        }
        self
    }

    pub(super) fn is_writing(&self) -> bool {
        self.writing
    }

    pub(super) fn take_changed(&mut self) -> bool {
        std::mem::take(&mut self.changed)
    }

    fn run(&mut self, f: impl FnOnce(&Path) -> Result<Reply, String> + Send + 'static) {
        let root = self.root.clone();
        let ctx = self.ctx.clone();
        let (tx, rx) = mpsc::channel();
        self.task = Some(rx);
        std::thread::spawn(move || {
            let _ = tx.send(f(&root));
            ctx.request_repaint();
        });
    }

    fn load(&mut self) {
        let trees = self.draft.destination.is_some();
        let created = self.draft.destination.clone().filter(|_| matches!(self.notice, Some(Ok(_))));
        self.run(move |root| {
            let mut data = Snapshot::load(root, trees)?;
            if let Some(path) = created {
                // Put the new worktree under the Open button, without switching projects.
                data.rows.sort_by_key(|r| r.path.as_deref() != Some(Path::new(&path)));
            }
            Ok(Reply::Loaded(data))
        });
    }

    fn poll(&mut self) -> Option<PathBuf> {
        let reply = match self.task.as_ref()?.try_recv() {
            Ok(reply) => reply,
            Err(mpsc::TryRecvError::Empty) => return None,
            Err(mpsc::TryRecvError::Disconnected) => Err(t("后台任务已中断，请刷新重试。")),
        };
        self.task = None;
        // A failed checkout may already have created the requested branch.
        self.changed |= std::mem::take(&mut self.writing);
        match reply {
            Ok(Reply::Loaded(data)) => {
                self.data = data;
                self.filter();
            }
            Ok(Reply::Preview(plan)) => self.plan = Some(plan),
            Ok(Reply::Created(message)) => {
                self.notice = Some(Ok(message));
                self.query.clear();
                self.draft.branch.clear();
                self.load();
            }
            Ok(Reply::Open(path)) => return Some(path),
            Err(error) => self.notice = Some(Err(error)),
        }
        None
    }

    fn filter(&mut self) {
        self.matches = self.data.filter(&self.query);
        self.selected = self.matches.first().copied();
    }

    pub(super) fn ui(&mut self, ui: &mut Ui) -> Option<PathBuf> {
        if let Some(path) = self.poll() {
            return Some(path);
        }
        let height = ui.available_height();
        let trees = self.draft.destination.is_some();
        if self.task.is_some() {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(if self.writing { t("正在创建…") } else { t("加载中…") });
            });
            return None;
        }
        egui::ScrollArea::vertical().id_salt("git-recovery-panel").max_height(height).show(ui, |ui| {
            if self.plan.is_some() {
                self.confirm(ui);
                return;
            }
            if let Some(notice) = &self.notice {
                let (text, color) = match notice {
                    Ok(text) => (text, OK()),
                    Err(text) => (text, ERR()),
                };
                ui.add(egui::Label::new(RichText::new(text).color(color)).truncate()).on_hover_text(text);
            }
            let mut refresh = false;
            let mut modified = false;
            let mut activate = false;
            ui.horizontal_wrapped(|ui| {
                let hint = if trees {
                    t("按路径、分支或哈希筛选")
                } else {
                    t("搜索已删除的分支名、哈希、操作或提交说明")
                };
                modified = search_box(ui, &mut self.query, &hint, (ui.available_width() - 110.).max(90.));
                ui.label(RichText::new(format!("{} / {}", self.matches.len(), self.data.rows.len())).small().color(TEXT3()));
                refresh = icon_button(ui, Icon::Refresh, &t("刷新"), false).clicked();
            });
            if refresh {
                self.notice = None;
                self.load();
                return;
            }
            let mut list = egui::ScrollArea::vertical().id_salt("git-recovery-list").auto_shrink([false, trees]);
            if modified {
                self.filter();
                list = list.vertical_scroll_offset(0.);
            }
            // Leave the preview button in view when a translated form wraps.
            let reserved = if trees {
                if ui.available_width() < 500. {
                    332.
                } else {
                    280.
                }
            } else {
                185.
            };
            let room = (height - reserved - if self.notice.is_some() { 25. } else { 0. }).max(92.);
            if self.matches.is_empty() {
                let note = if !trees && self.data.rows.is_empty() {
                    t("仓库暂无可恢复的引用日志。")
                } else {
                    t("没有匹配项")
                };
                ui.add_sized(vec2(ui.available_width(), 62.), egui::Label::new(RichText::new(note).color(TEXT3())));
            } else {
                list.max_height(room).show_rows(ui, 44., self.matches.len(), |ui, range| {
                    for &i in &self.matches[range] {
                        let row = &self.data.rows[i];
                        let r = row_ui(ui, row, self.selected == Some(i));
                        if r.clicked() {
                            self.selected = Some(i);
                            activate = r.double_clicked();
                        }
                    }
                });
            }
            ui.separator();
            let row = self.selected.and_then(|i| self.data.rows.get(i));
            if trees {
                if let Some(path) = row.and_then(|row| worktree_tools(ui, row, activate)) {
                    self.run(move |root| store::verify_tree(root, path).map(Reply::Open));
                    return;
                }
                worktree_form(ui, &self.root, &mut self.draft, &self.data.branches);
            } else if let Some(row) = row {
                ui.horizontal(|ui| {
                    if hash_chip(ui, short(&row.hash), ACCENT()).on_hover_text(t("复制提交哈希")).clicked() {
                        ui.ctx().copy_text(row.hash.clone());
                    }
                    ui.add(egui::Label::new(RichText::new(&row.subject).strong()).truncate()).on_hover_text(&row.subject);
                });
                ui.label(RichText::new(t("最近 2000 条记录。搜索旧分支名时优先显示切走前的提交。")).small().color(TEXT3()));
                self.draft.source = row.hash.clone();
            } else {
                return;
            }
            let mut preview = false;
            ui.horizontal_wrapped(|ui| {
                ui.label(t("新分支名"));
                let hint = if trees {
                    t("留空以分离 HEAD 打开")
                } else {
                    format!("recover/{}", short(&self.draft.source))
                };
                let width = (ui.available_width() - 174.).clamp(80., 540.);
                ui.add(egui::TextEdit::singleline(&mut self.draft.branch).hint_text(hint).desired_width(width));
                preview = primary(ui, if trees { t("预览工作树") } else { t("预览恢复") });
            });
            if preview || (!trees && activate) {
                self.notice = None;
                let mut draft = self.draft.clone();
                if !trees && draft.branch.is_empty() {
                    draft.branch = format!("recover/{}", short(&draft.source));
                }
                self.run(move |root| draft.preview(root).map(Reply::Preview));
            }
        });
        None
    }

    fn confirm(&mut self, ui: &mut Ui) {
        let Some(plan) = &self.plan else { return };
        let trees = plan.draft.destination.is_some();
        ui.label(RichText::new(if trees { t("新建独立工作树") } else { t("恢复到新分支") }).size(16.).strong());
        ui.add_space(8.);
        egui::Frame::new().fill(BG2()).stroke(st(1., LINE())).corner_radius(R_CARD).inner_margin(12.).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(RichText::new(&plan.subject).strong());
            ui.label(RichText::new(&plan.hash).monospace().color(ACCENT()));
            ui.separator();
            if let Some(path) = &plan.draft.destination {
                ui.label(RichText::new(path).monospace());
            }
            if plan.draft.branch.is_empty() {
                ui.colored_label(WARN(), t("分离 HEAD 模式，后续提交请先创建分支。"));
            } else {
                ui.label(tf("新分支 · {}", &[&plan.draft.branch]));
            }
        });
        ui.add_space(8.);
        ui.colored_label(TEXT2(), t("只创建新内容，保留当前分支和未提交的更改。"));
        ui.horizontal_wrapped(|ui| {
            if ui.button(t("返回修改")).clicked() {
                self.plan = None;
            } else if primary(ui, if trees { t("确认创建工作树") } else { t("确认恢复分支") }) {
                let plan = self.plan.take().unwrap();
                self.writing = true;
                self.run(move |root| plan.apply(root).map(Reply::Created));
            }
        });
    }
}

fn short(hash: &str) -> &str {
    hash.get(..8).unwrap_or(hash)
}

fn sibling(root: &Path) -> String {
    let name = root.file_name().unwrap_or_default().to_string_lossy();
    root.with_file_name(format!("{name}-worktree")).display().to_string()
}

fn primary(ui: &mut Ui, text: String) -> bool {
    ui.add(egui::Button::new(RichText::new(text).color(ON_ACCENT()).strong()).fill(ACCENT()).min_size(vec2(98., 28.)))
        .clicked()
}

fn row_ui(ui: &mut Ui, row: &Row, selected: bool) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), 44.), Sense::click());
    let painter = ui.painter().with_clip_rect(rect.intersect(ui.clip_rect()));
    let color = if row.path.is_some() {
        VIOLET()
    } else if row.previous.is_empty() {
        ACCENT()
    } else {
        OK()
    };
    list_selection(&painter, rect, &response, selected, color);
    painter.text(rect.left_center() + vec2(13., 0.), Align2::LEFT_CENTER, short(&row.hash), FontId::new(12., mono_bold()), color);
    let title = if row.previous.is_empty() {
        row.title.clone()
    } else {
        format!("{}  ·  {}", tf("切走前 · {}", &[&row.previous]), row.title)
    };
    painter.text(rect.left_center() + vec2(91., -9.), Align2::LEFT_CENTER, &title, FontId::new(13., bold()), TEXT());
    painter.text(rect.left_center() + vec2(91., 9.), Align2::LEFT_CENTER, &row.detail, FontId::proportional(11.5), TEXT3());
    response.on_hover_text(format!("{title}\n{}\n{}", row.detail, row.hash)).on_hover_cursor(egui::CursorIcon::PointingHand)
}

fn worktree_tools(ui: &mut Ui, row: &Row, activate: bool) -> Option<PathBuf> {
    let mut open = false;
    ui.horizontal(|ui| {
        open = ui.add_enabled(row.available, egui::Button::new(t("打开工程"))).clicked();
        if ui.button(t("复制路径")).clicked() {
            ui.ctx().copy_text(row.detail.clone());
        }
        ui.add(egui::Label::new(RichText::new(&row.detail).small().color(TEXT2())).truncate()).on_hover_text(&row.detail);
    });
    ui.separator();
    if open || (activate && row.available) {
        row.path.clone()
    } else {
        None
    }
}

fn worktree_form(ui: &mut Ui, root: &Path, draft: &mut Draft, branches: &[Branch]) {
    ui.label(RichText::new(t("新建独立工作树")).strong());
    ui.horizontal_wrapped(|ui| {
        ui.label(t("起始点"));
        egui::ComboBox::from_id_salt("git-tree-source").selected_text(t("选择分支")).width(96.).show_ui(ui, |ui| {
            if ui.selectable_label(draft.source == "HEAD", "HEAD").clicked() {
                draft.source = "HEAD".into();
            }
            for b in branches.iter().filter(|b| b.kind != RefKind::Tag) {
                if ui.selectable_label(draft.source == b.refname, &b.refname).clicked() {
                    draft.source.clone_from(&b.refname);
                }
            }
        });
        ui.add(
            egui::TextEdit::singleline(&mut draft.source)
                .hint_text(t("分支名或提交哈希"))
                .desired_width((ui.available_width() - 20.).clamp(92., 640.)),
        );
    });
    if let Some(path) = &mut draft.destination {
        ui.horizontal_wrapped(|ui| {
            ui.label(t("新目录"));
            if ui.button(t("选上级目录")).clicked() {
                if let Some(dir) = crate::diagnostics::file_dialog().pick_folder() {
                    let default = sibling(root);
                    let leaf = Path::new(path).file_name().or_else(|| Path::new(&default).file_name()).unwrap_or_default();
                    *path = dir.join(leaf).display().to_string();
                }
            }
            ui.add(egui::TextEdit::singleline(path).desired_width((ui.available_width() - 20.).clamp(92., 640.)));
        });
    }
}
