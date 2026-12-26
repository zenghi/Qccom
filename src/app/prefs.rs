//! 设置中心：集中管理所有设置，可搜索；快捷键也在这里改。

use super::*;
use crate::keymap::{chord_str, def, Chord, Combo, CommandShortcut, ACTIONS};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Cat {
    General,
    Appearance,
    Log,
    Connection,
    Editor,
    Keys,
    About,
}

impl Cat {
    pub const ALL: [Cat; 7] = [Cat::General, Cat::Appearance, Cat::Log, Cat::Connection, Cat::Editor, Cat::Keys, Cat::About];

    pub fn label(self) -> &'static str {
        match self {
            Cat::General => t("常规"),
            Cat::Appearance => t("外观"),
            Cat::Log => t("日志"),
            Cat::Connection => t("连接"),
            Cat::Editor => t("代码编辑器"),
            Cat::Keys => t("快捷键"),
            Cat::About => t("关于"),
        }
    }

    pub fn id(self) -> &'static str {
        match self {
            Cat::General => "general",
            Cat::Appearance => "appearance",
            Cat::Log => "log",
            Cat::Connection => "connection",
            Cat::Editor => "editor",
            Cat::Keys => "keys",
            Cat::About => "about",
        }
    }

    fn icon(self) -> Icon {
        match self {
            Cat::General => Icon::Gear,
            Cat::Appearance => Icon::Palette,
            Cat::Log => Icon::Lines,
            Cat::Connection => Icon::Plug,
            Cat::Editor => Icon::Code,
            Cat::Keys => Icon::Keyboard,
            Cat::About => Icon::Info,
        }
    }
}

/// 正在录制的快捷键：(命令, 替换第几个绑定（None = 新增）, 已按下的组合, 最后一次按键时间)
pub struct Recording {
    pub act: Act,
    pub slot: Option<usize>,
    pub combos: Vec<Combo>,
    pub at: Instant,
}

#[derive(Default)]
struct CommandPrefs {
    draft: Option<Vec<CommandShortcut>>,
    recording: Option<usize>,
    status: Option<(String, bool)>,
}

pub struct Prefs {
    pub cat: Cat,
    pub search: String,
    pub recording: Option<Recording>,
    commands: CommandPrefs,
    key_search: String,
    /// 刚改过、有冲突的命令，行上标红提示
    conflict: Option<(Act, Vec<Act>)>,
    /// 系统右键菜单是否已加入（查一次注册表 / 文件后缓存）
    ctx_menu: Option<bool>,
    offer_menu: bool,
}

impl Prefs {
    pub(super) fn recording_keys(&self) -> bool {
        self.recording.is_some() || self.commands.recording.is_some()
    }
}

impl Default for Prefs {
    fn default() -> Self {
        Prefs {
            cat: Cat::General,
            search: String::new(),
            recording: None,
            commands: CommandPrefs::default(),
            key_search: String::new(),
            conflict: None,
            ctx_menu: None,
            offer_menu: true,
        }
    }
}

/// 一行设置：左边标题和说明，右边控件。搜索时不匹配就不画
fn row(ui: &mut egui::Ui, q: &str, title: &str, desc: &str, add: impl FnOnce(&mut egui::Ui)) {
    settings_row(ui, q, title, desc, false, add);
}

fn settings_row(ui: &mut egui::Ui, q: &str, title: &str, desc: &str, stacked: bool, add: impl FnOnce(&mut egui::Ui)) {
    if !q.is_empty() && find_ci(title, q).is_none() && find_ci(desc, q).is_none() {
        return;
    }
    let w = ui.available_width();
    let stacked = stacked || w < 480.0;
    egui::Frame::new().inner_margin(egui::Margin::symmetric(0, 10)).show(ui, |ui| {
        ui.set_width(w);
        let text = |ui: &mut egui::Ui| {
            ui.label(RichText::new(title).size(13.5).color(TEXT()));
            if !desc.is_empty() {
                ui.add_space(2.0);
                ui.label(RichText::new(desc).size(12.0).color(TEXT3()));
            }
        };
        let control = |ui: &mut egui::Ui| {
            ui.spacing_mut().slider_width = if stacked { (w - 62.0).clamp(32.0, 170.0) } else { 170.0 };
            add(ui);
        };
        if stacked {
            text(ui);
            ui.add_space(4.0);
            ui.horizontal(control);
        } else {
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.set_width((w - 260.0).max(220.0));
                    text(ui);
                });
                ui.with_layout(Layout::right_to_left(Align::Center), control);
            });
        }
    });
    let y = ui.cursor().top();
    ui.painter().hline(ui.max_rect().x_range(), y, st(1.0, LINE()));
}

/// 这一类里有没有设置项匹配搜索（决定搜索时显示不显示分类标题）
fn cat_matches(cat: Cat, q: &str) -> bool {
    if cat == Cat::General && frame_time::matches(q) {
        return true;
    }
    if cat == Cat::Appearance && (search_material(q) || search_theme(q) || search_density(q) || find_ci(t("减少动态效果"), q).is_some() || find_ci(motion_tip(), q).is_some()) {
        return true;
    }
    if cat == Cat::Editor && (search_colors(q) || search_keywords(q)) {
        return true;
    }

    let items: &[&str] = match cat {
        Cat::General => &[
            "界面语言",
            "终端右键快速粘贴",
            "启动时自动检查更新",
            "检查更新",
            "便携模式",
            "系统右键菜单",
            "发送匿名使用统计",
            "社区与反馈",
            "自动发布故障报告",
            "命令面板",
            "需要时自动打开副页面",
            "来回切页时提示放在一起",
            "窄屏时把副页面放下方",
            "常用组合",
            "重置「不再自动」",
        ],
        Cat::Appearance => &[
            "界面主题",
            "深色",
            "浅色",
            "跟随系统",
            "界面缩放",
            "界面字体",
            "等宽字体",
            "日志字号",
            "字体预览",
            "背景图片",
            "不透明度",
            "显示方式",
        ],
        Cat::Log => &[
            "时间戳",
            "行号",
            "发送回显",
            "ANSI 颜色",
            "级别着色",
            "自定义日志标签",
            "高亮预设",
            "复制时带时间戳",
            "保留行数",
            "空闲分帧",
            "时间差",
            "连接串口时自动录制",
            "录制目录",
            "录制分卷大小",
            "录制分卷时长",
            "多行发送间隔",
        ],
        Cat::Connection => &["拔出后自动重连", "自动选中新设备", "DTR", "RTS", "共享到网络"],
        Cat::Editor => &[
            "代码字号",
            "缩略图",
            "使用 clangd",
            "clangd 路径",
            "代码片段",
            "Vim 键位",
            "自动保存",
            "行内 Blame",
            "灰显不生效的分支",
            "额外定义的宏",
            "当前块底色",
            "代码生成",
            "作者",
            "版权声明",
            "打印函数",
            "新建文件自动加文件头",
            "代码生成动作",
        ],
        Cat::Keys => &["快捷键", "快捷键方案"],
        Cat::About => &["关于", "版本", "许可证"],
    };
    q.is_empty() || find_ci(cat.label(), q).is_some() || items.iter().any(|s| find_ci(t(s), q).is_some())
}

fn search_colors(q: &str) -> bool {
    use crate::highlight::{pal::Role, samples};
    !q.is_empty()
        && (find_ci(t("代码配色"), q).is_some()
            || find_ci(t("单独设置某种语言的颜色，未改动的项目沿用全局配色。"), q).is_some()
            || samples::LANGUAGES.iter().any(|l| find_ci(l.name(), q).is_some())
            || Role::ALL.iter().any(|r| find_ci(r.label(), q).is_some()))
}

fn search_keywords(q: &str) -> bool {
    use crate::highlight::keywords::{MARKERS, PRESETS};
    !q.is_empty()
        && (find_ci(t("SDK 关键字"), q).is_some()
            || find_ci(t("仅匹配代码中的标识符，区分大小写。末尾 * 表示前缀，完整名称优先。"), q).is_some()
            || find_ci(t("注释标记"), q).is_some()
            || PRESETS.iter().chain(MARKERS).any(|s| find_ci(s, q).is_some()))
}

use crate::highlight::{pal::Role, Tok};

fn syntax_hex(value: &str) -> Option<[u8; 3]> {
    let value = value.strip_prefix('#').unwrap_or(value);
    if value.len() != 6 || !value.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let [_, r, g, b] = u32::from_str_radix(value, 16).ok()?.to_be_bytes();
    Some([r, g, b])
}

fn syntax_shortcuts(tokens: &[(usize, usize, Tok)]) -> Vec<Role> {
    let present = |r: &Role| tokens.iter().any(|&(_, _, t)| crate::highlight::role(t) == *r);
    let mut items: Vec<_> = [Role::VARIABLE, Role::PARAM, Role::DEFINITION, Role::FUNC, Role::METHOD, Role::FIELD]
        .into_iter()
        .filter(present)
        .collect();
    if items.is_empty() {
        items.extend([Role::VAR, Role::HEAD, Role::KW, Role::TY, Role::STR, Role::NUM, Role::COMMENT].into_iter().filter(present).take(5));
    }
    items
}

// A token can span several layout sections when SDK keyword colors are enabled.
fn syntax_role(tokens: &[(usize, usize, Tok)], byte: usize) -> Option<Role> {
    let i = tokens.partition_point(|&(_, end, _)| end <= byte);
    tokens.get(i).filter(|&&(start, _, _)| start <= byte).map(|&(_, _, t)| crate::highlight::role(t))
}

// Use the glyph under the pointer, not the nearest insertion cursor. The
// latter selects punctuation for the right half of the preceding character.
fn preview_hit(galley: &egui::Galley, pos: egui::Vec2, tokens: &[(usize, usize, Tok)]) -> Option<Role> {
    let row = galley.rows.iter().find(|r| r.min_y() <= pos.y && pos.y < r.max_y())?;
    let glyph = row.glyphs.iter().find(|g| g.pos.x <= pos.x && pos.x < g.max_x() && !g.chr.is_whitespace())?;
    let section = galley.job.sections.get(glyph.section_index as usize)?;
    syntax_role(tokens, section.byte_range.start)
}

fn mark_preview(job: &mut LayoutJob, tokens: &[(usize, usize, Tok)], selected: Role, background: Color32) {
    let cue = if contrast(luminance(background), luminance(ACCENT())) >= 3. {
        ACCENT()
    } else if luminance(background) > 0.18 {
        Color32::BLACK
    } else {
        Color32::WHITE
    };
    for section in &mut job.sections {
        if syntax_role(tokens, section.byte_range.start) == Some(selected) && !job.text[section.byte_range.clone()].trim().is_empty() {
            section.format.background = background.lerp_to_gamma(cue, 0.10);
            section.format.underline = st(1.25, cue);
        }
    }
}

/// One shared color scheme plus per-language token overrides. The editor
/// background, indentation guides and bracket guides remain global.
fn syntax_colors(ui: &mut egui::Ui, colors: &mut crate::highlight::pal::CodeColors, font_size: f32) -> bool {
    use crate::highlight::{self, pal::Syntax, samples, Lang};
    let light = is_light();
    let id = ui.make_persistent_id("code-color-language");
    let mut lang = ui.data_mut(|d| d.get_temp::<Option<Lang>>(id)).flatten();
    let mut changed = false;
    ui.horizontal_wrapped(|ui| {
        ui.label(if light { t("浅色") } else { t("深色") });
        egui::ComboBox::from_id_salt(id)
            .width(174.)
            .height(340.)
            .selected_text(lang.map_or_else(|| t("所有语言"), Lang::name))
            .show_ui(ui, |ui| {
                ui.selectable_value(&mut lang, None, t("所有语言"));
                ui.separator();
                for &option in samples::LANGUAGES {
                    let custom = colors.overrides(Some(option), light).is_some_and(|v| !v.is_empty());
                    let label = if custom { format!("{}  •", option.name()) } else { option.name().to_owned() };
                    ui.selectable_value(&mut lang, Some(option), label);
                }
            });
        ui.data_mut(|d| d.insert_temp(id, lang));
        let any = colors.overrides(lang, light).is_some_and(|v| !v.is_empty());
        if ui.add_enabled(any, egui::Button::new(if lang.is_some() { t("重置本语言") } else { t("恢复默认") })).clicked() {
            colors.update(lang, light, |map| map.clear());
            changed = true;
        }
    });
    let sample = lang.unwrap_or(Lang::C);
    let text = samples::example(sample);
    let tokens = highlight::tokenize(text, sample);
    let shortcuts = syntax_shortcuts(&tokens);
    let roles = id.with((lang, light));
    let mut role = ui.data_mut(|d| d.get_temp::<Role>(roles)).unwrap_or_else(|| shortcuts.first().copied().unwrap_or(Role::KW));
    if !shortcuts.is_empty() {
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(5., 4.);
            for &option in &shortcuts {
                let [r, g, b] = colors
                    .overrides(lang, light)
                    .and_then(|map| map.get(&option))
                    .copied()
                    .unwrap_or_else(|| colors.inherited(lang, light, option));
                let mut label = LayoutJob::default();
                label.append("● ", 0., TextFormat::simple(FontId::proportional(12.), Color32::from_rgb(r, g, b)));
                label.append(option.label(), 0., TextFormat::simple(FontId::proportional(12.), if option == role { TEXT() } else { TEXT2() }));
                if ui.add(egui::Button::new(label).selected(role == option)).clicked() {
                    role = option;
                }
            }
        });
    }
    ui.horizontal_wrapped(|ui| {
        egui::ComboBox::from_id_salt(roles).width(145.).height(330.).selected_text(role.label()).show_ui(ui, |ui| {
            for &option in Role::ALL {
                if lang.is_some() && !option.syntax() {
                    continue;
                }
                let modified = colors.overrides(lang, light).is_some_and(|v| v.contains_key(&option));
                let label = if modified { format!("{}  •", option.label()) } else { option.label().to_string() };
                ui.selectable_value(&mut role, option, label);
            }
        });
        let inherited = colors.inherited(lang, light, role);
        let current = colors.overrides(lang, light).and_then(|v| v.get(&role)).copied();
        let mut rgb = current.unwrap_or(inherited);
        let picked = ui.color_edit_button_srgb(&mut rgb).changed();
        let field = roles.with(role as usize);
        let mut hex = if !picked && !changed && ui.memory(|m| m.has_focus(field)) {
            ui.data_mut(|d| d.get_temp::<String>(field))
        } else {
            None
        }
        .unwrap_or_else(|| format!("#{:02X}{:02X}{:02X}", rgb[0], rgb[1], rgb[2]));
        let response = ui.add(egui::TextEdit::singleline(&mut hex).id(field).desired_width(80.).font(egui::TextStyle::Monospace).char_limit(7));
        let valid = syntax_hex(&hex);
        let edited = response.changed() && valid.is_some();
        if response.has_focus() && valid.is_none() {
            ui.painter().rect_stroke(response.rect, 4., st(1., WARN()), egui::StrokeKind::Inside);
            response.on_hover_text(t("请输入六位十六进制颜色，例如 #5BC0EB"));
        }
        if let Some(value) = valid.filter(|_| edited) {
            rgb = value;
        }
        ui.data_mut(|d| d.insert_temp(field, hex));
        let reset = ui.add_enabled(current.is_some(), egui::Button::new(t("重置此项"))).clicked();
        if picked || edited || reset {
            colors.update(lang, light, |map| {
                if reset || rgb == inherited {
                    map.remove(&role);
                } else {
                    map.insert(role, rgb);
                }
            });
            changed = true;
        }
        let custom = colors.overrides(lang, light).is_some_and(|map| map.contains_key(&role));
        if lang.is_some() {
            ui.label(RichText::new(if custom { t("自定义颜色") } else { t("沿用全局配色") }).size(11.5).color(TEXT3()));
        }
    });
    if changed {
        colors.apply();
    }
    let syntax = Syntax::current(lang);
    let background = highlight::pal::CANVAS();
    let ratio = contrast(luminance(background), luminance(syntax.get(role)));
    ui.horizontal_wrapped(|ui| {
        ui.label(RichText::new(t("点击预览中的代码选择配色项")).size(11.5).color(TEXT3()));
        if role.syntax() && ratio < 4.5 {
            ui.label(RichText::new(format!("{}  {:.1}∶1", t("对比度偏低"), ratio)).size(11.5).color(WARN()));
        }
    });
    egui::Frame::new().fill(background).corner_radius(6.).inner_margin(9).show(ui, |ui| {
        ui.set_min_width(ui.available_width());
        let mut preview = highlight::layout_tokens(text, sample, egui::FontId::monospace(font_size), syntax, &tokens);
        mark_preview(&mut preview, &tokens, role, background);
        let (pos, galley, response) = egui::Label::new(preview).wrap().selectable(false).sense(egui::Sense::click()).layout_in_ui(ui);
        if let Some(option) = response.hover_pos().and_then(|p| preview_hit(&galley, p - pos, &tokens)) {
            if response.clicked() {
                role = option;
                ui.ctx().request_repaint();
            }
            let c = syntax.get(option);
            let hint = format!("{}  ·  #{:02X}{:02X}{:02X}", option.label(), c.r(), c.g(), c.b());
            response.on_hover_text(hint).on_hover_cursor(egui::CursorIcon::PointingHand);
        }
        ui.painter().galley(pos, galley, syntax.get(Role::TEXT));
    });
    ui.data_mut(|d| d.insert_temp(roles, role));
    changed
}

#[cfg(test)]
mod syntax_color_tests {
    use super::*;
    use crate::highlight::{self, pal::Syntax, samples, Lang};

    #[test]
    fn hex_color_input_rejects_partial_and_malformed_values() {
        for value in ["#5BC0EB", "5bc0eb"] {
            assert_eq!(syntax_hex(value), Some([0x5b, 0xc0, 0xeb]));
        }
        for invalid in ["", "#abc", "#00000g", "1122334", "##12345", "+00000", "一二"] {
            assert!(syntax_hex(invalid).is_none());
        }
    }

    #[test]
    fn shortcuts_are_always_backed_by_real_sample_tokens() {
        for &lang in samples::LANGUAGES {
            let tokens = highlight::tokenize(samples::example(lang), lang);
            let roles = syntax_shortcuts(&tokens);
            assert!(roles.len() <= 6);
            for r in &roles {
                assert!(tokens.iter().any(|&(_, _, tok)| highlight::role(tok) == *r));
            }
            if lang == Lang::C {
                assert_eq!(roles.len(), 6);
            }
            if lang == Lang::Json {
                assert!(roles.contains(&Role::VAR));
            }
        }
    }

    #[test]
    fn wrapped_preview_selects_the_whole_glyph_and_marks_every_matching_role() {
        let ctx = egui::Context::default();
        crate::theme::load_fonts(&ctx);
        let text = samples::example(Lang::C);
        let tokens = highlight::tokenize(text, Lang::C);
        let _ = ctx.run(Default::default(), |ctx| {
            let mut job = highlight::layout_tokens(text, Lang::C, FontId::monospace(13.), Syntax::current(None), &tokens);
            job.wrap.max_width = 120.;
            mark_preview(&mut job, &tokens, Role::VARIABLE, Color32::BLACK);
            let galley = ctx.fonts(|f| f.layout_job(job));
            assert!(galley.rows.len() > text.lines().count());
            let mut uses = 0;
            for row in &galley.rows {
                for glyph in &row.glyphs {
                    let section = &galley.job.sections[glyph.section_index as usize];
                    let word = &text[section.byte_range.clone()];
                    let pos = vec2(glyph.pos.x + glyph.advance_width * 0.8, row.rect.center().y);
                    if glyph.chr.is_whitespace() {
                        assert!(preview_hit(&galley, pos, &tokens).is_none());
                    } else if word == "value" && glyph.chr == 'e' {
                        assert!(preview_hit(&galley, pos, &tokens) == Some(Role::VARIABLE));
                        assert!(section.format.underline.width > 0.);
                        uses += 1;
                    } else if word == "printf" {
                        assert_eq!(section.format.underline.width, 0.);
                    }
                }
            }
            assert!(uses >= 2);
        });
    }
}

fn keyword_colors(ui: &mut egui::Ui, keywords: &mut crate::highlight::keywords::Keywords) -> bool {
    use crate::highlight::keywords::{defaults, Error, MARKERS, PRESETS};
    let mode = is_light() as usize;
    let mut changed = false;
    ui.horizontal_wrapped(|ui| {
        for (title, options, comment) in [(t("预设"), PRESETS, false), (t("注释标记"), MARKERS, true)] {
            ui.label(RichText::new(title).size(12.).color(TEXT2()));
            for &pattern in options {
                let allowed = keywords.check(pattern, comment);
                let button = egui::Button::new(pattern).selected(allowed == Err(Error::Duplicate));
                if ui.add_enabled(allowed.is_ok(), button).clicked() {
                    changed |= keywords.add(pattern, comment).is_ok();
                }
            }
        }
    });
    let id = ui.make_persistent_id("sdk-keyword");
    let mut draft = ui.data_mut(|d| d.get_temp::<String>(id)).unwrap_or_default();
    ui.horizontal_wrapped(|ui| {
        let edit = ui.add(
            egui::TextEdit::singleline(&mut draft)
                .id(id)
                .desired_width((ui.available_width() - 90.).clamp(60., 192.))
                .char_limit(64)
                .hint_text("UART_Init / BSP_*"),
        );
        let valid = keywords.check(draft.trim(), false);
        let add = ui.add_enabled(valid.is_ok(), egui::Button::new(t("添加规则"))).clicked();
        if (add || edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter))) && keywords.add(draft.trim(), false).is_ok() {
            changed = true;
            draft.clear();
            edit.request_focus();
        }
        if let Err(error) = valid {
            let message = match error {
                Error::Full => Some(t("最多 64 条规则")),
                Error::Duplicate => Some(t("规则已存在")),
                Error::Invalid if !draft.is_empty() => Some(t("请输入完整标识符或带 * 的前缀")),
                _ => None,
            };
            if let Some(message) = message {
                ui.label(RichText::new(message).size(11.5).color(WARN()));
            }
        }
    });
    ui.data_mut(|d| d.insert_temp(id, draft));
    if keywords.is_empty() {
        return changed;
    }
    ui.horizontal_wrapped(|ui| {
        changed |= ui.checkbox(&mut keywords.enabled, t("启用")).changed();
        ui.label(RichText::new(if mode == 1 { t("浅色") } else { t("深色") }).size(12.).color(TEXT2()));
        ui.menu_button(t("重置"), |ui| {
            ui.label(t("清空全部规则？"));
            ui.horizontal(|ui| {
                if ui.button(t("清空")).clicked() {
                    *keywords = Default::default();
                    changed = true;
                    ui.close_menu();
                }
                if ui.button(t("取消")).clicked() {
                    ui.close_menu();
                }
            });
        });
    });
    let mut remove = None;
    egui::ScrollArea::vertical().id_salt(id.with("rules")).max_height(176.).auto_shrink([false, true]).show(ui, |ui| {
        for (i, rule) in keywords.rules.iter_mut().enumerate() {
            ui.push_id((&rule.pattern, rule.comment), |ui| {
                ui.horizontal(|ui| {
                    let default = defaults(&rule.pattern, rule.comment)[mode];
                    let rgb = &mut rule.colors[mode];
                    changed |= ui.color_edit_button_srgb(rgb).changed();
                    let color = Color32::from_rgb(rgb[0], rgb[1], rgb[2]);
                    let label = if rule.comment { format!("// {}", rule.pattern) } else { rule.pattern.clone() };
                    let width = (ui.available_width() - 122.).clamp(42., 220.);
                    ui.add_sized(
                        vec2(width, 22.),
                        egui::Label::new(RichText::new(&label).monospace().color(color).background_color(crate::highlight::pal::CANVAS())).truncate(),
                    )
                    .on_hover_text(format!("{label}  ·  #{:02X}{:02X}{:02X}", rgb[0], rgb[1], rgb[2]));
                    if ui.add_enabled(*rgb != default, egui::Button::new(t("重置此项")).small()).clicked() {
                        *rgb = default;
                        changed = true;
                    }
                    if icon_button(ui, Icon::Close, t("删除这条规则"), false).clicked() {
                        remove = Some(i);
                    }
                });
            });
        }
    });
    if let Some(index) = remove {
        keywords.rules.remove(index);
        if keywords.rules.is_empty() {
            keywords.enabled = false;
        }
        changed = true;
    }
    changed
}

fn font_picker(ui: &mut egui::Ui, id: &str, value: &mut String, kind: FontKind) -> bool {
    let names = font_names(kind);
    let selected = names.clone().find(|name| *name == value.as_str()).unwrap_or(kind.bundled());
    egui::ComboBox::from_id_salt(id)
        .selected_text(selected)
        .width(ui.available_width().min(160.0))
        .show_ui(ui, |ui| {
            for name in names {
                if ui.selectable_label(name == selected, name).clicked() && value.as_str() != name {
                    *value = name.into();
                    return true;
                }
            }
            false
        })
        .inner
        .unwrap_or(false)
}

fn font_preview(ui: &mut egui::Ui, log_size: f32) {
    ui.add_space(10.0);
    egui::Frame::new()
        .fill(BG2())
        .stroke(st(1.0, LINE()))
        .corner_radius(R_WIDGET)
        .inner_margin(egui::Margin::symmetric(12, 9))
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.label(RichText::new(t("字体预览")).size(11.0).color(TEXT3()));
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new(t("设备")).font(FontId::new(15.0, bold())).color(TEXT()));
                ui.label(RichText::new(format!("{} · {} · {}  Aa Bb 123", t("串口"), t("连接"), t("日志"))).color(TEXT2()));
            });
            let mono = FontId::monospace(log_size);
            ui.label(RichText::new("12:34:56.789  RX  01 03 00 FF").font(mono.clone()).color(TEXT()));
            ui.label(RichText::new("Aa 0O 1lI {} [] -> !=").font(mono).color(TEXT2()));
        });
    ui.add_space(10.0);
}

impl App {
    pub(super) fn set_shell_menu(&mut self, v: bool) {
        let r = if v { crate::shellint::install() } else { crate::shellint::uninstall() };
        match r {
            Ok(()) => {
                self.prefs.ctx_menu = Some(crate::shellint::installed());
                self.s.shell_menu_noticed = true;
                let msg = if v {
                    t("已加入系统右键菜单；程序换了位置后重新开一次")
                } else {
                    t("已从系统右键菜单移除")
                };
                self.toast(msg, OK());
            }
            Err(e) => self.toast(e, ERR()),
        }
    }

    pub(super) fn shell_menu_notice(&mut self, ctx: &egui::Context) {
        if self.s.shell_menu_noticed {
            return;
        }
        if *self.prefs.ctx_menu.get_or_insert_with(crate::shellint::installed) {
            self.s.shell_menu_noticed = true;
            return;
        }
        egui::TopBottomPanel::bottom("shell-menu-offer").show(ctx, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.checkbox(&mut self.prefs.offer_menu, t("将「用 QCCOM 打开 / 比较」加入系统右键菜单"));
                if ui.button(t("确认")).clicked() {
                    if self.prefs.offer_menu {
                        self.set_shell_menu(true);
                    } else {
                        self.s.shell_menu_noticed = true;
                    }
                }
                if ui.button(t("跳过")).clicked() {
                    self.s.shell_menu_noticed = true;
                }
            });
        });
    }

    pub(super) fn settings_page(&mut self, ctx: &egui::Context) {
        if ctx.input(|i| i.key_pressed(Key::Escape)) && !self.prefs.recording_keys() && !ctx.wants_keyboard_input() {
            self.set_page(self.prev_page);
            return;
        }
        egui::SidePanel::left("prefs-nav")
            .frame(egui::Frame::new().fill(BG1()).inner_margin(egui::Margin {
                left: 12,
                right: 12,
                top: 16,
                bottom: 12,
            }))
            .exact_width((ctx.available_rect().width() * 0.23).clamp(132.0, 220.0))
            .resizable(false)
            .show(ctx, |ui| {
                ui.label(RichText::new(t("设置")).font(FontId::new(18.0, bold())).color(TEXT()));
                ui.add_space(12.0);
                let r = ui.add(
                    egui::TextEdit::singleline(&mut self.prefs.search)
                        .hint_text(t("搜索设置"))
                        .desired_width(f32::INFINITY)
                        .margin(vec2(8.0, 6.0)),
                );
                if ctx.input(|i| i.modifiers.command && i.key_pressed(Key::F)) {
                    r.request_focus();
                }
                ui.add_space(10.0);
                for c in Cat::ALL {
                    let on = self.prefs.cat == c && self.prefs.search.is_empty();
                    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 32.0), Sense::click());
                    let p = ui.painter();
                    if on {
                        if glass_enabled() {
                            glass_surface(p, rect, 7., BG2(), true);
                        } else {
                            p.rect_filled(rect, CornerRadius::same(6), BG3());
                        }
                        p.rect_filled(Rect::from_min_size(rect.min + vec2(0.0, 8.0), vec2(2.5, 16.0)), 1.0, ACCENT());
                    } else if resp.hovered() {
                        p.rect_filled(rect, CornerRadius::same(6), tint(5));
                    }
                    let col = if on { TEXT() } else { TEXT2() };
                    draw_icon(
                        p,
                        Rect::from_center_size(pos2(rect.left() + 18.0, rect.center().y), vec2(15.0, 15.0)),
                        c.icon(),
                        if on { ACCENT() } else { TEXT3() },
                    );
                    p.text(pos2(rect.left() + 36.0, rect.center().y), Align2::LEFT_CENTER, c.label(), FontId::proportional(13.5), col);
                    if resp.clicked() {
                        self.prefs.cat = c;
                        self.prefs.search.clear();
                    }
                }
            });
        egui::CentralPanel::default().frame(egui::Frame::new().fill(BG0())).show(ctx, |ui| {
            // 右上角关闭
            let close = Rect::from_center_size(pos2(ui.max_rect().right() - 28.0, ui.max_rect().top() + 26.0), vec2(28.0, 28.0));
            let cr = ui.interact(close, ui.id().with("close-prefs"), Sense::click()).on_hover_text(t("关闭设置（Esc）"));
            if cr.hovered() {
                ui.painter().rect_filled(close, CornerRadius::same(6), BG3());
            }
            draw_icon(ui.painter(), close.shrink(8.0), Icon::Close, TEXT2());
            if cr.clicked() {
                self.set_page(self.prev_page);
                return;
            }
            egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                let inset = if ui.available_width() < 560.0 { 12.0 } else { 40.0 };
                let w = (ui.available_width() - inset * 2.0).clamp(1.0, 760.0);
                ui.horizontal(|ui| {
                    ui.add_space(inset);
                    ui.vertical(|ui| {
                        ui.set_width(w);
                        ui.add_space(24.0);
                        let q = self.prefs.search.trim().to_string();
                        if q.is_empty() {
                            self.prefs_cat(ui, self.prefs.cat, "");
                        } else {
                            let mut any = false;
                            for c in Cat::ALL {
                                if c != Cat::Keys && c != Cat::About && cat_matches(c, &q) {
                                    any = true;
                                    self.prefs_cat(ui, c, &q);
                                    ui.add_space(20.0);
                                }
                            }
                            if !any {
                                ui.label(RichText::new(t("没有匹配的设置")).color(TEXT3()));
                            }
                        }
                        ui.add_space(40.0);
                    });
                });
            });
        });
    }

    fn prefs_cat(&mut self, ui: &mut egui::Ui, cat: Cat, q: &str) {
        ui.label(RichText::new(cat.label()).font(FontId::new(20.0, bold())).color(TEXT()));
        ui.add_space(8.0);
        match cat {
            Cat::General => self.prefs_general(ui, q),
            Cat::Appearance => self.prefs_appearance(ui, q),
            Cat::Log => self.prefs_log(ui, q),
            Cat::Connection => self.prefs_conn(ui, q),
            Cat::Editor => self.prefs_editor(ui, q),
            Cat::Keys => self.prefs_keys(ui),
            Cat::About => self.prefs_about(ui),
        }
    }

    fn prefs_general(&mut self, ui: &mut egui::Ui, q: &str) {
        let det = i18n::LANGS[i18n::detect()].1;
        row(ui, q, t("界面语言"), t("默认跟随系统语言，切换立即生效"), |ui| {
            let cur = if self.s.lang == "auto" {
                format!("{}  ({det})", t("跟随系统"))
            } else {
                i18n::LANGS[i18n::current()].1.to_string()
            };
            egui::ComboBox::from_id_salt("pref-lang").width(200.0).selected_text(cur).show_ui(ui, |ui| {
                if ui.selectable_label(self.s.lang == "auto", format!("{}  ({det})", t("跟随系统"))).clicked() {
                    self.s.lang = "auto".into();
                    i18n::apply("auto");
                }
                for (code, name) in i18n::LANGS {
                    if ui.selectable_label(self.s.lang == *code, *name).clicked() {
                        self.s.lang = code.to_string();
                        i18n::apply(code);
                    }
                }
            });
        });
        self.frame_times.show(ui, q);
        row(ui, q, t("终端右键快速粘贴"), t("在底部命令行终端右键粘贴，Shift + 右键打开菜单。"), |ui| {
            ui.checkbox(&mut self.shells.s.right_click_paste, t("启用"));
        });
        row(ui, q, t("启动时自动检查更新"), t("有新版本时在右下角提示，不会自动安装"), |ui| {
            switch(ui, &mut self.s.auto_update);
        });
        row(ui, q, t("检查更新"), &tf("当前版本 v{}", &[&env!("CARGO_PKG_VERSION")]), |ui| {
            if ui.button(t("立即检查")).clicked() {
                self.check_update(true);
            }
        });
        let preview_portable = crate::preview::portable_location();
        let portable = if let Some(path) = &preview_portable {
            path.is_dir().then(|| path.clone())
        } else {
            crate::portable_dir()
        };
        let desc = match &portable {
            Some(d) => tf("已启用：设置和恢复数据保存在 {}", &[&d.display()]),
            None if preview_portable.is_some() => tf("启用后设置将保存在 {}", &[&preview_portable.as_ref().unwrap().display()]),
            None => t("把设置保存在程序旁边的 qccom-data 文件夹里，整个文件夹拷到 U 盘就能带着走").to_string(),
        };
        row(ui, q, t("便携模式"), &desc, |ui| {
            if portable.is_none() && ui.button(t("启用")).clicked() {
                match enable_portable() {
                    Ok(()) => self.toast(t("已启用便携模式，重启后生效"), OK()),
                    Err(e) => self.toast(e.to_string(), ERR()),
                }
            }
        });
        let on = *self.prefs.ctx_menu.get_or_insert_with(crate::shellint::installed);
        let desc = if cfg!(windows) {
            t("在资源管理器的右键菜单加入「用 QCCOM 打开」「用 QCCOM 比较」；Windows 11 在「显示更多选项」里。不需要管理员权限")
        } else {
            t("加入「用 QCCOM 打开」「用 QCCOM 比较」（文件管理器的打开方式、Nautilus 脚本、Dolphin 右键菜单）")
        };
        row(ui, q, t("系统右键菜单"), desc, |ui| {
            let mut v = on;
            if switch(ui, &mut v).changed() {
                self.set_shell_menu(v);
            }
            if on && cfg!(windows) && ui.button(t("添加或修复")).clicked() {
                self.set_shell_menu(true);
            }
        });
        row(
            ui,
            q,
            t("发送匿名使用统计"),
            t("随机设备 ID、版本、系统、语言、使用时长和各页面的打开次数，帮助作者知道哪些功能最常用。不含日志、文件和串口数据"),
            |ui| {
                if switch(ui, &mut self.s.telemetry).changed() {
                    crate::hub::set_enabled(self.s.telemetry);
                    self.s.telemetry_noticed = true;
                }
                ui.add_space(8.0);
                ui.menu_button(t("收集了什么"), |ui| {
                    ui.set_min_width(300.0);
                    ui.label(RichText::new(crate::hub::what_we_send()).font(FontId::new(12.0, FontFamily::Monospace)).color(TEXT2()));
                });
            },
        );
        let mut desc = format!("{}\n{} {}", t("提需求、给别人的需求投票、求助和分享经验"), t("服务器："), crate::hub::base_url());
        if let Some((at, e)) = crate::hub::last_error() {
            desc.push_str(&format!("\n{} {} · {}", t("最近一次出错："), crate::community::ago(at), e));
        }
        row(ui, q, t("社区与反馈"), &desc, |ui| {
            if ui.button(t("打开")).clicked() {
                self.set_page(Page::Community);
            }
        });
        if self.diagnostics.available() {
            let account = crate::community::diagnostics::Account::current();
            let desc = self.diagnostics.setting_description(account.as_ref());
            row(ui, q, t("自动发布故障报告"), &desc, |ui| {
                let mut enabled = self.diagnostics.automatic();
                ui.add_enabled_ui(account.is_some() || enabled, |ui| {
                    if switch(ui, &mut enabled).changed() && !self.diagnostics.set_automatic(enabled, account) {
                        self.toast(t("无法保存故障报告设置。"), ERR());
                    }
                });
                if self.diagnostics.has_report() && ui.button(t("查看故障报告")).clicked() {
                    self.diagnostics.review();
                }
            });
        }
        let pk = self.km.label(Act::Palette);
        row(ui, q, t("命令面板"), &tf("按 {} 可以搜索并执行任何功能", &[&pk]), |ui| {
            if ui.button(t("打开")).clicked() {
                self.open_palette();
            }
        });
        self.prefs_side(ui, q);
    }

    /// 常规 → 副页面（五项）
    fn prefs_side(&mut self, ui: &mut egui::Ui, q: &str) {
        row(
            ui,
            q,
            t("需要时自动打开副页面"),
            t("比如烧录后把串口放到代码旁边、电路通电后显示仿真串口；你收起过的那种以后只在状态栏提示"),
            |ui| {
                switch(ui, &mut self.s.work.auto);
            },
        );
        row(
            ui,
            q,
            t("来回切页时提示放在一起"),
            t("2 分钟内在两个页面之间来回切 3 次，底部提示「放在一起看」"),
            |ui| {
                switch(ui, &mut self.s.work.switch_hint);
            },
        );
        row(
            ui,
            q,
            t("窄屏时把副页面放下方"),
            t("窗口宽度不到 1400 像素时，自动打开的副页面放在下方而不是右边"),
            |ui| {
                switch(ui, &mut self.s.work.narrow_bottom);
            },
        );
        let combos = self.s.work.combos.clone();
        let desc = if combos.is_empty() {
            t("点过「放在一起看」的组合会列在这里，以后切过去直接并排").to_string()
        } else {
            t("以后在这两个页面之间切换时直接并排；点 × 删除").to_string()
        };
        row(ui, q, t("常用组合"), &desc, |ui| {
            ui.vertical(|ui| {
                let mut del = None;
                for (i, (a, b)) in combos.iter().enumerate() {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(App::combo_label(*a, *b)).color(TEXT()));
                        if ui.add(egui::Button::new(RichText::new("×").color(TEXT3())).frame(false)).on_hover_text(t("删除")).clicked() {
                            del = Some(i);
                        }
                    });
                }
                if let Some(i) = del {
                    self.s.work.combos.remove(i);
                }
                if combos.is_empty() {
                    ui.label(RichText::new(t("还没有")).color(TEXT3()));
                }
            });
        });
        let n = self.s.work.no_auto.len() + self.s.work.muted.len();
        row(
            ui,
            q,
            t("重置「不再自动」"),
            &tf("收起过的自动副页面、点过「不用」的组合：{} 项", &[&n]),
            |ui| {
                if ui.add_enabled(n > 0, egui::Button::new(t("重置"))).clicked() {
                    self.s.work.no_auto.clear();
                    self.s.work.muted.clear();
                    self.s.work.mute_streak = 0;
                    self.toast(t("已重置"), OK());
                }
            },
        );
    }

    pub(super) fn refresh_density(&self, ctx: &egui::Context) {
        set_density(self.s.density, self.s.reduce_motion);
        apply(ctx, self.s.font_size, &self.s.theme);
        self.repaint_log_windows(ctx);
    }

    fn prefs_appearance(&mut self, ui: &mut egui::Ui, q: &str) {
        if search_density(q) {
            if let Some(profile) = density_picker(ui, self.s.density) {
                self.s.density = profile;
                self.refresh_density(ui.ctx());
            }
        }
        row(ui, q, t("减少动态效果"), motion_tip(), |ui| {
            if switch(ui, &mut self.s.reduce_motion).changed() {
                self.refresh_density(ui.ctx());
            }
        });
        if search_theme(q) {
            ui.add_space(9.);
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new(t("界面主题")).size(13.5).color(TEXT()));
                ui.add_space(12.);
                let mut follow = self.s.theme == "system";
                if switch(ui, &mut follow).changed() {
                    let mode = if follow {
                        "system"
                    } else if is_light() {
                        "light"
                    } else {
                        "dark"
                    };
                    self.set_theme(ui.ctx(), mode);
                }
                ui.label(RichText::new(t("跟随系统")).size(12.5).color(TEXT2()));
            });
            ui.add_space(8.0);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(12., 14.);
                let choices = crate::theme::choices();
                let all = q.is_empty() || find_ci(t("界面主题"), q).is_some() || find_ci(t("跟随系统"), q).is_some();
                for &(mode, name) in choices[1..].iter().filter(|(_, name)| all || find_ci(name, q).is_some()) {
                    if theme_card(ui, mode, name, self.s.theme == mode).clicked() {
                        let ctx = ui.ctx().clone();
                        self.set_theme(&ctx, mode);
                    }
                }
            });
            ui.add_space(10.0);
            let y = ui.cursor().top();
            ui.painter().hline(ui.max_rect().x_range(), y, st(1.0, LINE()));
        }
        if search_material(q) {
            if let Some(next) = material_picker(ui, self.s.material) {
                self.s.material = next;
                set_material(next);
                self.repaint_log_windows(ui.ctx());
                ui.ctx().request_repaint();
            }
        }
        row(ui, q, t("界面缩放"), t("高分屏上觉得字小可以放大"), |ui| {
            let mut pct = (self.s.ui_scale * 100.0).round() as i32;
            let r = ui.add(egui::Slider::new(&mut pct, 80..=200).step_by(10.0).suffix("%"));
            if r.drag_stopped() || (r.changed() && !r.dragged()) {
                self.s.ui_scale = pct as f32 / 100.0;
                ui.ctx().set_zoom_factor(self.s.ui_scale);
            }
        });

        let mut rect = ui.available_rect_before_wrap();
        rect.max.x = (ui.clip_rect().right() - 12.0).min(rect.right()).max(rect.left() + 1.0);
        ui.scope_builder(egui::UiBuilder::new().max_rect(rect), |ui| self.prefs_fonts(ui, q));
        self.prefs_background(ui, q);
    }

    fn prefs_fonts(&mut self, ui: &mut egui::Ui, q: &str) {
        let stacked = ui.available_width() < 480.0;
        let mut fonts_changed = false;
        settings_row(ui, q, t("界面字体"), "", stacked, |ui| {
            fonts_changed |= font_picker(ui, "interface-font", &mut self.s.fonts.interface, FontKind::Interface);
        });
        settings_row(ui, q, t("等宽字体"), t("用于日志、终端和代码编辑器"), stacked, |ui| {
            fonts_changed |= font_picker(ui, "monospace-font", &mut self.s.fonts.monospace, FontKind::Monospace);
        });
        if fonts_changed {
            self.refresh_font_preferences(ui.ctx());
        }
        settings_row(ui, q, t("日志字号"), t("日志和终端使用的等宽字体大小"), stacked, |ui| {
            if ui.add(egui::Slider::new(&mut self.s.font_size, 10.0..=22.0).step_by(0.5)).changed() {
                self.refresh_log_font_size(ui.ctx());
            }
        });
        if q.is_empty() || ["字体预览", "界面字体", "等宽字体", "日志字号"].iter().any(|key| find_ci(t(key), q).is_some()) {
            font_preview(ui, self.s.font_size);
        }
    }

    /// 背景图片：编辑器、底部终端、串口终端
    fn prefs_background(&mut self, ui: &mut egui::Ui, q: &str) {
        use crate::bgimg::Fit;
        let mut toast = None;
        let pick = |path: &mut String, toast: &mut Option<(String, Color32)>| {
            if let Some(f) = crate::diagnostics::file_dialog().add_filter(t("图片"), &["png", "jpg", "jpeg", "bmp", "gif"]).pick_file() {
                match crate::bgimg::import(&f) {
                    Ok(p) => *path = p.to_string_lossy().into_owned(),
                    Err(e) => *toast = Some((e, ERR())),
                }
            }
        };
        let img_row = |ui: &mut egui::Ui, path: &mut String, toast: &mut Option<(String, Color32)>| {
            // 这一行是从右往左排的：按钮在最右，文件名在左
            ui.horizontal(|ui| {
                if ui.button(if path.is_empty() { t("选择图片…") } else { t("更换…") }).clicked() {
                    pick(path, toast);
                }
                if !path.is_empty() {
                    if ui.small_button("×").on_hover_text(t("移除")).clicked() {
                        path.clear();
                        return;
                    }
                    let name = std::path::Path::new(path.as_str()).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                    // 导入时加了时间戳前缀，显示时去掉
                    let name = name.split_once('-').map(|(_, n)| n.to_string()).unwrap_or(name);
                    ui.label(RichText::new(truncate(&name, 24)).monospace().size(12.0).color(TEXT2()));
                }
            });
        };
        let bg = &mut self.s.bg;
        row(ui, q, t("背景图片"), t("给代码编辑器和终端加一张背景图，文字照常清晰"), |ui| {
            switch(ui, &mut bg.on);
        });
        if bg.on {
            row(ui, q, t("三处共用一张"), t("关掉后可以给编辑器、底部终端、串口终端分别选图"), |ui| {
                switch(ui, &mut bg.same);
            });
            if bg.same {
                row(ui, q, t("图片"), "", |ui| img_row(ui, &mut bg.editor, &mut toast));
            } else {
                row(ui, q, t("代码编辑器"), "", |ui| img_row(ui, &mut bg.editor, &mut toast));
                row(ui, q, t("底部终端"), "", |ui| img_row(ui, &mut bg.shell, &mut toast));
                row(ui, q, t("串口终端"), "", |ui| img_row(ui, &mut bg.serial, &mut toast));
            }
            row(ui, q, t("不透明度"), t("越低文字越清楚，一般 10%–25%"), |ui| {
                let mut pct = (bg.opacity * 100.0).round() as i32;
                if ui.add(egui::Slider::new(&mut pct, 3..=60).suffix("%")).changed() {
                    bg.opacity = pct as f32 / 100.0;
                }
            });
            row(ui, q, t("显示方式"), "", |ui| {
                egui::ComboBox::from_id_salt("bg_fit")
                    .selected_text(match bg.fit {
                        Fit::Cover => t("铺满"),
                        Fit::Contain => t("居中完整显示"),
                        Fit::Tile => t("平铺"),
                        Fit::Corner => t("右下角"),
                    })
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut bg.fit, Fit::Cover, t("铺满"));
                        ui.selectable_value(&mut bg.fit, Fit::Contain, t("居中完整显示"));
                        ui.selectable_value(&mut bg.fit, Fit::Tile, t("平铺"));
                        ui.selectable_value(&mut bg.fit, Fit::Corner, t("右下角"));
                    });
            });
            row(ui, q, t("左侧渐隐"), t("从左往右渐渐露出图片，代码所在的左侧更干净"), |ui| {
                switch(ui, &mut bg.fade);
            });
        }
        if let Some((m, c)) = toast {
            self.toast(m, c);
        }
    }

    fn choose_record_dir(&mut self) -> bool {
        let mut dialog = crate::diagnostics::file_dialog().set_title(t("录制目录"));
        if !self.s.auto_record_dir.as_os_str().is_empty() {
            dialog = dialog.set_directory(&self.s.auto_record_dir);
        }
        let Some(path) = dialog.pick_folder() else { return false };
        self.s.auto_record_dir = path;
        true
    }

    fn apply_record_switch(&mut self, enabled: bool) {
        if enabled && self.s.auto_record_dir.as_os_str().is_empty() && !self.choose_record_dir() {
            return;
        }
        self.s.auto_record_serial = enabled;
    }

    fn record_folder(&mut self, ui: &mut egui::Ui) {
        let empty = self.s.auto_record_dir.as_os_str().is_empty();
        if ui.button(if empty { t("选择目录…") } else { t("更换…") }).clicked() {
            self.choose_record_dir();
        }
        if !empty {
            let path = self.s.auto_record_dir.display().to_string();
            if icon_button(ui, Icon::Copy, t("复制路径"), false).clicked() {
                ui.ctx().copy_text(path.clone());
            }
            ui.add(egui::Label::new(RichText::new(path.clone()).monospace().size(12.).color(TEXT2())).truncate())
                .on_hover_text(path);
        }
    }

    pub(super) fn record_menu(&mut self, ui: &mut egui::Ui) {
        ui.set_width((ui.ctx().screen_rect().width() - 36.).clamp(176., 340.));
        let mut enabled = self.s.auto_record_serial;
        if ui.checkbox(&mut enabled, t("连接串口时自动录制")).changed() {
            self.apply_record_switch(enabled);
        }
        ui.label(RichText::new(t("下次打开或重连串口时生效，每次按端口和时间新建日志。")).size(12.).color(TEXT3()));
        ui.horizontal(|ui| self.record_folder(ui));
        ui.separator();
        let active = self.buf.recording_path().is_some();
        if let Some(path) = self.buf.recording_path() {
            ui.add(egui::Label::new(RichText::new(format!("● REC  {}", path.display())).color(ERR()).size(12.)).truncate())
                .on_hover_text(path.display().to_string());
        }
        if ui.button(if active { t("停止录制") } else { t("开始录制") }).clicked() {
            self.toggle_record();
            ui.close_menu();
        }
    }

    fn prefs_log(&mut self, ui: &mut egui::Ui, q: &str) {
        let title = t("连接串口时自动录制");
        let folder = t("录制目录");
        if q.is_empty() || [title, folder].into_iter().any(|s| find_ci(s, q).is_some()) {
            row(ui, "", title, t("下次打开或重连串口时生效，每次按端口和时间新建日志。"), |ui| {
                let mut enabled = self.s.auto_record_serial;
                if switch(ui, &mut enabled).changed() {
                    self.apply_record_switch(enabled);
                }
            });
            settings_row(ui, "", folder, "", true, |ui| self.record_folder(ui));
        }
        row(ui, q, t("时间戳"), t("每行前显示接收时间（毫秒）"), |ui| {
            switch(ui, &mut self.s.show_ts);
        });
        row(ui, q, t("行号"), t("左侧显示行号"), |ui| {
            switch(ui, &mut self.s.show_ln);
        });
        row(ui, q, t("发送回显"), t("在日志里显示自己发送的数据"), |ui| {
            if switch(ui, &mut self.s.show_tx).changed() {
                self.invalidate_log_views();
            }
        });
        row(ui, q, t("ANSI 颜色"), t("解析终端颜色转义码（\\x1b[31m 等）"), |ui| {
            if switch(ui, &mut self.s.ansi).changed() {
                self.repaint_log_windows(ui.ctx());
            }
        });
        row(ui, q, t("自定义日志标签"), t("标签配置共用，筛选只影响当前会话。"), |ui| {
            if ui.button(t("编辑")).clicked() {
                self.edit_log_tags(ui.ctx(), self.tag_state.selected);
            }
        });
        row(ui, q, t("级别着色"), t("ERROR / WARN 整行上色，级别标记高亮"), |ui| {
            if switch(ui, &mut self.s.level_color).changed() {
                self.repaint_log_windows(ui.ctx());
            }
        });
        row(ui, q, t("高亮预设"), t("为文本与混合视图中的日志着色"), |ui| {
            if super::logx::log_preset_combo(ui, &mut self.s.log_preset) {
                self.repaint_log_windows(ui.ctx());
            }
        });
        row(
            ui,
            q,
            t("复制时带时间戳"),
            t("Ctrl+C 复制选中内容时，每行带上时间戳；右键菜单里两种都有"),
            |ui| {
                switch(ui, &mut self.s.copy_ts);
            },
        );
        row(ui, q, t("保留行数"), t("超过后丢弃最早的日志，避免占用太多内存"), |ui| {
            if ui.add(egui::DragValue::new(&mut self.s.max_lines).range(1000..=2_000_000).speed(1000).suffix(t(" 行"))).changed() {
                self.buf.max_lines = self.s.max_lines;
            }
        });
        row(
            ui,
            q,
            t("空闲分帧"),
            t("两次数据间隔超过这个时间就另起一行（0 = 只按换行符分行）。\n看二进制协议时很好用。"),
            |ui| {
                if ui.add(egui::DragValue::new(&mut self.s.frame_gap_ms).range(0..=5000).suffix(" ms")).changed() {
                    self.buf.frame_gap_ms = self.s.frame_gap_ms;
                }
            },
        );
        row(ui, q, t("时间差"), t("每行前显示和上一行相隔的时间，看时序很方便"), |ui| {
            if switch(ui, &mut self.s.show_delta).changed() {
                self.view_dirty = true;
            }
        });
        row(ui, q, t("录制分卷大小"), t("下一行会超出单个文件大小时，写入新文件（0 = 不限）"), |ui| {
            if ui.add(egui::DragValue::new(&mut self.s.rec_split_mb).range(0..=4096).suffix(" MiB")).changed() {
                self.configure_recording();
            }
        });
        row(
            ui,
            q,
            t("录制分卷时长"),
            t("达到单个文件的录制时长后，下次写入时换新文件（0 = 不限）"),
            |ui| {
                if ui.add(egui::DragValue::new(&mut self.s.rec_split_min).range(0..=1440).suffix(t(" 分钟"))).changed() {
                    self.configure_recording();
                }
            },
        );
        row(ui, q, t("多行发送间隔"), t("命令栏多行「逐行」发送时，每行之间等待的时间"), |ui| {
            ui.add(egui::DragValue::new(&mut self.s.line_gap_ms).range(0..=60_000).suffix(" ms"));
        });
    }

    fn prefs_conn(&mut self, ui: &mut egui::Ui, q: &str) {
        row(ui, q, t("拔出后自动重连"), t("设备断开后等它重新出现，自动连回去"), |ui| {
            if switch(ui, &mut self.s.auto_reconnect).changed() {
                self.auto_reconnect_changed();
            }
        });
        row(ui, q, t("自动选中新设备"), t("插入新串口时自动切换过去"), |ui| {
            switch(ui, &mut self.s.follow_new_port);
        });
        row(
            ui,
            q,
            t("共享到网络"),
            t("串口连接后可在链路卡片里打开：本机开一个 TCP 端口，连上来的客户端和串口双向透传"),
            |ui| {
                ui.add(egui::DragValue::new(&mut self.s.bridge_port).range(1..=65535).prefix(t("端口 ")));
            },
        );
        row(ui, q, "DTR", t("部分开发板（如 ESP32）用 DTR/RTS 控制复位和下载模式"), |ui| {
            if switch(ui, &mut self.s.dtr).changed() {
                if let Some(c) = &self.conn {
                    let _ = c.cmd.send(Cmd::SetDtr(self.s.dtr));
                }
            }
        });
        row(ui, q, "RTS", t("部分开发板（如 ESP32）用 DTR/RTS 控制复位和下载模式"), |ui| {
            if switch(ui, &mut self.s.rts).changed() {
                if let Some(c) = &self.conn {
                    let _ = c.cmd.send(Cmd::SetRts(self.s.rts));
                }
            }
        });
    }

    /// 本地历史和外部修改审阅（v1.8）
    fn prefs_history(&mut self, ui: &mut egui::Ui, q: &str) {
        if q.is_empty() || ["本地历史", "外部修改", "敏感文件", "存档点"].iter().any(|k| find_ci(t(k), q).is_some()) {
            ui.label(RichText::new(t("本地历史")).font(FontId::new(15.0, bold())).color(TEXT()));
            ui.add_space(2.0);
        }
        let mut changed = false;
        let cs = &mut self.code.s;
        row(
            ui,
            q,
            t("本地历史"),
            t("自动记下工程文件的每个版本，别的程序（AI 工具、Keil 等）改了文件会列出来让你审阅；可以随时回到存档点"),
            |ui| {
                changed |= switch(ui, &mut cs.hist_on).changed();
            },
        );
        row(ui, q, t("保留天数"), t("超过天数的普通版本自动清理，手动建的存档点不会删"), |ui| {
            changed |= ui.add(egui::DragValue::new(&mut cs.hist_days).range(1..=3650).suffix(t(" 天"))).changed();
        });
        row(ui, q, t("总容量上限"), t("所有工程的历史加起来超过这个大小时，从最旧的开始清理"), |ui| {
            changed |= ui.add(egui::DragValue::new(&mut cs.hist_gb).range(1..=1000).suffix(" GB")).changed();
        });
        row(ui, q, t("单个文件上限"), t("超过这个大小的文件不记版本（固件、图片等大文件）"), |ui| {
            changed |= ui.add(egui::DragValue::new(&mut cs.hist_max_mb).range(1..=1024).suffix(" MB")).changed();
        });
        row(
            ui,
            q,
            t("不提示的程序"),
            t("这些程序运行时的修改照常记版本，但不进审阅清单，逗号分隔，如 UV4.exe, iarbuild.exe"),
            |ui| {
                changed |= ui.add(egui::TextEdit::singleline(&mut cs.hist_quiet).desired_width(240.0).hint_text("UV4.exe")).changed();
            },
        );
        row(
            ui,
            q,
            t("敏感文件"),
            t("被外部修改时醒目标出（只提醒，不拦截）。写法和 .gitignore 一样，每行一条"),
            |ui| {
                ui.vertical(|ui| {
                    changed |= ui
                        .add(egui::TextEdit::multiline(&mut cs.sensitive).desired_width(240.0).desired_rows(5).font(egui::TextStyle::Monospace))
                        .changed();
                    if ui.small_button(t("恢复默认")).clicked() {
                        cs.sensitive = crate::history::review::SENSITIVE_DEFAULT.into();
                        changed = true;
                    }
                });
            },
        );
        if let Some(n) = self.code.hist_storage() {
            if q.is_empty() {
                ui.label(RichText::new(tf("历史占用 {} MB", &[&format!("{:.1}", n as f64 / 1048576.0)])).size(11.5).color(TEXT3()));
            }
        }
        if changed {
            self.code.hist_settings_changed(ui.ctx());
        }
    }

    fn prefs_editor(&mut self, ui: &mut egui::Ui, q: &str) {
        let color_query = if search_colors(q) { "" } else { q };
        settings_row(
            ui,
            color_query,
            t("代码配色"),
            t("单独设置某种语言的颜色，未改动的项目沿用全局配色。"),
            true,
            |ui| {
                ui.vertical(|ui| {
                    ui.set_width(ui.available_width());
                    if syntax_colors(ui, &mut self.code.s.colors, self.code.s.font_size) {
                        self.repaint_log_windows(ui.ctx());
                        ui.ctx().request_repaint();
                    }
                });
            },
        );
        settings_row(
            ui,
            if search_keywords(q) { "" } else { q },
            t("SDK 关键字"),
            t("仅匹配代码中的标识符，区分大小写。末尾 * 表示前缀，完整名称优先。"),
            true,
            |ui| {
                ui.vertical(|ui| {
                    ui.set_width(ui.available_width());
                    if keyword_colors(ui, &mut self.code.s.colors.keywords) {
                        self.code.s.colors.apply();
                        ui.ctx().request_repaint();
                    }
                });
            },
        );
        row(ui, q, t("代码字号"), t("代码浏览器的字体大小（Ctrl+= / Ctrl+- 也可以调）"), |ui| {
            ui.add(egui::Slider::new(&mut self.code.s.font_size, 9.0..=28.0).step_by(0.5));
        });
        row(ui, q, t("缩略图"), t("编辑器右侧显示整个文件的缩略图，可拖动定位"), |ui| {
            switch(ui, &mut self.code.s.minimap);
        });
        row(
            ui,
            q,
            t("使用 clangd"),
            t("装了 clangd 且工程里有 compile_commands.json 时，跳转定义交给 clangd，更准确；否则用内置索引"),
            |ui| {
                switch(ui, &mut self.code.s.clangd);
            },
        );
        let (status, ok) = self.code.clangd_status();
        if q.is_empty() || find_ci("clangd", q).is_some() {
            ui.horizontal(|ui| {
                ui.label(RichText::new(if ok { "●" } else { "○" }).size(10.0).color(if ok { ACCENT() } else { TEXT3() }));
                ui.label(RichText::new(status).size(12.0).color(TEXT2()));
            });
        }
        row(ui, q, t("clangd 路径"), t("留空会自动查找（PATH、LLVM 默认安装目录）"), |ui| {
            ui.add(egui::TextEdit::singleline(&mut self.code.s.clangd_path).desired_width(240.0).hint_text(t("自动")));
        });
        row(
            ui,
            q,
            t("代码片段"),
            t("输入前缀后按 Tab 展开，或按 Ctrl+Alt+J 搜索；片段保存在一个 JSON 文件里"),
            |ui| {
                if ui.button(t("编辑…")).clicked() {
                    self.code.edit_snippets();
                    self.set_page(Page::Code);
                }
            },
        );
        row(ui, q, t("Vim 键位"), t("普通 / 插入 / 可视模式、hjkl、dw、ciw、. 重复、:w 等常用操作"), |ui| {
            switch(ui, &mut self.code.s.vim);
        });
        row(ui, q, t("自动保存"), t("停止输入 1 秒后自动保存修改过的文件"), |ui| {
            switch(ui, &mut self.code.s.autosave);
        });
        row(ui, q, t("行内 Blame"), t("在当前行末尾淡淡显示最后修改它的人、时间和提交说明"), |ui| {
            switch(ui, &mut self.code.s.inline_blame);
        });
        row(
            ui,
            q,
            t("灰显不生效的分支"),
            t("#if 0、#ifdef 未定义的宏等不会被编译的代码显示成灰色（宏取自工程里的 #define）"),
            |ui| {
                switch(ui, &mut self.code.s.dim_inactive);
            },
        );
        row(
            ui,
            q,
            t("额外定义的宏"),
            t("编译选项里 -D 定义、工程里找不到的宏，用逗号分隔，如 DEBUG, USE_HAL_DRIVER, STM32F407xx"),
            |ui| {
                ui.add(egui::TextEdit::singleline(&mut self.code.s.defines).desired_width(240.0).hint_text("DEBUG, USE_HAL=1"));
            },
        );
        row(
            ui,
            q,
            t("当前块底色"),
            t("光标所在的函数体和 #if 块画一层淡淡的底色，左边一条细线"),
            |ui| {
                switch(ui, &mut self.code.s.scope_bg);
            },
        );
        ui.add_space(18.0);
        self.prefs_history(ui, q);
        ui.add_space(18.0);
        if q.is_empty() || ["代码生成", "作者", "版权声明", "打印函数", "文件头"].iter().any(|k| find_ci(t(k), q).is_some()) {
            ui.label(RichText::new(t("代码生成")).font(FontId::new(15.0, bold())).color(TEXT()));
            ui.add_space(2.0);
        }
        row(ui, q, t("作者"), t("文件头、函数说明、TODO 里的 ${AUTHOR}"), |ui| {
            ui.add(egui::TextEdit::singleline(&mut self.code.s.author).desired_width(240.0).hint_text(t("你的名字")));
        });
        row(ui, q, t("版权声明"), t("文件头里的 ${COPYRIGHT}，可以写 ${YEAR}；留空就不写这一行"), |ui| {
            ui.add(egui::TextEdit::singleline(&mut self.code.s.copyright).desired_width(240.0).hint_text("Copyright (c) ${YEAR} ..."));
        });
        row(
            ui,
            q,
            t("打印函数"),
            t("插入 printf 时用的函数，比如 printf、rt_kprintf、LOG_D、SEGGER_RTT_printf(0, "),
            |ui| {
                ui.add(egui::TextEdit::singleline(&mut self.code.s.print_fn).desired_width(240.0).hint_text("printf"));
            },
        );
        row(
            ui,
            q,
            t("新建文件自动加文件头"),
            t("在文件树里新建 .c / .h 时自动写入文件头说明，.h 还会加头文件保护"),
            |ui| {
                switch(ui, &mut self.code.s.auto_header);
            },
        );
        if q.is_empty() || find_ci(t("代码生成动作"), q).is_some() {
            self.macro_editor(ui);
        }
    }

    /// 代码生成动作列表：名字、位置、模板，可增删、恢复默认
    fn macro_editor(&mut self, ui: &mut egui::Ui) {
        ui.add_space(14.0);
        ui.horizontal(|ui| {
            ui.label(RichText::new(t("代码生成动作")).size(13.5).color(TEXT()));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui.button(t("全部恢复默认")).clicked() {
                    self.code.s.macros = crate::codegen::builtins();
                    self.code.publish_macro_names();
                }
                let full = self.code.s.macros.len() >= crate::keymap::MACRO_SLOTS;
                if ui.add_enabled(!full, egui::Button::new(t("添加动作"))).clicked() {
                    self.code.s.macros.push(crate::codegen::MacroDef {
                        name: tf("我的动作 {}", &[&(self.code.s.macros.len() + 1)]),
                        place: crate::codegen::Place::Cursor,
                        template: "${SELECTION}".into(),
                        builtin: String::new(),
                    });
                    self.code.publish_macro_names();
                }
            });
        });
        ui.add_space(2.0);
        ui.label(
            RichText::new(t(
                "变量：${SELECTION} ${WORD} ${FILE} ${FUNC} ${DATE} ${AUTHOR} ${PRINT} ${FMT} ${ARG} ${PARAMS} ${RETURN} ${GUARD} ${MARK} ${INPUT:提示} ${CURSOR}",
            ))
            .font(FontId::new(11.5, egui::FontFamily::Monospace))
            .color(TEXT3()),
        );
        ui.add_space(8.0);
        let w = ui.available_width();
        let mut remove = None;
        let mut up = None;
        let mut changed = false;
        let n = self.code.s.macros.len();
        for i in 0..n {
            let keys = self.km.label(Act::Macro(i as u8));
            let m = &mut self.code.s.macros[i];
            egui::Frame::new()
                .fill(BG2())
                .stroke(st(1.0, LINE()))
                .corner_radius(R_CARD)
                .inner_margin(egui::Margin::same(10))
                .show(ui, |ui| {
                    ui.set_width(w - 22.0);
                    ui.horizontal(|ui| {
                        changed |= ui.add(egui::TextEdit::singleline(&mut m.name).desired_width(220.0).font(FontId::proportional(13.0))).changed();
                        egui::ComboBox::from_id_salt(("macro-place", i)).selected_text(m.place.label()).width(150.0).show_ui(ui, |ui| {
                            for p in crate::codegen::Place::ALL {
                                ui.selectable_value(&mut m.place, p, p.label());
                            }
                        });
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if icon_button(ui, Icon::Close, t("删除"), false).clicked() {
                                remove = Some(i);
                            }
                            if i > 0 && ui.small_button(t("上移")).clicked() {
                                up = Some(i);
                            }
                            if !m.builtin.is_empty() {
                                if let Some(d) = crate::codegen::builtins().into_iter().find(|d| d.builtin == m.builtin) {
                                    if *m != d && ui.small_button(t("恢复默认")).clicked() {
                                        *m = d;
                                        changed = true;
                                    }
                                }
                            }
                            let k = if keys.is_empty() { t("未绑定快捷键").to_string() } else { keys.clone() };
                            ui.label(RichText::new(k).size(11.5).color(TEXT3()));
                        });
                    });
                    ui.add_space(6.0);
                    ui.add(
                        egui::TextEdit::multiline(&mut m.template)
                            .font(FontId::new(12.0, egui::FontFamily::Monospace))
                            .desired_width(f32::INFINITY)
                            .desired_rows(2),
                    );
                });
            ui.add_space(6.0);
        }
        if let Some(i) = remove {
            self.code.s.macros.remove(i);
            changed = true;
        }
        if let Some(i) = up {
            self.code.s.macros.swap(i, i - 1);
            changed = true;
        }
        if changed {
            self.code.publish_macro_names();
        }
        ui.label(RichText::new(t("快捷键在「快捷键」里按动作名字修改；每个动作也在编辑器右键 → 代码生成里")).size(11.5).color(TEXT3()));
    }

    fn prefs_about(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            let (r, _) = ui.allocate_exact_size(vec2(56.0, 56.0), Sense::hover());
            ui.painter().image(self.logo.id(), r, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), logo_tint());
            ui.vertical(|ui| {
                ui.label(RichText::new(format!("QCCOM  v{}", env!("CARGO_PKG_VERSION"))).font(FontId::new(17.0, bold())).color(TEXT()));
                ui.label(RichText::new(t("串口 / 网络调试助手")).color(TEXT2()));
                ui.label(RichText::new("© 2026 zenghi  ·  Apache License 2.0").size(12.0).color(TEXT3()));
            });
        });
        ui.add_space(14.0);
        ui.horizontal_wrapped(|ui| {
            if ui.button(t("功能导览")).clicked() {
                self.open_tour();
            }
            if ui.button("GitHub").clicked() {
                open_url("https://github.com/zenghi/QCCOM");
            }
            if ui.button(t("使用手册")).clicked() {
                open_url("https://github.com/zenghi/QCCOM/blob/main/docs/USER_GUIDE.md");
            }
            if ui.button(t("问题反馈")).clicked() {
                open_url("https://github.com/zenghi/QCCOM/issues");
            }
        });
    }

    // ------------------------------------------------------------ 快捷键

    /// 保存某个命令当前的绑定；和默认一样就删掉覆盖项
    fn store_keys(&mut self, a: Act, list: Vec<String>) {
        let d = def(a);
        let defaults: Vec<String> = self.km.defaults(a).iter().filter_map(|k| crate::keymap::parse_chord(k)).map(|c| chord_str(&c)).collect();
        if list == defaults {
            self.s.keys.remove(d.id);
        } else {
            self.s.keys.insert(d.id.to_string(), list);
        }
        self.km.rebuild(&self.s.keys);
    }

    fn record_keys(&mut self, ctx: &egui::Context) {
        let Some(rec) = self.prefs.recording.as_mut() else { return };
        let mut cancel = false;
        ctx.input_mut(|i| {
            i.events.retain(|e| {
                let egui::Event::Key { key, pressed: true, modifiers, .. } = e else {
                    return !matches!(e, egui::Event::Text(_));
                };
                if *key == Key::Escape && !modifiers.any() {
                    cancel = true;
                    return false;
                }
                let c = Combo::from_event(*key, *modifiers);
                if c.usable() && rec.combos.len() < 2 {
                    rec.combos.push(c);
                    rec.at = Instant::now();
                }
                false
            });
        });
        if cancel {
            self.prefs.recording = None;
            return;
        }
        let rec = self.prefs.recording.as_ref().unwrap();
        // 按完第一组后等一下，再按一组就是序列（如 Ctrl+K Ctrl+S）
        let done = rec.combos.len() == 2 || (!rec.combos.is_empty() && rec.at.elapsed() > Duration::from_millis(900));
        if !done {
            ctx.request_repaint_after(Duration::from_millis(100));
            return;
        }
        let rec = self.prefs.recording.take().unwrap();
        let chord: Chord = rec.combos;
        let mut list: Vec<String> = self.km.bindings(rec.act).iter().map(|c| chord_str(c)).collect();
        let s = chord_str(&chord);
        match rec.slot {
            Some(i) if i < list.len() => list[i] = s,
            _ => {
                if !list.contains(&s) {
                    list.push(s)
                }
            }
        }
        self.store_keys(rec.act, list);
        let clash = self.km.conflicts(rec.act, &chord);
        self.prefs.conflict = (!clash.is_empty()).then_some((rec.act, clash));
    }

    pub(super) fn route_command_recording(&mut self, ctx: &egui::Context) {
        let Some(index) = self.prefs.commands.recording else { return };
        if self.page != Page::Settings || self.prefs.cat != Cat::Keys || !ctx.input(|input| input.focused) {
            self.prefs.commands.recording = None;
            return;
        }
        let mut captured = None;
        let mut cancel = false;
        ctx.input_mut(|input| {
            input.events.retain(|event| match event {
                egui::Event::Key {
                    key,
                    pressed: true,
                    modifiers,
                    repeat: false,
                    ..
                } => {
                    if captured.is_none() && !cancel {
                        if *key == Key::Escape && !modifiers.any() {
                            cancel = true;
                        } else {
                            let combo = Combo::from_event(*key, *modifiers);
                            if combo.usable() && combo.key != Key::Escape {
                                captured = Some(combo.to_string());
                            }
                        }
                    }
                    false
                }
                egui::Event::Text(_) | egui::Event::Paste(_) | egui::Event::Copy | egui::Event::Cut | egui::Event::Ime(_) => false,
                _ => true,
            });
        });
        if let Some(keys) = captured {
            if let Some(cmd) = self.prefs.commands.draft.as_mut().and_then(|draft| draft.get_mut(index)) {
                cmd.keys = keys;
            }
            self.prefs.commands.recording = None;
        } else if cancel {
            self.prefs.commands.recording = None;
        }
    }

    fn command_shortcut_settings(&mut self, ui: &mut egui::Ui) {
        let prefs = &mut self.prefs.commands;
        let section = ui.collapsing(t("应用内全局快捷命令"), |ui| {
            ui.small(t("QCCOM 有焦点时，快捷命令填入当前输入框或终端。"));
            let draft = prefs.draft.get_or_insert_with(|| self.s.command_shortcuts.clone());
            let mut remove = None;
            for (i, cmd) in draft.iter_mut().enumerate() {
                ui.push_id(i, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        let recording = prefs.recording == Some(i);
                        if recording {
                            if ui.small_button(t("按下组合键 · Esc 取消")).clicked() {
                                prefs.recording = None;
                            }
                        } else {
                            let key = ui.add(egui::TextEdit::singleline(&mut cmd.keys).desired_width(116.).hint_text("Ctrl+Alt+J"));
                            if key.has_focus() {
                                prefs.recording = None;
                            }
                            if ui.small_button(t("录制按键")).clicked() {
                                self.prefs.recording = None;
                                prefs.recording = Some(i);
                            }
                        }
                        let text = ui.add(egui::TextEdit::singleline(&mut cmd.text).desired_width(212.).hint_text(t("命令文本")));
                        if text.clicked() {
                            prefs.recording = None;
                        }
                        ui.checkbox(&mut cmd.enter, t("追加回车"));
                        if ui.small_button(t("删除")).clicked() {
                            remove = Some(i);
                        }
                    });
                });
            }
            if let Some(i) = remove {
                draft.remove(i);
                prefs.recording = None;
                prefs.status = None;
            }
            ui.horizontal(|ui| {
                if ui.button(t("添加全局快捷命令")).clicked() {
                    if let Some(i) = draft.iter().position(|cmd| cmd.keys.trim().is_empty() && cmd.text.trim().is_empty()) {
                        prefs.recording = Some(i);
                    } else {
                        prefs.recording = Some(draft.len());
                        draft.push(CommandShortcut::default());
                    }
                    self.prefs.recording = None;
                    prefs.status = None;
                }
                if ui.add_enabled(prefs.recording.is_none(), egui::Button::new(t("应用"))).clicked() {
                    let mut commands = draft.clone();
                    match CommandShortcut::validate_all(&mut commands) {
                        Ok(()) => {
                            self.s.command_shortcuts.clone_from(&commands);
                            *draft = commands;
                            prefs.status = Some((t("已应用").into(), false));
                        }
                        Err(error) => prefs.status = Some((error, true)),
                    }
                }
            });
            if let Some((status, error)) = &prefs.status {
                ui.colored_label(if *error { ERR() } else { OK() }, status);
            }
        });
        if section.body_response.is_none() {
            prefs.recording = None;
        }
    }

    fn prefs_keys(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        self.record_keys(&ctx);
        self.command_shortcut_settings(ui);
        ui.horizontal(|ui| {
            ui.add(
                egui::TextEdit::singleline(&mut self.prefs.key_search)
                    .hint_text(t("按命令名称或按键搜索，如「清屏」「Ctrl+L」"))
                    .desired_width(320.0)
                    .margin(vec2(8.0, 6.0)),
            );
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui.button(t("恢复全部默认")).clicked() {
                    self.s.keys.clear();
                    self.km.rebuild(&self.s.keys);
                    self.prefs.conflict = None;
                }
                if ui.button(t("导出")).clicked() {
                    if let Some(p) = crate::diagnostics::file_dialog().set_file_name("qccom-keybindings.json").save_file() {
                        let txt = serde_json::to_string_pretty(&self.s.keys).unwrap_or_default();
                        match std::fs::write(&p, txt) {
                            Ok(()) => self.toast(t("已导出"), OK()),
                            Err(e) => self.toast(e.to_string(), ERR()),
                        }
                    }
                }
                if ui.button(t("导入")).clicked() {
                    if let Some(p) = crate::diagnostics::file_dialog().add_filter("JSON", &["json"]).pick_file() {
                        match std::fs::read_to_string(&p)
                            .map_err(|e| e.to_string())
                            .and_then(|s| serde_json::from_str::<Overrides>(&s).map_err(|e| e.to_string()))
                        {
                            Ok(ov) => {
                                self.s.keys = ov;
                                self.km.rebuild(&self.s.keys);
                                self.toast(t("已导入快捷键"), OK());
                            }
                            Err(e) => self.toast(tf("导入失败：{}", &[&e]), ERR()),
                        }
                    }
                }
            });
        });
        ui.add_space(10.0);
        ui.horizontal(|ui| {
            ui.label(RichText::new(t("快捷键方案")).size(13.0).color(TEXT2()));
            ui.add_space(6.0);
            for sc in crate::keymap::Scheme::ALL {
                let on = self.s.key_scheme == sc;
                let b = egui::Button::new(RichText::new(sc.label()).size(12.5).color(if on { ON_ACCENT() } else { TEXT() }))
                    .fill(if on { ACCENT() } else { BG3() })
                    .corner_radius(R_WIDGET)
                    .min_size(vec2(0.0, 26.0));
                if ui.add(b).clicked() && !on {
                    self.s.key_scheme = sc;
                    self.km.scheme = sc;
                    self.km.rebuild(&self.s.keys);
                    let n = self.s.keys.len();
                    self.toast(
                        if n > 0 {
                            tf("已切换到 {}，你单独改过的 {} 个快捷键保持不变", &[&sc.label(), &n])
                        } else {
                            tf("已切换到 {}", &[&sc.label()])
                        },
                        OK(),
                    );
                }
            }
        });
        ui.add_space(4.0);
        ui.label(
            RichText::new(t("点击按键可以修改，按 Esc 取消；连按两组组合键可以设成序列（如 Ctrl+K Ctrl+S）。右键可恢复默认或删除。"))
                .size(12.0)
                .color(TEXT3()),
        );
        ui.add_space(10.0);
        let q = self.prefs.key_search.trim().to_string();
        let w = ui.available_width();
        let mut last_scope = None;
        let mut action: Option<(Act, KeyOp)> = None;
        // 按范围分组显示，组内保持表里的顺序
        let mut defs: Vec<_> = ACTIONS.iter().collect();
        defs.sort_by_key(|d| d.scope as u8);
        for d in defs {
            if matches!(d.act, Act::Macro(i) if i as usize >= self.code.s.macros.len()) {
                continue;
            }
            let binds: Vec<String> = self.km.bindings(d.act).iter().map(|c| chord_str(c)).collect();
            let label_s = crate::keymap::act_label(d.act);
            let label = label_s.as_str();
            if !q.is_empty() && find_ci(label, &q).is_none() && find_ci(d.id, &q).is_none() && !binds.iter().any(|b| find_ci(b, &q).is_some()) {
                continue;
            }
            if last_scope != Some(d.scope) {
                last_scope = Some(d.scope);
                ui.add_space(12.0);
                ui.label(RichText::new(d.scope.label()).font(FontId::new(11.5, bold())).color(TEXT3()));
                ui.add_space(4.0);
            }
            let modified = self.s.keys.contains_key(d.id);
            let clash = self.prefs.conflict.as_ref().filter(|(a, _)| *a == d.act).map(|(_, v)| v.clone());
            let (rect, resp) = ui.allocate_exact_size(vec2(w, 36.0), Sense::click());
            let p = ui.painter().clone();
            if resp.hovered() {
                p.rect_filled(rect, CornerRadius::same(6), tint(4));
            }
            if modified {
                p.circle_filled(pos2(rect.left() + 6.0, rect.center().y), 3.0, ACCENT());
            }
            p.text(pos2(rect.left() + 16.0, rect.center().y), Align2::LEFT_CENTER, label, FontId::proportional(13.5), TEXT());
            // 绑定：每个一个按键帽组，可点
            let mut x = rect.left() + (w * 0.45).max(240.0);
            let recording_here = self.prefs.recording.as_ref().is_some_and(|r| r.act == d.act);
            for (i, b) in binds.iter().enumerate() {
                let br = Rect::from_min_size(pos2(x, rect.top() + 6.0), vec2(0.0, 24.0));
                let width = palette::key_caps(&p, pos2(x + 400.0, rect.center().y), b);
                let br = Rect::from_min_size(br.min, vec2(width + 8.0, 24.0));
                // key_caps 右对齐画的，挪到左边：重画一次
                p.rect_filled(
                    Rect::from_min_size(pos2(x + 400.0 - width - 2.0, rect.top() + 4.0), vec2(width + 4.0, 28.0)),
                    0.0,
                    if resp.hovered() { blend_bg() } else { BG0() },
                );
                let hit = ui.interact(br, ui.id().with((d.id, i)), Sense::click());
                if hit.hovered() {
                    p.rect(
                        br.expand(2.0),
                        CornerRadius::same(6),
                        Color32::TRANSPARENT,
                        st(1.0, ACCENT().gamma_multiply(0.6)),
                        egui::StrokeKind::Inside,
                    );
                }
                palette::key_caps(&p, pos2(x + width, rect.center().y), b);
                if hit.clicked() {
                    action = Some((d.act, KeyOp::Record(Some(i))));
                }
                hit.context_menu(|ui| {
                    if menu_item(ui, t("修改"), "") {
                        action = Some((d.act, KeyOp::Record(Some(i))));
                        ui.close_menu();
                    }
                    if menu_item(ui, t("删除这个快捷键"), "") {
                        action = Some((d.act, KeyOp::Remove(i)));
                        ui.close_menu();
                    }
                });
                x += width + 14.0;
            }
            if recording_here {
                let txt = match &self.prefs.recording {
                    Some(r) if !r.combos.is_empty() => format!("{} …", chord_str(&r.combos)),
                    _ => t("请按下新的快捷键…").to_string(),
                };
                let g = p.layout_no_wrap(txt, FontId::proportional(12.5), ACCENT());
                let rr = Rect::from_min_size(pos2(x, rect.center().y - 12.0), vec2(g.size().x + 16.0, 24.0));
                p.rect(rr, CornerRadius::same(5), ACCENT().gamma_multiply(0.1), st(1.0, ACCENT()), egui::StrokeKind::Inside);
                p.galley(pos2(rr.left() + 8.0, rr.center().y - g.size().y / 2.0), g, ACCENT());
            } else if resp.hovered() || binds.is_empty() {
                // 添加
                let ar = Rect::from_min_size(pos2(x, rect.center().y - 12.0), vec2(24.0, 24.0));
                let hit = ui.interact(ar, ui.id().with((d.id, "add")), Sense::click()).on_hover_text(t("添加快捷键"));
                p.rect(
                    ar,
                    CornerRadius::same(5),
                    if hit.hovered() { BG3() } else { Color32::TRANSPARENT },
                    st(1.0, LINE_HI()),
                    egui::StrokeKind::Inside,
                );
                draw_icon(&p, ar.shrink(6.0), Icon::Plus, TEXT2());
                if hit.clicked() {
                    action = Some((d.act, KeyOp::Record(None)));
                }
            }
            // 右侧：范围 / 恢复默认
            if modified && resp.hovered() {
                let rr = Rect::from_min_size(pos2(rect.right() - 86.0, rect.center().y - 12.0), vec2(80.0, 24.0));
                let hit = ui.interact(rr, ui.id().with((d.id, "reset")), Sense::click());
                p.text(
                    rr.center(),
                    Align2::CENTER_CENTER,
                    t("恢复默认"),
                    FontId::proportional(12.0),
                    if hit.hovered() { ACCENT() } else { TEXT3() },
                );
                if hit.clicked() {
                    action = Some((d.act, KeyOp::Reset));
                }
            }
            resp.context_menu(|ui| {
                if menu_item(ui, t("添加快捷键"), "") {
                    action = Some((d.act, KeyOp::Record(None)));
                    ui.close_menu();
                }
                if menu_item(ui, t("恢复默认"), "") {
                    action = Some((d.act, KeyOp::Reset));
                    ui.close_menu();
                }
                if menu_item(ui, t("删除全部快捷键"), "") {
                    action = Some((d.act, KeyOp::Clear));
                    ui.close_menu();
                }
            });
            if let Some(cl) = clash {
                let names: Vec<String> = cl.iter().map(|a| crate::keymap::act_label(*a)).collect();
                ui.label(RichText::new(tf("⚠ 和「{}」冲突，同一页面里按下时只会执行其中一个", &[&names.join("」「")])).size(12.0).color(ERR()));
            }
            let y = ui.cursor().top();
            ui.painter().hline(rect.x_range(), y, st(1.0, LINE().gamma_multiply(0.6)));
        }
        if let Some((a, op)) = action {
            self.prefs.conflict = None;
            match op {
                KeyOp::Record(slot) => {
                    self.prefs.recording = Some(Recording {
                        act: a,
                        slot,
                        combos: vec![],
                        at: Instant::now(),
                    });
                }
                KeyOp::Remove(i) => {
                    let mut list: Vec<String> = self.km.bindings(a).iter().map(|c| chord_str(c)).collect();
                    if i < list.len() {
                        list.remove(i);
                    }
                    self.store_keys(a, list);
                }
                KeyOp::Reset => {
                    self.s.keys.remove(def(a).id);
                    self.km.rebuild(&self.s.keys);
                }
                KeyOp::Clear => self.store_keys(a, vec![]),
            }
        }
    }
}

enum KeyOp {
    Record(Option<usize>),
    Remove(usize),
    Reset,
    Clear,
}

fn blend_bg() -> Color32 {
    // 悬停行的底色（BG0 上叠一层 tint）
    let b = BG0();
    let o = tint(4);
    let a = o.a() as f32 / 255.0;
    let mix = |x: u8, y: u8| (x as f32 * (1.0 - a) + y as f32) as u8;
    Color32::from_rgb(mix(b.r(), o.r()), mix(b.g(), o.g()), mix(b.b(), o.b()))
}

fn motion_tip() -> &'static str {
    t("关闭导航、按钮与开关的过渡，保留焦点和选中状态。")
}

fn search_theme(q: &str) -> bool {
    q.is_empty() || find_ci(t("界面主题"), q).is_some() || crate::theme::choices().iter().any(|(_, name)| find_ci(name, q).is_some())
}

fn search_density(q: &str) -> bool {
    q.is_empty() || find_ci(t("界面密度"), q).is_some() || Density::ALL.iter().any(|mode| find_ci(mode.label(), q).is_some() || find_ci(mode.hint(), q).is_some())
}

/// Use previews rather than a text-only menu. Labels remain visible when a
/// narrow settings pane wraps the four options into two or four rows.
fn density_picker(ui: &mut egui::Ui, current: Density) -> Option<Density> {
    let width = ui.available_width().max(1.);
    let text = FontId::proportional(12.5);
    let min_width = Density::ALL
        .iter()
        .map(|mode| ui.painter().layout_no_wrap(mode.label().into(), text.clone(), TEXT()).size().x + 22.)
        .fold(86., f32::max);
    let cols = [4usize, 2, 1].into_iter().find(|&n| n as f32 * (min_width + 8.) - 8. <= width).unwrap_or(1);
    let span = ((width + 8.) / cols as f32 - 8.).floor().max(1.);
    let mut clicked = None;
    ui.label(RichText::new(t("界面密度")).size(13.5).color(TEXT()));
    for row in Density::ALL.chunks(cols) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 8.;
            for &mode in row {
                let on = current == mode;
                let (rect, response) = ui.allocate_exact_size(vec2(span, 67.), Sense::click());
                if response.clicked() && !on {
                    clicked = Some(mode);
                }
                let p = ui.painter_at(rect);
                let heat = transition(ui.ctx(), response.id.with("density"), response.hovered());
                let tint = if on { 0.10 } else { 0.045 * heat };
                let edge = if on { ACCENT() } else { LINE().lerp_to_gamma(LINE_HI(), heat) };
                let base = BG1().lerp_to_gamma(ACCENT(), tint);
                p.rect(snap_rect(&p, rect), R_CARD, base, st(pixel_width(&p, 1.), edge), egui::StrokeKind::Inside);
                let color = if on { ACCENT() } else { TEXT2().lerp_to_gamma(TEXT(), heat) };
                if span > 58. {
                    let rail = if mode == Density::Immersive { 4. } else { 9. };
                    let origin = rect.center_top() + vec2(-23., 11.);
                    p.rect_filled(Rect::from_min_size(origin, vec2(rail, 24.)), 2., color.gamma_multiply(0.5));
                    let n = match mode {
                        Density::Simple => 2,
                        Density::Professional => 4,
                        _ => 3,
                    };
                    let step = 26. / n as f32;
                    for i in 0..n {
                        let r = Rect::from_min_size(origin + vec2(rail + 4., step * i as f32), vec2(42. - rail, step - 2.));
                        p.rect_filled(snap_rect(&p, r), 1.5, color.gamma_multiply(if i == 0 { 0.9 } else { 0.34 }));
                    }
                }
                p.text(rect.center_bottom() - vec2(0., 16.), Align2::CENTER_CENTER, mode.label(), text.clone(), color);
                if on {
                    p.circle_filled(rect.right_top() + vec2(-8., 8.), 2.5, ACCENT());
                }
                if response.has_focus() {
                    focus_ring(ui, rect, 8., ACCENT());
                }
                response.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::SelectableLabel, true, on, mode.label()));
                response.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(mode.hint());
            }
        });
    }
    ui.label(RichText::new(clicked.unwrap_or(current).hint()).size(12.).color(TEXT3()));
    clicked
}

fn material_description() -> &'static str {
    t("调整导航、标签和浮层的光影，代码与终端底色保持清晰。")
}

fn search_material(q: &str) -> bool {
    q.is_empty() || find_ci(t("界面质感"), q).is_some() || find_ci(material_description(), q).is_some() || Material::ALL.iter().any(|m| find_ci(m.label(), q).is_some())
}

// Split evenly rather than leaving one swatch stranded on a second row.
// Measuring translated labels also handles wider user-supplied interface fonts.
const MATERIAL_GAP: f32 = 8.;
fn material_rows(widths: &[f32], available: f32) -> usize {
    let n = widths.len();
    (1..=n)
        .find(|&rows| {
            (0..rows).all(|i| {
                let row = &widths[i * n / rows..(i + 1) * n / rows];
                row.iter().sum::<f32>() + MATERIAL_GAP * (row.len() - 1) as f32 <= available
            })
        })
        .unwrap_or(n)
}

fn material_picker(ui: &mut egui::Ui, current: Material) -> Option<Material> {
    let width = ui.available_width().max(1.);
    let options = Material::ALL;
    let font = FontId::proportional(12.5);
    let widths = options.map(|mode| {
        let text = ui.painter().layout_no_wrap(mode.label().into(), font.clone(), TEXT());
        (text.size().x + 26.).max(72.)
    });
    let rows = material_rows(&widths, width);
    let mut picked = None;
    egui::Frame::new().inner_margin(egui::Margin::symmetric(0, 10)).show(ui, |ui| {
        ui.set_width(width);
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new(t("界面质感")).size(13.5).color(TEXT()));
            ui.add_space(4.);
            ui.label(RichText::new(material_description()).size(12.).color(TEXT3()));
        });
        ui.add_space(3.);
        let n = options.len();
        for i in 0..rows {
            let range = i * n / rows..(i + 1) * n / rows;
            let total = widths[range.clone()].iter().sum::<f32>() + MATERIAL_GAP * (range.len() - 1) as f32;
            let extra = (width - total) / range.len() as f32;
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = MATERIAL_GAP;
                for index in range {
                    let mode = options[index];
                    let selected = mode == current;
                    let name = mode.label();
                    let (rect, resp) = ui.allocate_exact_size(vec2((widths[index] + extra).floor().max(1.), 38.), Sense::click());
                    if resp.clicked() {
                        picked = Some(mode);
                    }
                    if ui.is_rect_visible(rect) {
                        let p = ui.painter();
                        // Always show the same active control in every finish. The
                        // independent ring and check identify the current preference.
                        mode.paint(p, rect, 7., BG2(), true);
                        let hot = resp.hovered() || resp.has_focus();
                        if selected || hot {
                            let color = if selected || resp.has_focus() { ACCENT() } else { LINE_HI().lerp_to_gamma(ACCENT(), 0.6) };
                            let radius = if mode == Material::Ink { 4. } else { 9. };
                            p.rect_stroke(rect.expand(2.), radius, st(if selected { 1.7 } else { 1. }, color), egui::StrokeKind::Outside);
                        }
                        let mut job = egui::text::LayoutJob::simple_singleline(name.into(), font.clone(), TEXT());
                        job.wrap = egui::text::TextWrapping::truncate_at_width((rect.width() - 12.).max(1.));
                        let text = p.layout_job(job);
                        let clipped = text.elided;
                        p.galley(rect.center() - text.size() * 0.5, text, TEXT());
                        if selected && rect.width() > 30. {
                            let c = rect.right_top() + vec2(-6., 6.);
                            p.circle(c, 6.5, ACCENT(), st(1., BG0()));
                            p.add(Shape::line(vec![c + vec2(-3., 0.), c + vec2(-1., 2.), c + vec2(3., -2.)], st(1.5, ON_ACCENT())));
                        }
                        if clipped {
                            resp.clone().on_hover_text(name);
                        }
                    }
                    resp.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::SelectableLabel, true, selected, name));
                    resp.on_hover_cursor(egui::CursorIcon::PointingHand);
                }
            });
        }
    });
    ui.painter().hline(ui.max_rect().x_range(), ui.cursor().top(), st(1., LINE()));
    picked.filter(|m| *m != current)
}

/// 主题选择卡片：画一个小小的界面预览
fn theme_card(ui: &mut egui::Ui, mode: &str, name: &str, on: bool) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(150.0, 112.0), Sense::click());
    let p = ui.painter();
    let preview = Rect::from_min_size(rect.min, vec2(150.0, 84.0));
    let draw = |p: &egui::Painter, pal: &crate::theme::Palette| {
        let at = |x, y| preview.min + vec2(x, y);
        let block = |x, y, w, h, c| {
            p.rect_filled(Rect::from_min_size(at(x, y), vec2(w, h)), 2., c);
        };
        p.rect_filled(preview, CornerRadius::same(7), pal.bg1);
        for i in 0..5 {
            block(7., 9. + 13. * i as f32, 6., 6., if i == 1 { pal.accent } else { pal.line_hi });
        }
        block(21., 8., 39., 67., pal.bg2);
        block(26., 14., 22., 4., pal.text2);
        block(26., 24., 29., 8., pal.bg0);
        block(26., 36., 29., 8., pal.bg0);
        block(26., 51., 29., 10., pal.accent);
        block(65., 8., 77., 51., pal.bg0);
        for (i, col) in [pal.accent, pal.log_text, pal.violet, pal.ok, pal.warn].into_iter().enumerate() {
            let y = 15. + 8. * i as f32;
            block(71., y, 8., 3., col);
            block(83., y, [43., 28., 51., 38., 27.][i], 3., pal.text2);
        }
        block(65., 64., 77., 11., pal.bg2);
        block(123., 66., 16., 7., pal.accent);
    };
    if let Some(pal) = crate::theme::sample(mode) {
        draw(p, pal);
    } else {
        let (left, right) = preview.split_left_right_at_x(preview.center().x);
        draw(&p.with_clip_rect(p.clip_rect().intersect(left)), &crate::theme::DARK);
        draw(&p.with_clip_rect(p.clip_rect().intersect(right)), &crate::theme::LIGHT);
    }
    let border = if on {
        st(2.0, ACCENT())
    } else if resp.has_focus() || resp.hovered() {
        st(1.5, LINE_HI().lerp_to_gamma(ACCENT(), 0.5))
    } else {
        st(1.0, LINE())
    };
    p.rect(preview, CornerRadius::same(6), Color32::TRANSPARENT, border, egui::StrokeKind::Outside);
    p.text(
        pos2(rect.left() + 2.0, rect.bottom() - 10.0),
        Align2::LEFT_CENTER,
        name,
        FontId::proportional(13.0),
        if on { TEXT() } else { TEXT2() },
    );
    if on {
        let c = preview.right_top() + vec2(-12.0, 12.0);
        p.circle(c, 8., ACCENT(), st(1.0, BG1()));
        p.add(Shape::line(vec![c + vec2(-3.5, 0.), c + vec2(-1., 2.5), c + vec2(4., -2.5)], st(1.7, ON_ACCENT())));
    }
    if let Some(pal) = crate::theme::sample(mode) {
        let label = p.layout_no_wrap(name.into(), FontId::proportional(13.), TEXT2());
        if label.size().x + 46. < rect.width() {
            for (i, color) in [pal.accent, pal.violet, pal.ok].into_iter().enumerate() {
                p.circle(pos2(rect.right() - 31. + 12. * i as f32, rect.bottom() - 10.), 4.5, color, st(0.7, LINE_HI()));
            }
        }
    }
    resp.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::SelectableLabel, true, on, name));
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// 在 exe 旁边建 qccom-data，并把现有设置拷过去（下次启动就从那里读）
fn enable_portable() -> std::io::Result<()> {
    if let Some(root) = crate::preview::portable_location() {
        let current = crate::data_dir();
        let dir = crate::preview::instance_directory(&root);
        std::fs::create_dir_all(&dir)?;
        if current.join("app.ron").is_file() {
            std::fs::copy(current.join("app.ron"), dir.join("app.ron"))?;
        }
        return Ok(());
    }
    let exe = std::env::current_exe()?;
    let dir = exe.parent().ok_or_else(|| std::io::Error::other("exe dir"))?.join("qccom-data");
    std::fs::create_dir_all(&dir)?;
    if let Some(old) = eframe::storage_dir("qccom") {
        let _ = std::fs::copy(old.join("app.ron"), dir.join("app.ron"));
    }
    Ok(())
}

#[cfg(test)]
mod material_tests {
    use super::*;

    #[test]
    fn material_picker_balances_rows_and_accounts_for_long_translations() {
        let mut widths = [72.; 7];
        assert_eq!(material_rows(&widths, 760.), 1);
        assert_eq!(material_rows(&widths, 420.), 2);
        assert_eq!(material_rows(&widths, 248.), 3);
        assert_eq!(material_rows(&widths, 156.), 4);
        assert_eq!(material_rows(&widths, 55.), 7);
        widths[3] = 155.;
        assert_eq!(material_rows(&widths, 568.), 2);
    }

    #[test]
    fn palettes_and_density_can_be_found_by_display_name() {
        for (_, name) in crate::theme::choices() {
            assert!(cat_matches(Cat::Appearance, name));
            assert!(search_theme(name));
        }
        for profile in Density::ALL {
            assert!(cat_matches(Cat::Appearance, profile.label()));
            assert!(search_density(profile.hint()));
        }
        assert!(cat_matches(Cat::Appearance, motion_tip()));
    }

    #[test]
    fn every_displayed_finish_is_searchable() {
        for material in Material::ALL {
            assert!(cat_matches(Cat::Appearance, material.label()));
            assert!(search_material(material.label()));
        }
    }

    #[test]
    fn the_aurora_preview_is_clickable_on_narrow_and_wide_pages() {
        for width in [275., 760.] {
            let ctx = egui::Context::default();
            crate::theme::load_fonts(&ctx);
            let frame = |events| {
                let raw = egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(pos2(0., 0.), vec2(width, 600.))),
                    events,
                    ..Default::default()
                };
                let mut picked = None;
                let out = ctx.run(raw, |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        picked = material_picker(ui, Material::Satin);
                    });
                });
                (out, picked)
            };
            let (rendered, initial) = frame(vec![]);
            assert!(initial.is_none());
            let center = rendered
                .shapes
                .iter()
                .find_map(|s| match &s.shape {
                    Shape::Text(text) if text.galley.text() == Material::Aurora.label() => Some(text.pos + text.galley.size() * 0.5),
                    _ => None,
                })
                .expect("Aurora swatch");
            let button = |pressed| egui::Event::PointerButton {
                pos: center,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            };
            frame(vec![egui::Event::PointerMoved(center), button(true)]);
            assert_eq!(frame(vec![button(false)]).1, Some(Material::Aurora));
        }
    }
}
