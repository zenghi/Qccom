//! Interpret only paired, constant assignments. Never evaluate C, or assume
//! that a value read from a patch was actually written to a device.
use super::*;
use crate::toolbox::svd;

#[derive(Debug)]
pub(super) struct Pair {
    name: String,
    before: u64,
    after: u64,
}

fn number(input: &str) -> Option<u64> {
    let text = input.trim();
    let (base, digits) = if let Some(rest) = text.strip_prefix("0x").or_else(|| text.strip_prefix("0X")) {
        (16, rest)
    } else if let Some(rest) = text.strip_prefix("0b").or_else(|| text.strip_prefix("0B")) {
        (2, rest)
    } else {
        (10, text)
    };
    if digits.starts_with('_') || digits.ends_with('_') || digits.contains("__") || !digits.chars().all(|c| c == '_' || c.is_digit(base)) {
        return None;
    }
    u64::from_str_radix(&digits.replace('_', ""), base).ok()
}

fn assignment(line: &str) -> Option<(String, u64)> {
    let code = line.split("//").next()?.split("/*").next()?.trim().trim_end_matches(';').trim();
    let (key, rhs) = if let Some(rest) = code.strip_prefix("#define").filter(|s| s.starts_with(char::is_whitespace)) {
        rest.trim().split_once(char::is_whitespace)?
    } else {
        let (lhs, rhs) = code.split_once('=')?;
        let key = lhs.split_whitespace().next_back()?;
        if key.ends_with(['|', '&', '^', '!', '<', '>']) {
            return None;
        }
        (key, rhs)
    };
    let key = key.replace("->", ".");
    if !key
        .split('.')
        .all(|s| s.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_') && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '_'))
    {
        return None;
    }
    let rhs = rhs.trim();
    let rhs = rhs.strip_prefix('(').and_then(|v| v.strip_suffix(')')).unwrap_or(rhs).trim();
    let val = rhs.trim_end_matches(['u', 'U', 'l', 'L']);
    if !matches!(rhs[val.len()..].to_ascii_lowercase().as_str(), "" | "u" | "l" | "ul" | "lu" | "ll" | "ull" | "llu") {
        return None;
    }
    // Avoid confusing an octal C literal with decimal.
    if val.starts_with('0') && val.as_bytes().get(1).is_some_and(u8::is_ascii_digit) {
        return None;
    }
    Some((key, number(val)?))
}

impl Pair {
    pub(super) fn recognize(a: &str, b: &str) -> Option<Self> {
        let (name, before) = assignment(a)?;
        let (other, after) = assignment(b)?;
        (name == other && before != after).then_some(Self { name, before, after })
    }
}

#[derive(Default)]
pub(super) struct Panel {
    name: String,
    old: String,
    new: String,
}

impl From<&Pair> for Panel {
    fn from(p: &Pair) -> Self {
        Self {
            name: p.name.clone(),
            old: format!("{:#X}", p.before),
            new: format!("{:#X}", p.after),
        }
    }
}

fn summary(a: u64, b: u64) -> String {
    let mut lines = vec![format!("{a:#X} → {b:#X}    XOR {:#X}", a ^ b)];
    for i in (0..64).rev().filter(|i| (a ^ b) & (1u64 << i) != 0) {
        lines.push(format!("BIT {i:02}    {} → {}", (a >> i) & 1, (b >> i) & 1));
    }
    lines.join("\n")
}

impl Panel {
    pub(super) fn ui(&mut self, ui: &mut Ui, device: Option<&svd::Device>) {
        egui::ScrollArea::vertical().id_salt("git-registers").show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 8.;
            let cols = if ui.available_width() < 470. { 1 } else { 2 };
            let mut inputs = [(tr("修改前"), &mut self.old, "0x24"), (tr("修改后"), &mut self.new, "0x2C")];
            for row in inputs.chunks_mut(cols) {
                ui.columns(cols, |ui| {
                    for (col, (label, value, hint)) in row.iter_mut().enumerate() {
                        ui[col].label(RichText::new(*label).small().color(TEXT2()));
                        ui[col].add(
                            egui::TextEdit::singleline(*value)
                                .font(egui::TextStyle::Monospace)
                                .hint_text(*hint)
                                .desired_width(f32::INFINITY)
                                .char_limit(132),
                        );
                    }
                });
            }
            ui.horizontal_wrapped(|ui| {
                if icon_button(ui, Icon::Swap, tr("交换前后值"), false).clicked() {
                    std::mem::swap(&mut self.old, &mut self.new);
                }
                if let Some(device) = device {
                    ui.label(RichText::new(&device.name).color(VIOLET()));
                    ui.add(egui::TextEdit::singleline(&mut self.name).hint_text("GPIOA.MODER").desired_width(195.).char_limit(120));
                } else if !self.name.is_empty() {
                    ui.monospace(&self.name);
                }
            });
            let (Some(a), Some(b)) = (number(&self.old), number(&self.new)) else {
                ui.colored_label(TEXT2(), tr("支持 0x 十六进制、0b 二进制和十进制无符号整数，最多 64 位"));
                return;
            };
            let delta = a ^ b;
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new(format!("XOR  {delta:#X}")).font(FontId::new(15., mono_bold())).color(ACCENT()));
                ui.colored_label(OK(), format!("0 → 1   × {}", (!a & b).count_ones()));
                ui.colored_label(WARN(), format!("1 → 0   × {}", (a & !b).count_ones()));
                if ui.button(tr("复制位差异")).clicked() {
                    ui.ctx().copy_text(summary(a, b));
                }
            });
            let bits = match 64 - (a | b).leading_zeros() {
                0..=8 => 8,
                9..=16 => 16,
                17..=32 => 32,
                _ => 64,
            };
            let group = if ui.available_width() >= 548. { bits.min(16) } else { 8 };
            for row in (0..bits / group).rev() {
                let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 60.), Sense::hover());
                let pitch = r.width() / group as f32;
                for col in 0..group {
                    let i = (row + 1) * group - col - 1;
                    let x = r.left() + (col as f32 + 0.5) * pitch;
                    let old = (a >> i) & 1;
                    let new = (b >> i) & 1;
                    let color = if old == new {
                        TEXT3()
                    } else if new == 1 {
                        OK()
                    } else {
                        WARN()
                    };
                    let cell = Rect::from_center_size(pos2(x, r.center().y), vec2(pitch - 4., 58.));
                    let p = ui.painter();
                    p.rect_filled(cell, R_WIDGET, if old == new { BG2() } else { color.gamma_multiply(0.15) });
                    p.text(pos2(x, r.top() + 11.), Align2::CENTER_CENTER, i.to_string(), FontId::monospace(11.), color);
                    p.text(pos2(x, r.top() + 29.), Align2::CENTER_CENTER, old.to_string(), FontId::monospace(13.), TEXT2());
                    p.text(pos2(x, r.top() + 46.), Align2::CENTER_CENTER, new.to_string(), FontId::new(14., mono_bold()), color);
                }
            }
            if delta != 0 {
                ui.horizontal_wrapped(|ui| {
                    for bit in (0..64).rev().filter(|i| delta & (1u64 << i) != 0) {
                        let mask = 1u64 << bit;
                        let c = if b & mask != 0 { OK() } else { WARN() };
                        let text = format!("BIT {bit}   {} → {}", (a >> bit) & 1, (b >> bit) & 1);
                        if hash_chip(ui, &text, c).on_hover_text(format!("{}   {mask:#X}", tr("点击复制"))).clicked() {
                            ui.ctx().copy_text(format!("{mask:#X}"));
                        }
                    }
                });
            }
            if let Some(device) = device {
                let name = self.name.trim();
                let matched = name.split_once('.').or_else(|| name.split_once('_')).and_then(|(p, r)| device.find(p, r));
                if let Some((p, r)) = matched {
                    ui.label(RichText::new(format!("{}.{}   ·   {} bit", p.name, r.name, r.size)).strong());
                    if r.size > 0 && r.size < 64 && (a | b) >> r.size != 0 {
                        ui.colored_label(WARN(), tr("数值超出寄存器宽度，请核对 SVD 和输入值"));
                        return;
                    }
                    for f in &r.fields {
                        if f.lsb >= 64 || f.width == 0 || f.width > 64 - f.lsb || f.mask() & delta == 0 {
                            continue;
                        }
                        let show = |val| {
                            let x = f.get(val);
                            f.enum_name(x).map(|e| format!("{} ({})", e.name, x)).unwrap_or_else(|| x.to_string())
                        };
                        ui.monospace(format!("[{}:{}]  {}    {} → {}", f.lsb + f.width - 1, f.lsb, f.name, show(a), show(b)))
                            .on_hover_text(&f.desc);
                    }
                } else {
                    ui.weak(tr("输入 SVD 中的外设.寄存器名称以查看字段变化"));
                }
            } else {
                ui.weak(tr("在工具箱加载芯片 SVD 后，可按字段名称解读变化"));
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn same_register_only_and_no_expression_guessing() {
        let p = Pair::recognize("#define MODER (0x24UL) // a", "#define MODER 0x2C").unwrap();
        assert_eq!(summary(p.before, p.after), "0x24 → 0x2C    XOR 0x8\nBIT 03    0 → 1");
        let p = Pair::recognize("GPIOA->MODER = 0b11;", "GPIOA->MODER = 2u;").unwrap();
        assert_eq!(p.name, "GPIOA.MODER");
        assert!(Pair::recognize("A=1;", "B=2;").is_none());
        for value in ["x = (1 << 2);", "x = 034;", "x |= 4;", "x = 3+2;", "x = -1;", "x == 1", "x = 0xZZ"] {
            assert!(assignment(value).is_none(), "{value}");
        }
    }
    #[test]
    fn values_are_unsigned_and_preserve_the_high_bit() {
        assert_eq!(number("0XFFFF_ffff_FFFF_ffff"), Some(u64::MAX));
        assert_eq!(number("18446744073709551616"), None);
        assert_eq!(number("0b1x0"), None);
        assert_eq!(summary(1 << 63, 0), "0x8000000000000000 → 0x0    XOR 0x8000000000000000\nBIT 63    1 → 0");
    }
}
