use super::*;
use crate::toolbox::fault::{self, Report};
use std::sync::mpsc::{self, Receiver, TryRecvError};

#[derive(Default)]
pub(super) struct FaultUi {
    path: String,
    log: String,
    pending: Option<Receiver<Result<Report, String>>>,
    result: Option<Result<Report, String>>,
}

impl FaultUi {
    pub(super) fn set_path(&mut self, path: String) {
        self.path = path;
        self.result = None;
        self.pending = None;
    }
}

impl App {
    pub(super) fn tb_fault(&mut self, ui: &mut egui::Ui) {
        ui.heading(t("崩溃地址定位"));
        ui.label(t("选择与设备上运行的固件相同的 Cortex-M ELF，粘贴一次异常的寄存器日志。"));
        let recent = if ui.button(t("读取所选串口最近 200 行接收日志")).clicked() {
            Some(self.with_session(self.serial_sidebar_slot(), |app| {
                let total = app.buf.total();
                (total.saturating_sub(200).max(app.buf.dropped)..total)
                    .filter_map(|id| app.buf.get(id))
                    .filter(|line| line.dir == Dir::Rx)
                    .map(|line| line.plain.as_str())
                    .collect::<Vec<_>>()
                    .join("\n")
            }))
        } else {
            None
        };
        let state = &mut self.tb.z.fault;
        let mut changed = file_pick(ui, "ELF", &mut state.path, &["elf", "axf", "out"], false);
        if let Some(text) = recent {
            state.log = text;
            changed = true;
        }
        changed |= ui
            .add(
                egui::TextEdit::multiline(&mut state.log)
                    .desired_rows(6)
                    .desired_width(f32::INFINITY)
                    .hint_text("HardFault\nPC = 0x08001234  LR = 0x08001109"),
            )
            .changed();
        if changed {
            state.pending = None;
            state.result = None;
        }
        if ui
            .add_enabled(
                state.pending.is_none() && !state.path.trim().is_empty() && !state.log.trim().is_empty(),
                egui::Button::new(t("定位地址")),
            )
            .clicked()
        {
            let path = PathBuf::from(state.path.trim());
            let log = state.log.clone();
            let (send, recv) = mpsc::channel();
            let ctx = ui.ctx().clone();
            state.result = None;
            state.pending = Some(recv);
            std::thread::spawn(move || {
                let _ = send.send(fault::resolve(&path, &log));
                ctx.request_repaint();
            });
        }
        if let Some(pending) = &state.pending {
            match pending.try_recv() {
                Ok(result) => {
                    state.result = Some(result);
                    state.pending = None;
                }
                Err(TryRecvError::Disconnected) => {
                    state.result = Some(Err(t("解析任务意外结束").into()));
                    state.pending = None;
                }
                Err(TryRecvError::Empty) => {
                    ui.spinner();
                }
            }
        }
        let mut jump = None;
        match &state.result {
            Some(Err(e)) => {
                ui.colored_label(WARN(), e);
            }
            Some(Ok(report)) => {
                ui.separator();
                ui.label(format!("ELF SHA-256  {}", report.digest));
                ui.label(t("请与发布产物核对指纹。PC 表示日志记录的指令位置；LR 是返回地址。异常根因仍需结合故障寄存器和上下文判断。"));
                for frame in &report.frames {
                    ui.horizontal_wrapped(|ui| {
                        ui.monospace(format!("{}  0x{:08x}", frame.register, frame.raw));
                        if let Some(address) = frame.address {
                            if address != frame.raw {
                                ui.monospace(format!("→ 0x{address:08x}"));
                            }
                        }
                        ui.label(&frame.detail);
                        if let Some((file, line)) = &frame.source {
                            if ui.link(format!("{file}:{line}")).clicked() {
                                jump = Some((file.clone(), *line));
                            }
                        }
                    });
                }
                ui.label(&report.note);
            }
            None => {}
        }
        if let Some((file, line)) = jump {
            let path = PathBuf::from(&file);
            let local = if path.is_absolute() {
                Some(path)
            } else {
                self.code
                    .root()
                    .map(|root| root.join(&path))
                    .filter(|p| p.is_file())
                    .or_else(|| std::path::Path::new(&state.path).parent().map(|dir| dir.join(path)))
            };
            if let Some(p) = local.filter(|p| p.is_file()) {
                self.set_page(Page::Code);
                self.code.open_file(&p, Some((line - 1, None)));
            } else {
                self.toast(tf("找不到文件：{}", &[&file]), WARN());
            }
        }
    }
}
