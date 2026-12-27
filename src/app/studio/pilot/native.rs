//! Windows UI Automation client. Each operation runs in the caller's worker,
//! creates a fresh COM apartment and resolves the exact approved target again.
//! No clipboard, cursor movements, global keyboard hooks or SendInput.
mod capture;

use super::super::desktop::{window_application, Target};
use super::{printable, Control, Input, Snapshot};
use capture::Frame;
use sha2::{Digest, Sha256};
use std::{
    sync::atomic::{AtomicBool, Ordering},
    time::{Duration, Instant},
};
use windows::{
    core::BSTR,
    Win32::{
        Foundation::{E_NOINTERFACE, HWND as Window},
        System::{Com::*, Ole::*, Variant::VT_I4},
        UI::Accessibility::*,
    },
};
use windows_sys::Win32::{
    Foundation::HWND,
    UI::{Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
};

const STALE: &str = "窗口、控件或可用状态已改变，请重新观察。";
const STOP: &str = "已停止";
const UI_ERROR: &str = "应用不支持该辅助功能或未及时响应。";
const UNKNOWN: &str = "操作已提交，但无法验证结果。请手动核对，勿重复操作。";

const OCCUPIED: &str = "输入框已有内容，已保留原文，未自动填写。";
const SM_FLAGS: u32 = SMTO_ABORTIFHUNG | SMTO_ERRORONEXIT | SMTO_BLOCK;

fn title(target: &Target, cancel: &AtomicBool) -> Result<String, String> {
    if cancel.load(Ordering::Acquire) {
        return Err(STOP.into());
    }
    let hwnd = target.handle as HWND;
    let mut text = [0; 513];
    let mut pid = 0;
    // SAFETY: opaque HWND is only passed to the OS, never dereferenced.
    // Read one more character than the picker to reject truncated titles.
    unsafe {
        if hwnd.is_null()
            || GetWindowThreadProcessId(hwnd, &mut pid) == 0
            || pid != target.pid
            || pid == std::process::id()
            || GetAncestor(hwnd, GA_ROOT) != hwnd
            || IsWindowVisible(hwnd) == 0
            || IsWindowEnabled(hwnd) == 0
            || IsIconic(hwnd) != 0
            || IsHungAppWindow(hwnd) != 0
        {
            return Err("目标窗口不可用，请还原窗口或关闭模式对话框。".into());
        }
        let len = GetWindowTextW(hwnd, text.as_mut_ptr(), text.len() as i32);
        if len <= 0 || len >= 512 {
            return Err(STALE.into());
        }
        String::from_utf16(&text[..len as usize]).map_err(|_| STALE.to_owned())
    }
}

fn validate(target: &Target, cancel: &AtomicBool) -> Result<HWND, String> {
    if title(target, cancel)? != target.title {
        return Err(STALE.into());
    }
    Ok(target.handle as HWND)
}

fn added_dirty_mark(before: &str, after: &str) -> bool {
    let clean = |s: &str| s.chars().filter(|ch| !matches!(ch, '\u{200b}'..='\u{200f}' | '\u{feff}')).collect::<String>();
    let before = clean(before);
    !before.trim().is_empty() && !before.starts_with('*') && clean(after).strip_prefix('*') == Some(before.as_str())
}

// Only for the single post-write observation. Never rebind by caption or
// accept a renamed file, switched tab or a change of application.
pub(super) fn follow_rename(target: &Target, cancel: &AtomicBool) -> Result<Target, String> {
    let current = title(target, cancel)?;
    if current == target.title {
        guard_window(target, cancel)?;
        return Ok(target.clone());
    }
    if !added_dirty_mark(&target.title, &current) || !is_notepad(target) {
        return Err(STALE.into());
    }
    let updated = Target { title: current, ..target.clone() };
    guard_window(&updated, cancel)?;
    Ok(updated)
}

fn is_notepad(target: &Target) -> bool {
    window_application(target).as_deref() == Some("notepad.exe") && class(target.handle as HWND).as_deref() == Ok("notepad")
}

fn unsupported(e: &windows::core::Error) -> bool {
    // UIA returns S_OK with a null interface for an unsupported pattern.
    // windows-rs converts that case to Error::empty. Never fall back on
    // an access denial, transient timeout or a failure during invocation.
    e.code().0 == 0 || e.code() == E_NOINTERFACE || e.code().0 as u32 == UIA_E_NOTSUPPORTED
}

fn push_button(class: &str, style: i32) -> bool {
    class == "button" && style as u32 & WS_CHILD != 0 && matches!(style & BS_TYPEMASK, BS_PUSHBUTTON | BS_DEFPUSHBUTTON)
}

fn notepad_edit(class: &str, style: i32) -> bool {
    matches!(class, "edit" | "richeditd2dpt" | "richedit50w" | "richedit20w") && style as u32 & WS_CHILD != 0 && style & ES_MULTILINE != 0 && style & (ES_PASSWORD | ES_READONLY) == 0
}

fn empty_only(len: Option<usize>) -> Result<(), String> {
    match len {
        Some(0) => Ok(()),
        Some(_) => Err(OCCUPIED.into()),
        None => Err("无法核对输入框是否为空，未自动填写。".into()),
    }
}

enum Editor {
    Value(IUIAutomationValuePattern),
    Notepad(HWND),
}

fn restricted(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    [
        "wt.exe",
        "wsl.exe",
        "mintty.exe",
        "putty.exe",
        "kitty.exe",
        "hyper.exe",
        "tabby.exe",
        "cmd",
        "mshta.exe",
        "regedit.exe",
        "rundll32.exe",
        "explorer.exe",
        "run",
        "运行",
    ]
    .contains(&lower.trim())
        || [
            "consolewindowclass",
            "command prompt",
            "cmd.exe",
            "cmdline",
            "ssh client",
            "shell prompt",
            "bash.exe",
            "pwsh.exe",
            "passwd",
            "passcode",
            "passphrase",
            "密码",
            "cascadia_hosting_window_class",
            "terminal",
            "powershell",
            "conhost",
            "openconsole",
            "xshell",
            "securecrt",
            "mobaxterm",
            "wezterm",
            "alacritty",
            "conemu",
            "password",
            "credential",
            "logonui",
            "consent.exe",
            "keepass",
            "bitwarden",
            "终端",
            "命令提示符",
            "口令",
            "凭据",
        ]
        .iter()
        .any(|s| lower.contains(s))
}

fn class(hwnd: HWND) -> Result<String, String> {
    let mut buf = [0; 256];
    let len = unsafe { GetClassNameW(hwnd, buf.as_mut_ptr(), buf.len() as i32) };
    if len <= 0 {
        return Err(STALE.into());
    }
    Ok(String::from_utf16_lossy(&buf[..len as usize]).to_ascii_lowercase())
}

fn guard_window(target: &Target, cancel: &AtomicBool) -> Result<HWND, String> {
    let hwnd = validate(target, cancel)?;
    if restricted(&class(hwnd)?) || restricted(&target.title) || restricted(&window_application(target).ok_or(STALE)?) {
        return Err("不允许自动操作终端、系统外壳或凭据窗口。".into());
    }
    Ok(hwnd)
}

// UI Automation's GetRuntimeId transfers ownership of a SAFEARRAY of i32.
// Refuse providers returning oversized, empty or ill-typed runtime IDs.
fn runtime_id(element: &IUIAutomationElement) -> Option<Vec<i32>> {
    struct Array(*mut SAFEARRAY);
    impl Drop for Array {
        fn drop(&mut self) {
            unsafe {
                let _ = SafeArrayDestroy(self.0);
            }
        }
    }
    unsafe {
        let raw = element.GetRuntimeId().ok()?;
        if raw.is_null() {
            return None;
        }
        let array = Array(raw);
        if SafeArrayGetDim(array.0) != 1 || SafeArrayGetElemsize(array.0) != 4 || SafeArrayGetVartype(array.0).ok()? != VT_I4 {
            return None;
        }
        let start = SafeArrayGetLBound(array.0, 1).ok()?;
        let end = SafeArrayGetUBound(array.0, 1).ok()?;
        if !(0..64).contains(&end.checked_sub(start)?) {
            return None;
        }
        (start..=end)
            .map(|i| {
                let mut v = 0i32;
                SafeArrayGetElement(array.0, &i, (&mut v as *mut i32).cast()).ok()?;
                Some(v)
            })
            .collect()
    }
}

struct Apartment;
impl Drop for Apartment {
    fn drop(&mut self) {
        unsafe { CoUninitialize() }
    }
}

// Keep apartment last: release automation objects before CoUninitialize.
struct Session<'a> {
    target: &'a Target,
    cancel: &'a AtomicBool,
    frame: Frame,
    deadline: Instant,
    uia: IUIAutomation2,
    walker: IUIAutomationTreeWalker,
    cache: IUIAutomationCacheRequest,
    root: IUIAutomationElement,
    _apartment: Apartment,
}

impl<'a> Session<'a> {
    fn new(target: &'a Target, cancel: &'a AtomicBool) -> Result<Self, String> {
        let hwnd = guard_window(target, cancel)?;
        let frame = Frame::get(hwnd)?;
        let deadline = Instant::now() + Duration::from_secs(8);
        // SAFETY: worker is MTA, all COM objects remain on this thread. Timeout
        // settings also apply to slow clients when crossing process boundaries.
        unsafe {
            CoInitializeEx(None, COINIT_MULTITHREADED).ok().map_err(|_| UI_ERROR)?;
            let apartment = Apartment;
            let uia: IUIAutomation2 = CoCreateInstance(&CUIAutomation8, None, CLSCTX_INPROC_SERVER).map_err(|_| UI_ERROR)?;
            uia.SetConnectionTimeout(1000).map_err(|_| UI_ERROR)?;
            uia.SetTransactionTimeout(1200).map_err(|_| UI_ERROR)?;
            let root = uia.ElementFromHandle(Window(hwnd)).map_err(|_| UI_ERROR)?;
            if root.CurrentNativeWindowHandle().map_err(|_| STALE)?.0 != hwnd || root.CurrentProcessId().map_err(|_| STALE)? as u32 != target.pid {
                return Err(STALE.into());
            }
            let walker = uia.ControlViewWalker().map_err(|_| UI_ERROR)?;
            let cache = uia.CreateCacheRequest().map_err(|_| UI_ERROR)?;
            for id in [
                UIA_ProcessIdPropertyId,
                UIA_ControlTypePropertyId,
                UIA_IsPasswordPropertyId,
                UIA_IsOffscreenPropertyId,
                UIA_IsEnabledPropertyId,
                UIA_IsKeyboardFocusablePropertyId,
                UIA_HasKeyboardFocusPropertyId,
                UIA_NativeWindowHandlePropertyId,
                UIA_BoundingRectanglePropertyId,
                UIA_ClassNamePropertyId,
                UIA_AutomationIdPropertyId,
            ] {
                cache.AddProperty(id).map_err(|_| UI_ERROR)?;
            }
            Ok(Self {
                target,
                cancel,
                frame,
                deadline,
                uia,
                walker,
                cache,
                root,
                _apartment: apartment,
            })
        }
    }

    fn check(&self) -> Result<(), String> {
        if self.cancel.load(Ordering::Acquire) {
            return Err(STOP.into());
        }
        if Instant::now() > self.deadline {
            return Err("读取窗口控件超时，请稍后重试。".into());
        }
        Ok(())
    }

    fn valid_child(&self, hwnd: HWND) -> bool {
        let mut pid = 0;
        unsafe {
            !hwnd.is_null()
                && hwnd as isize != self.target.handle
                && GetAncestor(hwnd, GA_ROOT) as isize == self.target.handle
                && GetWindowThreadProcessId(hwnd, &mut pid) != 0
                && pid == self.target.pid
                && IsWindowVisible(hwnd) != 0
        }
    }

    // Traverse only the selected root's control-view descendants, not the
    // entire desktop. Never include a password node or descend into one.
    fn scan(&self) -> Result<(Vec<(Control, IUIAutomationElement)>, bool), String> {
        let mut rows = Vec::new();
        let mut protected = false;
        let mut stack = vec![(self.root.clone(), 0)];
        let mut budget = 384;
        while let Some((parent, depth)) = stack.pop() {
            self.check()?;
            if depth == 24 {
                protected = true;
                continue;
            }
            // UIA uses a null element (represented by Err) for end of siblings.
            let mut next = unsafe { self.walker.GetFirstChildElementBuildCache(&parent, &self.cache) };
            while let Ok(element) = next {
                self.check()?;
                if budget == 0 || rows.len() >= 128 {
                    return Ok((rows, true));
                }
                budget -= 1;
                unsafe {
                    if element.CachedIsPassword().is_none_or_true() {
                        protected = true;
                    } else if element.CachedProcessId().is_ok_and(|n| n as u32 == self.target.pid) && !element.CachedIsOffscreen().is_none_or_true() {
                        if let Some(control) = self.describe(&element) {
                            rows.push((control, element.clone()));
                        }
                        stack.push((element.clone(), depth + 1));
                    }
                    next = self.walker.GetNextSiblingElementBuildCache(&element, &self.cache);
                }
            }
        }
        Ok((rows, protected))
    }

    #[allow(non_upper_case_globals)]
    fn describe(&self, el: &IUIAutomationElement) -> Option<Control> {
        // Do not read or export the value of any edit box. A label is only
        // requested after checking the password flag and owner.
        unsafe {
            if el.CachedIsPassword().is_none_or_true() || el.CachedIsOffscreen().is_none_or_true() || el.CachedProcessId().ok()? as u32 != self.target.pid {
                return None;
            }
            let role = match el.CachedControlType().ok()? {
                UIA_EditControlTypeId => "Edit",
                UIA_DocumentControlTypeId => "Document",
                UIA_ButtonControlTypeId | UIA_SplitButtonControlTypeId => "Button",
                UIA_ListControlTypeId => "List",
                UIA_ListItemControlTypeId => "ListItem",
                UIA_TextControlTypeId => "Text",
                UIA_MenuItemControlTypeId => "MenuItem",
                UIA_TabItemControlTypeId => "TabItem",
                UIA_TreeItemControlTypeId => "TreeItem",
                UIA_DataItemControlTypeId => "DataItem",
                UIA_RadioButtonControlTypeId => "RadioButton",
                UIA_CheckBoxControlTypeId => "CheckBox",
                UIA_HyperlinkControlTypeId => "Hyperlink",
                UIA_ComboBoxControlTypeId => "ComboBox",
                UIA_StatusBarControlTypeId => "StatusBar",
                UIA_CustomControlTypeId => "Custom",
                _ => return None,
            };
            let rect = self.frame.relative(el.CachedBoundingRectangle().ok()?)?;
            let hwnd = el.CachedNativeWindowHandle().ok()?.0;
            let native = self.valid_child(hwnd);
            if !hwnd.is_null() && !native && hwnd as isize != self.target.handle {
                return None;
            }
            let kind = el.CachedClassName().ok()?.to_string();
            let id = el.CachedAutomationId().ok()?.to_string();
            if restricted(&kind) || restricted(&id) || kind.len() > 512 || id.len() > 512 {
                return None;
            }
            let native_edit = native && class(hwnd).ok().is_some_and(|s| s == "edit" || s.starts_with("richedit"));
            if ((role == "Edit" && native) || native_edit) && GetWindowLongPtrW(hwnd, GWL_STYLE) & ES_PASSWORD as isize != 0 {
                return None;
            }
            let label = el.CurrentName().ok()?;
            if label.len() > 512 {
                return None;
            }
            let raw = label.to_string();
            if matches!(role, "Edit" | "Document") && restricted(&raw) {
                return None;
            }
            let mut name = printable(&raw, 128);
            if raw.chars().count() > 128 {
                name.push('…');
            }
            if name.trim().is_empty() {
                if matches!(role, "Text" | "Custom" | "StatusBar") {
                    return None;
                }
                name = format!("[{role}]");
            }
            let rid = runtime_id(el)?;
            let mut identity = format!("{}:{}:{:?}:{:?}:{:?}:{:?}:{:?}", self.target.pid, self.target.handle, rid, hwnd, kind, id, raw);
            let enabled = el.CachedIsEnabled().ok()?.as_bool();
            let focusable = el.CachedIsKeyboardFocusable().ok()?.as_bool();
            let focused = el.CachedHasKeyboardFocus().ok()?.as_bool();
            let editor = if enabled && focusable && (role == "Edit" || (role == "Document" && native_edit)) {
                self.editor(el)
            } else {
                None
            };
            let writable = editor.is_some();
            if matches!(editor, Some(Editor::Notepad(_))) {
                identity.push_str(":native-notepad");
            }
            let navigable = enabled && native && focusable && matches!(role, "Edit" | "Document" | "List" | "ComboBox");
            let click = Click::pattern(self, el, role);
            if matches!(click, Some(Click::Push(_))) {
                identity.push_str(":native-push");
            }
            if let Some(state) = click.as_ref().and_then(Click::state) {
                identity.push_str(state);
                name.push_str(state);
            }
            let key = format!("{:x}", Sha256::digest(identity.as_bytes()));
            Some(Control {
                role: role.into(),
                key,
                name,
                enabled,
                writable,
                clickable: enabled && click.is_some(),
                navigable,
                focused,
                rect: Some(rect),
            })
        }
    }
}

trait Unavailable {
    fn is_none_or_true(self) -> bool;
}
impl Unavailable for windows::core::Result<windows::core::BOOL> {
    fn is_none_or_true(self) -> bool {
        self.map_or(true, |b| b.as_bool())
    }
}

enum Click {
    Invoke(IUIAutomationInvokePattern),
    Push(HWND),
    Toggle(IUIAutomationTogglePattern),
    Select(IUIAutomationSelectionItemPattern),
}

impl Click {
    fn pattern(session: &Session<'_>, el: &IUIAutomationElement, role: &str) -> Option<Self> {
        unsafe {
            match role {
                "CheckBox" => Some(Self::Toggle(el.GetCurrentPatternAs(UIA_TogglePatternId).ok()?)),
                "RadioButton" | "TabItem" | "ListItem" | "TreeItem" | "DataItem" => Some(Self::Select(el.GetCurrentPatternAs(UIA_SelectionItemPatternId).ok()?)),
                "Button" | "MenuItem" | "Hyperlink" | "Custom" => match el.GetCurrentPatternAs(UIA_InvokePatternId) {
                    Ok(pattern) => Some(Self::Invoke(pattern)),
                    Err(error) if role == "Button" && unsupported(&error) && el.CurrentIsKeyboardFocusable().ok()?.as_bool() => {
                        let hwnd = session.bound_child(el)?;
                        push_button(&class(hwnd).ok()?, GetWindowLongPtrW(hwnd, GWL_STYLE) as i32).then_some(Self::Push(hwnd))
                    }
                    _ => None,
                },
                _ => None,
            }
        }
    }

    fn state(&self) -> Option<&'static str> {
        unsafe {
            match self {
                Self::Invoke(_) | Self::Push(_) => None,
                Self::Toggle(p) => {
                    let state = p.CurrentToggleState().ok()?;
                    Some(if state == ToggleState_On {
                        " [on]"
                    } else if state == ToggleState_Off {
                        " [off]"
                    } else {
                        " [mixed]"
                    })
                }
                Self::Select(p) => Some(if p.CurrentIsSelected().ok()?.as_bool() { " [selected]" } else { " [unselected]" }),
            }
        }
    }
}

pub(super) fn inspect(target: &Target, capture: bool, cancel: &AtomicBool) -> Result<Snapshot, String> {
    let session = Session::new(target, cancel)?;
    let (rows, protected) = session.scan()?;
    let frame = session.frame;
    if frame != Frame::get(validate(target, cancel)?)? {
        return Err(STALE.into());
    }
    let jpeg = if capture {
        if protected {
            return Err("窗口含受保护的控件或控件过多，已阻止截图。请改用控件列表。".into());
        }
        Some(frame.jpeg(target, cancel)?)
    } else {
        None
    };
    session.check()?;
    Ok(Snapshot {
        controls: rows.into_iter().map(|row| row.0).collect(),
        jpeg,
        width: frame.width,
        height: frame.height,
    })
}

fn navigation(key: &str) -> Option<u16> {
    Some(match key {
        "Up" => VK_UP,
        "Down" => VK_DOWN,
        "Left" => VK_LEFT,
        "Right" => VK_RIGHT,
        "Home" => VK_HOME,
        "End" => VK_END,
        "PageUp" => VK_PRIOR,
        "PageDown" => VK_NEXT,
        _ => return None,
    })
}

impl Session<'_> {
    // Validate the current element and its ancestry *after* acquiring a
    // pattern, just before the operation. No coordinate or label fallback.
    fn recheck(&self, el: &IUIAutomationElement, expected: &Control) -> Result<(), String> {
        self.check()?;
        unsafe {
            let mut node = el.clone();
            let mut found = false;
            for _ in 0..=24 {
                if self.uia.CompareElements(&node, &self.root).map_err(|_| STALE)?.as_bool() {
                    found = true;
                    break;
                }
                if node.CurrentProcessId().map_err(|_| STALE)? as u32 != self.target.pid || node.CurrentIsPassword().is_none_or_true() {
                    return Err(STALE.into());
                }
                node = self.walker.GetParentElement(&node).map_err(|_| STALE)?;
            }
            if !found {
                return Err(STALE.into());
            }
            let live = el.BuildUpdatedCache(&self.cache).map_err(|_| STALE)?;
            let mut current = self.describe(&live).ok_or(STALE)?;
            // Switching from the confirmation UI can change focus, never
            // change the element, its bounds, purpose or supported actions.
            current.focused = expected.focused;
            if current != *expected || !current.enabled || Frame::get(guard_window(self.target, self.cancel)?)? != self.frame {
                return Err(STALE.into());
            }
        }
        self.check()
    }

    fn bound_child(&self, el: &IUIAutomationElement) -> Option<HWND> {
        unsafe {
            let hwnd = el.CurrentNativeWindowHandle().ok()?.0;
            if !self.valid_child(hwnd) || IsWindowEnabled(hwnd) == 0 || restricted(&class(hwnd).ok()?) {
                return None;
            }
            let child = self.uia.ElementFromHandle(Window(hwnd)).ok()?;
            self.uia.CompareElements(el, &child).ok()?.as_bool().then_some(hwnd)
        }
    }

    fn editor(&self, el: &IUIAutomationElement) -> Option<Editor> {
        unsafe {
            match el.GetCurrentPatternAs::<IUIAutomationValuePattern>(UIA_ValuePatternId) {
                Ok(p) if !p.CurrentIsReadOnly().is_none_or_true() => Some(Editor::Value(p)),
                Err(error) if unsupported(&error) && is_notepad(self.target) => {
                    let hwnd = self.bound_child(el)?;
                    notepad_edit(&class(hwnd).ok()?, GetWindowLongPtrW(hwnd, GWL_STYLE) as i32).then_some(Editor::Notepad(hwnd))
                }
                _ => None,
            }
        }
    }

    fn ensure_empty(&self, el: &IUIAutomationElement, editor: &Editor) -> Result<(), String> {
        self.check()?;
        unsafe {
            if el.CurrentIsPassword().is_none_or_true() {
                return Err(STALE.into());
            }
            let len = match editor {
                Editor::Value(p) => p.CurrentValue().ok().map(|v| v.len()),
                Editor::Notepad(hwnd) => {
                    if !self.valid_child(*hwnd) || !notepad_edit(&class(*hwnd)?, GetWindowLongPtrW(*hwnd, GWL_STYLE) as i32) {
                        return Err(STALE.into());
                    }
                    let mut n = 0usize;
                    (SendMessageTimeoutW(*hwnd, WM_GETTEXTLENGTH, 0, 0, SM_FLAGS, 400, &mut n) != 0).then_some(n)
                }
            };
            // A space, a single newline, and an unreadable value must all
            // refuse auto-fill. Never log or send any prior content.
            empty_only(len)
        }
    }

    // Notepad RichEdit can expose TextPattern without ValuePattern. Only
    // insert into a verified empty, focused Notepad child. Do not emulate
    // Select All, replace existing text or use an unscoped typing fallback.
    fn fill_notepad(&self, el: &IUIAutomationElement, hwnd: HWND, text: &str) -> Result<(), String> {
        // WinUser.h EM_REPLACESEL, a system-marshalled edit control message.
        const EM_REPLACESEL: u32 = 0x00c2;
        let encoded: Vec<_> = text.encode_utf16().chain([0]).collect();
        self.check_native_focus(el, hwnd)?;
        self.ensure_empty(el, &Editor::Notepad(hwnd))?;
        self.check()?;
        // SAFETY: the exact native child is bound to the approved UIA element.
        // Both buffers stay alive through these synchronous, bounded Windows
        // messages. EM_REPLACESEL wParam TRUE keeps the edit undoable.
        unsafe {
            if !self.valid_child(hwnd) || GetForegroundWindow() as isize != self.target.handle {
                return Err(STALE.into());
            }
            if SendMessageTimeoutW(hwnd, EM_REPLACESEL, 1, encoded.as_ptr() as isize, SM_FLAGS, 750, std::ptr::null_mut()) == 0 {
                return Err(UNKNOWN.into());
            }
            if !self.valid_child(hwnd) || el.CurrentIsPassword().is_none_or_true() || self.bound_child(el) != Some(hwnd) {
                return Err(UNKNOWN.into());
            }
            // Read up to one excess character to detect truncation or other
            // concurrent edits. Window title may now have an unsaved marker.
            let mut readback = vec![0u16; encoded.len() + 1];
            let mut count = 0usize;
            if SendMessageTimeoutW(hwnd, WM_GETTEXT, readback.len(), readback.as_mut_ptr() as isize, SM_FLAGS, 500, &mut count) == 0
                || count != encoded.len() - 1
                || readback[..encoded.len()] != encoded
            {
                return Err(UNKNOWN.into());
            }
        }
        Ok(())
    }

    fn write(&self, el: &IUIAutomationElement, control: &Control, text: &str, fill: bool) -> Result<String, String> {
        self.recheck(el, control)?;
        let editor = self.editor(el).ok_or(STALE)?;
        let empty = fill || matches!(editor, Editor::Notepad(_));
        if empty {
            // Reject an occupied field without first taking the user's focus.
            self.ensure_empty(el, &editor)?;
        }
        self.focus(el, control)?;
        self.recheck(el, control)?;
        match &editor {
            Editor::Notepad(hwnd) => self.fill_notepad(el, *hwnd, text)?,
            Editor::Value(pattern) => unsafe {
                let new_text = BSTR::from(text);
                if pattern.CurrentIsReadOnly().is_none_or_true() || !self.focused(el) || el.CurrentIsPassword().is_none_or_true() {
                    return Err("输入框只读、受保护或已失去焦点。".into());
                }
                validate(self.target, self.cancel)?;
                // UIA has no conditional write. Check again immediately before
                // SetValue and never retry a write with an unknown outcome.
                if empty {
                    self.ensure_empty(el, &editor)?;
                }
                self.check()?;
                if GetForegroundWindow() as isize != self.target.handle {
                    return Err(STALE.into());
                }
                pattern.SetValue(&new_text).map_err(|_| UNKNOWN)?;
                if el.CurrentIsPassword().is_none_or_true() || !pattern.CurrentValue().is_ok_and(|v| v == new_text) {
                    return Err(UNKNOWN.into());
                }
            },
        }
        Ok(if empty {
            "已填写空白输入框并核对回读结果。"
        } else {
            "已替换输入框全部内容并核对回读结果。"
        }
        .into())
    }

    fn focused(&self, el: &IUIAutomationElement) -> bool {
        unsafe { el.CurrentHasKeyboardFocus().is_ok_and(|v| v.as_bool()) && self.uia.GetFocusedElement().and_then(|focused| self.uia.CompareElements(el, &focused)).is_ok_and(|v| v.as_bool()) }
    }

    fn focus(&self, el: &IUIAutomationElement, control: &Control) -> Result<(), String> {
        if !control.writable && !control.navigable {
            return Err(STALE.into());
        }
        self.activate(el, control)
    }

    fn activate(&self, el: &IUIAutomationElement, control: &Control) -> Result<(), String> {
        self.recheck(el, control)?;
        // Give Windows the final decision on foreground activation. Never
        // attach input queues, simulate Alt, or override foreground locks.
        let hwnd = self.target.handle as HWND;
        unsafe {
            if GetForegroundWindow() != hwnd {
                if SetForegroundWindow(hwnd) == 0 {
                    return Err("Windows 未允许切换窗口，请先手动激活目标窗口。".into());
                }
                self.recheck(el, control)?;
                if GetForegroundWindow() != hwnd {
                    return Err("无法验证目标窗口已激活，未发送输入。".into());
                }
            }
        }
        if !self.focused(el) {
            self.check()?;
            unsafe {
                el.SetFocus().map_err(|_| "无法聚焦所选控件。")?;
            }
            for _ in 0..5 {
                self.check()?;
                if self.focused(el) {
                    return Ok(());
                }
                std::thread::sleep(Duration::from_millis(40));
            }
            return Err("无法验证所选控件的焦点，未发送输入。".into());
        }
        Ok(())
    }

    fn check_native_focus(&self, el: &IUIAutomationElement, hwnd: HWND) -> Result<(), String> {
        unsafe {
            let mut gui = GUITHREADINFO {
                cbSize: std::mem::size_of::<GUITHREADINFO>() as u32,
                ..Default::default()
            };
            let thread = GetWindowThreadProcessId(hwnd, std::ptr::null_mut());
            if self.bound_child(el) != Some(hwnd)
                || !self.focused(el)
                || thread == 0
                || GetForegroundWindow() as isize != self.target.handle
                || GetGUIThreadInfo(thread, &mut gui) == 0
                || gui.hwndFocus != hwnd
                || [VK_SHIFT, VK_MENU, VK_CONTROL, VK_LWIN, VK_RWIN].iter().any(|vk| GetAsyncKeyState(*vk as i32) < 0)
            {
                return Err("焦点已改变或仍按着修饰键，未发送输入。".into());
            }
        }
        validate(self.target, self.cancel)?;
        self.check()
    }

    fn press(&self, el: &IUIAutomationElement, control: &Control, vk: u16) -> Result<String, String> {
        // A previously focused editor can receive navigation without a
        // second prompt. Do not steal focus back if the user moved on.
        if control.focused {
            if !self.focused(el) {
                return Err("焦点已改变，未发送按键。".into());
            }
        } else {
            self.focus(el, control)?;
        }
        // Only a child HWND bound one-to-one to the UIA element may receive
        // navigation messages. Never inject into the global input stream or a
        // shared host such as a browser's renderer.
        unsafe {
            let hwnd = self.bound_child(el).ok_or(STALE)?;
            self.recheck(el, control)?;
            self.check_native_focus(el, hwnd)?;
            let scan = MapVirtualKeyW(vk.into(), MAPVK_VK_TO_VSC) & 0xff;
            let bits = 1 | (scan << 16) | (1 << 24);
            let send = |msg, lp: u32| SendMessageTimeoutW(hwnd, msg, vk as usize, lp as isize, SM_FLAGS, 400, std::ptr::null_mut()) != 0;
            if !self.valid_child(hwnd) {
                return Err(STALE.into());
            }
            if !send(WM_KEYDOWN, bits) || !self.valid_child(hwnd) || !send(WM_KEYUP, bits | 0xc000_0000) {
                return Err(UNKNOWN.into());
            }
        }
        Ok("导航按键已送达目标控件，页面变化以重新观察为准。".into())
    }
}

pub(super) fn act(target: &Target, control: &Control, input: &Input, cancel: &AtomicBool) -> Result<String, String> {
    let session = Session::new(target, cancel)?;
    let (rows, _) = session.scan()?;
    let mut matched = rows.iter().filter(|(c, _)| c.key == control.key);
    let (_, el) = matched.next().ok_or(STALE)?;
    if matched.next().is_some() || !control.enabled {
        return Err(STALE.into());
    }
    match input {
        Input::Focus => {
            session.focus(el, control)?;
            Ok("已验证目标控件获得焦点。".into())
        }
        Input::Key(key) if control.navigable => session.press(el, control, navigation(key).ok_or("不支持该导航按键。")?),
        Input::Type(value) | Input::Fill(value) if control.writable && super::safe_text(value, 512) && !value.trim().is_empty() && !value.contains("[已隐藏]") => {
            session.write(el, control, value, matches!(input, Input::Fill(_)))
        }
        Input::Click if control.clickable => {
            let pattern = Click::pattern(&session, el, &control.role).ok_or(STALE)?;
            let before = pattern.state();
            session.recheck(el, control)?;
            match &pattern {
                Click::Invoke(p) => {
                    unsafe {
                        p.Invoke().map_err(|_| UNKNOWN)?;
                    }
                    Ok("已向目标控件提交点击，实际结果以重新观察为准。".into())
                }
                Click::Push(hwnd) => {
                    // BM_CLICK asks an actual Win32 pushbutton to perform its
                    // own press/release. No screen coordinate is dispatched.
                    session.activate(el, control)?;
                    session.recheck(el, control)?;
                    session.check_native_focus(el, *hwnd)?;
                    unsafe {
                        if !push_button(&class(*hwnd)?, GetWindowLongPtrW(*hwnd, GWL_STYLE) as i32) || !session.valid_child(*hwnd) {
                            return Err(STALE.into());
                        }
                        if SendMessageTimeoutW(*hwnd, BM_CLICK, 0, 0, SM_FLAGS, 750, std::ptr::null_mut()) == 0 {
                            return Err(UNKNOWN.into());
                        }
                    }
                    Ok("已向目标按钮提交点击，实际结果以重新观察为准。".into())
                }
                Click::Toggle(p) => {
                    before.ok_or(STALE)?;
                    unsafe {
                        p.Toggle().map_err(|_| UNKNOWN)?;
                    }
                    let after = pattern.state();
                    if after.is_none() || after == before {
                        return Err(UNKNOWN.into());
                    }
                    Ok("已验证复选框状态变化。".into())
                }
                Click::Select(p) => {
                    unsafe {
                        p.Select().map_err(|_| UNKNOWN)?;
                        if !p.CurrentIsSelected().is_ok_and(|v| v.as_bool()) {
                            return Err(UNKNOWN.into());
                        }
                    }
                    Ok("已验证目标项选中。".into())
                }
            }
        }
        _ => Err("控件不支持此操作。".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shortcuts_and_terminal_surfaces_are_rejected() {
        for k in ["Enter", "Ctrl+S", "Delete", "Tab", "F4", "Up\n"] {
            assert_eq!(navigation(k), None);
        }
        for k in super::super::KEYS {
            assert!(navigation(k).is_some());
        }
        for name in ["cmd.exe", "Cascadia_Hosting_Window_Class", "WindowsTerminal.exe", "powershell_ise.exe", "口令管理", "CredentialDialog"] {
            assert!(restricted(name));
        }
        assert!(!restricted("notepad.exe"));
    }

    #[test]
    fn auto_fill_requires_a_known_zero_length() {
        assert!(empty_only(Some(0)).is_ok());
        assert!(empty_only(None).is_err());
        for occupied in [" ", "\r\n", "a", "中文", "🔍"] {
            assert_eq!(empty_only(Some(occupied.encode_utf16().count())).unwrap_err(), OCCUPIED);
        }
    }

    #[test]
    fn only_notepad_dirty_marker_counts_as_the_same_title() {
        assert!(added_dirty_mark("report - 记事本", "*report - 记事本"));
        assert!(added_dirty_mark("\u{200e}report - Notepad", "\u{200f}*report - Notepad"));
        for new in ["*report2", " report", "report*", "**report", "*report.exe", "* report", "*report\n"] {
            assert!(!added_dirty_mark("report", new));
        }
        assert!(!added_dirty_mark("*report", "**report"));
        assert!(!added_dirty_mark("", "*"));
    }

    #[test]
    fn win32_fallback_rejects_unknown_unsupported_or_read_only_controls() {
        let child = WS_CHILD as i32;
        assert!(push_button("button", child | BS_DEFPUSHBUTTON));
        for style in [BS_OWNERDRAW, BS_GROUPBOX, BS_RADIOBUTTON, BS_CHECKBOX] {
            assert!(!push_button("button", child | style));
        }
        assert!(!push_button("button", BS_PUSHBUTTON));
        assert!(!push_button("toolbar", child | BS_PUSHBUTTON));
        let editor = child | ES_MULTILINE;
        assert!(notepad_edit("richeditd2dpt", editor));
        assert!(!notepad_edit("richeditd2dpt", editor | ES_PASSWORD));
        assert!(!notepad_edit("edit", editor | ES_READONLY));
        assert!(!notepad_edit("edit", child));
        assert!(!notepad_edit("terminal", editor));
        assert!(unsupported(&windows::core::Error::empty()));
        assert!(!unsupported(&windows::core::Error::from_hresult(windows::Win32::Foundation::E_ACCESSDENIED)));
    }

    #[test]
    fn cancelled_request_never_opens_a_window() {
        let target = Target {
            handle: 0,
            pid: 0,
            title: "test".into(),
        };
        assert_eq!(inspect(&target, true, &AtomicBool::new(true)), Err(STOP.to_owned()));
        assert_eq!(follow_rename(&target, &AtomicBool::new(true)), Err(STOP.to_owned()));
    }
}
