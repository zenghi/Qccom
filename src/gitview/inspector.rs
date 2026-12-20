//! Context actions and a single, on-demand entry for the less common workflows.
//! Keep the git workers, their snapshots and the large previews out of idle views.
use super::*;
use crate::toolbox::svd;

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum Tool {
    Home,
    Archive,
    Matrix,
    Recovery,
    Worktrees,
    Stash,
    Split,
    Registers,
    Evolution,
}

impl Tool {
    fn style(self) -> (Icon, Color32, &'static str) {
        match self {
            Self::Home => (Icon::Toolbox, ACCENT(), tr("Git 工具")),
            Self::Archive => (Icon::Files, ACCENT(), tr("浏览此版本")),
            Self::Matrix => (Icon::Relations, VIOLET(), tr("分支修复矩阵")),
            Self::Recovery => (Icon::History, WARN(), tr("找回提交")),
            Self::Worktrees => (Icon::Split, ACCENT(), tr("并行工作树")),
            Self::Stash => (Icon::Bookmark, VIOLET(), tr("浏览储藏")),
            Self::Split => (Icon::Commit, OK(), tr("拆分提交")),
            Self::Registers => (Icon::Pulse, OK(), tr("寄存器位差异")),
            Self::Evolution => (Icon::History, ACCENT(), tr("追踪函数或选区演变")),
        }
    }

    fn action(self, ui: &mut Ui, note: &str, enabled: bool) -> bool {
        let (icon, color, title) = self.style();
        let (r, response) = ui.allocate_exact_size(vec2(ui.available_width(), 62.), if enabled { Sense::click() } else { Sense::hover() });
        let hot = enabled && (response.hovered() || response.has_focus());
        let p = &ui.painter_at(r);
        let tone = if enabled { color } else { TEXT3() };
        glass_surface(p, r, R_CARD.nw as f32, BG2(), hot);
        if hot {
            p.rect_stroke(r, R_CARD, st(1., tone), egui::StrokeKind::Inside);
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        let mark = Rect::from_center_size(pos2(r.left() + 28., r.center().y), vec2(32., 32.));
        p.rect_filled(mark, R_WIDGET, tone.gamma_multiply(if hot { 0.22 } else { 0.11 }));
        draw_icon(p, mark.shrink(7.), icon, tone);
        let labels = p.with_clip_rect(r.shrink2(vec2(15., 0.)));
        labels.text(r.min + vec2(56., 20.), Align2::LEFT_CENTER, title, FontId::new(14., bold()), if enabled { TEXT() } else { TEXT3() });
        let note_rect = labels.text(r.min + vec2(56., 42.), Align2::LEFT_CENTER, note, FontId::proportional(12.), TEXT2());
        let go = response.clicked() && enabled;
        if note_rect.right() > r.right() - 15. {
            response.on_hover_text(note);
        }
        go
    }
}

pub(super) enum Inspector {
    Home,
    Archive(archive::Panel),
    Matrix(matrix::Panel),
    Recovery(bool, recovery::Panel),
    Stash(stashes::Panel),
    Split(split::Panel),
    Registers(registers::Panel),
    Evolution(evolution::Panel),
}

impl Inspector {
    fn tool(&self) -> Tool {
        match self {
            Self::Home => Tool::Home,
            Self::Archive(_) => Tool::Archive,
            Self::Matrix(_) => Tool::Matrix,
            Self::Recovery(true, _) => Tool::Worktrees,
            Self::Recovery(false, _) => Tool::Recovery,
            Self::Stash(_) => Tool::Stash,
            Self::Split(_) => Tool::Split,
            Self::Registers(_) => Tool::Registers,
            Self::Evolution(_) => Tool::Evolution,
        }
    }

    fn writing(&self) -> bool {
        match self {
            Self::Stash(s) => s.writing(),
            Self::Split(s) => s.staging(),
            Self::Recovery(_, s) => s.is_writing(),
            _ => false,
        }
    }
}

impl GitView {
    pub(crate) fn inspecting(&self) -> bool {
        self.inspector.is_some()
    }

    pub(crate) fn open_evolution(&mut self, path: PathBuf, start: usize, end: usize, text: String) {
        if self.inspecting() {
            return;
        }
        let root = PathBuf::from(".");
        self.inspector = Some(Box::new(Inspector::Evolution(evolution::Panel::new(root, path, start, end, text, self.ctx.clone()))));
    }

    /// Explicit navigation from the tour. Never execute a preview or a write.
    pub(crate) fn open_from_guide(&mut self, tool: Tool) {
        if self.root.is_none() || self.svn.is_some() || self.inspecting() || self.confirm.is_some() || self.ops.tag_win.is_some() {
            return;
        }
        let hash = match &self.sel {
            Sel::Commit(hash) => Some(hash.clone()),
            _ => None,
        };
        if hash.is_none() && matches!(tool, Tool::Archive | Tool::Matrix) {
            self.show_history();
            self.toast(t("请先在历史中选中一条提交"), ACCENT());
            return;
        }
        self.open_tool(tool, hash);
    }

    pub(super) fn open_tool(&mut self, tool: Tool, hash: Option<String>) {
        let Some(root) = self.root.clone() else { return };
        if self.busy.is_some() || self.ops.checking || self.confirm.is_some() {
            self.toast(t("请等待当前 Git 操作结束"), WARN());
            return;
        }
        let ctx = self.ctx.clone();
        self.history_click = None;
        let panel = match tool {
            Tool::Home => Inspector::Home,
            Tool::Archive | Tool::Matrix => {
                let Some(h) = hash else { return };
                if tool == Tool::Archive {
                    Inspector::Archive(archive::Panel::new(root, h, ctx))
                } else {
                    Inspector::Matrix(matrix::Panel::new(root, h, ctx))
                }
            }
            Tool::Recovery | Tool::Worktrees => {
                let trees = tool == Tool::Worktrees;
                Inspector::Recovery(trees, recovery::Panel::new(root, trees, ctx).with_source(hash))
            }
            Tool::Stash => Inspector::Stash(stashes::Panel::new(root, ctx)),
            Tool::Split => Inspector::Split(split::Panel::new(root, ctx)),
            Tool::Registers => Inspector::Registers(registers::Panel::default()),
            Tool::Evolution => {
                self.events.push(GitEvt::TraceSelection);
                self.ctx.request_repaint();
                return;
            }
        };
        self.inspector = Some(Box::new(panel));
    }

    fn tool_grid(&self, ui: &mut Ui) -> Option<(Tool, Option<String>)> {
        let mut selected = None;
        let hash = match &self.sel {
            Sel::Commit(h) => Some(h.clone()),
            _ => None,
        };
        let cols = if ui.available_width() < 610. { 1 } else { 2 };
        egui::ScrollArea::vertical().id_salt("git-tools").show(ui, |ui| {
            ui.spacing_mut().item_spacing = vec2(9., 9.);
            let context = hash.as_ref().map(|h| tf("选中提交  {}", &[&h.get(..10).unwrap_or(h)])).unwrap_or_else(|| t("请先在历史中选中一条提交"));
            ui.label(RichText::new(context).size(12.).color(TEXT2()));
            let items = [
                (Tool::Archive, tr("查找文件或代码，保持当前分支不变")),
                (Tool::Matrix, tr("核对各分支的原提交与等效补丁")),
                (Tool::Split, tr("按用途和差异块选择本次要提交的内容")),
                (Tool::Stash, tr("预览 stash，单独恢复一个文件")),
                (Tool::Worktrees, tr("在独立目录打开另一个分支")),
                (Tool::Recovery, tr("从本地 reflog 新建恢复分支")),
                (Tool::Registers, tr("对比两个数值，查看位和 SVD 字段变化")),
                (Tool::Evolution, tr("从代码页当前光标或选区查看历史")),
            ];
            for row in items.chunks(cols) {
                ui.columns(cols, |ui| {
                    for (col, &(tool, note)) in row.iter().enumerate() {
                        let enabled = !matches!(tool, Tool::Archive | Tool::Matrix) || hash.is_some();
                        if tool.action(&mut ui[col], note, enabled) {
                            selected = Some((tool, hash.clone()));
                        }
                    }
                });
            }
        });
        selected
    }

    pub(crate) fn inspector_ui(&mut self, ctx: &egui::Context, device: Option<&svd::Device>) {
        let Some(mut panel) = self.inspector.take() else { return };
        let tool = panel.tool();
        let (icon, color, title) = tool.style();
        let (w, h) = match tool {
            Tool::Home => (752., 368.),
            Tool::Registers => (760., if device.is_some() { 480. } else { 356. }),
            _ => (960., 600.),
        };
        let available = ctx.screen_rect().size() - vec2(64., 68.);
        let mut close = false;
        let mut changed = false;
        let mut next = None;
        let mut project = None;
        let writing = panel.writing();
        let dialog = egui::Modal::new(egui::Id::new(("git-inspector", tool)))
            .frame(egui::Frame::popup(&ctx.style()).fill(BG1()).inner_margin(18).corner_radius(R_CARD).stroke(st(1., LINE())))
            .show(ctx, |ui| {
                ui.set_width(available.x.clamp(220., w));
                ui.set_height(available.y.clamp(160., h));
                ui.horizontal(|ui| {
                    let (r, _) = ui.allocate_exact_size(vec2(32., 32.), Sense::hover());
                    ui.painter().rect_filled(r, R_WIDGET, color.gamma_multiply(0.14));
                    draw_icon(ui.painter(), r.shrink(7.), icon, color);
                    ui.label(RichText::new(title).font(FontId::new(16., bold())).color(TEXT()));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if writing {
                            ui.spinner();
                        } else {
                            close = icon_button(ui, Icon::Close, tr("关闭"), false).clicked();
                            if tool != Tool::Home && self.root.is_some() && self.svn.is_none() && icon_button(ui, Icon::Toolbox, tr("Git 工具"), false).clicked() {
                                next = Some((Tool::Home, None));
                            }
                        }
                    });
                });
                ui.add_space(5.);
                ui.separator();
                ui.add_space(5.);
                let size = ui.available_size();
                ui.allocate_ui_with_layout(size, egui::Layout::top_down(egui::Align::Min), |ui| {
                    ui.set_clip_rect(ui.clip_rect().intersect(ui.max_rect().expand(3.)));
                    match &mut *panel {
                        Inspector::Home => next = self.tool_grid(ui),
                        Inspector::Archive(p) => p.ui(ui),
                        Inspector::Matrix(p) => p.ui(ui),
                        Inspector::Evolution(p) => p.ui(ui),
                        Inspector::Registers(p) => p.ui(ui, device),
                        Inspector::Recovery(_, p) => {
                            project = p.ui(ui);
                            changed = p.take_changed();
                        }
                        Inspector::Stash(p) => {
                            p.ui(ui, &self.unsaved);
                            changed = p.take_changed();
                        }
                        Inspector::Split(p) => {
                            p.ui(ui, &self.unsaved);
                            changed = p.take_changed();
                        }
                    }
                });
            });
        if changed {
            if tool == Tool::Split {
                self.show_work();
                close = true;
            }
            self.finish_write();
        }
        if let Some(path) = project {
            match std::env::current_exe().and_then(|exe| std::process::Command::new(exe).args(["--new-window", "--project"]).arg(path).spawn()) {
                Ok(_) => close = true,
                Err(e) => self.toast(e.to_string(), ERR()),
            }
        }
        if panel.writing() {
            self.inspector = Some(panel);
        } else if let Some((tool, hash)) = next {
            self.open_tool(tool, hash);
        } else if !close && !dialog.should_close() {
            self.inspector = Some(panel);
        }
    }
}
