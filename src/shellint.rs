//! 系统右键菜单「用 QCCOM 打开」「用 QCCOM 比较」，以及把命令行参数转给已经开着的窗口。
//! Windows 写当前用户的注册表（HKCU，不需要管理员权限）；Linux 装 .desktop、Nautilus 脚本和 Dolphin 服务菜单。

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{Shutdown, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use crate::i18n::t;

/// 转发的一条命令：打开文件 / 文件夹，或者加入比较
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Req {
    Activate,
    Open(PathBuf),
    Project(PathBuf),
    Compare(PathBuf),
    /// 一次给了两个：直接比较
    Pair(PathBuf, PathBuf),
}

impl Req {
    fn line(&self) -> String {
        match self {
            Req::Activate => "activate".into(),
            Req::Open(p) => format!("open\t{}", p.display()),
            Req::Project(p) => format!("proj\t{}", p.display()),
            Req::Compare(p) => format!("cmp\t{}", p.display()),
            Req::Pair(a, b) => format!("pair\t{}\t{}", a.display(), b.display()),
        }
    }

    fn parse(l: &str) -> Option<Req> {
        let mut it = l.trim_end_matches(['\r', '\n']).split('\t');
        let k = it.next()?;
        if k == "activate" && it.next().is_none() {
            return Some(Req::Activate);
        }
        let a = PathBuf::from(it.next()?);
        Some(match k {
            "open" => Req::Open(a),
            "proj" => Req::Project(a),
            "cmp" => Req::Compare(a),
            "pair" => Req::Pair(a, PathBuf::from(it.next()?)),
            _ => return None,
        })
    }
}

/// 解析 --file / --project / --compare 参数；普通的已有文件参数也当成打开
pub fn parse_args(args: &[String]) -> Vec<Req> {
    let mut out = vec![];
    let mut mode = "";
    let mut cmp = vec![];
    let mut args = args.iter();
    while let Some(a) = args.next() {
        match a.as_str() {
            "--file" | "--project" | "--compare" => {
                mode = a;
                continue;
            }
            "--open" | "--replay" => {
                args.next(); // This value belongs to the log viewer, not the editor.
                mode = "";
                continue;
            }
            _ if a.starts_with("--") => {
                mode = "";
                continue;
            }
            _ => {}
        }
        let p = absolute(&shell_path(a));
        match mode {
            "--file" if p.is_dir() => out.push(Req::Project(p)),
            "--file" => out.push(Req::Open(p)),
            "--project" => out.push(Req::Project(p)),
            "--compare" => cmp.push(p),
            _ if p.is_file() => out.push(Req::Open(p)),
            _ => {}
        }
    }
    match cmp.len() {
        0 => {}
        2 => out.push(Req::Pair(cmp[0].clone(), cmp[1].clone())),
        _ => out.extend(cmp.into_iter().map(Req::Compare)),
    }
    out
}

fn shell_path(arg: &str) -> PathBuf {
    #[cfg(windows)]
    if let Some(p) = arg.strip_suffix('"') {
        // Older Explorer registrations wrapped a drive root as "D:\". Windows
        // consumes the backslash as an escape and delivers D:" instead.
        return PathBuf::from(format!("{p}\\"));
    }
    PathBuf::from(arg)
}

pub fn should_forward(args: &[String], reqs: &[Req]) -> bool {
    !reqs.is_empty() && !args.iter().any(|a| matches!(a.as_str(), "--new-window" | "--open" | "--replay")) && !reqs.iter().any(|r| matches!(r, Req::Project(_)))
}

fn absolute(p: &Path) -> PathBuf {
    if p.is_absolute() {
        p.to_path_buf()
    } else {
        std::env::current_dir().map(|d| d.join(p)).unwrap_or_else(|_| p.to_path_buf())
    }
}

/// 已经有窗口开着就把请求转过去，返回 true（这个进程直接退出）。
/// 同时选中两个文件时资源管理器会一下子启动两个进程，抢不到端口的那个再等一下重试连接。
pub fn forward(reqs: &[Req]) -> bool {
    if reqs.is_empty() {
        return false;
    }
    let port = crate::instance_base_port() + 1;
    for _ in 0..20 {
        if let Ok(mut s) = TcpStream::connect_timeout(&([127, 0, 0, 1], port).into(), std::time::Duration::from_millis(300)) {
            let mut msg = String::from("QCCOM1\n");
            for r in reqs {
                msg.push_str(&r.line());
                msg.push('\n');
            }
            // 这个进程是资源管理器刚启动的，有权把窗口切到前台：把这个权利让给已经开着的窗口
            allow_foreground();
            if s.write_all(msg.as_bytes()).is_err() {
                return false;
            }
            if reqs == [Req::Activate] {
                // An older running build ignores Activate. Open a window if it never acknowledges.
                let _ = s.set_read_timeout(Some(std::time::Duration::from_millis(750)));
                let _ = s.shutdown(Shutdown::Write);
                let mut ack = [0];
                return s.read_exact(&mut ack).is_ok() && ack == [1];
            }
            return true;
        }
        // 没人在听：自己占住端口当第 1 个窗口
        if let Ok(l) = TcpListener::bind(("127.0.0.1", port)) {
            crate::claim_instance(l);
            return false;
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    false
}

/// 第 1 个窗口：在后台收其他进程转来的请求
pub fn listen(l: &TcpListener, ctx: eframe::egui::Context) -> Arc<Mutex<Vec<Req>>> {
    let q = Arc::new(Mutex::new(vec![]));
    let Ok(l) = l.try_clone() else { return q };
    let q2 = q.clone();
    std::thread::spawn(move || {
        for mut s in l.incoming().flatten() {
            let _ = s.set_read_timeout(Some(std::time::Duration::from_secs(2)));
            let mut lines = BufReader::new(&s).lines();
            // 只认自己的握手，别的程序误连进来不理
            if lines.next().and_then(|l| l.ok()).as_deref() != Some("QCCOM1") {
                continue;
            }
            let reqs: Vec<Req> = lines.map_while(|l| l.ok()).filter_map(|l| Req::parse(&l)).collect();
            if !reqs.is_empty() {
                let acknowledge = reqs == [Req::Activate];
                q2.lock().unwrap().extend(reqs);
                // 窗口最小化时界面不刷新，请求会一直排队：在这个线程里直接把窗口还原、提到前台
                raise_window(true);
                ctx.request_repaint();
                if acknowledge {
                    let _ = s.write_all(&[1]);
                }
            }
        }
    });
    q
}

#[cfg(windows)]
#[link(name = "user32")]
extern "system" {
    fn AllowSetForegroundWindow(pid: u32) -> i32;
    fn IsIconic(hwnd: isize) -> i32;
    fn ShowWindowAsync(hwnd: isize, cmd: i32) -> i32;
    fn ShowWindow(hwnd: isize, cmd: i32) -> i32;
    fn SetForegroundWindow(hwnd: isize) -> i32;
}

#[cfg(windows)]
static HWND: std::sync::atomic::AtomicIsize = std::sync::atomic::AtomicIsize::new(0);

pub fn register_window(_cc: &eframe::CreationContext<'_>) {
    #[cfg(windows)]
    {
        use raw_window_handle::{HasWindowHandle, RawWindowHandle};
        if let Ok(handle) = _cc.window_handle() {
            if let RawWindowHandle::Win32(window) = handle.as_raw() {
                HWND.store(window.hwnd.get(), std::sync::atomic::Ordering::Release);
            }
        }
    }
}

fn allow_foreground() {
    #[cfg(windows)]
    unsafe {
        // ASFW_ANY
        AllowSetForegroundWindow(u32::MAX);
    }
}

fn raise_window(_background: bool) {
    #[cfg(windows)]
    {
        let hwnd = HWND.load(std::sync::atomic::Ordering::Acquire);
        if hwnd == 0 {
            return;
        }
        unsafe {
            if IsIconic(hwnd) != 0 {
                const SW_RESTORE: i32 = 9;
                if _background {
                    // Wake the UI thread even if it stopped drawing while minimized.
                    ShowWindowAsync(hwnd, SW_RESTORE);
                    return;
                }
                ShowWindow(hwnd, SW_RESTORE);
            }
            SetForegroundWindow(hwnd);
        }
    }
}

pub fn show_forwarded_window(ctx: &eframe::egui::Context) {
    use eframe::egui::ViewportCommand;
    raise_window(false);
    #[cfg(not(windows))]
    ctx.send_viewport_cmd(ViewportCommand::Minimized(false));
    ctx.send_viewport_cmd(ViewportCommand::Focus);
}

// ------------------------------------------------------------------ 右键菜单

fn exe() -> Result<PathBuf, String> {
    std::env::current_exe().map_err(|e| e.to_string())
}

#[cfg(windows)]
mod sys {
    use super::*;
    use crate::i18n::tf;
    use std::ffi::{c_void, OsString};
    use std::fs::{self, File, OpenOptions};
    use std::io;
    use winreg::{
        enums::{HKEY_CURRENT_USER, KEY_READ, KEY_WRITE},
        RegKey,
    };

    const PREVIEW: bool = cfg!(feature = "ux-preview");
    const NAME: &str = if PREVIEW { "QCCOMPreview" } else { "QCCOM" };
    const PROGID: &str = if PREVIEW { "QCCOM.PreviewEditor" } else { "QCCOM.Editor" };
    const ROOTS: [&str; 2] = [r"*\shell", r"Directory\shell"];
    const BACKGROUND: &str = r"Directory\Background\shell";
    const MENU_VERSION: u32 = 2;
    const PICK_ARG: &str = "--explorer-compare-left";
    const WITH_ARG: &str = "--explorer-compare-with";

    fn key(root: &str, suffix: &str) -> String {
        format!(r"{root}\{NAME}{suffix}")
    }

    fn label(title: &str) -> String {
        if PREVIEW {
            format!("{title} ({})", t("预览"))
        } else {
            title.to_owned()
        }
    }

    fn classes() -> io::Result<RegKey> {
        RegKey::predef(HKEY_CURRENT_USER).create_subkey(r"Software\Classes").map(|(key, _)| key)
    }

    // Explorer invokes each verb in a separate process. Serialize edits to the
    // anchor and the two menu entries that display it.
    fn menu_lock() -> io::Result<File> {
        let id = if PREVIEW { "QCCOM-Preview" } else { "qccom" };
        let dir = eframe::storage_dir(id).unwrap_or_else(|| std::env::temp_dir().join(id));
        fs::create_dir_all(&dir)?;
        let lock = OpenOptions::new().read(true).write(true).create(true).truncate(false).open(dir.join("explorer-menu.lock"))?;
        lock.lock()?;
        Ok(lock)
    }

    #[link(name = "shell32")]
    extern "system" {
        fn SHChangeNotify(event: i32, flags: u32, first: *const c_void, second: *const c_void);
    }

    #[link(name = "user32")]
    extern "system" {
        fn MessageBoxW(hwnd: isize, text: *const u16, title: *const u16, flags: u32) -> i32;
    }

    fn refresh_explorer() {
        // SHCNE_ASSOCCHANGED, SHCNF_IDLIST. Explorer should rebuild the next menu.
        unsafe { SHChangeNotify(0x08000000, 0, std::ptr::null(), std::ptr::null()) };
    }

    fn associations(classes: &RegKey, exe: &str) -> io::Result<()> {
        let (prog, _) = classes.create_subkey(PROGID)?;
        prog.set_value("", &label("QCCOM Editor"))?;
        prog.create_subkey("DefaultIcon")?.0.set_value("", &format!("\"{exe}\",0"))?;
        prog.create_subkey(r"shell\open\command")?.0.set_value("", &format!("\"{exe}\" --file \"%1\""))?;
        for (_, extensions) in crate::highlight::EMBEDDED_TYPES {
            for ext in *extensions {
                let (list, _) = classes.create_subkey(format!(r".{ext}\OpenWithProgids"))?;
                list.set_value(PROGID, &"")?;
            }
        }
        prog.set_value("AssociationVersion", &1u32)?;
        Ok(())
    }

    fn remove_missing(result: io::Result<()>) -> io::Result<()> {
        match result {
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
            other => other,
        }
    }

    fn verb(classes: &RegKey, path: &str, title: &str, exe: &str, flag: &str, arg: &str) -> io::Result<RegKey> {
        let menu = classes.create_subkey(path)?.0;
        menu.set_value("", &title)?;
        menu.set_value("Icon", &format!("\"{exe}\",0"))?;
        menu.create_subkey("command")?.0.set_value("", &format!("\"{exe}\" {flag} \"{arg}\""))?;
        Ok(menu)
    }

    fn get_anchor(state: &RegKey) -> Option<PathBuf> {
        state.get_value::<OsString, _>("LeftPath").ok().map(PathBuf::from)
    }

    fn update_pair_label(classes: &RegKey, anchor: Option<&Path>) -> io::Result<()> {
        for root in ROOTS {
            let menu = classes.open_subkey_with_flags(key(root, "CompareWith"), KEY_READ | KEY_WRITE)?;
            if let Some(anchor) = anchor {
                let named = anchor.file_name().unwrap_or(anchor.as_os_str()).to_string_lossy();
                let mut short: String = named.chars().filter(|c| !c.is_control()).take(70).collect();
                if named.chars().count() > 70 {
                    short.push('…');
                }
                // Explorer interprets an ampersand as a keyboard accelerator.
                let title = tf("与“{}”比较", &[&short.replace('&', "&&")]);
                menu.set_value("", &label(&title))?;
                remove_missing(menu.delete_value("LegacyDisable"))?;
            } else {
                menu.set_value("LegacyDisable", &"")?;
            }
        }
        Ok(())
    }

    fn install_impl(classes: &RegKey, exe: &str) -> io::Result<()> {
        for (i, root) in ROOTS.into_iter().enumerate() {
            let arg = if i == 0 { "%1" } else { r"%1\." };
            let open = if i == 0 { "--file" } else { "--project" };
            verb(classes, &key(root, ""), &label(t("用 QCCOM 打开")), exe, open, arg)?;
            let first = label(&format!("{} · {}", t("用 QCCOM 比较"), t("选为比较左侧")));
            verb(classes, &key(root, "Compare"), &first, exe, PICK_ARG, arg)?;
            verb(classes, &key(root, "CompareWith"), &label(t("用 QCCOM 比较")), exe, WITH_ARG, arg)?;
        }
        verb(classes, &key(BACKGROUND, ""), &label(t("用 QCCOM 打开")), exe, "--project", r"%V\.")?;
        associations(classes, exe)?;
        let state = classes.open_subkey_with_flags(key(ROOTS[0], "Compare"), KEY_READ | KEY_WRITE)?;
        state.set_value("MenuLanguage", &(crate::i18n::current() as u32))?;
        let anchor = get_anchor(&state).filter(|p| p.exists());
        update_pair_label(classes, anchor.as_deref())?;
        state.set_value("MenuVersion", &MENU_VERSION)?;
        Ok(())
    }

    // Refresh the verbs after an in-place update of an already registered executable.
    pub fn upgrade_associations() {
        let Ok(exe) = exe() else { return };
        let Ok(classes) = classes() else { return };
        let command = format!("\"{}\" --file \"%1\"", exe.display());
        let owned = classes
            .open_subkey(format!(r"{}\command", key(ROOTS[0], "")))
            .and_then(|k| k.get_value::<String, _>(""))
            .is_ok_and(|s| s == command);
        let current = classes
            .open_subkey(key(ROOTS[0], "Compare"))
            .and_then(|k| k.get_value::<u32, _>("MenuVersion"))
            .is_ok_and(|v| v == MENU_VERSION);
        if owned && !current {
            let _ = install();
        }
    }

    pub fn installed() -> bool {
        RegKey::predef(HKEY_CURRENT_USER).open_subkey(format!(r"Software\Classes\{}", key(ROOTS[0], ""))).is_ok()
    }

    pub fn install() -> Result<(), String> {
        let exe = exe()?;
        let _lock = menu_lock().map_err(|e| e.to_string())?;
        install_impl(&classes().map_err(|e| e.to_string())?, &exe.to_string_lossy()).map_err(|e| e.to_string())?;
        refresh_explorer();
        Ok(())
    }

    pub fn uninstall() -> Result<(), String> {
        let remove = || -> io::Result<()> {
            let _lock = menu_lock()?;
            let classes = classes()?;
            for (_, extensions) in crate::highlight::EMBEDDED_TYPES {
                for ext in *extensions {
                    if let Ok(list) = classes.open_subkey_with_flags(format!(r".{ext}\OpenWithProgids"), KEY_WRITE) {
                        remove_missing(list.delete_value(PROGID))?;
                    }
                }
            }
            remove_missing(classes.delete_subkey_all(PROGID))?;
            for root in ROOTS {
                for suffix in ["", "Compare", "CompareWith"] {
                    remove_missing(classes.delete_subkey_all(key(root, suffix)))?;
                }
            }
            remove_missing(classes.delete_subkey_all(key(BACKGROUND, "")))
        };
        remove().map_err(|e| e.to_string())?;
        refresh_explorer();
        Ok(())
    }

    pub fn explorer_request(args: &[String]) -> Option<Result<Option<Req>, String>> {
        let pick = match args.first()?.as_str() {
            PICK_ARG => true,
            WITH_ARG => false,
            _ => return None,
        };
        crate::i18n::apply("auto");
        Some((|| {
            let _lock = menu_lock().map_err(|e| e.to_string())?;
            let classes = classes().map_err(|e| e.to_string())?;
            let state = classes.open_subkey_with_flags(key(ROOTS[0], "Compare"), KEY_READ | KEY_WRITE).map_err(|e| e.to_string())?;
            if let Ok(lang) = state.get_value::<u32, _>("MenuLanguage") {
                crate::i18n::set(lang as usize);
            }
            let arg = args.get(1).ok_or_else(|| t("请选择要比较的文件或目录").to_owned())?;
            let path = absolute(&shell_path(arg));
            let path = path.components().collect::<PathBuf>();
            let current = fs::metadata(&path).map_err(|_| tf("路径不存在：{}", &[&path.display()]))?;
            if pick {
                state.set_value("LeftPath", &path.as_os_str()).map_err(|e| e.to_string())?;
                update_pair_label(&classes, Some(&path)).map_err(|e| e.to_string())?;
                refresh_explorer();
                return Ok(None);
            }

            let Some(left) = get_anchor(&state) else {
                return Err(t("请先选为比较左侧").to_owned());
            };
            let previous = match fs::metadata(&left) {
                Ok(m) => m,
                Err(e) if e.kind() == io::ErrorKind::NotFound => {
                    remove_missing(state.delete_value("LeftPath")).map_err(|err| err.to_string())?;
                    update_pair_label(&classes, None).map_err(|err| err.to_string())?;
                    refresh_explorer();
                    return Err(tf("路径不存在：{}", &[&left.display()]));
                }
                Err(e) => return Err(e.to_string()),
            };
            if previous.is_dir() != current.is_dir() {
                return Err(t("请选择两个文件或两个目录进行比较").to_owned());
            }
            if left == path || fs::canonicalize(&left).is_ok_and(|a| fs::canonicalize(&path).is_ok_and(|b| a == b)) {
                return Err(t("请选择另一个文件或目录进行比较").to_owned());
            }
            Ok(Some(Req::Pair(left, path)))
        })())
    }

    pub fn explorer_error(message: &str) {
        let message: Vec<_> = message.encode_utf16().chain(Some(0)).collect();
        let title: Vec<_> = "QCCOM".encode_utf16().chain(Some(0)).collect();
        unsafe {
            MessageBoxW(0, message.as_ptr(), title.as_ptr(), 0x30);
        }
    }
}

#[cfg(not(windows))]
mod sys {
    use super::*;

    fn home() -> PathBuf {
        std::env::var_os("HOME").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("."))
    }

    fn files() -> [PathBuf; 5] {
        let share = std::env::var_os("XDG_DATA_HOME").map(PathBuf::from).unwrap_or_else(|| home().join(".local/share"));
        [
            share.join("applications/qccom.desktop"),
            share.join("icons/hicolor/64x64/apps/qccom.png"),
            share.join("nautilus/scripts").join(t("用 QCCOM 打开")),
            share.join("nautilus/scripts").join(t("用 QCCOM 比较")),
            share.join("kio/servicemenus/qccom.desktop"),
        ]
    }

    pub fn installed() -> bool {
        files()[0].exists()
    }

    fn write(p: &Path, data: &[u8], exec: bool) -> Result<(), String> {
        if let Some(d) = p.parent() {
            std::fs::create_dir_all(d).map_err(|e| e.to_string())?;
        }
        std::fs::write(p, data).map_err(|e| format!("{}: {e}", p.display()))?;
        if exec {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(p, std::fs::Permissions::from_mode(0o755));
        }
        Ok(())
    }

    pub fn install() -> Result<(), String> {
        let exe = exe()?.display().to_string();
        let f = files();
        let (open, cmp) = (t("用 QCCOM 打开"), t("用 QCCOM 比较"));
        let desktop = format!(
            "[Desktop Entry]\nType=Application\nName=QCCOM\nComment={}\nExec=\"{exe}\" --file %F\nIcon=qccom\nTerminal=false\nCategories=Development;Utility;\nMimeType=text/plain;text/x-csrc;text/x-chdr;text/x-c++src;text/x-c++hdr;text/rust;text/x-rust;application/json;application/toml;application/yaml;application/xml;text/x-asm;text/x-makefile;text/x-cmake;text/x-python;text/x-log;application/octet-stream;inode/directory;\nActions=compare;\n\n[Desktop Action compare]\nName={cmp}\nExec=\"{exe}\" --compare %F\n",
            t("串口、网络调试和代码查看")
        );
        write(&f[0], desktop.as_bytes(), false)?;
        // 图标：从内置的 64×64 RGBA 编成 PNG
        let rgba = include_bytes!("../assets/icon64.rgba").to_vec();
        if let Some(img) = image::RgbaImage::from_raw(64, 64, rgba) {
            let mut png = std::io::Cursor::new(vec![]);
            if img.write_to(&mut png, image::ImageFormat::Png).is_ok() {
                write(&f[1], &png.into_inner(), false)?;
            }
        }
        write(&f[2], format!("#!/bin/sh\n# qccom-menu\nexec \"{exe}\" --file \"$@\"\n").as_bytes(), true)?;
        write(&f[3], format!("#!/bin/sh\n# qccom-menu\nexec \"{exe}\" --compare \"$@\"\n").as_bytes(), true)?;
        let svc = format!(
            "[Desktop Entry]\nType=Service\nMimeType=all/all;inode/directory;\nActions=qccomOpen;qccomCompare;\nX-KDE-Priority=TopLevel\n\n[Desktop Action qccomOpen]\nName={open}\nIcon=qccom\nExec=\"{exe}\" --file %F\n\n[Desktop Action qccomCompare]\nName={cmp}\nIcon=qccom\nExec=\"{exe}\" --compare %F\n"
        );
        write(&f[4], svc.as_bytes(), true)?;
        let _ = std::process::Command::new("update-desktop-database").arg(f[0].parent().unwrap()).output();
        Ok(())
    }

    pub fn uninstall() -> Result<(), String> {
        let f = files();
        // Nautilus 脚本的文件名跟着界面语言，按内容里的标记找
        if let Some(dir) = f[2].parent() {
            for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
                if std::fs::read_to_string(e.path()).is_ok_and(|s| s.contains("# qccom-menu")) {
                    let _ = std::fs::remove_file(e.path());
                }
            }
        }
        for p in f {
            let _ = std::fs::remove_file(p);
        }
        Ok(())
    }
}

#[cfg(windows)]
pub use sys::{explorer_error, explorer_request, upgrade_associations};
pub use sys::{install, installed, uninstall};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn req_roundtrip() {
        for r in [Req::Activate, Req::Open("/a b/c.txt".into()), Req::Pair("/x".into(), "/y".into()), Req::Compare("C:\\fw\\a.c".into())] {
            assert_eq!(Req::parse(&r.line()), Some(r));
        }
        let a = std::env::temp_dir();
        let b = std::env::current_dir().unwrap();
        let args = vec!["--compare".into(), a.to_string_lossy().into_owned(), b.to_string_lossy().into_owned()];
        let reqs = parse_args(&args);
        assert_eq!(reqs, vec![Req::Pair(a, b)]);
        assert!(should_forward(&args, &reqs));
    }

    #[test]
    fn explorer_folder_opens_in_a_new_window() {
        assert!(!should_forward(&[], &parse_args(&[])));
        let folder = std::env::temp_dir();
        for flag in ["--project", "--file"] {
            let args = vec![flag.into(), folder.to_string_lossy().into_owned()];
            let reqs = parse_args(&args);
            assert_eq!(reqs, vec![Req::Project(folder.clone())]);
            assert!(!should_forward(&args, &reqs));
        }
        let file = folder.join("file with spaces.c");
        let mut args = vec!["--file".into(), file.to_string_lossy().into_owned()];
        let reqs = parse_args(&args);
        assert_eq!(reqs, vec![Req::Open(file)]);
        assert!(should_forward(&args, &reqs));
        args.push("--new-window".into());
        assert!(!should_forward(&args, &reqs));
    }

    #[cfg(windows)]
    #[test]
    fn legacy_explorer_drive_root_stays_absolute() {
        let args = vec!["--project".into(), "D:\"".into()];
        assert_eq!(parse_args(&args), vec![Req::Project(PathBuf::from("D:\\"))]);
    }
}
