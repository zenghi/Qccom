//! Pick an exact numbered target. Neither the title nor the handle is ever
//! inserted into the input field, sent as an instruction or used as markup.
use super::*;

#[derive(Clone, Copy, Default, PartialEq)]
enum Mode {
    #[default]
    Focus,
    Maximize,
    Minimize,
    Restore,
    Left,
    Right,
    Pair(Option<usize>),
}
impl Mode {
    fn label(self) -> &'static str {
        t(match self {
            Self::Focus => "激活窗口",
            Self::Maximize => "最大化",
            Self::Minimize => "最小化",
            Self::Restore => "还原窗口",
            Self::Left => "靠左半屏",
            Self::Right => "靠右半屏",
            Self::Pair(_) => "左右分屏",
        })
    }
    fn prompt(self, n: usize, zh: bool) -> Option<String> {
        Some(match (zh, self) {
            (true, Self::Focus) => format!("激活第 {n} 个窗口"),
            (true, Self::Maximize) => format!("最大化第 {n} 个窗口"),
            (true, Self::Minimize) => format!("最小化第 {n} 个窗口"),
            (true, Self::Restore) => format!("还原第 {n} 个窗口"),
            (true, Self::Left) => format!("把第 {n} 个窗口靠左"),
            (true, Self::Right) => format!("把第 {n} 个窗口靠右"),
            (true, Self::Pair(Some(left))) if left != n => format!("将第 {left} 个窗口和第 {n} 个窗口左右分屏"),
            (false, Self::Focus) => format!("Focus window {n}"),
            (false, Self::Maximize) => format!("Maximize window {n}"),
            (false, Self::Minimize) => format!("Minimize window {n}"),
            (false, Self::Restore) => format!("Restore window {n}"),
            (false, Self::Left) => format!("Snap window {n} left"),
            (false, Self::Right) => format!("Snap window {n} right"),
            (false, Self::Pair(Some(left))) if left != n => format!("Tile windows {left} and {n} side by side"),
            (_, Self::Pair(_)) => return None,
        })
    }
}

pub(super) fn menu(ui: &mut egui::Ui, plan: &computer::Plan) -> Option<(computer::Plan, Option<String>)> {
    let rows = plan.window_rows()?;
    let key = ui.id().with(("windows", rows));
    let screen = ui.ctx().screen_rect();
    let mut mode = ui.data(|d| d.get_temp::<Mode>(key)).unwrap_or_default();
    let mut open = false;
    let mut choice = None;
    ui.menu_button(RichText::new(t("窗口操作")).small(), |ui| {
        open = true;
        ui.set_width((screen.width() - 42.).clamp(174., 358.));
        ui.horizontal_wrapped(|ui| {
            for item in [Mode::Focus, Mode::Maximize, Mode::Minimize, Mode::Restore, Mode::Left, Mode::Right, Mode::Pair(None)] {
                if matches!(item, Mode::Pair(_)) && rows.len() < 2 {
                    continue;
                }
                let active = item == mode || matches!((mode, item), (Mode::Pair(_), Mode::Pair(_)));
                if ui.selectable_label(active, RichText::new(item.label()).small()).clicked() {
                    mode = item;
                }
            }
        });
        match mode {
            Mode::Pair(None) => {
                ui.weak(t("先选左侧窗口，再选右侧窗口。"));
            }
            Mode::Pair(Some(n)) => {
                ui.weak(tf("左侧 #{} · 请选择右侧窗口", &[&n]));
            }
            _ => {}
        }
        ui.separator();
        egui::ScrollArea::vertical().max_height((screen.height() * 0.42).clamp(60., 324.)).show(ui, |ui| {
            for (i, row) in rows.iter().enumerate() {
                let n = i + 1;
                let left = mode == Mode::Pair(Some(n));
                let title = row
                    .title
                    .chars()
                    .filter(|&c| !c.is_control() && !matches!(c,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}'))
                    .collect::<String>();
                let label = format!("#{n:02}  {title}");
                let button = egui::Button::new(&label).selected(left).truncate();
                if ui.add(button).on_hover_text(&label).clicked() {
                    if let Some(text) = mode.prompt(n, matches!(crate::i18n::current(), 0 | 2)) {
                        choice = Some(text);
                        ui.close_menu();
                    } else {
                        mode = Mode::Pair((!left).then_some(n));
                    }
                }
            }
        });
    });
    ui.data_mut(|d| if open && choice.is_none() { d.insert_temp(key, mode) } else { d.remove::<Mode>(key) });
    let text = choice?;
    let next = plan.follow_up(&text).filter(|p| p.picked_row())?;
    Some((next, Some(text)))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn picker_never_interprets_a_window_title_or_sends_an_incomplete_pair() {
        for mode in [Mode::Focus, Mode::Maximize, Mode::Minimize, Mode::Restore, Mode::Left, Mode::Right, Mode::Pair(Some(12))] {
            for zh in [true, false] {
                let text = mode.prompt(3, zh).unwrap();
                let plan = computer::Plan::parse(&text).unwrap();
                assert!(plan.row_action() && !plan.picked_row() && !plan.refreshable(), "{text}");
            }
        }
        assert!(Mode::Pair(None).prompt(2, true).is_none());
        assert!(Mode::Pair(Some(2)).prompt(2, false).is_none());
    }
}
