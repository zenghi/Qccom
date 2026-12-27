//! Resolve explicit desktop references locally. Never submit the window picker,
//! process list or Z order to the model. A title is not evidence of an app's
//! identity. The native driver checks the actual target again on every use.
use super::{Target, MAX_WINDOWS};

const MISSING: &str = "没有找到指定窗口，请说出应用名或用引号注明窗口标题。";
const AMBIGUOUS: &str = "无法唯一确定窗口。请在任务中用引号注明标题，例如「在“测试记录.txt”窗口中查找」。";

#[cfg(windows)]
pub(super) fn viable(target: &Target) -> bool {
    use windows_sys::Win32::{
        Foundation::HWND,
        UI::{Input::KeyboardAndMouse::IsWindowEnabled, WindowsAndMessaging::*},
    };
    #[link(name = "dwmapi")]
    unsafe extern "system" {
        fn DwmGetWindowAttribute(hwnd: HWND, attribute: u32, data: *mut std::ffi::c_void, size: u32) -> i32;
    }
    const DWMWA_CLOAKED: u32 = 14;
    let hwnd = target.handle as HWND;
    let mut pid = 0;
    let mut cloaked = 0u32;
    let mut class = [0u16; 256];
    // SAFETY: opaque HWND is passed back to Win32, not dereferenced. Output
    // arguments are initialized and live for the entire synchronous call.
    unsafe {
        if hwnd.is_null()
            || GetWindowThreadProcessId(hwnd, &mut pid) == 0
            || pid != target.pid
            || pid == std::process::id()
            || GetAncestor(hwnd, GA_ROOT) != hwnd
            || IsWindowVisible(hwnd) == 0
            || IsWindowEnabled(hwnd) == 0
            || IsHungAppWindow(hwnd) != 0
        {
            return false;
        }
        let flags = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32;
        if flags & (WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE) != 0 || (flags & WS_EX_APPWINDOW == 0 && !GetWindow(hwnd, GW_OWNER).is_null()) {
            return false;
        }
        if DwmGetWindowAttribute(hwnd, DWMWA_CLOAKED, (&mut cloaked as *mut u32).cast(), 4) < 0 || cloaked != 0 {
            return false;
        }
        let count = GetClassNameW(hwnd, class.as_mut_ptr(), class.len() as i32);
        count > 0
            && !matches!(
                String::from_utf16_lossy(&class[..count as usize]).as_str(),
                "Progman" | "WorkerW" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd" | "Windows.UI.Core.CoreWindow" | "tooltips_class32" | "ApplicationManager_DesktopShellWindow"
            )
    }
}
#[cfg(not(windows))]
pub(super) fn viable(_: &Target) -> bool {
    false
}

// QCCOM is normally foreground while the user types. The previous external
// window is then the first normal (not pinned or minimized) Z-order candidate.
// Leave minimized windows on the list for explicit by-name requests.
#[cfg(windows)]
pub(super) fn prioritize_foreground(windows: &mut [(Target, String)]) -> bool {
    use windows_sys::Win32::{Foundation::HWND, UI::WindowsAndMessaging::*};
    // SAFETY: non-owning queries on handles already enumerated locally.
    let foreground = unsafe { GetForegroundWindow() };
    let current = windows.iter().position(|(w, _)| w.handle as HWND == foreground);
    let index = current.or_else(|| {
        windows.iter().position(|(w, _)| {
            let hwnd = w.handle as HWND;
            unsafe { IsIconic(hwnd) == 0 && GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST == 0 }
        })
    });
    if let Some(i) = index {
        windows[..=i].rotate_right(1);
        true
    } else {
        false
    }
}
#[cfg(not(windows))]
pub(super) fn prioritize_foreground(_: &mut [(Target, String)]) -> bool {
    false
}

struct AppName {
    aliases: &'static [&'static str],
    images: &'static [&'static str],
}
macro_rules! app {
    ([$($name:literal),+] => [$($exe:literal),+]) => {
        AppName { aliases:&[$($name),+], images:&[$($exe),+] }
    }
}

static APPS: &[AppName] = &[
    app!(["记事本","記事本","notepad","windows notepad"] => ["notepad.exe"]),
    app!(["计算器","計算機","calculator","calc"] => ["calc.exe","calculator.exe","calculatorapp.exe"]),
    app!(["画图","画图工具","小畫家","paint","mspaint","microsoft paint"] => ["mspaint.exe"]),
    app!(["notepad++","记事本++"] => ["notepad++.exe"]),
    app!(["谷歌浏览器","谷歌浏览器 chrome","google chrome","chrome 浏览器","chrome浏览器","chrome browser","chrome"] => ["chrome.exe"]),
    app!(["微软浏览器","microsoft edge","edge 浏览器","edge浏览器","edge browser","edge"] => ["msedge.exe"]),
    app!(["火狐浏览器","火狐","firefox浏览器","firefox browser","firefox","mozilla firefox"] => ["firefox.exe"]),
    app!(["浏览器","browser"] => ["chrome.exe","msedge.exe","firefox.exe","brave.exe","vivaldi.exe","opera.exe"]),
    app!(["vscode","vs code","visual studio code","vscode编辑器"] => ["code.exe"]),
    app!(["visual studio"] => ["devenv.exe"]),
    app!(["zed"] => ["zed.exe"]),
    app!(["cursor"] => ["cursor.exe"]),
    app!(["word","microsoft word"] => ["winword.exe"]),
    app!(["excel","microsoft excel"] => ["excel.exe"]),
    app!(["powerpoint","ppt"] => ["powerpnt.exe"]),
    app!(["wps","wps office"] => ["wps.exe","et.exe","wpp.exe"]),
    app!(["任务管理器","task manager"] => ["taskmgr.exe"]),
    app!(["设备管理器","device manager"] => ["mmc.exe"]),
    app!(["文件资源管理器","文件管理器","资源管理器","file explorer"] => ["explorer.exe"]),
    app!(["微信","wechat","weixin"] => ["weixin.exe","wechat.exe"]),
    app!(["钉钉","dingtalk"] => ["dingtalk.exe"]),
    app!(["mqttx"] => ["mqttx.exe"]),
    app!(["sscom","sscom32"] => ["sscom.exe","sscom32.exe"]),
    app!(["vofa+","vofa"] => ["vofa+.exe","vofa.exe"]),
    app!(["postman"] => ["postman.exe"]),
    app!(["kicad"] => ["kicad.exe"]),
    app!(["keil","μvision","uvision"] => ["uv4.exe"]),
];

fn eligible(w: &Target, image: &str) -> bool {
    w.pid != 0
        && w.handle != 0
        && !w.title.trim().is_empty()
        && !image.is_empty()
        && !image.to_ascii_lowercase().starts_with("qccom")
        && !matches!(
            image.to_ascii_lowercase().as_str(),
            "shellexperiencehost.exe" | "startmenuexperiencehost.exe" | "textinputhost.exe" | "searchhost.exe" | "applicationframehost.exe"
        )
}
fn names(app: &AppName) -> impl Iterator<Item = &'static str> {
    app.aliases.iter().chain(app.images).copied()
}
fn matches_app(app: &AppName, image: &str) -> bool {
    app.images.iter().any(|n| image.eq_ignore_ascii_case(n))
}
fn exact(name: &str) -> Option<&'static AppName> {
    APPS.iter().find(|app| names(app).any(|s| s == name))
}
fn boundary(c: char) -> bool {
    c.is_ascii_alphanumeric() || matches!(c, '_' | '+' | '/' | '\\' | '@')
}
fn token(s: &str, start: usize, end: usize) -> bool {
    let prefix = &s[..start];
    let suffix = &s[end..];
    !prefix.ends_with(boundary) && !suffix.starts_with(boundary) && !suffix.strip_prefix('.').is_some_and(|s| s.starts_with(|c: char| c.is_ascii_alphanumeric()))
}
fn starts(s: &str, options: &[&str]) -> bool {
    options.iter().any(|v| s.starts_with(v))
}
fn ends(s: &str, options: &[&str]) -> bool {
    options.iter().any(|v| s.ends_with(v))
}

#[derive(Clone, Copy)]
struct Reference<'a> {
    start: usize,
    end: usize,
    app: Option<&'static AppName>,
    title: Option<&'a str>,
}

// Remove quoted payloads before looking for apps or foreground instructions.
// Keep byte offsets so qualifiers can still be associated with the right app.
fn split(goal: &str) -> Option<(String, Vec<Reference<'_>>)> {
    if goal.is_empty() || goal.len() > 4096 || !goal.chars().all(super::visible) {
        return None;
    }
    let mut plain = goal.to_owned();
    let mut chars = goal.char_indices();
    let mut refs = Vec::new();
    while let Some((i, c)) = chars.next() {
        let close = match c {
            '“' => '”',
            '‘' => '’',
            '「' => '」',
            '『' => '』',
            '《' => '》',
            '"' => '"',
            '\'' if !goal[..i].ends_with(boundary) => '\'',
            '”' | '」' | '』' | '》' => return None,
            _ => continue,
        };
        let (last, _) = chars.find(|(_, c)| *c == close)?;
        let end = last + close.len_utf8();
        let name = goal[i + c.len_utf8()..last].trim();
        let before = goal[..i].trim_end();
        let after = goal[end..].trim_start();
        let explicit = ends(
            before,
            &[
                "窗口",
                "标题为",
                "标题是",
                "标题包含",
                "窗口名为",
                "window titled",
                "window named",
                "window called",
                "in window",
                "in the window",
            ],
        ) || starts(after, &["窗口", "的窗口", "window", "的标题", "的记事本", "记事本窗口"]);
        let address = ends(
            before,
            &[
                "在",
                "切换到",
                "查看",
                "对比",
                "比较",
                "打开",
                "启动",
                "激活",
                "操作",
                "切到",
                " in",
                " into",
                " from",
                " and",
                "compare",
                "inspect",
                "open",
                "launch",
                "in",
                "into",
                "from",
                "和",
                "与",
            ],
        ) && !starts(after, &["按钮", "控件", "输入框", "文本", "文字", "button", "field", "text"]);
        if (explicit || address) && !ends(before, &["输入", "填入", "填写", "写入", "点击", "按下", "type", "enter", "click", "input", "write"]) {
            if name.is_empty() {
                return None;
            }
            let app = exact(name);
            refs.push(Reference {
                start: i,
                end,
                app,
                title: app.is_none().then_some(name),
            });
        }
        plain.replace_range(i..end, &" ".repeat(end - i));
    }
    Some((plain, refs))
}

fn current(s: &str) -> bool {
    [
        "当前窗口",
        "当前的窗口",
        "当前屏幕",
        "识别屏幕",
        "识别一下屏幕",
        "看看屏幕",
        "看一下屏幕",
        "看下屏幕",
        "读取屏幕",
        "识别这个屏幕",
        "屏幕上",
        "current screen",
        "this screen",
        "inspect the screen",
        "read the screen",
        "前台窗口",
        "当前应用",
        "当前软件",
        "上一个窗口",
        "上个窗口",
        "刚才的窗口",
        "刚刚的窗口",
        "活动窗口",
        "这个窗口",
        "此窗口",
        "最前面的窗口",
        "current window",
        "active window",
        "foreground window",
        "previous window",
        "current app",
        "this window",
    ]
    .iter()
    .any(|v| s.contains(v))
}

pub(super) fn wants_current(goal: &str) -> bool {
    split(&goal.to_lowercase()).is_some_and(|(plain, _)| current(&plain))
}

// An unquoted literal can itself mention apps, e.g. “type Microsoft Word
// into Notepad”. Its contents never choose an extra window.
fn payload(prefix: &str) -> bool {
    if ends(prefix, &[" into", " in", " on", " then", " and", "输入到", "填入到", "写入到", "键入到", "输入至", "写入至"]) {
        return false;
    }
    let scope = ["，", ",", "然后", "再到", "接着", " into ", " in ", " on ", " then ", " and "]
        .iter()
        .filter_map(|w| prefix.rfind(w))
        .max();
    ["输入", "填写", "填入", "键入", "写入", "type ", "write ", "enter ", "input ", "fill "].iter().any(|w| {
        let Some(i) = prefix.rfind(w) else { return false };
        scope.is_none_or(|n| i >= n) && !prefix[i + w.len()..].starts_with('框')
    }) || ends(prefix, &["type", "write", "enter", "input", "fill"])
}

fn references<'a>(goal: &'a str, windows: &'a [(Target, String)]) -> Option<(String, Vec<Reference<'a>>)> {
    let (plain, mut refs) = split(goal)?;
    for app in APPS {
        for name in names(app) {
            for (start, _) in plain.match_indices(name) {
                let end = start + name.len();
                if !token(&plain, start, end) {
                    continue;
                }
                let prefix = plain[..start].trim_end();
                let suffix = plain[end..].trim_start();
                if payload(prefix)
                    || (ends(prefix, &["点击", "按下", "click"]) && !starts(suffix, &["中", "里", "上", "窗口", "的", "window"]))
                    || starts(suffix, &["按钮", "选项", "控件", "button", "tab", "field"])
                {
                    continue;
                }
                refs.push(Reference {
                    start,
                    end,
                    app: Some(app),
                    title: None,
                });
            }
        }
    }
    // For other software accept an explicit, distinctive executable stem or
    // whole title adjacent to a window reference. Never scan the entire caption
    // for an arbitrary word from the task.
    for (w, image) in windows {
        if !eligible(w, image) {
            continue;
        }
        let image = image.to_ascii_lowercase();
        let title = w.title.trim().to_lowercase();
        let stem = image.strip_suffix(".exe").unwrap_or_default();
        for name in [title.as_str(), stem, image.as_str()] {
            if name.chars().count() < 3 || exact(name).is_some() || (name == stem && exact(&image).is_some()) {
                continue;
            }
            for (start, _) in plain.match_indices(name) {
                let end = start + name.len();
                let before = plain[..start].trim_end();
                let after = plain[end..].trim_start();
                if !token(&plain, start, end)
                    || current(&format!("{name}{after}"))
                    || payload(before)
                    || !(starts(after, &["窗口", "的窗口", "window"])
                        || ends(before, &["窗口标题为", "window titled", "window named"])
                        || (name == stem && ends(before, &["在", "切换到", "打开", "启动", " in", " into", "inspect"]) && starts(after, &["里", "中", "上", "的"])))
                {
                    continue;
                }
                refs.push(Reference {
                    start,
                    end,
                    app: None,
                    title: Some(&goal[start..end]),
                });
            }
        }
    }
    refs.sort_by_key(|r| (r.start, std::cmp::Reverse(r.end)));
    let mut result: Vec<Reference<'a>> = Vec::new();
    for r in refs {
        if let Some(last) = result.last_mut() {
            if last.end > r.start {
                continue;
            }
            let gap = plain[last.end..r.start].trim();
            if matches!(gap, "" | "的" | "中" | "中的" | "窗口" | "窗口中" | "窗口中的" | "窗口标题为" | "window" | "titled" | "named") && last.title.is_some() != r.title.is_some() {
                last.end = r.end;
                last.app = last.app.or(r.app);
                last.title = last.title.or(r.title);
                continue;
            }
        }
        result.push(r);
    }
    Some((plain, result))
}

fn target_matches(reference: Reference<'_>, w: &Target, image: &str) -> bool {
    if !eligible(w, image) || reference.app.is_some_and(|app| !matches_app(app, image)) {
        return false;
    }
    if image.eq_ignore_ascii_case("mmc.exe") && !["设备管理器", "裝置管理員", "device manager"].iter().any(|label| w.title.to_lowercase().contains(label)) {
        return false;
    }
    let Some(name) = reference.title else { return true };
    // Also bind a quoted caption such as “log.txt - Notepad” to its application.
    if let Some((_, app)) = name.rsplit_once(" - ") {
        if exact(app.trim()).is_some_and(|app| !matches_app(app, image)) {
            return false;
        }
    }
    let title = w.title.to_lowercase();
    image.eq_ignore_ascii_case(name) || image.to_lowercase().strip_suffix(".exe") == Some(name) || title == name || (name.chars().count() >= 2 && title.contains(name))
}

fn count(text: &str) -> Option<usize> {
    if ends(text, &["两个", "这两个", "2 个", "2个", "两个不同的", "two", "both", "2"]) {
        Some(2)
    } else if ends(text, &["三个", "3 个", "3个", "three", "3"]) {
        Some(3)
    } else {
        None
    }
}

pub(super) fn resolve(goal: &str, windows: &[(Target, String)]) -> Result<Vec<Target>, String> {
    let goal = goal.trim().to_lowercase();
    let (plain, refs) = references(&goal, windows).ok_or(MISSING)?;
    if refs.is_empty() {
        if current(&plain) {
            let (w, exe) = windows.first().ok_or(MISSING)?;
            if eligible(w, exe) {
                return Ok(vec![w.clone()]);
            }
        }
        if let Some(n) = ["窗口", "软件", "windows", "apps"].iter().find_map(|k| plain.split_once(k).and_then(|(p, _)| count(p.trim_end()))) {
            let list = windows.iter().filter(|(w, image)| eligible(w, image)).map(|(w, _)| w.clone()).collect::<Vec<_>>();
            return if list.len() == n && n <= MAX_WINDOWS { Ok(list) } else { Err(AMBIGUOUS.into()) };
        }
        return Err(MISSING.into());
    }
    let mut resolved: Vec<Target> = Vec::new();
    for r in refs {
        let mut hits: Vec<_> = windows.iter().filter(|(w, image)| target_matches(r, w, image)).map(|(w, _)| w).collect();
        if hits.is_empty() {
            return Err(MISSING.into());
        }
        let prefix = plain[..r.start].trim_end();
        let expected = count(prefix).unwrap_or(1);
        if hits.len() > 1 && expected == 1 {
            if let Some(name) = r.title {
                let exact: Vec<_> = hits.iter().copied().filter(|w| w.title.trim().to_lowercase() == name).collect();
                if exact.len() == 1 {
                    hits = exact;
                }
            }
        }
        if hits.len() != expected {
            return Err(AMBIGUOUS.into());
        }
        for w in hits {
            if !resolved.iter().any(|e| e.handle == w.handle) {
                resolved.push(w.clone());
            }
            if resolved.len() > MAX_WINDOWS {
                return Err("单次桌面任务最多操作三个窗口。".into());
            }
        }
    }
    Ok(resolved)
}

// A clarification field is an explicit name, even without surrounding quotes.
// Never turn an arbitrary instruction into a title fragment.
pub(super) fn resolve_hint(hint: &str, windows: &[(Target, String)]) -> Result<Vec<Target>, String> {
    let hint = hint.trim();
    if hint.is_empty() || hint.chars().count() > 512 || !hint.chars().all(super::visible) {
        return Err(MISSING.into());
    }
    if hint.contains(['“', '”', '‘', '’', '「', '」', '『', '』', '《', '》', '"', '\'']) {
        if let Some((left, right)) = hint.chars().next().zip(hint.chars().last()) {
            if matches!((left, right), ('“', '”') | ('‘', '’') | ('「', '」') | ('『', '』') | ('《', '》') | ('"', '"') | ('\'', '\'')) {
                return resolve(&format!("在{hint}窗口"), windows);
            }
        }
        return resolve(hint, windows);
    }
    let name = hint.to_lowercase();
    if wants_current(hint) || exact(name.trim_end_matches("窗口").trim_end_matches(" window").trim_end_matches('的').trim()).is_some() {
        return resolve(hint, windows);
    }
    resolve(&format!("在“{hint}”窗口"), windows)
}

pub(super) fn launchable(goal: &str) -> Option<&'static str> {
    let goal = goal.trim().to_lowercase();
    let (plain, refs) = references(&goal, &[])?;
    let [r] = refs.as_slice() else { return None };
    if r.title.is_some() {
        return None;
    }
    let mut start = plain[..r.start].trim();
    for p in ["请", "麻烦", "帮我", "给我", "直接", "自动", "先", "please ", "help me ", "first "] {
        start = start.strip_prefix(p).unwrap_or(start).trim_start();
    }
    if !matches!(start, "打开" | "启动" | "运行" | "open" | "launch" | "start") {
        return None;
    }
    let tail = goal[r.end..].trim();
    if !tail.is_empty() && !starts(tail, &["，", ",", "。", ".", "然后", "并", "再", "输入", "写入", "填入", "后", "在", "and ", "then ", "to "]) {
        return None;
    }
    if plain.contains(['\\', '/', ':', '&', '|', ';', '`', '\n', '\r', '?', '？']) || plain.contains("不要") || plain.contains("别打开") {
        return None;
    }
    match r.app?.images.first().copied()? {
        app @ ("notepad.exe" | "calc.exe" | "mspaint.exe") => Some(app),
        _ => None,
    }
}

pub(super) fn should_launch(goal: &str, windows: &[(Target, String)]) -> Option<&'static str> {
    let app = launchable(goal)?;
    let known = exact(app)?;
    (!windows.iter().any(|(_, image)| matches_app(known, image))).then_some(app)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn window(id: isize, image: &str, title: &str) -> (Target, String) {
        (
            Target {
                handle: id,
                pid: 100 + id as u32,
                title: title.into(),
            },
            image.into(),
        )
    }
    fn ids(goal: &str, windows: &[(Target, String)]) -> Vec<isize> {
        resolve(goal, windows).unwrap_or_else(|e| panic!("{goal}: {e}")).iter().map(|w| w.handle).collect()
    }
    #[test]
    fn direct_chat_and_clarification() {
        let windows = [window(1, "tools.exe", "示波器"), window(2, "notepad.exe", "log-B.txt - 记事本"), window(3, "msedge.exe", "Page")];
        for goal in ["打开记事本输入你好", "打开记事本，在空白编辑区输入“QCCOM 你好”", "打开记事本输入你好 Edge", "请在记事本里输入“刷新”"] {
            assert_eq!(ids(goal, &windows), [2], "{goal}");
        }
        assert_eq!(ids("把“ABC”输入到记事本", &windows), [2]);
        assert_eq!(ids("Type “Hi” in Notepad", &windows), [2]);
        for goal in ["在当前窗口点击刷新", "识别当前窗口，告诉我版本号", "识别屏幕上的文字", "识别当前窗口"] {
            assert_eq!(ids(goal, &windows), [1], "{goal}");
        }
        for hint in ["log-b.txt", "“log-B.txt”", "记事本", "notepad", "notepad.exe", "在“log-b.txt”窗口"] {
            assert_eq!(resolve_hint(hint, &windows).unwrap(), [windows[1].0.clone()], "{hint}");
        }
        assert_eq!(ids("在 Edge 浏览器里点击刷新", &windows), [3]);
        for query in ["记事本", "记事本窗口", "日志A - 记事本", "log - Notepad", "“Notepad”", "Notepad window"] {
            assert!(resolve_hint(query, &[window(1, "tools.exe", query)]).is_err(), "{query}");
        }
        assert_eq!(should_launch("打开记事本，在空白编辑区输入“QCCOM 你好”", &[]), Some("notepad.exe"));
        assert_eq!(should_launch("打开记事本输入你好", &[]), Some("notepad.exe"));
    }
    #[test]
    fn image_name_beats_spoofed_titles_and_prefixes() {
        let windows = [
            window(1, "chrome.exe", "记事本"),
            window(2, "NOTEPAD.EXE", "日志.txt - 记事本"),
            window(3, "notepad++.exe", "doc - Notepad++"),
            window(4, "code.exe", "main.c - Visual Studio Code"),
            window(5, "devenv.exe", "Visual Studio"),
        ];
        assert_eq!(ids("在记事本窗口中输入“notepad++”", &windows), [2]);
        assert_eq!(ids("Type “Visual Studio” into Notepad++", &windows), [3]);
        assert_eq!(ids("inspect Visual Studio Code", &windows), [4]);
        assert_eq!(ids("在VS Code和记事本对比结果", &windows), [4, 2]);
        assert_eq!(ids("在“记事本”窗口中搜索", &windows), [2]);
        assert!(resolve("在记事本输入 Hello", &windows[..1]).is_err());
        assert!(resolve("在“日志.txt - 记事本”窗口中搜索", &[window(7, "chrome.exe", "日志.txt - 记事本")]).is_err());
        assert!(resolve("在 NotepadPlus 窗口输入 Hello", &windows).is_err());
    }
    #[test]
    fn same_app_needs_a_distinguishing_title_or_an_exact_count() {
        let windows = [
            window(1, "notepad.exe", "log-A.txt - Notepad"),
            window(2, "notepad.exe", "log-B.txt - Notepad"),
            window(3, "postman.exe", "Postman"),
        ];
        assert!(resolve("在记事本中输入“x”", &windows).is_err());
        assert_eq!(ids("在“log-B.txt”窗口点击刷新", &windows), [2]);
        assert_eq!(ids("对比“log-B.txt”和“log-A.txt”窗口", &windows), [2, 1]);
        assert_eq!(ids("在记事本窗口“log-A.txt”点击刷新", &windows), [1]);
        assert_eq!(ids("对比两个记事本中的状态", &windows), [1, 2]);
        assert!(resolve("比较三个记事本窗口", &windows).is_err());
        assert!(resolve("比较两个窗口", &windows).is_err());
        assert!(resolve("在“log-”窗口点击刷新", &windows).is_err());
        assert!(resolve("在“log-A.txt”窗口和“missing”窗口对比", &windows).is_err());
    }
    #[test]
    fn current_is_explicit_and_quoted_labels_never_grant_access() {
        let windows = [window(1, "tools.exe", "仪表监视器"), window(2, "msedge.exe", "fixture"), window(3, "calc.exe", "calc")];
        assert_eq!(ids("查看当前窗口的连接状态", &windows), [1]);
        assert_eq!(ids("帮我看一下屏幕", &windows), [1]);
        assert_eq!(ids("Inspect the previous window", &windows), [1]);
        assert_eq!(ids("在仪表监视器窗口中点击“Edge”按钮", &windows), [1]);
        assert_eq!(ids("对比计算器与 Edge 的状态", &windows), [3, 2]);
        assert_eq!(ids("在Edge中输入“计算器”，再点击“当前窗口”", &windows), [2]);
        assert!(!wants_current("输入“当前窗口”"));
        assert!(wants_current("inspect the active window"));
        for s in ["点击刷新", "点击“Edge”", "输入“当前窗口”", "在“未知”窗口点击", "输入“chrome", "type calculator", "查看工作窗口"] {
            assert!(resolve(s, &windows).is_err(), "{s}");
        }
        assert!(resolve("查看当前窗口", &[window(1, "qccom-portable.exe", "stub")]).is_err());
    }
    #[test]
    fn named_window_order_limits_and_duplicate_references() {
        let windows = [
            window(1, "excel.exe", "Book1"),
            window(2, "msedge.exe", "Edge"),
            window(3, "mqttx.exe", "mqtt"),
            window(4, "chrome.exe", "Google Chrome"),
        ];
        assert_eq!(ids("比较 MQTTX 与 Edge 以及 Excel，再看 MQTTX", &windows), [3, 2, 1]);
        assert!(resolve("比较chrome、edge、mqttx和excel", &windows).is_err());
        assert!(resolve("点击浏览器里的按钮", &windows).is_err());
        assert!(resolve("查看 Chrome 和记事本窗口", &windows).is_err());
    }
    #[test]
    fn only_explicit_unambiguous_system_launch_requests() {
        for (s, exe) in [
            ("请帮我打开记事本并输入“Hello”", "notepad.exe"),
            ("打开“计算器”然后输入 2+2", "calc.exe"),
            ("launch Paint and inspect the toolbar", "mspaint.exe"),
            ("open Notepad.exe and type “Calculator”", "notepad.exe"),
        ] {
            assert_eq!(should_launch(s, &[]), Some(exe), "{s}");
        }
        for s in [
            "不要打开记事本",
            "怎么打开记事本",
            "请打开记事本和计算器",
            "open notepad /a",
            "打开C:\\记事本.exe",
            "点击“打开记事本”",
            "打开Chrome",
            "打开记事本.exe.bat",
            "open notepad++",
            "open calculator?",
        ] {
            assert_eq!(launchable(s), None, "{s}");
        }
        assert_eq!(should_launch("打开计算器", &[window(3, "calculatorapp.exe", "Calc")]), None);
        assert_eq!(should_launch("打开记事本", &[window(1, "notepad.exe", "A"), window(2, "notepad.exe", "B")]), None);
    }
}
