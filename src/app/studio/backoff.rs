//! Offline example from the product plan. No project, API or transport access.
use super::*;
#[derive(Clone)]
pub(super) struct Lab {
    start: u32,
    cap: u32,
    limited: bool,
    center: usize,
}
impl Default for Lab {
    fn default() -> Self {
        Self {
            start: 1,
            cap: 30,
            limited: true,
            center: 257,
        }
    }
}
impl Lab {
    fn series(&self, limited: bool) -> [u32; 300] {
        let mut count = 0u8;
        std::array::from_fn(|_| {
            let seconds = self.start.saturating_mul(1u32.checked_shl(count as u32).unwrap_or(u32::MAX)).min(self.cap);
            if !limited || seconds < self.cap {
                count = count.wrapping_add(1);
            }
            seconds
        })
    }
    pub fn show(&mut self, ui: &mut egui::Ui) {
        ui.collapsing(t("重试间隔实验"), |ui| {
            ui.weak(t("本机模拟连续失败 300 次。不会发出指令，也不会读取固件。"));
            ui.horizontal_wrapped(|ui| {
                ui.label(t("初始间隔"));
                ui.add(egui::DragValue::new(&mut self.start).range(1..=60).suffix(" s"));
                ui.label(t("间隔上限"));
                self.cap = self.cap.max(self.start);
                ui.add(egui::DragValue::new(&mut self.cap).range(self.start..=3600).suffix(" s"));
                if ui.small_button(t("重置")).clicked() {
                    *self = Self::default();
                }
            });
            ui.horizontal_wrapped(|ui| {
                ui.selectable_value(&mut self.limited, false, t("8 位循环计数"));
                ui.selectable_value(&mut self.limited, true, t("到达上限后停止递增"));
            });
            let times = self.series(self.limited);
            if let Some(i) = times.windows(2).position(|s| s[0] > s[1]) {
                ui.colored_label(WARN(), tf("第 {} 次重试回落至 {} 秒", &[&(i + 2), &times[i + 1]]));
            } else {
                ui.colored_label(OK(), tf("从第 {} 次重试起保持 {} 秒", &[&(times.iter().position(|s| *s == self.cap).unwrap_or(299) + 1), &self.cap]));
            }
            let (r, response) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 124.), egui::Sense::hover());
            let p = ui.painter_at(r);
            p.rect_filled(r, 7., BG0());
            let w = r.width() / 15.;
            let off = self.center - 8;
            for (i, &seconds) in times[off..off + 15].iter().enumerate() {
                let x = r.left() + (i as f32 + 0.5) * w;
                let top = r.bottom() - 23. - 78. * seconds as f32 / self.cap as f32;
                let index = off + i + 1;
                let c = if index >= 257 && seconds < self.cap {
                    WARN()
                } else if index == 257 {
                    OK()
                } else {
                    ACCENT()
                };
                let rect = egui::Rect::from_min_max(pos2(x - w * 0.31, top), pos2(x + w * 0.31, r.bottom() - 21.));
                p.rect_filled(rect, 3., c.gamma_multiply(0.84));
                if w >= 29. || i % 4 == 0 || i == 7 && w >= 23. {
                    for (y, v) in [(r.bottom() - 11., format!("{index}")), (top - 10., seconds.to_string())] {
                        p.text(pos2(x, y), egui::Align2::CENTER_CENTER, v, egui::FontId::monospace(11.), TEXT2());
                    }
                }
                if response.hover_pos().is_some_and(|m| (m.x - x).abs() < w / 2.) {
                    response.clone().on_hover_text(format!("#{index}   {seconds} s"));
                }
            }
            ui.horizontal_wrapped(|ui| {
                if ui.button("#1").clicked() {
                    self.center = 8
                }
                ui.add(egui::Slider::new(&mut self.center, 8..=293).show_value(false));
                if ui.button("#257").clicked() {
                    self.center = 257
                }
                if ui.button("#300").clicked() {
                    self.center = 293
                }
                if ui.button(t("复制结果")).clicked() {
                    let values = (1..=300).zip(self.series(false)).zip(self.series(true)).map(|((n, a), b)| format!("{n},{a},{b}")).collect::<Vec<_>>();
                    ui.ctx().copy_text(format!("attempt,wrapping_s,capped_s\n{}", values.join("\n")));
                }
            });
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rollover_only_on_unbounded_count() {
        let mut lab = Lab::default();
        assert_eq!(&lab.series(false)[..7], &[1, 2, 4, 8, 16, 30, 30]);
        assert_eq!(&lab.series(false)[255..259], &[30, 1, 2, 4]);
        assert!(lab.series(true)[5..].iter().all(|s| *s == 30));
        lab.start = 60;
        lab.cap = 3600;
        assert_eq!(lab.series(false)[256], 60);
        assert_eq!(lab.series(true)[256], 3600);
    }
}
