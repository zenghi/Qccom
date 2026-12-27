//! Use only the order and file identities bound to the visible result.
use super::*;

#[derive(Clone, Default)]
struct Selection(Vec<usize>);

impl Selection {
    fn toggle(&mut self, n: usize) {
        if let Some(i) = self.0.iter().position(|&v| v == n) {
            self.0.remove(i);
        } else if self.0.len() < 2 {
            self.0.push(n);
        }
    }
    fn comparison(&self, zh: bool) -> Option<String> {
        let &[a, b] = self.0.as_slice() else {
            return None;
        };
        Some(if zh { format!("对比第{a}个和第{b}个") } else { format!("Compare files {a} and {b}") })
    }
}

pub(super) fn menu(ui: &mut egui::Ui, plan: &computer::Plan) -> Option<(computer::Plan, Option<String>)> {
    let rows = plan.file_rows()?;
    let width = (ui.ctx().screen_rect().width() - 48.).clamp(214., 380.);
    let height = (ui.ctx().screen_rect().height() * 0.46).clamp(84., 320.);
    let zh = matches!(crate::i18n::current(), 0 | 2);
    let key = ui.id().with(("choose-pair", rows));
    let mut choice = ui.data(|d| d.get_temp::<Selection>(key));
    let mut command = None;
    // egui 0.31 only returns the inner response when the menu closes.
    // Retain a pair across frames while its popup is actually drawn.
    let mut open = false;
    ui.menu_button(RichText::new(t("文件操作")).small(), |ui| {
        open = true;
        ui.set_width(width);
        let available = rows.items().filter(|&(_, _, ok)| ok).count();
        let first_two = rows.items().filter(|&(i, _, ok)| i <= 2 && ok).count() == 2;
        if available >= 2 {
            ui.horizontal_wrapped(|ui| {
                if let Some(pair) = choice.as_ref() {
                    if ui.small_button(t("取消")).clicked() {
                        choice = None;
                    } else if let Some(request) = pair.comparison(zh) {
                        let label = tf("比较 #{} 和 #{}", &[&pair.0[0], &pair.0[1]]);
                        if ui.small_button(label).clicked() {
                            command = Some(request);
                        }
                    } else {
                        ui.weak(format!("{}  {}/2", t("选择两项"), pair.0.len()));
                    }
                } else {
                    if first_two && ui.small_button(t("比较 #1 和 #2")).on_hover_text(t("按字节比较，仅读取本机文件。也可在对话中指定其他编号。")).clicked() {
                        command = Selection(vec![1, 2]).comparison(zh);
                    }
                    if (available > 2 || !first_two) && ui.small_button(t("选择两项")).clicked() {
                        choice = Some(Selection::default());
                    }
                }
            });
            ui.separator();
        }
        egui::ScrollArea::vertical().max_height(height).show(ui, |ui| {
            for (n, relative, selectable) in rows.items() {
                ui.push_id(n, |ui| {
                    if let Some(pair) = choice.as_mut() {
                        let selected = pair.0.contains(&n);
                        let text = format!("{n:02}  {}", relative.display());
                        if ui
                            .add_enabled(selectable && (selected || pair.0.len() < 2), egui::Button::new(&text).selected(selected).truncate())
                            .on_hover_text(&text)
                            .clicked()
                        {
                            pair.toggle(n);
                        }
                        return;
                    }
                    ui.add_enabled_ui(selectable, |ui| {
                        ui.horizontal(|ui| {
                            ui.monospace(format!("{n:02}"));
                            let name = relative.file_name().unwrap_or_default().to_string_lossy();
                            let editable = rows.code_row(n).is_some();
                            let log = rows.log_row(n);
                            let w = (ui.available_width() - 150. - 33. * (u8::from(editable) + u8::from(log)) as f32).max(20.);
                            ui.allocate_ui_with_layout(vec2(w, 24.), Layout::left_to_right(Align::Center), |ui| {
                                ui.set_width(w);
                                ui.add(egui::Label::new(name.as_ref()).truncate()).on_hover_text(relative.display().to_string());
                            });
                            if editable && icon_button(ui, Icon::Code, t("在代码页打开"), false).clicked() {
                                command = Some(if zh { format!("在代码页打开第 {n} 个") } else { format!("Open row {n} in editor") });
                            }
                            if log && icon_button(ui, Icon::Search, t("仅在本机统计异常、超时和信号，不发送日志内容。"), false).clicked() {
                                command = Some(if zh { format!("分析第 {n} 个日志") } else { format!("Analyze log {n}") });
                            }
                            if ui.small_button("SHA-256").on_hover_text(t("计算 SHA-256")).clicked() {
                                command = Some(if zh { format!("计算第 {n} 个的 SHA-256") } else { format!("SHA256 file {n}") });
                            }
                            if icon_button(ui, Icon::Copy, t("复制路径"), false).clicked() {
                                command = Some(if zh { format!("复制第 {n} 个的路径") } else { format!("Copy path {n}") });
                            }
                            if icon_button(ui, Icon::Folder, t("定位文件"), false).clicked() {
                                command = Some(if zh { format!("定位第 {n} 个") } else { format!("Reveal file {n}") });
                            }
                        })
                    });
                });
            }
        });
        if command.is_some() {
            ui.close_menu();
        }
    });
    ui.data_mut(|d| match choice {
        Some(selection) if open && command.is_none() => d.insert_temp(key, selection),
        _ => d.remove::<Selection>(key),
    });
    let text = command?;
    let next = plan.follow_up(&text).or_else(|| computer::Plan::parse(&text))?;
    Some((next, Some(text)))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn file_pair_selection_is_explicit_and_handles_non_adjacent_rows() {
        let mut selection = Selection::default();
        selection.toggle(24);
        assert!(selection.comparison(true).is_none());
        selection.toggle(5);
        selection.toggle(6);
        for zh in [true, false] {
            let text = selection.comparison(zh).unwrap();
            assert_eq!(os_files::pick::request(&text), Some((24, os_files::pick::Action::Compare(5))));
        }
        selection.toggle(24);
        assert!(selection.comparison(false).is_none());
        selection.toggle(8);
        assert_eq!(selection.comparison(false).unwrap(), "Compare files 5 and 8");
    }
}
