//! Git studio palettes. Neutral backgrounds stay independent of branch and
//! status hues so they work in editors, logs, terminals and device panels.
use super::*;

pub(super) const OBSIDIAN: Palette = Palette {
    bg0: Color32::from_rgb(16, 19, 23),
    bg1: Color32::from_rgb(23, 27, 33),
    bg2: Color32::from_rgb(32, 38, 46),
    bg3: Color32::from_rgb(42, 49, 59),
    line: Color32::from_rgb(42, 48, 57),
    line_hi: Color32::from_rgb(57, 66, 79),
    text: Color32::from_rgb(237, 242, 250),
    text2: Color32::from_rgb(182, 193, 210),
    text3: Color32::from_rgb(142, 155, 173),
    log_text: Color32::from_rgb(219, 230, 243),
    accent: Color32::from_rgb(92, 228, 196),
    on_accent: Color32::from_rgb(4, 37, 32),
    violet: Color32::from_rgb(190, 166, 255),
    ok: Color32::from_rgb(84, 220, 176),
    warn: Color32::from_rgb(249, 184, 94),
    err: Color32::from_rgb(255, 133, 137),
    debug: Color32::from_rgb(130, 185, 255),
    ..DARK
};

pub(super) const AURORA: Palette = Palette {
    bg0: Color32::from_rgb(14, 17, 32),
    bg1: Color32::from_rgb(20, 24, 42),
    bg2: Color32::from_rgb(29, 34, 57),
    bg3: Color32::from_rgb(41, 46, 71),
    line: Color32::from_rgb(42, 48, 73),
    line_hi: Color32::from_rgb(62, 70, 99),
    text: Color32::from_rgb(241, 243, 255),
    text2: Color32::from_rgb(190, 198, 224),
    text3: Color32::from_rgb(141, 153, 186),
    log_text: Color32::from_rgb(226, 230, 254),
    accent: Color32::from_rgb(178, 166, 255),
    on_accent: Color32::from_rgb(27, 18, 58),
    violet: Color32::from_rgb(215, 170, 255),
    ok: Color32::from_rgb(94, 228, 192),
    warn: Color32::from_rgb(255, 181, 105),
    err: Color32::from_rgb(255, 137, 151),
    debug: Color32::from_rgb(121, 200, 255),
    trace: Color32::from_rgb(151, 170, 204),
    ..DARK
};

pub(super) const PORCELAIN: Palette = Palette {
    bg0: Color32::from_rgb(254, 254, 255),
    bg1: Color32::from_rgb(246, 248, 252),
    bg2: Color32::from_rgb(255, 255, 255),
    bg3: Color32::from_rgb(230, 237, 248),
    line: Color32::from_rgb(219, 227, 240),
    line_hi: Color32::from_rgb(188, 204, 229),
    text: Color32::from_rgb(16, 33, 62),
    text2: Color32::from_rgb(67, 87, 116),
    text3: Color32::from_rgb(87, 105, 134),
    log_text: Color32::from_rgb(25, 45, 83),
    accent: Color32::from_rgb(40, 93, 224),
    violet: Color32::from_rgb(116, 67, 191),
    ok: Color32::from_rgb(0, 115, 92),
    warn: Color32::from_rgb(155, 87, 6),
    err: Color32::from_rgb(188, 41, 70),
    debug: Color32::from_rgb(32, 87, 192),
    ..LIGHT
};
