//! ATK-XCOM v2.6 offers CSV export. The official v3.0 guide shows a table
//! with selection, command and description and separate global HEX/newline
//! switches. Let the user confirm the actual columns and those global options.
//! https://www.openedv.com/docs/tool/ruanjian/ATK-XCOM.html
use super::{
    import::{decode, read_file, Preview},
    *,
};
use std::path::Path;

pub(super) struct TableImport {
    filename: String,
    rows: Vec<Vec<String>>,
    columns: usize,
    header: bool,
    command: Option<usize>,
    description: Option<usize>,
    hex: bool,
    ending: LineEnding,
    encoding: Encoding,
    interval_ms: Option<u32>,
}

impl TableImport {
    pub(super) fn open(path: &Path) -> Result<Self, String> {
        Self::parse(&path.file_name().unwrap_or_default().to_string_lossy(), &read_file(path)?)
    }

    fn parse(filename: &str, bytes: &[u8]) -> Result<Self, String> {
        let text = decode(bytes)?;
        let first = text.lines().next().unwrap_or("");
        let separator = if first.contains('\t') || filename.to_ascii_lowercase().ends_with(".tsv") { '\t' } else { ',' };
        let (rows, unclosed) = crate::compare::table::delimited_rows(&text, separator);
        let columns = rows.iter().map(Vec::len).max().unwrap_or(0);
        if unclosed || rows.is_empty() || rows.len() > 4096 || !(1..=64).contains(&columns) {
            return Err(t("命令表无效或超出范围（4096 行、64 列）").into());
        }
        let command = rows[0].iter().position(|s| s.trim() == "指令");
        let description = rows[0].iter().position(|s| s.trim() == "描述");
        Ok(Self {
            filename: filename.into(),
            rows,
            columns,
            header: command.is_some(),
            command,
            description,
            hex: false,
            ending: LineEnding::None,
            encoding: Encoding::Gbk,
            interval_ms: None,
        })
    }

    pub(super) fn ui(&mut self, ui: &mut egui::Ui) -> Option<bool> {
        ui.heading(format!("XCOM · {}", self.filename));
        ui.label(t("按原工具的发送设置选择列、模式与行尾。"));
        ui.checkbox(&mut self.header, t("首行为表头"));
        for (id, label, column) in [("cmd_column", t("指令列"), &mut self.command), ("desc_column", t("描述列"), &mut self.description)] {
            ui.horizontal(|ui| {
                ui.label(label);
                egui::ComboBox::from_id_salt(id)
                    .selected_text(column.map_or_else(|| t("选择").to_string(), |i| format!("#{}", i + 1)))
                    .show_ui(ui, |ui| {
                        ui.selectable_value(column, None, t("无"));
                        for i in 0..self.columns {
                            let sample = self.rows[0].get(i).map(|s| s.chars().take(32).collect::<String>()).unwrap_or_default();
                            ui.selectable_value(column, Some(i), format!("#{}  {sample}", i + 1));
                        }
                    });
            });
        }
        ui.horizontal_wrapped(|ui| {
            ui.checkbox(&mut self.hex, "HEX");
            ui.add_enabled_ui(!self.hex, |ui| {
                egui::ComboBox::from_id_salt("xcom_encoding").selected_text(self.encoding.name()).show_ui(ui, |ui| {
                    for e in Encoding::ALL {
                        ui.selectable_value(&mut self.encoding, e, e.name());
                    }
                });
                egui::ComboBox::from_id_salt("xcom_ending").selected_text(self.ending.name()).show_ui(ui, |ui| {
                    for e in [LineEnding::None, LineEnding::CrLf, LineEnding::Cr, LineEnding::Lf] {
                        ui.selectable_value(&mut self.ending, e, e.name());
                    }
                });
            });
            let mut custom = self.interval_ms.is_some();
            if ui.checkbox(&mut custom, t("逐条间隔")).changed() {
                self.interval_ms = custom.then_some(200);
            }
            if let Some(ms) = &mut self.interval_ms {
                ui.add(egui::DragValue::new(ms).suffix(" ms"));
            }
        });
        let mut result = None;
        ui.horizontal(|ui| {
            if ui.add_enabled(self.command.is_some() && self.command != self.description, egui::Button::new(t("预览"))).clicked() {
                result = Some(true);
            }
            if ui.button(t("取消")).clicked() {
                result = Some(false);
            }
        });
        egui::ScrollArea::both().show_rows(ui, 22.0, self.rows.len(), |ui, range| {
            for row in &self.rows[range] {
                let sample = row.iter().map(|s| s.chars().take(48).collect::<String>()).collect::<Vec<_>>();
                ui.monospace(sample.join("   │   "));
            }
        });
        result
    }

    pub(super) fn preview(&self, existing: &[QuickCmd]) -> Preview {
        let mut out = Preview {
            source: "XCOM CSV / TSV",
            filename: self.filename.clone(),
            commands: vec![],
            skipped: 0,
            duplicates: 0,
            scripts: 0,
            details: vec![],
        };
        for (index, row) in self.rows.iter().enumerate().skip(usize::from(self.header)) {
            let line = index + 1;
            let payload = self.command.and_then(|c| row.get(c)).cloned().unwrap_or_default();
            if payload.is_empty() || (self.hex && (!payload.is_ascii() || parse_hex(&payload).map_or(true, |b| b.is_empty()))) {
                out.skipped += 1;
                out.details.push(format!("#{line} · {}", t("空数据或无效格式")));
                continue;
            }
            let name = self
                .description
                .and_then(|c| row.get(c))
                .filter(|s| !s.trim().is_empty())
                .cloned()
                .unwrap_or_else(|| format!("XCOM #{line}"));
            let cmd = QuickCmd {
                name,
                payload,
                hex: self.hex,
                ending: Some(if self.hex { LineEnding::None } else { self.ending }),
                encoding: (!self.hex).then_some(self.encoding),
                interval_ms: self.interval_ms,
                target: None,
            };
            if existing.contains(&cmd) || out.commands.contains(&cmd) {
                out.duplicates += 1;
                out.details.push(format!("#{line} · {} · {}", t("重复"), cmd.name));
            } else {
                out.commands.push(cmd);
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn mapped_columns_preserve_quoted_payload_and_first_headerless_row() {
        let mut t = TableImport::parse("buttons.csv", b"1,\"A,B\",first\r\n0,\"C\"\"D\",second\r\n").unwrap();
        assert!(t.command.is_none() && !t.header);
        t.command = Some(1);
        t.description = Some(2);
        t.ending = LineEnding::CrLf;
        let preview = t.preview(&[]);
        assert_eq!(preview.commands[0].bytes(Encoding::Utf8, LineEnding::None).unwrap(), b"A,B\r\n");
        assert_eq!(preview.commands[1].payload, "C\"D");
        let mut t = TableImport::parse("buttons.tsv", "选择\t指令\t描述\n1\tAA 55\t示例".as_bytes()).unwrap();
        assert!(t.header);
        t.hex = true;
        assert_eq!(t.preview(&[]).commands[0].bytes(Encoding::Utf8, LineEnding::CrLf).unwrap(), [0xaa, 0x55]);
        let wide: Vec<u8> = std::iter::once(0xfeffu16).chain("指令,描述\r\nAT,测试".encode_utf16()).flat_map(u16::to_le_bytes).collect();
        let table = TableImport::parse("export.csv", &wide).unwrap();
        assert_eq!(table.preview(&[]).commands[0].name, "测试");
        assert!(TableImport::parse("bad.csv", b"1,\"open").is_err());
    }
}
