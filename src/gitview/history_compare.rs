//! Read-only, two-endpoint commit comparisons. Never resolve HEAD during file navigation.
use super::*;

#[derive(Clone, PartialEq)]
pub(super) struct Comparison {
    pub id: u64,
    pub base: String,
    pub target: String,
    // Keep labels paired with their immutable commit IDs during later checkouts.
    pub labels: Arc<[(String, String); 2]>,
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

// A pending comparison always gets first refusal on a click, even on the
// second click of a double-click. Never route an endpoint to checkout.
pub(super) fn row_action(hash: &str, anchor: Option<&str>, pick_a: bool) -> Option<Action> {
    match anchor {
        Some(base) if base == hash => Some(Action::Cancel),
        Some(_) => Some(Action::Compare),
        None => pick_a.then_some(Action::Pick),
    }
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
                self.history_refs.follow = false;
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

    pub(super) fn comparison_label(&self, hash: &str) -> (String, String) {
        let branch = self.scope.iter().chain(&self.branches).find(|b| b.hash == hash);
        let commit = self.visible_commit(hash);
        let title = branch.map(|b| b.name.clone()).or_else(|| commit.and_then(|c| c.refs.first().cloned()));
        let summary = commit.map(|c| &c.subject).or_else(|| branch.map(|b| &b.subject)).cloned().unwrap_or_default();
        match title {
            Some(name) => (name, summary),
            None => (summary, String::new()),
        }
    }

    fn endpoint(&mut self, ui: &mut Ui, hash: &str, label: &(String, String), letter: &str, tone: Color32) {
        let (name, subject) = label;
        let tall = !subject.is_empty() && ui.available_height() > 168.;
        let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), if tall { 48. } else { 30. }), Sense::click());
        let p = ui.painter().with_clip_rect(rect);
        p.rect(
            rect,
            6.,
            tone.gamma_multiply(if resp.hovered() { 0.12 } else { 0.055 }),
            st(1., tone.gamma_multiply(0.23)),
            egui::StrokeKind::Inside,
        );
        let badge = Rect::from_center_size(pos2(rect.left() + 19., rect.center().y), vec2(22., 22.));
        p.rect_filled(badge, 5., tone.gamma_multiply(0.17));
        p.text(badge.center(), Align2::CENTER_CENTER, letter, FontId::new(12., mono_bold()), tone);
        let y = rect.top() + 15.;
        let id = p.text(pos2(rect.right() - 8., y), Align2::RIGHT_CENTER, short(hash), FontId::monospace(11.5), tone);
        let left = badge.right() + 9.;
        draw_ref_name(&p, Rect::from_min_max(pos2(left, y - 11.), pos2(id.left() - 7., y + 11.)), name, FontId::new(12.0, bold()), TEXT());
        if tall {
            draw_ref_name(&p, Rect::from_min_max(pos2(left, y + 8.), rect.max - vec2(8., 3.)), subject, FontId::proportional(11.5), TEXT2());
        }
        if hash != "HEAD"
            && resp
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .on_hover_text(format!("{name}\n{subject}\n{hash}\n{}", t("点击复制完整哈希")))
                .clicked()
        {
            ui.ctx().copy_text(hash.to_owned());
            self.toast(t("已复制"), OK());
        }
    }

    pub(super) fn start_comparison(&mut self, base: String, target: String) {
        self.atlas.cancel_reveal();
        self.history_click = None;
        self.history_refs.follow = false;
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
            labels: Arc::new([self.comparison_label(&base), self.comparison_label(&target)]),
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
        if self.visible_commit(&target).is_some() {
            self.select_commit(&target);
        }
    }

    pub(super) fn comparison_button(&mut self, ui: &mut Ui) {
        if let Sel::Commit(hash) = &self.sel {
            if hash_chip(ui, "A/B", VIOLET()).on_hover_text(t("将所选提交设为 A，再单击另一条提交进行只读比较")).clicked() {
                self.compare_action(hash.clone(), Action::Pick);
            }
        } else if matches!(self.sel, Sel::Compare(_)) && hash_chip(ui, "× A/B", VIOLET()).on_hover_text(t("结束比较")).clicked() {
            self.finish_comparison();
        }
    }

    pub(super) fn comparison_banner(&mut self, ui: &mut Ui) {
        let Some(base) = self.compare_anchor.as_deref() else { return };
        let clear = hash_chip(ui, "×", TEXT2()).on_hover_text(t("取消选择")).clicked();
        let label = if ui.available_width() >= 198. { format!("A  {}", short(base)) } else { "A".into() };
        ui.label(RichText::new(label).monospace().color(VIOLET()).strong()).on_hover_text(base);
        let hint = t("单击另一条提交作为 B");
        ui.add(egui::Label::new(RichText::new(&hint).color(ACCENT()).size(12.)).truncate()).on_hover_text(hint);
        if clear {
            self.compare_anchor = None;
            self.history_click = None;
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
                        if ui.small_button(t("固件发布")).clicked() {
                            self.firmware.pair(c.base.clone(), c.target.clone());
                            self.change_layout(atlas::Layout::Firmware);
                            return;
                        }
                        swap = icon_button(ui, Icon::Swap, &t("交换左右"), false).clicked();
                    }
                });
            });
            self.endpoint(ui, &c.base, &c.labels[0], "A", VIOLET());
            self.endpoint(ui, &c.target, &c.labels[1], "B", ACCENT());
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
            let total = files.adds + files.dels;
            if total > 0 {
                let (bar, _) = ui.allocate_exact_size(vec2(ui.available_width(), 4.), Sense::hover());
                let x = bar.left() + bar.width() * files.adds as f32 / total as f32;
                if files.adds > 0 {
                    ui.painter().hline(bar.left()..=x, bar.center().y, st(2.5, OK().gamma_multiply(0.8)));
                }
                if files.dels > 0 {
                    ui.painter().hline(x..=bar.right(), bar.center().y, st(2.5, ERR().gamma_multiply(0.8)));
                }
            }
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
    fn row_comparison_consumes_both_clicks_and_preserves_filter() {
        let mut view = GitView::new(GitSettings::default(), egui::Context::default());
        view.history_click = Some(("a".into(), Instant::now() + Duration::from_secs(1)));
        view.query = "author:Test".into();
        view.history_refs.follow = true;
        let click = |v: &mut GitView, hash: &str, badge| {
            let action = row_action(hash, v.compare_anchor.as_deref(), badge).unwrap();
            v.compare_action(hash.into(), action);
            assert!(v.history_click.is_none() && v.busy.is_none() && v.confirm.is_none());
        };
        assert!(row_action("a", None, false).is_none());
        click(&mut view, "a", true);
        assert!(!view.history_refs.follow);
        click(&mut view, "a", false);
        assert!(view.compare_anchor.is_none() && view.sel == Sel::None);
        click(&mut view, "a", true);
        click(&mut view, "b", false);
        assert!(matches!(&view.sel, Sel::Compare(pair) if pair.base == "a" && pair.target == "b"));
        assert_eq!(view.query, "author:Test");
        assert!(view.compare_anchor.is_none());
    }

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
