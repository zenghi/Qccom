//! The tour only decodes embedded clips on demand. Keep one composited GIF
//! frame on the GPU, never an animation-sized collection of full-size images.
use super::*;
use image::{codecs::gif::GifDecoder, AnimationDecoder};
use std::io::{Cursor, Write};

const FRAMES_PER_STEP: usize = 9;
const SIZE: [usize; 2] = [560, 160];

impl Topic {
    fn clip(self) -> (&'static str, &'static [u8]) {
        macro_rules! gif {
            ($name:literal) => {
                ($name, include_bytes!(concat!("../../../assets/tour/", $name, ".gif")))
            };
        }
        match self {
            Serial => gif!("serial"),
            Recording => gif!("recording"),
            Identity => gif!("identity"),
            Wave => gif!("wave"),
            Snapshot => gif!("snapshot"),
            Mqtt => gif!("mqtt"),
            Ble => gif!("ble"),
            Network => gif!("network"),
            Ssh => gif!("ssh"),
            Code => gif!("code"),
            Syntax => gif!("syntax"),
            Git => gif!("git"),
            GitArchive => gif!("git-archive"),
            GitMatrix => gif!("git-matrix"),
            GitTrace => gif!("git-trace"),
            GitBits => gif!("git-bits"),
            GitSplit => gif!("git-split"),
            GitStash => gif!("git-stash"),
            GitTrees => gif!("git-worktrees"),
            GitRecover => gif!("git-reflog"),
            Compare => gif!("compare"),
            Circuit => gif!("circuit"),
            Layout => gif!("layout"),
            Look => gif!("look"),
            Tools => gif!("tools"),
        }
    }
}

#[derive(Default)]
pub(super) struct Player {
    frames: Option<image::Frames<'static>>,
    texture: Option<egui::TextureHandle>,
    count: usize,
    next: f64,
    paused: Option<f64>,
    export: Option<String>,
}

impl Player {
    fn play(&mut self, topic: Topic, now: f64) {
        if self.frames.is_some() {
            if let Some(left) = self.paused.take() {
                self.next = now + left;
            } else {
                self.paused = Some((self.next - now).max(0.));
            }
            return;
        }
        self.count = 0;
        self.next = now;
        self.frames = GifDecoder::new(Cursor::new(topic.clip().1)).ok().map(|d| d.into_frames());
    }

    fn tick(&mut self, ctx: &egui::Context, now: f64) {
        let Some(frames) = self.frames.as_mut() else { return };
        if self.paused.is_some() {
            return;
        }
        if now >= self.next {
            let Some(Ok(frame)) = frames.next() else {
                self.frames = None;
                return;
            };
            let (n, d) = frame.delay().numer_denom_ms();
            let pixels = frame.into_buffer();
            let img = egui::ColorImage::from_rgba_unmultiplied(SIZE, pixels.as_raw());
            if let Some(texture) = &mut self.texture {
                texture.set(img, egui::TextureOptions::LINEAR);
            } else {
                self.texture = Some(ctx.load_texture("tour-clip", img, egui::TextureOptions::LINEAR));
            }
            self.next = now + (n as f64 / d as f64 / 1000.).max(0.04);
            self.count += 1;
        }
        ctx.request_repaint_after(Duration::from_secs_f64((self.next - now).max(0.)));
    }

    pub(super) fn controls(&mut self, ui: &mut egui::Ui, topic: Topic) {
        let now = ui.input(|i| i.time);
        self.tick(ui.ctx(), now);
        let (icon, action) = if self.paused.is_some() {
            (Icon::Play, t("继续"))
        } else if self.frames.is_some() {
            (Icon::Pause, t("暂停"))
        } else if self.count > 0 {
            (Icon::Refresh, t("重播"))
        } else {
            (Icon::Play, t("播放"))
        };
        if preview_ui::toolbar_action(ui, icon, &format!("{action} GIF"), self.frames.is_some(), ACCENT()).clicked() {
            self.play(topic, now);
            self.tick(ui.ctx(), now);
            ui.ctx().request_repaint();
        }
        if icon_button(ui, Icon::Download, t("导出 GIF"), false).clicked() {
            let (id, data) = topic.clip();
            if let Some(mut path) = crate::diagnostics::file_dialog().add_filter("GIF", &["gif"]).set_file_name(format!("qccom-{id}.gif")).save_file() {
                // An extension appended after the native dialog has not
                // been through its overwrite confirmation.
                let saved = if path.extension().is_none() {
                    path.set_extension("gif");
                    std::fs::File::create_new(path).and_then(|mut file| file.write_all(data))
                } else {
                    std::fs::write(path, data)
                };
                self.export = Some(match saved {
                    Ok(()) => t("已导出").into(),
                    Err(e) => format!("{}  {e}", t("保存失败")),
                });
            }
        }
        if let Some(message) = &self.export {
            ui.weak(message);
        }
    }

    pub(super) fn draw(&self, ui: &mut egui::Ui, topic: Topic, step: &mut usize) {
        let Some(handle) = &self.texture else {
            demo::draw(ui, topic, *step);
            return;
        };
        *step = (self.count.saturating_sub(1) / FRAMES_PER_STEP).min(2);
        let w = ui.available_width();
        let h = w * SIZE[1] as f32 / SIZE[0] as f32;
        let (rect, _) = ui.allocate_exact_size(vec2(w, h), Sense::hover());
        ui.put(rect, egui::Image::new((handle.id(), rect.size())).corner_radius(8.));
        let progress = (self.count as f32 / (3 * FRAMES_PER_STEP) as f32).clamp(0., 1.);
        let p = ui.painter_at(rect);
        p.hline(rect.left()..=rect.left() + w * progress, rect.bottom() - 1., st(2., ACCENT()));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tour_movies_stay_small_and_each_step_has_a_complete_animation() {
        let mut total = 0;
        let mut names = std::collections::HashSet::new();
        for topic in TOPICS {
            let (name, gif) = topic.clip();
            assert!(names.insert(name), "{name}");
            total += gif.len();
            let mut last = None;
            let mut count = 0;
            for frame in GifDecoder::new(Cursor::new(gif)).unwrap().into_frames() {
                let f = frame.unwrap();
                let rgba = f.into_buffer();
                assert_eq!(rgba.dimensions(), (SIZE[0] as u32, SIZE[1] as u32));
                assert!(last.as_ref() != Some(&rgba), "{name} / {count}");
                last = Some(rgba);
                count += 1;
            }
            assert_eq!(count, 3 * FRAMES_PER_STEP, "{name}");
        }
        assert!(total < 512 * 1024);
    }

    #[test]
    fn pause_resume_replay_and_page_change_are_local_to_the_tour() {
        let ctx = egui::Context::default();
        let mut guide = Guide::new(true);
        let p = &mut guide.player;
        p.play(Serial, 0.);
        p.tick(&ctx, 0.);
        p.play(Serial, 0.1);
        p.tick(&ctx, 30.);
        assert_eq!(p.count, 1);
        p.play(Serial, 30.);
        p.tick(&ctx, 30.3);
        assert_eq!(p.count, 2);
        for i in 1..=30 {
            p.tick(&ctx, 30.3 + i as f64 * 3.);
        }
        assert!(p.frames.is_none());
        p.play(Serial, 130.);
        p.tick(&ctx, 130.);
        assert_eq!(p.count, 1);
        guide.select(1);
        assert!(guide.player.texture.is_none() && guide.player.frames.is_none());
    }
}
