//! File-local lexical rename. No scope inference or cross-file changes.
use super::*;

const RESERVED: &str = "alignas alignof and and_eq asm auto bitand bitor bool break case catch char char8_t char16_t char32_t class compl concept const consteval constexpr constinit const_cast continue co_await co_return co_yield decltype default delete do double dynamic_cast else enum explicit export extern false float for friend goto if inline int long mutable namespace new noexcept not not_eq nullptr operator or or_eq private protected public register reinterpret_cast requires restrict return short signed sizeof static static_assert static_cast struct switch template this thread_local throw true try typedef typeid typename typeof typeof_unqual union unsigned using virtual void volatile wchar_t while xor xor_eq _Alignas _Alignof _Atomic _BitInt _Bool _Complex _Decimal128 _Decimal32 _Decimal64 _Generic _Imaginary _Noreturn _Static_assert _Thread_local";

fn valid(s: &str) -> bool {
    !s.is_empty() && !s.as_bytes()[0].is_ascii_digit() && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_') && !RESERVED.split_ascii_whitespace().any(|w| w == s)
}

fn supported(d: &Doc) -> bool {
    d.textual()
        && !d.show_special
        && d.lang == Lang::C
        && d.path
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| highlight::EMBEDDED_TYPES.iter().any(|(lang, exts)| *lang == Lang::C && exts.iter().any(|x| x.eq_ignore_ascii_case(e))))
}

fn stale() -> &'static str {
    t("文件或草稿已变化，请重新预览。")
}

pub(super) struct Preview {
    path: PathBuf,
    version: u64,
    editor: egui::Id,
    disk: crate::history::Hash,
    draft: String,
    old: String,
    new: String,
    hits: Vec<(usize, bool)>,
    focus: bool,
    collision: bool,
}

impl Preview {
    fn create(d: &Doc) -> Result<Self, &'static str> {
        let bad = t("请在 C/C++ 代码中的标识符上操作。");
        let limit = t("重命名预览支持 1 MiB 以内的文件和最多 512 处匹配。");
        if !supported(d) || d.ed.sels.len() != 1 {
            return Err(bad);
        }
        if d.ext_changed || d.missing || d.format_job.is_some() {
            return Err(stale());
        }
        if d.buf.text.len() > 1024 * 1024 {
            return Err(limit);
        }
        let selection = d.ed.primary_sel().range();
        let (a, b, name) = d.word_at(d.ed.head()).ok_or(bad)?;
        if !valid(name) || (!selection.is_empty() && selection != (a..b)) {
            return Err(bad);
        }
        let mut hits = Vec::new();
        c_indent::visit_identifiers(&d.buf.text, |at, w| {
            if w == name && hits.len() <= 512 {
                hits.push((at, true))
            }
        });
        if hits.len() > 512 {
            return Err(limit);
        }
        if !hits.iter().any(|&(at, _)| at == a) {
            return Err(bad);
        }
        Ok(Self {
            path: d.path.clone(),
            version: d.buf.ver,
            editor: d.ed.id,
            disk: d.saved_hash.clone(),
            draft: d.buf.text.clone(),
            old: name.to_owned(),
            new: String::new(),
            hits,
            focus: true,
            collision: false,
        })
    }

    fn current(&self, d: &Doc) -> bool {
        self.editor == d.ed.id && self.path == d.path && self.version == d.buf.ver && self.disk == d.saved_hash && supported(d) && !d.ext_changed && !d.missing && d.format_job.is_none()
    }

    fn apply(&self, d: &mut Doc, now: f64) -> Result<usize, String> {
        if !self.current(d) || self.draft != d.buf.text {
            return Err(stale().to_owned());
        }
        if !valid(&self.new) || self.new == self.old || !self.hits.iter().any(|h| h.1) {
            return Err(t("使用英文字母、数字或下划线，不能以数字开头或使用关键字。").to_string());
        }
        d.verify_saved()?;
        let edits: Vec<_> = self.hits.iter().filter(|h| h.1).map(|&(at, _)| (at..at + self.old.len(), self.new.clone())).collect();
        let count = edits.len();
        d.ed.replace_ranges(&mut d.buf, edits, now);
        d.syms_stale = Some(now);
        d.edited_at = Some(now);
        Ok(count)
    }

    fn draw(&mut self, ui: &mut Ui, d: &Doc) -> Option<bool> {
        let screen = ui.ctx().screen_rect();
        ui.set_width((screen.width() - 60.).clamp(190., 620.));
        ui.heading(t("重命名标识符…"));
        ui.add(egui::Label::new(d.rel.as_str()).truncate()).on_hover_text(self.path.display().to_string());
        ui.weak(t("仅当前文件的同名标识符，不区分作用域。跳过注释、字符串、预处理指令和续行。"));
        ui.horizontal(|ui| {
            ui.add_sized([ui.available_width() * 0.34, 24.], egui::Label::new(RichText::new(&self.old).monospace().color(WARN())).truncate());
            ui.label("→");
            let edit = ui.add(
                egui::TextEdit::singleline(&mut self.new)
                    .font(egui::TextStyle::Monospace)
                    .hint_text(t("新名字"))
                    .char_limit(128)
                    .desired_width(ui.available_width()),
            );
            if edit.changed() {
                self.collision = false;
                if valid(&self.new) && self.new != self.old {
                    c_indent::visit_identifiers(&self.draft, |_, word| self.collision |= word == self.new);
                }
            }
            if std::mem::take(&mut self.focus) {
                edit.request_focus();
            }
        });
        let ok = valid(&self.new) && self.new != self.old;
        if !valid(&self.new) {
            ui.weak(t("使用英文字母、数字或下划线，不能以数字开头或使用关键字。"));
        } else if ok && self.collision {
            ui.colored_label(WARN(), t("新名字在文件中已存在，请核对作用域。"));
        }
        ui.horizontal_wrapped(|ui| {
            for (label, on) in [(t("全选"), true), (t("全不选"), false)] {
                if ui.button(label).clicked() {
                    for h in &mut self.hits {
                        h.1 = on
                    }
                }
            }
        });
        let row = ui.spacing().interact_size.y.max(24.);
        egui::ScrollArea::vertical()
            .max_height((screen.height() - 310.).clamp(64., 355.))
            .show_rows(ui, row, self.hits.len(), |ui, rows| {
                for i in rows {
                    let (at, on) = &mut self.hits[i];
                    let line = d.buf.line_of(*at);
                    let left = &self.draft[d.buf.start(line)..*at];
                    let right = &self.draft[*at + self.old.len()..d.buf.end(line)];
                    let start = left.char_indices().rev().nth(22).map_or(0, |x| x.0);
                    let suffix = right.char_indices().nth(45).map_or(right.len(), |x| x.0);
                    let mut job = egui::text::LayoutJob::default();
                    let mut append = |s: &str, color| {
                        job.append(
                            s,
                            0.,
                            egui::TextFormat {
                                font_id: FontId::monospace(12.5),
                                color,
                                ..Default::default()
                            },
                        )
                    };
                    append(&format!("{}:{}   ", line + 1, left.chars().count() + 1), TEXT3());
                    append(&left[start..], TEXT2());
                    if *on && ok {
                        append(&self.new, OK());
                    } else {
                        append(&self.old, WARN());
                    }
                    append(&right[..suffix], TEXT2());
                    ui.horizontal(|ui| {
                        ui.checkbox(on, "");
                        if ui.add(egui::Label::new(job).truncate().sense(Sense::click())).clicked() {
                            *on = !*on
                        }
                    });
                }
            });
        let count = self.hits.iter().filter(|h| h.1).count();
        ui.horizontal_wrapped(|ui| {
            ui.monospace(format!("{count} / {}", self.hits.len()));
            if ui.add_enabled(ok && count > 0, egui::Button::new(t("应用"))).clicked() {
                Some(true)
            } else if ui.button(t("取消")).clicked() {
                Some(false)
            } else {
                None
            }
        })
        .inner
    }
}

impl CodeView {
    pub(super) fn rename_menu(&mut self, ui: &mut Ui) {
        if let Some(d) = self.tabs.get(self.active).filter(|d| supported(d)) {
            if crate::app::menu_item(ui, t("重命名标识符…"), "C/C++") {
                match Preview::create(d) {
                    Ok(p) => self.rename = Some(p),
                    Err(e) => self.toast(e, WARN()),
                }
                ui.close_menu();
            }
        }
    }

    pub(super) fn rename_ui(&mut self, ctx: &egui::Context) {
        let Some(mut pending) = self.rename.take() else { return };
        let Some(d) = self.tabs.get_mut(self.active).filter(|d| pending.current(d) && pending.draft == d.buf.text) else {
            self.toast(stale(), WARN());
            return;
        };
        let modal = egui::Modal::new(egui::Id::new("identifier-rename")).show(ctx, |ui| pending.draw(ui, d));
        if modal.inner == Some(true) {
            let result = pending.apply(d, ctx.input(|i| i.time));
            d.ed.focus_req = true;
            match result {
                Ok(n) => {
                    self.update_find();
                    self.toast(tf("已重命名 {} 处，可一次撤销。", &[&n]), OK())
                }
                Err(e) => self.toast(e, WARN()),
            }
        } else if modal.inner == Some(false) || modal.should_close() {
            d.ed.focus_req = true;
        } else {
            self.rename = Some(pending);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identifiers_skip_literals_comments_directives_and_splices() {
        let text = r###"#include <pin.h>
#define pin pin
pin(pin); other_pin(); pin2(); 中文pin++;
const char *name = "pin \" pin"; auto c = 'pin';
auto example = u8R"tag("pin"
/* pin */ pin )tag"; /* pin
pin */ pin++;
// pin \
pin
/\
/ pin
"pin"pin; pin;
"###;
        let mut hits = Vec::new();
        c_indent::visit_identifiers(text, |i, w| {
            if w == "pin" {
                hits.push(i)
            }
        });
        let first = text.find("pin(pin)").unwrap();
        assert_eq!(hits, [first, first + 4, text.find("*/ pin++").unwrap() + 3, text.rfind("pin;").unwrap()]);
        for s in ["", "int", "class", "3v", "f()", "a b", "bool", "constexpr", "co_return", "_Atomic"] {
            assert!(!valid(s), "{s}");
        }
        assert!(valid("_gpio12"));
    }

    #[test]
    fn selective_rename_preserves_unsaved_edits_and_undo_restores_the_draft() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("driver.cpp");
        let original = "int pin;\r\npin += pin; // pin\r\n";
        std::fs::write(&path, original).unwrap();
        let mut d = Doc::load(&path, dir.path()).unwrap();
        d.ed.replace_ranges(&mut d.buf, vec![(0..0, "/* 草稿 */ ".into())], 1.);
        let draft = d.buf.text.clone();
        let first = draft.find("pin").unwrap();
        d.ed.select(first, first + 3);
        let mut r = Preview::create(&d).unwrap();
        assert_eq!(r.hits.len(), 3);
        r.hits[1].1 = false;
        r.new = "return".into();
        assert!(r.apply(&mut d, 2.).is_err());
        r.new = "gpio_pin".into();
        assert_eq!(r.apply(&mut d, 2.).unwrap(), 2);
        assert_eq!(d.buf.text, "/* 草稿 */ int gpio_pin;\npin += gpio_pin; // pin\n");
        assert_eq!(std::fs::read_to_string(&path).unwrap(), original);
        assert!(d.ed.undo(&mut d.buf));
        assert_eq!(d.buf.text, draft);
        assert!(d.dirty());
        assert!(r.apply(&mut d, 3.).is_err());
    }

    #[test]
    fn preview_rejects_non_code_positions_and_concurrent_disk_changes() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("driver.c");
        let src = "int led; // led\n";
        std::fs::write(&path, src).unwrap();
        let mut d = Doc::load(&path, dir.path()).unwrap();
        d.ed.select(12, 12);
        assert!(Preview::create(&d).is_err());
        d.ed.select(4, 4);
        let mut r = Preview::create(&d).unwrap();
        r.new = "light".into();
        std::fs::write(&path, "int ext; // ext\n").unwrap();
        assert!(r.apply(&mut d, 3.).is_err());
        assert_eq!(d.buf.text, src);
        assert!(d.ext_changed);
    }
}
