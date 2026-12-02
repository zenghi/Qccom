//! Shared file limits, text decoding and append-only command-list preview.
use super::*;
use std::{fs::File, io::Read, path::Path};

const MAX_BYTES: usize = 1024 * 1024;

pub(super) struct Preview {
    pub(super) source: &'static str,
    pub(super) details: Vec<String>,
    pub(super) filename: String,
    pub(super) commands: Vec<QuickCmd>,
    pub(super) duplicates: usize,
    pub(super) skipped: usize,
    pub(super) scripts: usize,
}

pub(super) fn read_file(path: &Path) -> Result<Vec<u8>, String> {
    let mut bytes = Vec::new();
    File::open(path).and_then(|f| f.take((MAX_BYTES + 1) as u64).read_to_end(&mut bytes)).map_err(|e| e.to_string())?;
    if bytes.len() > MAX_BYTES {
        return Err(t("命令表超过 1 MiB").into());
    }
    Ok(bytes)
}
impl Preview {
    pub(super) fn ui(&self, ui: &mut egui::Ui, group: &str) -> Option<bool> {
        ui.heading(format!("{} · {}", t("导入命令表"), self.source));
        ui.label(tf("{} → {}", &[&self.filename, &group]));
        if self.source == "LLCOM" {
            ui.label(tf(
                "待追加 {}，重复 {}，空数据 {}，含接收脚本 {}",
                &[&self.commands.len(), &self.duplicates, &self.skipped, &self.scripts],
            ));
            ui.label(t("仅导入命令数据。文本使用当前编码，无额外换行；脚本和全局设置不导入。"));
        } else {
            ui.label(tf("待追加 {}，重复 {}，跳过 {}", &[&self.commands.len(), &self.duplicates, &self.skipped]));
            ui.label(t("仅追加命令；串口设置、校验和自动发送状态不导入。"));
        }
        if !self.details.is_empty() {
            ui.collapsing(t("跳过的条目"), |ui| {
                egui::ScrollArea::vertical().id_salt("import_details").max_height(120.0).show(ui, |ui| {
                    for detail in &self.details {
                        ui.label(detail);
                    }
                });
            });
        }
        let mut choice = None;
        ui.horizontal_wrapped(|ui| {
            if ui.add_enabled(!self.commands.is_empty(), egui::Button::new(t("追加到当前组"))).clicked() {
                choice = Some(true);
            }
            if ui.button(t("取消")).clicked() {
                choice = Some(false);
            }
        });
        egui::ScrollArea::vertical().show_rows(ui, 24.0, self.commands.len(), |ui, rows| {
            for i in rows {
                let c = &self.commands[i];
                let kind = if c.hex { "HEX" } else { "TXT" };
                let sample: String = c.payload.chars().take(72).map(|ch| if ch.is_control() { '·' } else { ch }).collect();
                let delay = c.interval_ms.map(|v| format!(" · {v} ms")).unwrap_or_default();
                let enc = c.encoding.map(|v| v.name()).unwrap_or("");
                let ending = if c.hex { "" } else { c.ending.map_or("", |e| e.name()) };
                ui.add(egui::Label::new(format!("{kind} {enc} {ending}{delay}   {}   {sample}", c.name)).truncate())
                    .on_hover_text(&c.payload);
            }
        });
        choice
    }

    pub(super) fn append(self, group: &mut CmdGroup) {
        group.cmds.extend(self.commands);
    }
}

pub(super) fn decode(bytes: &[u8]) -> Result<std::borrow::Cow<'_, str>, String> {
    use encoding_rs::{Encoding as FileEncoding, GBK, UTF_8};
    let unsupported = || t("无法识别命令表编码").to_owned();
    let text = if let Some((encoding, bom_len)) = FileEncoding::for_bom(bytes) {
        encoding.decode_without_bom_handling_and_without_replacement(&bytes[bom_len..]).ok_or_else(unsupported)?
    } else {
        UTF_8
            .decode_without_bom_handling_and_without_replacement(bytes)
            .or_else(|| GBK.decode_without_bom_handling_and_without_replacement(bytes))
            .ok_or_else(unsupported)?
    };
    if text.contains('\0') {
        return Err(unsupported());
    }
    Ok(text)
}
