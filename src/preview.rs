use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::OnceLock;

use eframe::egui;

use crate::compareview::{CmpEvt, CompareView};
use crate::i18n::{t, tf};
use crate::shellint::{self, Req};
use crate::theme;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Mode {
    Workbench,
    Serial,
    Compare,
}

static MODE: OnceLock<Mode> = OnceLock::new();
const STORAGE_ID: &str = if cfg!(feature = "ux-preview") { "QCCOM-Preview" } else { "QCCOM-Tools" };
const PORTABLE_DIR: &str = if cfg!(feature = "ux-preview") { "qccom-preview-data" } else { "qccom-tools-data" };

pub(crate) fn mode() -> Option<Mode> {
    MODE.get().copied()
}

pub(crate) fn is_workbench() -> bool {
    matches!(mode(), None | Some(Mode::Workbench))
}

impl Mode {
    fn directory(self) -> &'static str {
        match self {
            Self::Workbench => "workbench",
            Self::Serial => "serial",
            Self::Compare => "compare",
        }
    }

    pub(crate) fn base_port(self) -> u16 {
        match self {
            Self::Workbench => 31200,
            Self::Serial => 32300,
            Self::Compare => 33400,
        }
    }

    fn argument(self) -> &'static str {
        match self {
            Self::Workbench => "--workbench",
            Self::Serial => "--serial-window",
            Self::Compare => "--compare-window",
        }
    }
}

pub(crate) fn data_dir() -> Option<PathBuf> {
    mode()?;
    let root = portable_location()
        .filter(|p| p.is_dir())
        .or_else(|| eframe::storage_dir(STORAGE_ID))
        .unwrap_or_else(|| std::env::temp_dir().join(STORAGE_ID));
    Some(instance_directory(&root))
}

pub(crate) fn portable_location() -> Option<PathBuf> {
    mode()?;
    let exe = std::env::current_exe().ok()?;
    Some(exe.parent()?.join(PORTABLE_DIR))
}

pub(crate) fn instance_directory(root: &Path) -> PathBuf {
    root.join(mode().unwrap_or(Mode::Workbench).directory()).join(crate::instance().to_string())
}

pub(crate) fn spawn(mode: Mode) -> std::io::Result<()> {
    Command::new(std::env::current_exe()?).arg(mode.argument()).spawn()?;
    Ok(())
}

fn open_in_workbench(path: &Path) -> std::io::Result<()> {
    Command::new(std::env::current_exe()?).arg(Mode::Workbench.argument()).arg("--file").arg(path).spawn()?;
    Ok(())
}

pub(crate) fn run(mut args: Vec<String>, explorer: Option<Req>) -> eframe::Result {
    let mut launch = Mode::Workbench;
    args.retain(|arg| {
        launch = match arg.as_str() {
            "--workbench" => Mode::Workbench,
            "--serial-window" => Mode::Serial,
            "--compare-window" => Mode::Compare,
            _ => return true,
        };
        false
    });
    let _ = MODE.set(launch);
    crate::i18n::apply("auto");
    crate::reclaim_updated_slot(&args);
    let startup = explorer.map_or_else(|| shellint::parse_args(&args), |pair| vec![pair]);
    if launch == Mode::Workbench && shellint::should_forward(&args, &startup) && shellint::forward(&startup) {
        return Ok(());
    }
    let dir = crate::data_dir();
    std::fs::create_dir_all(&dir).map_err(|e| eframe::Error::AppCreation(Box::new(e)))?;
    let n = crate::instance();
    #[cfg(windows)]
    if n == 1 && launch == Mode::Workbench {
        shellint::upgrade_associations();
    }
    crate::diagnostics::init(dir.clone(), n);
    let name = match launch {
        Mode::Workbench => tf("QCCOM 预览版", &[]),
        Mode::Serial => format!("QCCOM · {}", t("独立串口调试")),
        Mode::Compare => format!("QCCOM · {}", t("独立文件比较")),
    };
    let title = if n == 1 { name } else { format!("{name} ({n})") };
    let size = match launch {
        Mode::Workbench => crate::window::DEFAULT_SIZE,
        Mode::Serial => [900.0, 620.0],
        Mode::Compare => [1140.0, 730.0],
    };
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title(title)
            .with_icon(crate::icon())
            .with_inner_size(size)
            .with_maximized(launch == Mode::Workbench)
            .with_min_inner_size([480.0, 370.0]),
        persistence_path: Some(dir.join("app.ron")),
        persist_window: launch == Mode::Compare,
        ..Default::default()
    };
    eframe::run_native(
        STORAGE_ID,
        options,
        Box::new(move |cc| {
            crate::ime::install();
            if launch == Mode::Compare {
                Ok(Box::new(CompareWindow::new(cc, startup)))
            } else {
                Ok(Box::new(crate::app::App::new(cc, args, startup)))
            }
        }),
    )
}

struct CompareWindow {
    view: CompareView,
    message: Option<(String, egui::Color32)>,
    close_anyway: bool,
}

impl CompareWindow {
    fn new(cc: &eframe::CreationContext<'_>, startup: Vec<Req>) -> Self {
        let settings = cc.storage.and_then(|storage| eframe::get_value(storage, eframe::APP_KEY)).unwrap_or_default();
        theme::set_font_preferences(&cc.egui_ctx, &theme::FontSettings::default());
        theme::apply(&cc.egui_ctx, 13.0, theme::resolve("system", &cc.egui_ctx));
        let mut view = CompareView::new(settings);
        for req in startup {
            match req {
                Req::Pair(a, b) => view.open(&a, &b, None),
                Req::Open(path) | Req::Compare(path) | Req::Project(path) => view.drop_files(vec![path]),
                Req::Activate => {}
            }
        }
        Self {
            view,
            message: None,
            close_anyway: false,
        }
    }
}

impl eframe::App for CompareWindow {
    fn raw_input_hook(&mut self, _: &egui::Context, raw: &mut egui::RawInput) {
        crate::ime::drop_ime_keys(&mut raw.events);
    }

    fn save(&mut self, storage: &mut dyn eframe::Storage) {
        eframe::set_value(storage, eframe::APP_KEY, &self.view.s);
    }

    fn update(&mut self, ctx: &egui::Context, frame: &mut eframe::Frame) {
        crate::titlebar::apply(frame, !theme::is_light(), theme::BG0(), theme::TEXT(), theme::LINE());
        if ctx.input(|i| i.viewport().close_requested()) && self.view.has_unsaved() && !self.close_anyway {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.close_anyway = true;
            self.message = Some((t("比较页有未保存的修改；再关一次会直接退出").into(), theme::WARN()));
        }
        if let Some((message, color)) = &self.message {
            egui::TopBottomPanel::bottom("compare-status").show(ctx, |ui| {
                ui.colored_label(*color, message);
            });
        }
        let paths = ctx.input(|i| i.raw.dropped_files.iter().filter_map(|item| item.path.clone()).collect());
        self.view.drop_files(paths);
        self.view.ui(ctx);
        for event in std::mem::take(&mut self.view.events) {
            match event {
                CmpEvt::Toast(message, color) => self.message = Some((message, color)),
                CmpEvt::OpenFile(path, _) => {
                    if let Err(err) = open_in_workbench(&path) {
                        self.message = Some((err.to_string(), theme::ERR()));
                    }
                }
            }
        }
    }
}
