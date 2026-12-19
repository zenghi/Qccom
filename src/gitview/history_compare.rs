//! Read-only, two-endpoint commit comparisons. Never resolve HEAD during file navigation.
use super::*;

#[derive(Clone, PartialEq)]
pub(super) struct Comparison {
    pub id: u64,
    pub base: String,
    pub target: String,
    pub result: Option<Result<Arc<git::ComparedFiles>, String>>,
}

fn short(hash: &str) -> &str {
    hash.get(..8).unwrap_or(hash)
}

pub(super) enum Action {
    Pick,
    Cancel,
    Compare,
    Head,
}

pub(super) fn menu(ui: &mut Ui, hash: &str, anchor: Option<&str>) -> Option<Action> {
    let mut clicked = None;
    if let Some(base) = anchor {
        if base != hash && ui.button(t("与所选提交比较")).on_hover_text(format!("{} → {}", short(base), short(hash))).clicked() {
            clicked = Some(Action::Compare);
        }
        if ui.button(t("取消选择")).on_hover_text(format!("{} · {}", t("比较起点"), short(base))).clicked() {
            clicked = Some(Action::Cancel);
        }
    }
    if anchor != Some(hash) && ui.button(t("选择此提交进行比较")).clicked() {
        clicked = Some(Action::Pick);
    }
    if ui.button(t("与 HEAD 比较")).on_hover_text(format!("{} → HEAD", short(hash))).clicked() {
        clicked = Some(Action::Head);
    }
    if clicked.is_some() {
        ui.close_menu();
    }
    clicked
}

impl GitView {
    pub(super) fn compare_action(&mut self, hash: String, action: Action) {
        self.history_click = None;
        match action {
            Action::Pick => {
                self.compare_anchor = Some(hash);
                self.show_narrow_commit = false;
                if matches!(self.sel, Sel::Compare(_)) {
                    self.finish_comparison();
                }
            }
            Action::Cancel => self.compare_anchor = None,
            Action::Compare => {
                if let Some(base) = self.compare_anchor.take() {
                    self.start_comparison(base, hash);
                }
            }
            Action::Head => self.start_comparison(hash, "HEAD".into()),
        }
    }

    fn start_comparison(&mut self, base: String, target: String) {
        self.compare_anchor = None;
        self.compare_filter.clear();
        self.show_narrow_commit = false;
        self.diff = None;
        self.file_sel = None;
        self.info = None;
        self.diff_gen += 1;
        let id = self.diff_gen;
        self.sel = Sel::Compare(Comparison {
            id,
            base: base.clone(),
            target: target.clone(),
            result: None,
        });
        self.spawn(move |root| Msg::Comparison(id, git::compare_commits(&root, &base, &target)));
    }

    pub(super) fn finish_comparison(&mut self) {
        let Sel::Compare(c) = &self.sel else { return };
        let target = c.target.clone();
        self.sel = Sel::None;
        self.diff = None;
        self.file_sel = None;
        self.compare_filter.clear();
        if self.commits.iter().any(|c| c.hash == target) {
            self.select_commit(&target);
        }
    }

    pub(super) fn comparison_banner(&mut self, ui: &mut Ui) {
        let Some(base) = self.compare_anchor.as_deref() else { return };
        let mut clear = false;
        ui.horizontal(|ui| {
            clear = ui.small_button("×").on_hover_text(t("取消选择")).clicked();
            ui.label(RichText::new(t("比较起点")).color(VIOLET()).strong());
            ui.monospace(short(base)).on_hover_text(base);
            ui.add(egui::Label::new(RichText::new(t("右键另一条提交，选择「与所选提交比较」")).color(TEXT2()).size(11.5)).truncate())
                .on_hover_text(t("右键另一条提交，选择「与所选提交比较」"));
        });
        if clear {
            self.compare_anchor = None;
        }
    }

    pub(super) fn comparison_panel(&mut self, ui: &mut Ui, c: Comparison) {
        let mut close = false;
        let mut swap = false;
        egui::Frame::new().inner_margin(egui::Margin::symmetric(12, 8)).show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new(t("提交比较")).font(FontId::new(15.0, bold())).color(TEXT()));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    close = icon_button(ui, Icon::Close, &t("结束比较"), false).clicked();
                    if matches!(c.result, Some(Ok(_))) {
                        swap = icon_button(ui, Icon::Swap, &t("交换左右"), false).clicked();
                    }
                });
            });
            ui.horizontal_wrapped(|ui| {
                for (index, (hash, color)) in [(&c.base, VIOLET()), (&c.target, ACCENT())].into_iter().enumerate() {
                    if hash == "HEAD" {
                        ui.monospace(hash);
                    } else if hash_chip(ui, short(hash), color).on_hover_text(format!("{}\n{}", hash, t("点击复制完整哈希"))).clicked() {
                        ui.ctx().copy_text(hash.clone());
                        self.toast(t("已复制"), OK());
                    }
                    if index == 0 {
                        ui.weak("→");
                    }
                }
            });
        });
        if close {
            self.finish_comparison();
            return;
        }
        if swap {
            self.start_comparison(c.target, c.base);
            return;
        }
        let files = match &c.result {
            Some(Ok(changes)) => changes,
            Some(Err(message)) => {
                ui.colored_label(ERR(), message);
                if ui.button(t("重新比较")).clicked() {
                    self.start_comparison(c.base, c.target);
                }
                return;
            }
            None => {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.weak(t("读取改动的文件…"));
                });
                return;
            }
        };
        if files.files.is_empty() {
            ui.add_space(18.0);
            ui.vertical_centered(|ui| ui.colored_label(OK(), t("两个提交的文件内容相同")));
            return;
        }
        egui::Frame::new().inner_margin(egui::Margin::symmetric(12, 4)).show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.strong(tf("改动的文件  {}", &[&files.files.len()]));
                ui.colored_label(OK(), format!("+{}", files.adds));
                ui.colored_label(ERR(), format!("−{}", files.dels));
            });
            search_box(ui, &mut self.compare_filter, &t("筛选文件名…"), ui.available_width());
        });
        let filter = self.compare_filter.trim().to_lowercase();
        let mut open = None;
        let matching = (!filter.is_empty()).then(|| {
            files
                .files
                .iter()
                .enumerate()
                .filter(|(_, f)| f.path.to_lowercase().contains(&filter) || f.old_path.as_ref().is_some_and(|p| p.to_lowercase().contains(&filter)))
                .map(|(index, _)| index)
                .collect::<Vec<_>>()
        });
        let count = matching.as_ref().map_or(files.files.len(), Vec::len);
        if count == 0 {
            ui.vertical_centered(|ui| ui.weak(t("没有匹配项")));
            return;
        }
        ui.spacing_mut().item_spacing.y = 0.0;
        egui::ScrollArea::vertical()
            .id_salt(("compare-files", c.id))
            .auto_shrink([false, false])
            .show_rows(ui, 24.0, count, |ui, range| {
                for row in range {
                    let f = &files.files[matching.as_ref().map_or(row, |indices| indices[row])];
                    let active = self.file_sel.as_deref() == Some(f.path.as_str());
                    let r = file_row(ui, f.status, &f.path, f.adds, f.dels, active).on_hover_ui(|ui| {
                        if let Some(old) = &f.old_path {
                            ui.label(format!("{old} → {}", f.path));
                        } else {
                            ui.label(&f.path);
                        }
                        if let (Some(a), Some(d)) = (f.adds, f.dels) {
                            ui.monospace(format!("+{a}  −{d}"));
                        }
                    });
                    if r.clicked() {
                        open = Some(f.clone());
                    }
                    r.context_menu(|ui| {
                        if ui.button(t("复制路径")).clicked() {
                            ui.ctx().copy_text(f.path.clone());
                            ui.close_menu();
                        }
                    });
                }
            });
        if let Some(file) = open {
            let title = format!("{} → {}", short(&c.base), short(&c.target));
            self.open_diff(title, file.path.clone(), None, move |root| git::comparison_diff(&root, &c.base, &c.target, &file).map(|text| (text, 0)));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn late_comparisons_cannot_replace_another_selection_or_revive_a_cancelled_result() {
        let mut view = GitView::new(GitSettings::default(), egui::Context::default());
        view.compare_action("a".into(), Action::Pick);
        view.compare_action("b".into(), Action::Compare);
        let first = view.diff_gen;
        view.compare_action("c".into(), Action::Head);
        let second = view.diff_gen;
        let answer = |id, hash: &str| Msg::Comparison(id, Ok((hash.to_owned(), Default::default())));
        view.tx.send((view.repo_gen, answer(first, "b"))).unwrap();
        view.poll();
        assert!(matches!(&view.sel,Sel::Compare(c) if c.base=="c" && c.result.is_none()));
        view.tx.send((view.repo_gen, answer(second, "resolved"))).unwrap();
        view.poll();
        assert!(matches!(&view.sel,Sel::Compare(c) if c.target=="resolved" && c.result.is_some()));
        view.finish_comparison();
        view.tx.send((view.repo_gen, answer(second, "again"))).unwrap();
        view.poll();
        assert!(view.sel == Sel::None);
    }
}
