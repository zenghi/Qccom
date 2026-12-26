//! Density is independent of UI zoom, color, material and source/log font sizes.
//! All windows in this process use the same metrics, including detached panes.
use super::*;
use crate::i18n::t;
use std::sync::atomic::AtomicBool;

#[derive(Serialize, Deserialize, Default, Clone, Copy, Debug, PartialEq, Eq)]
#[repr(usize)]
pub enum Density {
    Simple,
    #[default]
    Standard,
    Professional,
    Immersive,
}

static DENSITY: AtomicUsize = AtomicUsize::new(Density::Standard as usize);
static REDUCED: AtomicBool = AtomicBool::new(false);

pub fn set_density(profile: Density, reduce_motion: bool) {
    DENSITY.store(profile as usize, Ordering::Relaxed);
    REDUCED.store(reduce_motion, Ordering::Relaxed);
}

pub fn density() -> Density {
    Density::ALL[DENSITY.load(Ordering::Relaxed)]
}

pub fn reduced_motion() -> bool {
    REDUCED.load(Ordering::Relaxed)
}

/// Fixed hit targets and a brief ease-in/out. Reduced motion skips the animation
/// manager entirely, so keeping the pointer still never schedules new frames.
pub fn transition(ctx: &egui::Context, id: egui::Id, on: bool) -> f32 {
    if reduced_motion() {
        return if on { 1. } else { 0. };
    }
    let x = ctx.animate_bool_with_time(id, on, 0.135);
    x * x * (3. - 2. * x)
}

impl Density {
    pub const ALL: [Self; 4] = [Self::Simple, Self::Standard, Self::Professional, Self::Immersive];

    pub fn label(self) -> &'static str {
        match self {
            Self::Simple => t("精简"),
            Self::Standard => t("标准"),
            Self::Professional => t("专业"),
            Self::Immersive => t("沉浸"),
        }
    }

    pub fn hint(self) -> &'static str {
        match self {
            Self::Simple => t("加大常用控件和间距，方便点选。"),
            Self::Standard => t("均衡的留白与信息量，适合日常调试。"),
            Self::Professional => t("缩短控件间距，让双窗容纳更多内容。"),
            Self::Immersive => t("收窄导航栏，只显示图标。悬停查看名称。"),
        }
    }

    pub fn rail_width(self) -> f32 {
        if self == Self::Immersive {
            46.
        } else {
            62.
        }
    }

    pub fn rail_height(self) -> f32 {
        match self {
            Self::Simple => 44.,
            Self::Standard => 39.,
            Self::Professional => 34.,
            Self::Immersive => 36.,
        }
    }

    pub fn icon_size(self) -> egui::Vec2 {
        match self {
            Self::Professional => egui::vec2(26., 26.),
            _ => egui::vec2(30., 28.),
        }
    }

    pub fn row_height(self) -> f32 {
        match self {
            Self::Simple => 30.,
            Self::Standard => 26.,
            Self::Professional => 23.,
            Self::Immersive => 26.,
        }
    }

    pub(super) fn configure(self, style: &mut egui::Style, reduced: bool) {
        use egui::vec2;
        let (gap, padding, margin) = match self {
            Self::Simple => (vec2(8., 8.), vec2(10., 5.), 12),
            Self::Standard => (vec2(8., 6.), vec2(10., 4.), 10),
            Self::Professional => (vec2(5., 3.), vec2(6., 3.), 8),
            Self::Immersive => (vec2(6., 5.), vec2(8., 4.), 9),
        };
        style.spacing.item_spacing = gap;
        style.spacing.button_padding = padding;
        style.spacing.interact_size.y = self.row_height();
        style.spacing.window_margin = egui::Margin::same(margin);
        style.animation_time = if reduced { 0. } else { 0.135 };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn profiles_round_trip_and_do_not_change_user_fonts() {
        assert_eq!(Density::default(), Density::Standard);
        for (i, profile) in Density::ALL.into_iter().enumerate() {
            assert_eq!(profile as usize, i);
            let json = serde_json::to_string(&profile).unwrap();
            assert_eq!(serde_json::from_str::<Density>(&json).unwrap(), profile);
            let mut style = egui::Style::default();
            let text = style.text_styles.clone();
            profile.configure(&mut style, true);
            assert_eq!(style.text_styles, text);
            assert_eq!(style.animation_time, 0.);
            profile.configure(&mut style, false);
            assert!(style.animation_time > 0.);
            assert!(style.spacing.interact_size.y >= 22.);
            assert!(profile.rail_height() >= 34.);
        }
        assert!(Density::Professional.row_height() < Density::Standard.row_height());
        assert!(Density::Simple.row_height() > Density::Standard.row_height());
        assert!(Density::Immersive.rail_width() < Density::Standard.rail_width());
    }
}
