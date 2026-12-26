//! 主题：冷调深色、靠底色深浅和细分隔线分层，青色只用在焦点上。
//! 默认界面字体是 Inter，默认等宽字体是 JetBrains Mono，中文回退到系统字体。

use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, OnceLock};

use eframe::egui::{self, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Stroke, TextStyle};
use serde::{Deserialize, Serialize};

/// 一套界面配色。深色靠底色深浅和细分隔线分层，浅色反过来用白卡片 + 浅灰面板。
pub struct Palette {
    pub light: bool,
    pub bg0: Color32,
    pub bg1: Color32,
    pub bg2: Color32,
    pub bg3: Color32,
    pub line: Color32,
    pub line_hi: Color32,
    pub text: Color32,
    pub text2: Color32,
    pub text3: Color32,
    pub log_text: Color32,
    pub accent: Color32,
    /// 强调色底上的文字
    pub on_accent: Color32,
    pub violet: Color32,
    pub ok: Color32,
    pub warn: Color32,
    pub err: Color32,
    pub debug: Color32,
    pub trace: Color32,
    pub shadow: Color32,
    /// 搜索命中的底色和文字
    pub find_bg: Color32,
    pub find_fg: Color32,
}

pub const DARK: Palette = Palette {
    light: false,
    bg0: Color32::from_rgb(0x0d, 0x11, 0x18),
    bg1: Color32::from_rgb(0x13, 0x19, 0x23),
    bg2: Color32::from_rgb(0x1a, 0x22, 0x30),
    bg3: Color32::from_rgb(0x23, 0x30, 0x43),
    line: Color32::from_rgb(0x2a, 0x36, 0x46),
    line_hi: Color32::from_rgb(0x41, 0x53, 0x6a),
    text: Color32::from_rgb(0xeb, 0xf0, 0xf6),
    text2: Color32::from_rgb(0xb4, 0xc1, 0xd1),
    text3: Color32::from_rgb(0x89, 0x9b, 0xb2),
    log_text: Color32::from_rgb(0xd2, 0xdf, 0xed),
    accent: Color32::from_rgb(0x51, 0xd6, 0xd5),
    on_accent: Color32::from_rgb(0x07, 0x24, 0x26),
    violet: Color32::from_rgb(0xb2, 0xa0, 0xff),
    ok: Color32::from_rgb(0x49, 0xd6, 0xa3),
    warn: Color32::from_rgb(0xfb, 0xc5, 0x68),
    err: Color32::from_rgb(0xff, 0x86, 0x8d),
    debug: Color32::from_rgb(0x74, 0xb4, 0xff),
    trace: Color32::from_rgb(0x8b, 0x9b, 0xb1),
    shadow: Color32::from_rgba_premultiplied(0, 0, 0, 180),
    find_bg: Color32::from_rgb(0xfb, 0xbf, 0x24),
    find_fg: Color32::from_rgb(0x08, 0x09, 0x0c),
};

pub const LIGHT: Palette = Palette {
    light: true,
    bg0: Color32::from_rgb(0xff, 0xff, 0xff),
    bg1: Color32::from_rgb(0xf2, 0xf5, 0xf9),
    bg2: Color32::from_rgb(0xff, 0xff, 0xff),
    bg3: Color32::from_rgb(0xe6, 0xef, 0xf7),
    line: Color32::from_rgb(0xdb, 0xe3, 0xed),
    line_hi: Color32::from_rgb(0xba, 0xc9, 0xdb),
    text: Color32::from_rgb(0x17, 0x23, 0x37),
    text2: Color32::from_rgb(0x43, 0x53, 0x6a),
    text3: Color32::from_rgb(0x58, 0x6a, 0x80),
    log_text: Color32::from_rgb(0x20, 0x32, 0x4a),
    accent: Color32::from_rgb(0x00, 0x6e, 0x79),
    on_accent: Color32::from_rgb(0xff, 0xff, 0xff),
    violet: Color32::from_rgb(0x65, 0x47, 0xbf),
    ok: Color32::from_rgb(0x12, 0x75, 0x4e),
    warn: Color32::from_rgb(0x96, 0x59, 0x04),
    err: Color32::from_rgb(0xbe, 0x35, 0x42),
    debug: Color32::from_rgb(0x23, 0x5f, 0xbc),
    trace: Color32::from_rgb(0x5a, 0x6c, 0x84),
    shadow: Color32::from_rgba_premultiplied(0x10, 0x18, 0x28, 40),
    find_bg: Color32::from_rgb(0xff, 0xdc, 0x5c),
    find_fg: Color32::from_rgb(0x1a, 0x1e, 0x25),
};

const INDIGO: Palette = Palette {
    bg0: Color32::from_rgb(0x08, 0x0e, 0x20),
    bg1: Color32::from_rgb(0x10, 0x19, 0x2f),
    bg2: Color32::from_rgb(0x19, 0x25, 0x42),
    bg3: Color32::from_rgb(0x24, 0x35, 0x59),
    line: Color32::from_rgb(0x2b, 0x3b, 0x60),
    line_hi: Color32::from_rgb(0x49, 0x5f, 0x8d),
    text: Color32::from_rgb(0xef, 0xf4, 0xff),
    text2: Color32::from_rgb(0xb7, 0xc8, 0xe9),
    text3: Color32::from_rgb(0x91, 0xa7, 0xce),
    log_text: Color32::from_rgb(0xdb, 0xe7, 0xff),
    accent: Color32::from_rgb(0x90, 0xba, 0xff),
    on_accent: Color32::from_rgb(0x08, 0x17, 0x30),
    violet: Color32::from_rgb(0xc5, 0xa4, 0xff),
    ok: Color32::from_rgb(0x56, 0xde, 0xc0),
    warn: Color32::from_rgb(0xff, 0xd0, 0x8a),
    err: Color32::from_rgb(0xff, 0x92, 0x9c),
    debug: Color32::from_rgb(0x74, 0xca, 0xfb),
    trace: Color32::from_rgb(0x92, 0xa6, 0xd0),
    ..DARK
};

const AMBER: Palette = Palette {
    bg0: Color32::from_rgb(0x15, 0x13, 0x12),
    bg1: Color32::from_rgb(0x1e, 0x1b, 0x19),
    bg2: Color32::from_rgb(0x29, 0x25, 0x22),
    bg3: Color32::from_rgb(0x38, 0x31, 0x2c),
    line: Color32::from_rgb(0x40, 0x37, 0x32),
    line_hi: Color32::from_rgb(0x60, 0x52, 0x48),
    text: Color32::from_rgb(0xf4, 0xee, 0xe5),
    text2: Color32::from_rgb(0xcc, 0xbf, 0xaf),
    text3: Color32::from_rgb(0xaa, 0x9b, 0x8c),
    log_text: Color32::from_rgb(0xe7, 0xdd, 0xd2),
    accent: Color32::from_rgb(0xef, 0xbf, 0x82),
    on_accent: Color32::from_rgb(0x26, 0x1b, 0x0b),
    violet: Color32::from_rgb(0xc6, 0xaf, 0xf9),
    ok: Color32::from_rgb(0x88, 0xd2, 0xab),
    warn: Color32::from_rgb(0xff, 0xd5, 0x89),
    err: Color32::from_rgb(0xff, 0x92, 0x86),
    debug: Color32::from_rgb(0x95, 0xc7, 0xf2),
    trace: Color32::from_rgb(0xaa, 0x9d, 0x91),
    ..DARK
};

const PINE: Palette = Palette {
    bg0: Color32::from_rgb(0x0a, 0x15, 0x15),
    bg1: Color32::from_rgb(0x10, 0x20, 0x20),
    bg2: Color32::from_rgb(0x18, 0x2e, 0x2d),
    bg3: Color32::from_rgb(0x20, 0x3e, 0x39),
    line: Color32::from_rgb(0x2a, 0x46, 0x42),
    line_hi: Color32::from_rgb(0x43, 0x69, 0x63),
    text: Color32::from_rgb(0xe6, 0xf4, 0xee),
    text2: Color32::from_rgb(0xaf, 0xcd, 0xc2),
    text3: Color32::from_rgb(0x89, 0xab, 0xa2),
    log_text: Color32::from_rgb(0xcb, 0xe8, 0xde),
    accent: Color32::from_rgb(0x78, 0xdc, 0xaf),
    on_accent: Color32::from_rgb(0x09, 0x28, 0x1c),
    violet: Color32::from_rgb(0xb8, 0xb8, 0xff),
    ok: Color32::from_rgb(0x7c, 0xe3, 0xb1),
    warn: Color32::from_rgb(0xf8, 0xce, 0x83),
    err: Color32::from_rgb(0xff, 0x99, 0x8a),
    debug: Color32::from_rgb(0x89, 0xc8, 0xfa),
    trace: Color32::from_rgb(0x87, 0xab, 0xa2),
    ..DARK
};

const LINEN: Palette = Palette {
    bg0: Color32::from_rgb(0xff, 0xfd, 0xf8),
    bg1: Color32::from_rgb(0xf5, 0xf1, 0xe9),
    bg2: Color32::from_rgb(0xff, 0xff, 0xfe),
    bg3: Color32::from_rgb(0xef, 0xe9, 0xdd),
    line: Color32::from_rgb(0xe0, 0xd9, 0xcb),
    line_hi: Color32::from_rgb(0xbf, 0xb5, 0xa3),
    text: Color32::from_rgb(0x27, 0x24, 0x1e),
    text2: Color32::from_rgb(0x51, 0x4d, 0x43),
    text3: Color32::from_rgb(0x6b, 0x63, 0x56),
    log_text: Color32::from_rgb(0x30, 0x2d, 0x28),
    accent: Color32::from_rgb(0x97, 0x46, 0x24),
    on_accent: Color32::from_rgb(0xff, 0xff, 0xff),
    violet: Color32::from_rgb(0x67, 0x42, 0xa0),
    ok: Color32::from_rgb(0x1c, 0x69, 0x46),
    warn: Color32::from_rgb(0x93, 0x57, 0x01),
    err: Color32::from_rgb(0xb8, 0x2d, 0x39),
    debug: Color32::from_rgb(0x26, 0x5d, 0x99),
    trace: Color32::from_rgb(0x71, 0x69, 0x5a),
    ..LIGHT
};

const GRAPHITE: Palette = Palette {
    bg0: Color32::from_rgb(0x10, 0x11, 0x13),
    bg1: Color32::from_rgb(0x18, 0x1a, 0x1d),
    bg2: Color32::from_rgb(0x22, 0x25, 0x29),
    bg3: Color32::from_rgb(0x30, 0x34, 0x39),
    line: Color32::from_rgb(0x37, 0x3b, 0x40),
    line_hi: Color32::from_rgb(0x53, 0x5a, 0x61),
    text: Color32::from_rgb(0xf1, 0xf4, 0xf6),
    text2: Color32::from_rgb(0xc3, 0xc9, 0xce),
    text3: Color32::from_rgb(0x9a, 0xa2, 0xab),
    log_text: Color32::from_rgb(0xe0, 0xe4, 0xe7),
    accent: Color32::from_rgb(0xc2, 0xe7, 0x79),
    on_accent: Color32::from_rgb(0x1a, 0x26, 0x0c),
    violet: Color32::from_rgb(0xc7, 0xb1, 0xff),
    ok: Color32::from_rgb(0x61, 0xdc, 0xb7),
    warn: Color32::from_rgb(0xff, 0xc1, 0x6b),
    err: Color32::from_rgb(0xff, 0x8d, 0x83),
    debug: Color32::from_rgb(0x87, 0xbf, 0xfa),
    trace: Color32::from_rgb(0x99, 0xa4, 0xab),
    ..DARK
};

const ORCHID: Palette = Palette {
    bg0: Color32::from_rgb(0x19, 0x15, 0x21),
    bg1: Color32::from_rgb(0x22, 0x1d, 0x2e),
    bg2: Color32::from_rgb(0x30, 0x28, 0x3e),
    bg3: Color32::from_rgb(0x41, 0x35, 0x4d),
    line: Color32::from_rgb(0x43, 0x39, 0x50),
    line_hi: Color32::from_rgb(0x65, 0x54, 0x73),
    text: Color32::from_rgb(0xf7, 0xf0, 0xfc),
    text2: Color32::from_rgb(0xd2, 0xc5, 0xe0),
    text3: Color32::from_rgb(0xac, 0x9c, 0xbe),
    log_text: Color32::from_rgb(0xe9, 0xdd, 0xf5),
    accent: Color32::from_rgb(0xf5, 0xa4, 0xc1),
    on_accent: Color32::from_rgb(0x38, 0x13, 0x2b),
    violet: Color32::from_rgb(0xbb, 0xa7, 0xff),
    ok: Color32::from_rgb(0x67, 0xd6, 0xbf),
    warn: Color32::from_rgb(0xf4, 0xc8, 0x82),
    err: Color32::from_rgb(0xff, 0x95, 0x84),
    debug: Color32::from_rgb(0x86, 0xc9, 0xfb),
    trace: Color32::from_rgb(0xad, 0xa0, 0xc2),
    ..DARK
};

const GLACIER: Palette = Palette {
    bg0: Color32::from_rgb(0xfa, 0xfd, 0xff),
    bg1: Color32::from_rgb(0xec, 0xf3, 0xfb),
    bg2: Color32::from_rgb(0xff, 0xff, 0xff),
    bg3: Color32::from_rgb(0xdc, 0xe9, 0xfb),
    line: Color32::from_rgb(0xcf, 0xdd, 0xee),
    line_hi: Color32::from_rgb(0xa3, 0xba, 0xd9),
    text: Color32::from_rgb(0x14, 0x28, 0x49),
    text2: Color32::from_rgb(0x30, 0x4e, 0x72),
    text3: Color32::from_rgb(0x50, 0x67, 0x83),
    log_text: Color32::from_rgb(0x19, 0x33, 0x52),
    accent: Color32::from_rgb(0x23, 0x5a, 0xb9),
    on_accent: Color32::from_rgb(0xff, 0xff, 0xff),
    violet: Color32::from_rgb(0x69, 0x42, 0xb0),
    ok: Color32::from_rgb(0x09, 0x69, 0x4f),
    warn: Color32::from_rgb(0x8f, 0x51, 0x08),
    err: Color32::from_rgb(0xb5, 0x2f, 0x4c),
    debug: Color32::from_rgb(0x16, 0x59, 0x99),
    trace: Color32::from_rgb(0x51, 0x68, 0x84),
    ..LIGHT
};

const CELADON: Palette = Palette {
    bg0: Color32::from_rgb(0xfb, 0xfd, 0xf9),
    bg1: Color32::from_rgb(0xeb, 0xf3, 0xee),
    bg2: Color32::from_rgb(0xff, 0xff, 0xfe),
    bg3: Color32::from_rgb(0xdc, 0xec, 0xe2),
    line: Color32::from_rgb(0xd1, 0xe0, 0xd7),
    line_hi: Color32::from_rgb(0xa6, 0xc2, 0xb2),
    text: Color32::from_rgb(0x1c, 0x35, 0x2e),
    text2: Color32::from_rgb(0x37, 0x57, 0x49),
    text3: Color32::from_rgb(0x50, 0x6c, 0x5f),
    log_text: Color32::from_rgb(0x23, 0x3f, 0x37),
    accent: Color32::from_rgb(0x12, 0x65, 0x4c),
    on_accent: Color32::from_rgb(0xff, 0xff, 0xff),
    violet: Color32::from_rgb(0x75, 0x47, 0x9c),
    ok: Color32::from_rgb(0x11, 0x68, 0x45),
    warn: Color32::from_rgb(0x90, 0x50, 0x00),
    err: Color32::from_rgb(0xaf, 0x38, 0x40),
    debug: Color32::from_rgb(0x22, 0x5d, 0x93),
    trace: Color32::from_rgb(0x53, 0x6b, 0x61),
    ..LIGHT
};

mod density;
mod studio;
mod surface;
pub use density::{density, reduced_motion, set_density, transition, Density};
pub use surface::{glass_enabled, glass_surface, rail_wash, set_material, Material, SurfaceFrame};

const HARBOR: Palette = Palette {
    bg0: Color32::from_rgb(10, 17, 31),
    bg1: Color32::from_rgb(16, 26, 45),
    bg2: Color32::from_rgb(23, 36, 58),
    bg3: Color32::from_rgb(35, 51, 78),
    line: Color32::from_rgb(37, 55, 80),
    line_hi: Color32::from_rgb(65, 88, 120),
    text: Color32::from_rgb(235, 242, 255),
    text2: Color32::from_rgb(186, 203, 230),
    text3: Color32::from_rgb(143, 164, 197),
    log_text: Color32::from_rgb(213, 227, 245),
    accent: Color32::from_rgb(111, 203, 255),
    on_accent: Color32::from_rgb(9, 29, 53),
    violet: Color32::from_rgb(190, 164, 255),
    ok: Color32::from_rgb(94, 224, 184),
    warn: Color32::from_rgb(255, 197, 120),
    err: Color32::from_rgb(255, 135, 155),
    debug: Color32::from_rgb(134, 179, 255),
    ..DARK
};

const WISTERIA: Palette = Palette {
    bg0: Color32::from_rgb(253, 252, 255),
    bg1: Color32::from_rgb(242, 240, 248),
    bg2: Color32::from_rgb(255, 255, 255),
    bg3: Color32::from_rgb(231, 226, 245),
    line: Color32::from_rgb(221, 216, 234),
    line_hi: Color32::from_rgb(186, 174, 211),
    text: Color32::from_rgb(41, 35, 60),
    text2: Color32::from_rgb(75, 65, 102),
    text3: Color32::from_rgb(100, 91, 127),
    log_text: Color32::from_rgb(50, 44, 71),
    accent: Color32::from_rgb(97, 64, 165),
    on_accent: Color32::WHITE,
    violet: Color32::from_rgb(150, 53, 118),
    ok: Color32::from_rgb(17, 104, 85),
    warn: Color32::from_rgb(144, 70, 12),
    err: Color32::from_rgb(177, 48, 70),
    debug: Color32::from_rgb(37, 90, 154),
    ..LIGHT
};

static ACTIVE: AtomicUsize = AtomicUsize::new(0);
// Keep the persisted mode, preview and localized name in the same registry.
// The first two entries are also used for the operating system defaults.
pub(crate) const THEMES: [(&str, &Palette, &str); 15] = [
    ("dark", &DARK, "深色"),
    ("light", &LIGHT, "浅色"),
    ("obsidian", &studio::OBSIDIAN, "黑曜石"),
    ("aurora", &studio::AURORA, "极光"),
    ("porcelain", &studio::PORCELAIN, "白瓷"),
    ("indigo", &INDIGO, "靛蓝"),
    ("amber", &AMBER, "黑金"),
    ("pine", &PINE, "松石"),
    ("linen", &LINEN, "暖瓷"),
    ("graphite", &GRAPHITE, "曜石"),
    ("orchid", &ORCHID, "暮樱"),
    ("glacier", &GLACIER, "冰川"),
    ("celadon", &CELADON, "青瓷"),
    ("harbor", &HARBOR, "夜航"),
    ("wisteria", &WISTERIA, "雾紫"),
];

pub fn choices() -> [(&'static str, &'static str); THEMES.len() + 1] {
    use crate::i18n::t;
    let mut entries = std::array::from_fn(|index| {
        if index == 0 {
            ("system", t("跟随系统"))
        } else {
            let (mode, _, name) = THEMES[index - 1];
            (mode, t(name))
        }
    });
    // Show the three studio palettes before the two OS defaults.
    entries[1..=5].rotate_left(2);
    entries
}

fn palette_index(mode: &str) -> Option<usize> {
    THEMES.iter().position(|&(name, _, _)| name == mode)
}

pub fn sample(mode: &str) -> Option<&'static Palette> {
    palette_index(mode).map(|i| THEMES[i].1)
}

pub fn is_light() -> bool {
    pal().light
}

pub fn pal() -> &'static Palette {
    THEMES[ACTIVE.load(Ordering::Relaxed)].1
}

pub fn shared_mode() -> String {
    std::fs::read_to_string(crate::shared_dir().join("theme")).unwrap_or_else(|_| "system".into())
}

// 下面这些名字保留成大写，读起来和以前的常量一样；现在会随主题变化
macro_rules! colors {
    ($($name:ident => $field:ident),* $(,)?) => {
        $(
            #[allow(non_snake_case)]
            #[inline]
            pub fn $name() -> Color32 {
                pal().$field
            }
        )*
    };
}
colors! {
    BG0 => bg0, BG1 => bg1, BG2 => bg2, BG3 => bg3, LINE => line, LINE_HI => line_hi,
    TEXT => text, TEXT2 => text2, TEXT3 => text3, LOG_TEXT => log_text,
    ACCENT => accent, ON_ACCENT => on_accent, VIOLET => violet,
    OK => ok, WARN => warn, ERR => err, INFO => ok, DEBUG => debug, TRACE => trace,
    FIND_BG => find_bg, FIND_FG => find_fg,
}

/// 内容颜色（ANSI、关键词等为深色背景设计的颜色）在浅色主题下自动压暗，保证和背景至少 4.5:1 的对比度
pub fn ink(c: Color32) -> Color32 {
    if !is_light() {
        return c;
    }
    let bg = luminance(pal().bg0);
    let mut x = c;
    for _ in 0..12 {
        if contrast(luminance(x), bg) >= 4.5 {
            break;
        }
        x = Color32::from_rgb((x.r() as f32 * 0.85) as u8, (x.g() as f32 * 0.85) as u8, (x.b() as f32 * 0.85) as u8);
    }
    x
}

pub fn luminance(c: Color32) -> f32 {
    let f = |v: u8| {
        let v = v as f32 / 255.0;
        if v <= 0.04045 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * f(c.r()) + 0.7152 * f(c.g()) + 0.0722 * f(c.b())
}

pub fn contrast(a: f32, b: f32) -> f32 {
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

pub const R_CARD: CornerRadius = CornerRadius::same(8);
pub const R_WIDGET: CornerRadius = CornerRadius::same(5);

pub fn st(width: f32, color: Color32) -> Stroke {
    Stroke::new(width, color)
}

/// Snap only the painted surface, keeping layout and hit testing in points.
/// Painter scale belongs to the current viewport, including mixed-DPI screens.
pub fn snap_rect(p: &egui::Painter, rect: egui::Rect) -> egui::Rect {
    use egui::emath::GuiRounding;
    rect.round_to_pixels(p.pixels_per_point())
}

pub fn pixel_width(p: &egui::Painter, points: f32) -> f32 {
    let scale = p.pixels_per_point();
    (points * scale).round().max(1.) / scale
}

/// One keyboard focus treatment for framed input, editors and terminal views.
/// It never requests focus or eats pointer events. All strokes are inside the
/// original hit area so that adjacent panes can share an edge.
pub fn focus_ring(ui: &egui::Ui, rect: egui::Rect, radius: f32, color: Color32) {
    if !ui.is_enabled() || !rect.is_finite() || rect.width().min(rect.height()) < 6.0 || !ui.is_rect_visible(rect) || !ui.input(|i| i.focused) {
        return;
    }
    let p = ui.painter_at(rect);
    let rect = snap_rect(&p, rect);
    let line = pixel_width(&p, 1.25);
    let radius = radius.min(rect.width().min(rect.height()) * 0.5);
    p.rect_stroke(rect, radius, st(line, color), egui::StrokeKind::Inside);
    p.rect_stroke(
        rect.shrink(line),
        (radius - line).max(0.),
        st(pixel_width(&p, 1.5), color.gamma_multiply(0.15)),
        egui::StrokeKind::Inside,
    );
}

pub fn bold() -> FontFamily {
    FontFamily::Name("bold".into())
}

pub fn mono_bold() -> FontFamily {
    FontFamily::Name("mono-bold".into())
}

pub fn apply(ctx: &egui::Context, font_size: f32, mode: &str) {
    let selected = palette_index(mode).unwrap_or_else(|| usize::from(ctx.system_theme() == Some(egui::Theme::Light)));
    ACTIVE.store(selected, Ordering::Relaxed);
    let light = is_light();
    let mut v = if light { egui::Visuals::light() } else { egui::Visuals::dark() };
    v.panel_fill = BG1();
    v.window_fill = BG2();
    v.extreme_bg_color = BG0(); // 输入框底色
    v.faint_bg_color = BG2();
    v.code_bg_color = BG2();
    v.hyperlink_color = ACCENT();
    v.selection.bg_fill = ACCENT().gamma_multiply(if light { 0.18 } else { 0.24 });
    v.selection.stroke = st(1.0, ACCENT());
    v.window_stroke = st(1.0, LINE_HI());
    v.menu_corner_radius = R_CARD;
    v.window_corner_radius = CornerRadius::same(11);
    v.text_cursor.stroke = st(2.0, ACCENT());
    v.striped = false;
    v.interact_cursor = Some(egui::CursorIcon::PointingHand);
    v.window_shadow = egui::Shadow {
        offset: [0, 12],
        blur: 32,
        spread: 0,
        color: pal().shadow.gamma_multiply(0.65),
    };
    v.popup_shadow = egui::Shadow {
        offset: [0, 6],
        blur: 18,
        spread: 0,
        color: shade(96),
    };
    v.indent_has_left_vline = true;
    v.slider_trailing_fill = true;

    let w = &mut v.widgets;
    w.noninteractive.bg_fill = BG1();
    w.noninteractive.weak_bg_fill = BG1();
    w.noninteractive.bg_stroke = st(1.0, LINE());
    w.noninteractive.fg_stroke = st(1.0, TEXT2());
    w.inactive.bg_fill = BG2();
    w.inactive.weak_bg_fill = BG2();
    w.inactive.bg_stroke = st(1.0, LINE().lerp_to_gamma(LINE_HI(), 0.32));
    w.inactive.fg_stroke = st(1.0, TEXT());
    w.hovered.bg_fill = BG3().lerp_to_gamma(ACCENT(), 0.055);
    w.hovered.weak_bg_fill = w.hovered.bg_fill;
    w.hovered.bg_stroke = st(1.0, LINE_HI().lerp_to_gamma(ACCENT(), 0.42));
    w.hovered.fg_stroke = st(1.0, TEXT());
    w.hovered.expansion = 0.0;
    w.active.bg_fill = BG3().lerp_to_gamma(ACCENT(), 0.14);
    w.active.weak_bg_fill = w.active.bg_fill;
    w.active.bg_stroke = st(1.0, ACCENT().gamma_multiply(0.8));
    w.active.fg_stroke = st(1.0, TEXT());
    w.active.expansion = 0.0;
    w.open.bg_fill = BG2().lerp_to_gamma(ACCENT(), 0.08);
    w.open.weak_bg_fill = w.open.bg_fill;
    w.open.bg_stroke = st(1.0, LINE_HI().lerp_to_gamma(ACCENT(), 0.55));
    w.open.fg_stroke = st(1.0, ACCENT());
    for s in [&mut w.noninteractive, &mut w.inactive, &mut w.hovered, &mut w.active, &mut w.open] {
        s.corner_radius = R_WIDGET;
    }
    // 两套 egui 主题都设成同一份样式，并固定主题偏好，
    // 否则系统切换深浅色时 egui 会换回它自带的样式（弹窗变成白底，文字看不清）
    let pref = if light { egui::ThemePreference::Light } else { egui::ThemePreference::Dark };
    ctx.options_mut(|o| o.theme_preference = pref);
    ctx.set_visuals_of(egui::Theme::Dark, v.clone());
    ctx.set_visuals_of(egui::Theme::Light, v);

    ctx.all_styles_mut(|s| {
        density().configure(s, reduced_motion());
        s.spacing.combo_height = 320.0;
        s.spacing.menu_margin = egui::Margin::same(7);
        s.spacing.slider_rail_height = 5.;
        s.interaction.tooltip_delay = 0.36;
        s.spacing.scroll = egui::style::ScrollStyle::thin();
        s.spacing.scroll.bar_width = 7.;
        s.spacing.scroll.floating_width = 3.;
        s.spacing.scroll.dormant_handle_opacity = 0.36;
        s.spacing.scroll.active_handle_opacity = 0.64;
        s.spacing.scroll.interact_handle_opacity = 0.92;
        s.interaction.selectable_labels = false;
        s.text_styles = [
            (TextStyle::Heading, FontId::new(15.0, bold())),
            (TextStyle::Body, FontId::new(13.0, FontFamily::Proportional)),
            (TextStyle::Button, FontId::new(13.0, FontFamily::Proportional)),
            (TextStyle::Small, FontId::new(11.0, FontFamily::Proportional)),
            (TextStyle::Monospace, FontId::new(font_size, FontFamily::Monospace)),
        ]
        .into();
    });
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct FontSettings {
    pub interface: String,
    pub monospace: String,
}

impl Default for FontSettings {
    fn default() -> Self {
        Self {
            interface: FontKind::Interface.bundled().into(),
            monospace: FontKind::Monospace.bundled().into(),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum FontKind {
    Interface,
    Monospace,
}

impl FontKind {
    pub fn bundled(self) -> &'static str {
        match self {
            Self::Interface => "Inter",
            Self::Monospace => "JetBrains Mono",
        }
    }
}

struct SystemFont {
    name: &'static str,
    kind: FontKind,
    regular: PathBuf,
    bold: PathBuf,
}

const MAX_FONT_BYTES: u64 = 32 * 1024 * 1024;

fn system_fonts() -> &'static [SystemFont] {
    static FONTS: OnceLock<Vec<SystemFont>> = OnceLock::new();
    FONTS.get_or_init(|| {
        use FontKind::{Interface, Monospace};

        #[cfg(windows)]
        let (dirs, faces) = {
            let mut dirs = vec![PathBuf::from(std::env::var_os("SystemRoot").unwrap_or_else(|| r"C:\Windows".into())).join("Fonts")];
            if let Some(app_data) = std::env::var_os("LOCALAPPDATA") {
                dirs.push(PathBuf::from(app_data).join(r"Microsoft\Windows\Fonts"));
            }
            let faces = [
                ("Segoe UI", Interface, "segoeui.ttf", "segoeuib.ttf"),
                ("Arial", Interface, "arial.ttf", "arialbd.ttf"),
                ("Calibri", Interface, "calibri.ttf", "calibrib.ttf"),
                ("Tahoma", Interface, "tahoma.ttf", "tahomabd.ttf"),
                ("Verdana", Interface, "verdana.ttf", "verdanab.ttf"),
                ("Trebuchet MS", Interface, "trebuc.ttf", "trebucbd.ttf"),
                ("Microsoft YaHei", Interface, "msyh.ttc", "msyhbd.ttc"),
                ("SimHei", Interface, "simhei.ttf", "simhei.ttf"),
                ("Consolas", Monospace, "consola.ttf", "consolab.ttf"),
                ("Cascadia Mono", Monospace, "CascadiaMono-Regular.ttf", "CascadiaMono-Bold.ttf"),
                ("Cascadia Mono", Monospace, "CascadiaMono.ttf", "CascadiaMono.ttf"),
                ("Cascadia Code", Monospace, "CascadiaCode-Regular.ttf", "CascadiaCode-Bold.ttf"),
                ("Cascadia Code", Monospace, "CascadiaCode.ttf", "CascadiaCode.ttf"),
                ("Fira Code", Monospace, "FiraCode-Regular.ttf", "FiraCode-Bold.ttf"),
                ("Lucida Console", Monospace, "lucon.ttf", "lucon.ttf"),
                ("Courier New", Monospace, "cour.ttf", "courbd.ttf"),
            ];
            (dirs, faces)
        };
        #[cfg(target_os = "macos")]
        let (dirs, faces) = (
            vec![PathBuf::from("/System/Library/Fonts/Supplemental")],
            [
                ("Arial", Interface, "Arial.ttf", "Arial Bold.ttf"),
                ("Verdana", Interface, "Verdana.ttf", "Verdana Bold.ttf"),
                ("Courier New", Monospace, "Courier New.ttf", "Courier New Bold.ttf"),
            ],
        );
        #[cfg(target_os = "linux")]
        let (dirs, faces) = {
            let mut dirs: Vec<_> = [
                "/usr/share/fonts/truetype/dejavu",
                "/usr/share/fonts/dejavu",
                "/usr/share/fonts/dejavu-sans-fonts",
                "/usr/share/fonts/dejavu-sans-mono-fonts",
                "/usr/share/fonts/truetype/liberation",
                "/usr/share/fonts/truetype/liberation2",
                "/usr/share/fonts/liberation-fonts",
                "/usr/share/fonts/truetype/noto",
                "/usr/share/fonts/noto",
                "/usr/share/fonts/TTF",
                "/usr/share/fonts/truetype/roboto/unhinted/RobotoTTF",
            ]
            .into_iter()
            .map(PathBuf::from)
            .collect();
            let mut roots = vec![
                PathBuf::from("/usr/share/fonts"),
                PathBuf::from("/usr/share/fonts/truetype"),
                PathBuf::from("/usr/share/fonts/opentype"),
                PathBuf::from("/usr/local/share/fonts"),
            ];
            let home = std::env::var_os("HOME").map(PathBuf::from);
            let data = std::env::var_os("XDG_DATA_HOME").map(PathBuf::from).filter(|path| path.is_absolute());
            if let Some(data) = data.or_else(|| home.as_ref().map(|home| home.join(".local/share"))) {
                roots.push(data.join("fonts"));
            }
            if let Some(home) = home {
                roots.push(home.join(".fonts"));
            }
            // Packages install families in subdirectories named for the distro's package or font family.
            for root in roots {
                if let Ok(entries) = std::fs::read_dir(&root) {
                    let mut children: Vec<_> = entries
                        .filter_map(Result::ok)
                        .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_dir()))
                        .map(|entry| entry.path())
                        .collect();
                    children.sort_unstable();
                    dirs.push(root);
                    dirs.extend(children);
                }
            }
            let faces = [
                ("DejaVu Sans", Interface, "DejaVuSans.ttf", "DejaVuSans-Bold.ttf"),
                ("Liberation Sans", Interface, "LiberationSans-Regular.ttf", "LiberationSans-Bold.ttf"),
                ("Noto Sans", Interface, "NotoSans-Regular.ttf", "NotoSans-Bold.ttf"),
                ("Ubuntu", Interface, "Ubuntu-R.ttf", "Ubuntu-B.ttf"),
                ("Ubuntu", Interface, "Ubuntu-Regular.ttf", "Ubuntu-Bold.ttf"),
                ("Cantarell", Interface, "Cantarell-Regular.otf", "Cantarell-Bold.otf"),
                ("Cantarell", Interface, "Cantarell-VF.otf", "Cantarell-VF.otf"),
                ("Open Sans", Interface, "OpenSans-Regular.ttf", "OpenSans-Bold.ttf"),
                ("Lato", Interface, "Lato-Regular.ttf", "Lato-Bold.ttf"),
                ("Roboto", Interface, "Roboto-Regular.ttf", "Roboto-Bold.ttf"),
                ("Source Sans 3", Interface, "SourceSans3-Regular.otf", "SourceSans3-Bold.otf"),
                ("Source Sans 3", Interface, "SourceSans3-Regular.ttf", "SourceSans3-Bold.ttf"),
                ("DejaVu Sans Mono", Monospace, "DejaVuSansMono.ttf", "DejaVuSansMono-Bold.ttf"),
                ("Liberation Mono", Monospace, "LiberationMono-Regular.ttf", "LiberationMono-Bold.ttf"),
                ("Noto Sans Mono", Monospace, "NotoSansMono-Regular.ttf", "NotoSansMono-Bold.ttf"),
                ("Noto Mono", Monospace, "NotoMono-Regular.ttf", "NotoMono-Regular.ttf"),
                ("Ubuntu Mono", Monospace, "UbuntuMono-R.ttf", "UbuntuMono-B.ttf"),
                ("Ubuntu Mono", Monospace, "UbuntuMono-Regular.ttf", "UbuntuMono-Bold.ttf"),
                ("Fira Code", Monospace, "FiraCode-Regular.ttf", "FiraCode-Bold.ttf"),
                ("Fira Code", Monospace, "FiraCode-VF.ttf", "FiraCode-VF.ttf"),
                ("Fira Mono", Monospace, "FiraMono-Regular.ttf", "FiraMono-Bold.ttf"),
                ("Hack", Monospace, "Hack-Regular.ttf", "Hack-Bold.ttf"),
                ("Inconsolata", Monospace, "Inconsolata-Regular.ttf", "Inconsolata-Bold.ttf"),
                ("Source Code Pro", Monospace, "SourceCodePro-Regular.otf", "SourceCodePro-Bold.otf"),
                ("Source Code Pro", Monospace, "SourceCodePro-Regular.ttf", "SourceCodePro-Bold.ttf"),
                ("Cascadia Mono", Monospace, "CascadiaMono-Regular.ttf", "CascadiaMono-Bold.ttf"),
                ("Cascadia Mono", Monospace, "CascadiaMono.ttf", "CascadiaMono.ttf"),
                ("IBM Plex Mono", Monospace, "IBMPlexMono-Regular.ttf", "IBMPlexMono-Bold.ttf"),
            ];
            (dirs, faces)
        };
        #[cfg(not(any(windows, target_os = "macos", target_os = "linux")))]
        let (dirs, faces): (Vec<PathBuf>, [(&str, FontKind, &str, &str); 0]) = (Vec::new(), []);
        let mut fonts: Vec<SystemFont> = Vec::new();
        for (name, kind, regular, bold) in faces {
            if fonts.iter().any(|font| font.name == name && font.kind == kind) {
                continue;
            }
            if let Some((regular, dir)) = dirs.iter().find_map(|dir| {
                let path = dir.join(regular);
                let installed = path.metadata().is_ok_and(|meta| meta.is_file() && (1..=MAX_FONT_BYTES).contains(&meta.len()));
                installed.then_some((path, dir))
            }) {
                fonts.push(SystemFont {
                    name,
                    kind,
                    regular,
                    bold: dir.join(bold),
                });
            }
        }
        fonts
    })
}

pub fn font_names(kind: FontKind) -> impl Iterator<Item = &'static str> + Clone {
    std::iter::once(kind.bundled()).chain(system_fonts().iter().filter(move |font| font.kind == kind).map(|font| font.name))
}

pub fn set_font_preferences(ctx: &egui::Context, prefs: &FontSettings) {
    ctx.set_fonts(font_definitions(prefs));
    ctx.request_repaint();
}

#[cfg(test)]
pub fn load_fonts(ctx: &egui::Context) {
    set_font_preferences(ctx, &FontSettings::default());
}

fn font_definitions(prefs: &FontSettings) -> FontDefinitions {
    static DEFAULT_FONTS: OnceLock<FontDefinitions> = OnceLock::new();
    let mut fonts = DEFAULT_FONTS.get_or_init(bundled_fonts).clone();
    for (kind, name, families, keys) in [
        (FontKind::Interface, &prefs.interface, [FontFamily::Proportional, bold()], ["interface-user", "interface-user-bold"]),
        (FontKind::Monospace, &prefs.monospace, [FontFamily::Monospace, mono_bold()], ["monospace-user", "monospace-user-bold"]),
    ] {
        if name == kind.bundled() {
            continue;
        }
        let Some(font) = system_fonts().iter().find(|font| font.kind == kind && font.name == name) else {
            continue;
        };
        let Some(regular) = read_font(&font.regular) else { continue };
        let strong = if font.bold == font.regular {
            regular.clone()
        } else {
            read_font(&font.bold).unwrap_or_else(|| regular.clone())
        };
        for ((family, key), data) in families.into_iter().zip(keys).zip([regular, strong]) {
            fonts.font_data.insert(key.into(), data);
            fonts.families.entry(family).or_default().insert(0, key.into());
        }
    }
    fonts
}

fn read_font(path: &Path) -> Option<Arc<FontData>> {
    let file = std::fs::File::open(path).ok()?;
    let mut bytes = Vec::new();
    file.take(MAX_FONT_BYTES + 1).read_to_end(&mut bytes).ok()?;
    if bytes.len() as u64 > MAX_FONT_BYTES || ab_glyph::FontRef::try_from_slice(&bytes).is_err() {
        return None;
    }
    Some(Arc::new(FontData::from_owned(bytes)))
}

fn bundled_fonts() -> FontDefinitions {
    let mut fonts = FontDefinitions::default();
    let mut add = |name: &str, bytes: &'static [u8]| {
        fonts.font_data.insert(name.into(), Arc::new(FontData::from_static(bytes)));
    };
    add("inter", include_bytes!("../assets/Inter-Regular.ttf"));
    add("inter-semibold", include_bytes!("../assets/Inter-SemiBold.ttf"));
    add("jbmono", include_bytes!("../assets/JetBrainsMono-Regular.ttf"));
    add("jbmono-bold", include_bytes!("../assets/JetBrainsMono-Bold.ttf"));
    // egui 子菜单的箭头 ⏵：从 JetBrains Mono 里取 ▸ 做成的 1 KB 小字体
    add("symbols", include_bytes!("../assets/qccom-symbols.ttf"));

    // 回退顺序：界面字体 → 等宽字体（符号多）→ 系统中文字体
    let fam = |names: &[&str]| names.iter().map(|n| n.to_string()).collect::<Vec<_>>();
    fonts.families.insert(FontFamily::Proportional, fam(&["inter", "jbmono", "symbols"]));
    fonts.families.insert(bold(), fam(&["inter-semibold", "jbmono-bold", "symbols"]));
    fonts.families.insert(FontFamily::Monospace, fam(&["jbmono", "inter", "symbols"]));
    fonts.families.insert(mono_bold(), fam(&["jbmono-bold", "jbmono", "symbols"]));

    // 中文：用系统字体做后备（不内置，保持体积小）。
    // 用内存映射而不是整个读进内存：只有真正用到的字形所在的页才会占内存，
    // 微软雅黑这类 20 MB 的字体实际只占几 MB。
    let candidates: &[&str] = &[
        "C:\\Windows\\Fonts\\msyh.ttc",
        "C:\\Windows\\Fonts\\msyh.ttf",
        "C:\\Windows\\Fonts\\simhei.ttf",
        "C:\\Windows\\Fonts\\simsun.ttc",
        "/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc",
        "/usr/share/fonts/noto-cjk/NotoSansCJK-Regular.ttc",
        "/usr/share/fonts/google-noto-cjk/NotoSansCJK-Regular.ttc",
        "/usr/share/fonts/opentype/noto/NotoSansCJKsc-Regular.otf",
        "/usr/share/fonts/truetype/wqy/wqy-microhei.ttc",
        "/usr/share/fonts/wqy-microhei/wqy-microhei.ttc",
        "/usr/share/fonts/truetype/wqy/wqy-zenhei.ttc",
        "/usr/share/fonts/wenquanyi/wqy-zenhei/wqy-zenhei.ttc",
        "/usr/share/fonts/truetype/droid/DroidSansFallbackFull.ttf",
        "/System/Library/Fonts/PingFang.ttc",
        "/System/Library/Fonts/STHeiti Light.ttc",
    ];
    // 中文字体里没有的韩文、日文假名再各找一个系统字体兜底（同样是内存映射，没用到就几乎不占内存）
    let korean: &[&str] = &[
        "C:\\Windows\\Fonts\\malgun.ttf",
        "/usr/share/fonts/truetype/nanum/NanumGothic.ttf",
        "/usr/share/fonts/nanum/NanumGothic.ttf",
        "/System/Library/Fonts/AppleSDGothicNeo.ttc",
    ];
    let japanese: &[&str] = &["C:\\Windows\\Fonts\\YuGothM.ttc", "C:\\Windows\\Fonts\\meiryo.ttc", "C:\\Windows\\Fonts\\msgothic.ttc"];
    for (name, list) in [("cjk", candidates), ("kr", korean), ("jp", japanese)] {
        if let Some(bytes) = list.iter().find_map(|p| map_font(p)) {
            fonts.font_data.insert(name.into(), Arc::new(FontData::from_static(bytes)));
            for fam in [FontFamily::Proportional, FontFamily::Monospace, bold(), mono_bold()] {
                fonts.families.entry(fam).or_default().push(name.into());
            }
        }
    }
    fonts
}

/// 把字体文件映射进内存。映射在程序整个运行期间都要用，所以有意不释放。
fn map_font(path: &str) -> Option<&'static [u8]> {
    let file = std::fs::File::open(path).ok()?;
    // 安全性：系统字体文件在运行期间不会被改写
    let map = unsafe { memmap2::Mmap::map(&file) }.ok()?;
    let map: &'static memmap2::Mmap = Box::leak(Box::new(map));
    Some(&map[..])
}

/// 很淡的叠加色：深色主题提亮一点，浅色主题压暗一点（行悬停、当前行等）
pub fn tint(alpha: u8) -> Color32 {
    if is_light() {
        Color32::from_black_alpha((alpha as f32 * 0.7) as u8)
    } else {
        Color32::from_white_alpha(alpha)
    }
}

/// 阴影：浅色主题下要轻得多，否则显脏
pub fn shade(alpha: u8) -> Color32 {
    if is_light() {
        Color32::from_rgba_unmultiplied(0x10, 0x18, 0x28, (alpha as f32 * 0.22) as u8)
    } else {
        Color32::from_black_alpha(alpha)
    }
}

/// 主按钮悬停色
pub fn accent_hover() -> Color32 {
    ACCENT().lerp_to_gamma(if is_light() { Color32::BLACK } else { Color32::WHITE }, 0.15)
}

/// 原子图标是亮色线条，浅色背景上压暗成主题青色才看得清
pub fn logo_tint() -> Color32 {
    if is_light() {
        ACCENT()
    } else {
        Color32::WHITE
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_palette_is_listed_once_with_studio_previews_first() {
        let ids = choices().map(|(mode, _)| mode);
        assert_eq!(&ids[..4], ["system", "obsidian", "aurora", "porcelain"]);
        for (mode, _, _) in THEMES {
            assert_eq!(ids.iter().filter(|&&id| id == mode).count(), 1);
        }
    }

    #[test]
    fn panel_edges_follow_the_active_viewport_scale() {
        for scale in [1., 1.25, 1.5, 2.] {
            let ctx = egui::Context::default();
            let mut input = egui::RawInput::default();
            input.viewports.get_mut(&egui::ViewportId::ROOT).unwrap().native_pixels_per_point = Some(scale);
            let _ = ctx.run(input, |ctx| {
                let p = ctx.debug_painter();
                assert_eq!(p.pixels_per_point(), scale);
                let original = egui::Rect::from_min_size(egui::pos2(2.2, 4.35), egui::vec2(45.4, 11.55));
                let rect = snap_rect(&p, original);
                for v in [rect.left(), rect.right(), rect.top(), rect.bottom(), pixel_width(&p, 1.25)] {
                    assert!((v * scale - (v * scale).round()).abs() < 0.0001);
                }
                assert!(rect.min.distance(original.min) < 1.0);
            });
        }
    }

    #[test]
    fn primary_and_secondary_text_are_legible_on_each_surface() {
        for (_, palette, _) in THEMES {
            for foreground in [palette.text, palette.text2] {
                for surface in [palette.bg0, palette.bg1, palette.bg2, palette.bg3] {
                    assert!(contrast(luminance(foreground), luminance(surface)) >= 4.5);
                }
            }
            assert!(contrast(luminance(palette.on_accent), luminance(palette.accent)) >= 4.5);
        }
    }

    #[test]
    fn missing_font_choices_fall_back_to_bundled_defaults() {
        let defaults: FontSettings = serde_json::from_str("{}").unwrap();
        let base = font_definitions(&defaults);
        let missing = FontSettings {
            interface: "Missing interface face".into(),
            monospace: "Missing monospace face".into(),
        };
        assert_eq!(font_definitions(&missing).families, base.families);
        assert_eq!(base.families[&FontFamily::Proportional][0], "inter");
        assert_eq!(base.families[&FontFamily::Monospace][0], "jbmono");
    }

    #[test]
    fn selected_system_faces_keep_the_bundled_and_cjk_fallbacks() {
        let defaults = FontSettings::default();
        let base = font_definitions(&defaults);
        for font in system_fonts().iter().filter(|font| read_font(&font.regular).is_some()) {
            let mut prefs = defaults.clone();
            let (regular, strong, first) = match font.kind {
                FontKind::Interface => {
                    prefs.interface = font.name.into();
                    (FontFamily::Proportional, bold(), "interface-user")
                }
                FontKind::Monospace => {
                    prefs.monospace = font.name.into();
                    (FontFamily::Monospace, mono_bold(), "monospace-user")
                }
            };
            let selected = font_definitions(&prefs);
            assert_eq!(selected.families[&regular][0], first);
            assert_eq!(selected.families[&regular][1..], base.families[&regular]);
            assert_eq!(selected.families[&strong][1..], base.families[&strong]);
        }
    }
}

#[test]
fn all_theme_previews_have_readable_text_and_actions() {
    for (mode, _, name) in THEMES {
        assert_eq!(THEMES.iter().filter(|v| v.0 == mode).count(), 1);
        assert!(!name.is_empty());
        let pal = sample(mode).unwrap();
        for (fg, bg) in [(pal.text, pal.bg1), (pal.text2, pal.bg2), (pal.text3, pal.bg1), (pal.on_accent, pal.accent), (pal.accent, pal.bg0)] {
            assert!(contrast(luminance(fg), luminance(bg)) >= 4.5, "{mode} {fg:?} {bg:?}");
        }
    }
}
