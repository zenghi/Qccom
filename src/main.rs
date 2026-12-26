#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod api;
mod app;
mod askpass;
mod atcmds;
mod bgimg;
mod binview;
mod ble;
mod bridge;
mod capture;
mod checksum;
mod cindex;
mod circuit;
mod circuitview;
mod cmds;
mod codegen;
mod codeview;
mod community;
mod compare;
mod compareview;
mod cpp;
mod diagnostics;
mod editor;
mod git;
mod gitops;
mod gitview;
mod highlight;
mod history;
mod hub;
mod i18n;
mod ime;
#[cfg(windows)]
mod jump;
mod keymap;
mod logbuf;
mod lsp;
mod mcp;
mod modbus;
mod net;
mod pattern;
mod portuse;
mod preview;
mod record;
mod remote;
mod script;
mod serial;
mod shell;
mod shellint;
mod snippets;
mod ssh_files;
mod term;
mod termview;
mod theme;
mod titlebar;
mod toolbox;
mod tools;
mod update;
mod viewer;
mod vim;
mod window;
mod ws;
mod xfer;

/// Named tools opened in separate processes share only explicitly saved libraries and appearance.
fn shared_dir() -> std::path::PathBuf {
    portable_dir().or_else(|| eframe::storage_dir("qccom")).unwrap_or_else(data_dir)
}

static DATA_DIR: std::sync::OnceLock<std::path::PathBuf> = std::sync::OnceLock::new();

/// 程序数据目录（设置、崩溃恢复）：便携模式下是 exe 旁边的 qccom-data，否则是系统的应用数据目录
pub fn data_dir() -> std::path::PathBuf {
    DATA_DIR
        .get_or_init(|| {
            preview::data_dir()
                .or_else(portable_dir)
                .or_else(|| eframe::storage_dir("qccom"))
                .unwrap_or_else(|| std::path::PathBuf::from("."))
        })
        .clone()
}

/// exe 旁边有 qccom-data 文件夹就是便携模式（放 U 盘里带着走，设置跟着走）
pub fn portable_dir() -> Option<std::path::PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let d = exe.parent()?.join("qccom-data");
    if exe.file_stem().and_then(|s| s.to_str()).is_some_and(|s| s.eq_ignore_ascii_case("qccom-portable")) {
        return Some(d);
    }
    d.is_dir().then_some(d)
}

static INSTANCE: std::sync::OnceLock<(u16, Option<std::net::TcpListener>)> = std::sync::OnceLock::new();

fn instance_base_port() -> u16 {
    preview::mode().map_or(29170, preview::Mode::base_port)
}

/// 第几个窗口（从 1 开始）。每个窗口占住一个本机端口来确定编号，窗口关掉编号自动释放；
/// 第 2 个起的窗口各用一份设置，互不覆盖。
pub fn instance() -> u16 {
    INSTANCE
        .get_or_init(|| {
            let base = instance_base_port();
            let slots = if matches!(preview::mode(), Some(preview::Mode::Tool(_))) { 512 } else { 1024 };
            for n in 1..=slots {
                if let Ok(l) = std::net::TcpListener::bind(("127.0.0.1", base + n)) {
                    return (n, Some(l));
                }
            }
            let listener = std::net::TcpListener::bind(("127.0.0.1", 0)).expect("allocate instance slot");
            (listener.local_addr().expect("instance address").port(), Some(listener))
        })
        .0
}

/// 转发请求时抢到了第 1 个窗口的端口
pub fn claim_instance(l: std::net::TcpListener) {
    let _ = INSTANCE.set((1, Some(l)));
}

/// 第 1 个窗口的监听端口（收其他进程转来的打开请求）
pub fn instance_listener() -> Option<&'static std::net::TcpListener> {
    if preview::mode().is_some_and(|mode| mode != preview::Mode::Workbench) {
        return None;
    }
    INSTANCE.get().and_then(|(n, l)| if *n == 1 { l.as_ref() } else { None })
}

fn persistence_path() -> Option<std::path::PathBuf> {
    let n = instance();
    if n == 1 {
        return portable_dir().map(|d| d.join("app.ron"));
    }
    let dir = data_dir();
    let p = dir.join(format!("app-{n}.ron"));
    if !p.exists() {
        let _ = std::fs::create_dir_all(&dir);
        let _ = std::fs::copy(dir.join("app.ron"), &p);
    }
    Some(p)
}

// The old process owns its window's profile until it has saved and exited.
fn reclaim_updated_slot(args: &[String]) {
    if !args.iter().any(|arg| arg == "--updated") {
        return;
    }
    let slot = args.iter().find_map(|arg| arg.strip_prefix("--updated-slot=")?.parse::<u16>().ok());
    if let Some(n) = slot.filter(|n| (1..=1024).contains(n)) {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        loop {
            if let Ok(listener) = std::net::TcpListener::bind(("127.0.0.1", instance_base_port() + n)) {
                let _ = INSTANCE.set((n, Some(listener)));
                break;
            }
            if std::time::Instant::now() >= deadline {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(30));
        }
    }
}

fn renderer() -> eframe::Renderer {
    #[cfg(feature = "experimental-wgpu")]
    if std::env::var("QCCOM_RENDERER").is_ok_and(|s| s.eq_ignore_ascii_case("wgpu")) {
        return eframe::Renderer::Wgpu;
    }
    eframe::Renderer::Glow
}

fn main() -> eframe::Result {
    if let Some(success) = askpass::run_helper() {
        std::process::exit(i32::from(!success));
    }
    // Files and comparisons reuse the first window; projects open a separate workspace.
    let args: Vec<String> = std::env::args().skip(1).collect();
    #[cfg(windows)]
    let shell_request = match shellint::explorer_request(&args) {
        Some(Ok(Some(pair))) => Some(pair),
        Some(Ok(None)) => return Ok(()),
        Some(Err(message)) => {
            shellint::explorer_error(&message);
            return Ok(());
        }
        None => None,
    };
    #[cfg(not(windows))]
    let shell_request: Option<shellint::Req> = None;
    let args = if shell_request.is_some() { Vec::new() } else { args };
    let independent_tool = args.iter().any(|arg| matches!(preview::Mode::parse(arg), Some(mode) if mode != preview::Mode::Workbench));
    if (cfg!(feature = "ux-preview") || independent_tool) && args.first().map(String::as_str) != Some("--mcp") {
        return preview::run(args, shell_request);
    }
    reclaim_updated_slot(&args);
    let startup = shell_request.map_or_else(|| shellint::parse_args(&args), |req| vec![req]);
    if args.first().map(String::as_str) == Some("--mcp") {
        std::process::exit(mcp::stdio(&args[1..]));
    }
    if shellint::should_forward(&args, &startup) && shellint::forward(&startup) {
        return Ok(());
    }
    if let Some(dir) = portable_dir() {
        std::fs::create_dir_all(&dir).map_err(|e| eframe::Error::AppCreation(Box::new(e)))?;
    } else {
        migrate_storage();
    }
    let n = instance();
    #[cfg(windows)]
    if n == 1 {
        shellint::upgrade_associations();
    }
    #[cfg(windows)]
    jump::identify(preview::Mode::Workbench);
    let title = if n == 1 { "QCCOM".to_string() } else { format!("QCCOM ({n})") };
    let options = eframe::NativeOptions {
        renderer: crate::renderer(),
        viewport: eframe::egui::ViewportBuilder::default()
            .with_title(title)
            .with_inner_size(window::DEFAULT_SIZE)
            .with_maximized(true)
            .with_min_inner_size([480.0, 520.0])
            .with_icon(icon()),
        vsync: true,
        persistence_path: persistence_path(),
        persist_window: false, // App::save keeps the last visible placement.
        window_builder: Some(Box::new(window::startup_builder)),
        ..Default::default()
    };
    diagnostics::init(data_dir(), n);
    eframe::run_native(
        "qccom",
        options,
        Box::new(move |cc| {
            ime::install();
            Ok(Box::new(app::App::new(cc, args, startup)))
        }),
    )
}

/// 窗口图标（任务栏、标题栏）；exe 文件图标由 build.rs 写入
fn icon() -> eframe::egui::IconData {
    eframe::egui::IconData {
        rgba: include_bytes!("../assets/icon64.rgba").to_vec(),
        width: 64,
        height: 64,
    }
}

/// 0.4 及以前叫 uartlog，设置存在 uartlog 目录；改名后第一次启动把旧设置搬过来
fn migrate_storage() {
    if let (Some(old), Some(new)) = (eframe::storage_dir("uartlog"), eframe::storage_dir("qccom")) {
        if old.exists() && !new.exists() {
            let _ = std::fs::create_dir_all(&new);
            if let Ok(rd) = std::fs::read_dir(&old) {
                for e in rd.flatten() {
                    let _ = std::fs::copy(e.path(), new.join(e.file_name()));
                }
            }
        }
    }
}
