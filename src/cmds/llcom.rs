//! LLCOM exports a single quick-send list as a JSON array (*.lclst).
//! Format: chenxuuu/llcom@ac7cc26, MainWindow.QuickSendExportButton_Click,
//! Model/ToSendData.cs and Tools/Global.cs (Hex2Byte).
use super::*;
use std::{collections::HashSet, fs::File, io::Read, path::Path};

const MAX_BYTES: usize = 1024 * 1024;

#[derive(Deserialize)]
struct Row {
    text: Option<String>,
    hex: bool,
    commit: Option<String>,
    #[serde(rename = "recvScriptPath")]
    script: Option<String>,
}

pub(super) struct Preview {
    filename: String,
    commands: Vec<QuickCmd>,
    duplicates: usize,
    skipped: usize,
    scripts: usize,
}

impl Preview {
    pub(super) fn open(path: &Path, existing: &[QuickCmd]) -> Result<Self, String> {
        let mut bytes = Vec::new();
        File::open(path).and_then(|f| f.take((MAX_BYTES + 1) as u64).read_to_end(&mut bytes)).map_err(|e| e.to_string())?;
        if bytes.len() > MAX_BYTES {
            return Err(t("命令表超过 1 MiB").into());
        }
        Self::parse(&path.file_name().unwrap_or_default().to_string_lossy(), &bytes, existing)
    }

    fn parse(filename: &str, bytes: &[u8], existing: &[QuickCmd]) -> Result<Self, String> {
        let rows: Vec<Row> = serde_json::from_slice(bytes.strip_prefix(&[0xef, 0xbb, 0xbf]).unwrap_or(bytes)).map_err(|e| e.to_string())?;
        let mut result = Self {
            filename: filename.into(),
            commands: Vec::new(),
            duplicates: 0,
            skipped: 0,
            scripts: 0,
        };
        // Name, mode and exact payload are significant. Only compare existing
        // commands with the same destination and line-ending behavior.
        let mut seen: HashSet<(String, bool, String)> = existing
            .iter()
            .filter(|c| c.target.is_none() && (c.hex || c.ending == Some(LineEnding::None)))
            .map(|c| (c.name.clone(), c.hex, c.payload.clone()))
            .collect();
        for (i, row) in rows.into_iter().enumerate() {
            let mut payload = row.text.unwrap_or_default();
            if row.hex {
                // LLCOM strips non-hex characters and discards a trailing nibble.
                // Normalize to the same complete bytes before handing off to Qccom.
                let digits: Vec<u8> = payload.bytes().filter(u8::is_ascii_hexdigit).collect();
                payload.clear();
                for pair in digits.chunks_exact(2) {
                    if !payload.is_empty() {
                        payload.push(' ');
                    }
                    payload.push(pair[0].to_ascii_uppercase() as char);
                    payload.push(pair[1].to_ascii_uppercase() as char);
                }
            }
            if payload.is_empty() {
                result.skipped += 1;
                continue;
            }
            let name = row.commit.filter(|s| !s.trim().is_empty()).unwrap_or_else(|| format!("LLCOM #{}", i + 1));
            if !seen.insert((name.clone(), row.hex, payload.clone())) {
                result.duplicates += 1;
                continue;
            }
            if row.script.is_some_and(|s| !s.is_empty()) {
                result.scripts += 1;
            }
            result.commands.push(QuickCmd {
                name,
                payload,
                hex: row.hex,
                ending: Some(LineEnding::None),
                target: None,
            });
        }
        Ok(result)
    }

    pub(super) fn ui(&self, ui: &mut egui::Ui, group: &str) -> Option<bool> {
        ui.heading(t("导入 LLCOM 命令表"));
        ui.label(tf("{} → {}", &[&self.filename, &group]));
        ui.label(tf(
            "待追加 {}，重复 {}，空数据 {}，含接收脚本 {}",
            &[&self.commands.len(), &self.duplicates, &self.skipped, &self.scripts],
        ));
        ui.label(t("仅导入命令数据。文本使用当前编码，无额外换行；脚本和全局设置不导入。"));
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
                ui.add(egui::Label::new(format!("{kind}   {}   {sample}", c.name)).truncate()).on_hover_text(&c.payload);
            }
        });
        choice
    }

    pub(super) fn append(self, group: &mut CmdGroup) {
        group.cmds.extend(self.commands);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn import_preserves_wire_bytes_order_and_skips_duplicates() {
        let src = br#"[{"id":1,"text":"hi\r\n","hex":false,"commit":"line","recvScriptPath":"listen"},
                        {"id":2,"text":"aa-01:0d 0a f","hex":true,"commit":null},
                        {"text":"hi\r\n","hex":false,"commit":"line"},
                        {"text":null,"hex":false}]"#;
        let mut group = CmdGroup::default();
        let preview = Preview::parse("commands.lclst", src, &group.cmds).unwrap();
        assert_eq!((preview.commands.len(), preview.duplicates, preview.skipped, preview.scripts), (2, 1, 1, 1));
        assert!(group.cmds.is_empty());
        preview.append(&mut group);
        assert_eq!(group.cmds[0].bytes(Encoding::Utf8, LineEnding::CrLf).unwrap(), b"hi\r\n");
        assert_eq!(group.cmds[1].bytes(Encoding::Utf8, LineEnding::CrLf).unwrap(), [0xaa, 1, 13, 10]);
        assert_eq!(Preview::parse("commands.lclst", src, &group.cmds).unwrap().duplicates, 3);
        assert!(Preview::parse("settings.json", br#"{"quickSendList":[]}"#, &[]).is_err());
    }
}
