use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::OnceLock;

use eframe::egui;

use crate::app::toolbox::{self, Tool};
use crate::compareview::{CmpEvt, CompareView};
use crate::i18n::{t, tf};
use crate::shellint::{self, Req};
use crate::theme;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Mode {
    Workbench,
    Serial,
    Compare,
    Catalog,
    Tool(Tool),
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
    pub(crate) fn parse(arg: &str) -> Option<Self> {
        match arg {
            "--workbench" => Some(Self::Workbench),
            "--serial-window" => Some(Self::Serial),
            "--compare-window" => Some(Self::Compare),
            "--toolbox-window" => Some(Self::Catalog),
            _ => {
                let key = arg.strip_prefix("--tool-window=")?;
                toolbox::groups()
                    .into_iter()
                    .flat_map(|(_, tools)| tools)
                    .copied()
                    .find(|tool| format!("{tool:?}").eq_ignore_ascii_case(key))
                    .map(Self::Tool)
            }
        }
    }

    pub(crate) fn directory(self) -> String {
        match self {
            Self::Workbench => "workbench".into(),
            Self::Serial => "serial".into(),
            Self::Compare => "compare".into(),
            Self::Catalog => "catalog".into(),
            Self::Tool(tool) => format!("tool-{tool:?}").to_ascii_lowercase(),
        }
    }

    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Workbench => "QCCOM",
            Self::Serial => t("独立串口调试"),
            Self::Compare => t("独立文件比较"),
            Self::Catalog => t("工具箱"),
            Self::Tool(tool) => toolbox::tool_text(tool).0,
        }
    }

    pub(crate) fn base_port(self) -> u16 {
        match self {
            Self::Workbench => 31200,
            Self::Serial => 32300,
            Self::Compare => 33400,
            Self::Catalog => 34500,
            Self::Tool(tool) => 35600 + tool as u16 * 512,
        }
    }

    pub(crate) fn argument(self) -> String {
        match self {
            Self::Workbench => "--workbench".into(),
            Self::Serial => "--serial-window".into(),
            Self::Compare => "--compare-window".into(),
            Self::Catalog => "--toolbox-window".into(),
            Self::Tool(tool) => format!("--tool-window={tool:?}").to_ascii_lowercase(),
        }
    }

    pub(crate) fn shortcuts() -> [Mode; 7] {
        let [mqtt, ble, tcp, ssh] = toolbox::MAIN_TOOLS.map(Self::Tool);
        [Self::Serial, mqtt, ble, tcp, ssh, Self::Compare, Self::Catalog]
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

fn launch_window(command: &mut Command) -> std::io::Result<()> {
    let child = command.spawn()?;
    // Reap only our own window on Unix. Blocking the GUI or ignoring SIGCHLD
    // process-wide would interfere with interactive shells and Git commands.
    #[cfg(unix)]
    std::thread::Builder::new().name("qccom-window".into()).stack_size(128 * 1024).spawn(move || {
        let mut child = child;
        let _ = child.wait();
    })?;
    #[cfg(not(unix))]
    drop(child);
    Ok(())
}

pub(crate) fn spawn(mode: Mode) -> std::io::Result<()> {
    launch_window(Command::new(std::env::current_exe()?).arg(mode.argument()))
}

fn open_in_workbench(path: &Path) -> std::io::Result<()> {
    launch_window(Command::new(std::env::current_exe()?).arg(Mode::Workbench.argument()).arg("--file").arg(path))
}

pub(crate) fn run(mut args: Vec<String>, explorer: Option<Req>) -> eframe::Result {
    let mut launch = Mode::Workbench;
    args.retain(|arg| {
        let Some(selected) = Mode::parse(arg) else { return true };
        launch = selected;
        false
    });
    let _ = MODE.set(launch);
    #[cfg(windows)]
    crate::jump::identify(launch);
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
        _ => format!("QCCOM · {}", launch.label()),
    };
    let title = if n == 1 { name } else { format!("{name} ({n})") };
    let size = match launch {
        Mode::Workbench => crate::window::DEFAULT_SIZE,
        Mode::Serial => [900.0, 620.0],
        Mode::Compare => [1140.0, 730.0],
        Mode::Tool(_) | Mode::Catalog => [1060.0, 700.0],
    };
    let options = eframe::NativeOptions {
        renderer: crate::renderer(),
        viewport: egui::ViewportBuilder::default()
            .with_title(title)
            .with_icon(crate::icon())
            .with_inner_size(size)
            .with_maximized(launch == Mode::Workbench)
            .with_min_inner_size([480.0, 370.0]),
        persistence_path: Some(dir.join("app.ron")),
        persist_window: launch != Mode::Workbench,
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
        theme::apply(&cc.egui_ctx, 13.0, &theme::shared_mode());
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

#[test]
fn every_tool_has_a_unique_round_trip_launch_target() {
    use std::collections::HashSet;
    let mut dirs = HashSet::new();
    let mut ports = HashSet::new();
    let tools = toolbox::groups().into_iter().flat_map(|(_, tools)| tools).copied().map(Mode::Tool);
    for mode in [Mode::Workbench, Mode::Serial, Mode::Compare, Mode::Catalog].into_iter().chain(tools) {
        assert!(Mode::parse(&mode.argument()) == Some(mode));
        assert!(dirs.insert(mode.directory()));
        let slots = if matches!(mode, Mode::Tool(_)) { 512 } else { 1024 };
        for n in 1..=slots {
            assert!(ports.insert(mode.base_port() + n));
        }
    }
    assert!(Mode::parse("--tool-window=../mqtt").is_none());
}
