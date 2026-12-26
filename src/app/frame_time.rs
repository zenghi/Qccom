//! Local, bounded timing for the workbench. This does not feed telemetry or
//! the independent stall watchdog and never requests a repaint.
use super::*;

const WINDOW: usize = 3600;
const SLOW_US: u32 = 16_667;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Sample {
    ui: u32,
    frame: u32,
}

#[derive(Default)]
pub(super) struct FrameTimes {
    samples: VecDeque<Sample>,
    pending_ui: Option<u32>,
    cached: Option<(Stats, Stats)>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Stats {
    p95: u32,
    p99: u32,
    peak: u32,
    slow: usize,
}

fn stats(mut values: Vec<u32>) -> Stats {
    values.sort_unstable();
    let rank = |n: usize| values[(values.len() * n).div_ceil(100) - 1];
    Stats {
        p95: rank(95),
        p99: rank(99),
        peak: values[values.len() - 1],
        slow: values.len() - values.partition_point(|&us| us <= SLOW_US),
    }
}

fn ms(us: u32) -> f32 {
    us as f32 / 1000.
}

impl Stats {
    fn summary(self, name: &str) -> String {
        format!(
            "{name}  P95 {:.2} ms   P99 {:.2} ms   max {:.2} ms   >16.67 ms: {}",
            ms(self.p95),
            ms(self.p99),
            ms(self.peak),
            self.slow
        )
    }
}

pub(super) fn matches(q: &str) -> bool {
    [t("界面性能"), t("慢帧"), t("帧耗时"), "P95", "P99", "CPU"].iter().any(|s| find_ci(s, q).is_some())
}

impl FrameTimes {
    /// eframe reports the *previous* frame. Multiple egui passes in a frame
    /// contribute to its single update time. Never measure inter-frame idle time.
    fn advance(&mut self, seconds: Option<f32>, eligible: bool) {
        let previous = self.pending_ui.take();
        self.pending_ui = eligible.then_some(0);
        if let (Some(ui), Some(t)) = (previous, seconds.filter(|t| t.is_finite() && *t >= 0.)) {
            if self.samples.len() == WINDOW {
                self.samples.pop_front();
            }
            self.samples.push_back(Sample {
                ui,
                frame: (t * 1_000_000.).round() as u32,
            });
            self.cached = None;
        }
    }

    pub(super) fn begin(&mut self, ctx: &egui::Context, frame: &eframe::Frame, eligible: bool) -> Option<Instant> {
        if ctx.output(|o| o.num_completed_passes == 0) {
            self.advance(frame.info().cpu_usage, eligible);
        }
        self.pending_ui.map(|_| Instant::now())
    }

    pub(super) fn end(&mut self, started: Option<Instant>) {
        if let (Some(t), Some(us)) = (started, &mut self.pending_ui) {
            *us = us.saturating_add(t.elapsed().as_micros().min(u32::MAX as u128) as u32);
        }
    }

    fn snapshot(&mut self) -> Option<(Stats, Stats)> {
        if self.samples.is_empty() {
            return None;
        }
        Some(
            *self
                .cached
                .get_or_insert_with(|| (stats(self.samples.iter().map(|s| s.ui).collect()), stats(self.samples.iter().map(|s| s.frame).collect()))),
        )
    }

    pub(super) fn show(&mut self, ui: &mut egui::Ui, search: &str) {
        if !search.is_empty() && !matches(search) {
            return;
        }
        let head = egui::CollapsingHeader::new(RichText::new(t("界面性能")).color(TEXT()).size(13.5))
            .id_salt("workbench-performance")
            .open((!search.is_empty()).then_some(true));
        ui.add_space(4.);
        head.show(ui, |ui| {
            ui.label(RichText::new(t("仅本机统计最近 3600 帧。打开设置时暂停采样，返回工作区后继续。")).color(TEXT3()).size(12.));
            let Some((update, total)) = self.snapshot() else {
                ui.label(RichText::new(t("请返回工作区操作片刻，再查看帧耗时。")).color(TEXT2()));
                return;
            };
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new(format!("{}/{}", self.samples.len(), WINDOW)).monospace().color(TEXT2()));
                if ui.button(t("复制结果")).clicked() {
                    ui.ctx().copy_text(format!(
                        "QCCOM {}   n={}\n{}\n{}",
                        env!("CARGO_PKG_VERSION"),
                        self.samples.len(),
                        update.summary("UI"),
                        total.summary("eframe CPU")
                    ));
                }
                if ui.button(t("重置")).clicked() {
                    *self = Self::default();
                }
            });
            if self.samples.is_empty() {
                return;
            }
            timeline(ui, &self.samples);
            for (label, values, color) in [("UI", update, ACCENT()), ("eframe CPU", total, VIOLET())] {
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new(label).color(color).strong());
                    for (name, val) in [("P95", values.p95), ("P99", values.p99), (t("峰值"), values.peak)] {
                        ui.label(RichText::new(format!("{name} {:.2} ms", ms(val))).monospace().size(12.5).color(TEXT()));
                    }
                    ui.label(RichText::new(format!("{} {}", t("慢帧"), values.slow)).color(if values.slow > 0 { WARN() } else { TEXT2() }));
                });
            }
            ui.label(
                RichText::new(t("UI 为主窗口更新耗时。eframe CPU 含绘制，排除垂直同步等待。慢帧以 60 Hz 的 16.67 ms 为参考。"))
                    .size(12.)
                    .color(TEXT3()),
            );
        });
        ui.separator();
    }
}

fn timeline(ui: &mut egui::Ui, samples: &VecDeque<Sample>) {
    let w = ui.available_width().max(1.);
    let (rect, resp) = ui.allocate_exact_size(vec2(w, 66.), Sense::hover());
    if !ui.is_rect_visible(rect) {
        return;
    }
    let p = ui.painter_at(rect);
    p.rect(rect, 6., BG0(), st(pixel_width(&p, 1.), LINE()), egui::StrokeKind::Inside);
    let b = rect.shrink(6.);
    if b.width() < 8. {
        return;
    }
    let shown = (b.width() / 4.).floor().min(160.) as usize;
    let start = samples.len().saturating_sub(shown);
    let step = b.width() / shown as f32;
    let y = |us| b.bottom() - b.height() * (ms(us) / 33.34).min(1.);
    for (i, sample) in samples.iter().skip(start).enumerate() {
        let x = b.left() + step * (i as f32 + 0.5);
        let color = if sample.frame > SLOW_US { WARN() } else { VIOLET() };
        p.vline(x, y(sample.frame)..=b.bottom(), st(2.5, color));
        p.vline(x, y(sample.ui)..=b.bottom(), st(1.5, ACCENT()));
    }
    p.hline(b.x_range(), y(SLOW_US), st(pixel_width(&p, 1.), WARN().gamma_multiply(0.62)));
    if let Some(at) = resp.hover_pos().filter(|pt| b.contains(*pt)) {
        if let Some(sample) = samples.get(start + ((at.x - b.left()) / step) as usize) {
            resp.on_hover_text(format!("UI {:.2} ms\neframe CPU {:.2} ms", ms(sample.ui), ms(sample.frame)));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn percentiles_use_nearest_rank_and_slow_count_uses_frame_budget() {
        assert_eq!(
            stats((1..=100).rev().map(|n| n * 1000).collect()),
            Stats {
                p95: 95_000,
                p99: 99_000,
                peak: 100_000,
                slow: 84
            }
        );
        assert_eq!(stats(vec![SLOW_US]).slow, 0);
        assert_eq!(stats(vec![SLOW_US + 1]).slow, 1);
    }

    #[test]
    fn pair_previous_frame_and_ignore_disabled_or_invalid_measurements() {
        let mut f = FrameTimes::default();
        f.advance(None, true);
        assert!(f.snapshot().is_none());
        f.pending_ui = Some(8_250);
        f.advance(Some(0.012), false);
        f.advance(Some(1.), true);
        f.advance(Some(f32::NAN), true);
        f.advance(Some(-1.), true);
        assert_eq!(f.samples.len(), 1);
        assert_eq!(f.samples[0], Sample { ui: 8_250, frame: 12_000 });
        let (ui, frame) = f.snapshot().unwrap();
        assert_eq!((ui.p95, frame.p99), (8_250, 12_000));
        for _ in 0..WINDOW {
            f.advance(Some(0.002), true);
        }
        assert_eq!(f.samples.len(), WINDOW);
        assert_eq!(f.snapshot().unwrap().1.peak, 2_000);
    }
}
