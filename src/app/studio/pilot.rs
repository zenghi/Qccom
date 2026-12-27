//! Window-scoped desktop tasks. Observation is separated from authority:
//! model responses can only refer to numbered controls from the latest observation.
//! Authority derives from the user's current instruction or an explicit review.
//! A point in a preview can identify a control, never send input to a desktop pixel.
use super::*;
use crate::history::store::hash_of;
use serde_json::json;
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc,
};
use std::time::{Duration, Instant};
mod chat;
mod intent;
#[cfg(windows)]
mod native;
mod run;
mod target;
mod verify;
pub(super) use chat::Grant;
pub(super) use intent::requested;
#[cfg(test)]
mod tests;
mod view;

pub(super) use run::Pilot;
const MAX_STEPS: usize = 16;
const MAX_WINDOWS: usize = 3;
const KEYS: [&str; 8] = ["Up", "Down", "Left", "Right", "Home", "End", "PageUp", "PageDown"];

#[derive(Clone, Debug, PartialEq, Eq)]
struct Control {
    name: String,
    role: String,
    key: String,
    enabled: bool,
    focused: bool,
    clickable: bool,
    writable: bool,
    navigable: bool,
    rect: Option<[i32; 4]>,
}
#[derive(Clone, Debug, PartialEq, Eq)]
struct Snapshot {
    controls: Vec<Control>,
    jpeg: Option<Vec<u8>>,
    width: u32,
    height: u32,
}
#[derive(Clone, Debug, PartialEq, Eq)]
enum Input {
    Click,
    Type(String),
    // Only created locally. The native backend must check emptiness immediately before input.
    Fill(String),
    Key(String),
    Focus,
}
#[derive(Clone, Debug, PartialEq, Eq)]
struct Step {
    window: usize,
    control: Control,
    input: Input,
}

impl Step {
    // Re-resolve by actual element identity, never by row or caption alone.
    fn resolve(&self, screens: &[Snapshot]) -> Result<Self, String> {
        let screen = screens.get(self.window).ok_or("没有选择此窗口")?;
        let mut matches = screen.controls.iter().filter(|c| !c.key.is_empty() && c.key == self.control.key);
        let c = matches.next().ok_or("控件已消失，请重新识别")?;
        if matches.next().is_some() || c.name != self.control.name || c.role != self.control.role || !c.enabled {
            return Err("控件已变化或不可用，请重新识别".into());
        }
        let valid = match &self.input {
            Input::Key(key) => c.navigable && KEYS.contains(&key.as_str()),
            Input::Focus => c.writable || c.navigable,
            Input::Fill(s) | Input::Type(s) => c.writable && safe_text(s, 512) && !s.trim().is_empty() && !s.contains("[已隐藏]"),
            Input::Click => c.clickable,
        };
        if !valid {
            return Err("该控件不支持此操作，或参数不安全".into());
        }
        Ok(Self {
            window: self.window,
            control: c.clone(),
            input: self.input.clone(),
        })
    }

    // Optional pre-approval is deliberately limited to an explicitly picked, named
    // navigation/refresh control. All other model clicks are reviewed individually.
    fn permittable(&self) -> bool {
        self.input == Input::Click
            && self.control.enabled
            && self.control.clickable
            && (self.control.role == "TabItem"
                || (self.control.role == "Button"
                    && matches!(
                        self.control.name.trim().to_ascii_lowercase().as_str(),
                        "refresh" | "刷新" | "上页" | "下页" | "上一页" | "下一页" | "next page" | "previous page" | "展开" | "折叠" | "expand" | "collapse"
                    )))
    }

    fn caption(&self) -> String {
        let op = match &self.input {
            Input::Click => t("点击").into(),
            Input::Focus => t("聚焦控件").into(),
            Input::Key(key) => format!("{} {key}", t("按键")),
            Input::Type(_) => t("替换输入框全部内容").into(),
            Input::Fill(_) => t("填写空白输入框").into(),
        };
        format!("#{} · {op} · {} {}", self.window + 1, self.control.role, printable(&self.control.name, 100))
    }
}

fn safe_text(text: &str, max: usize) -> bool {
    text.chars().count() <= max && text.chars().all(visible)
}
fn visible(c: char) -> bool {
    !(c.is_control() || matches!(c,'\u{061c}' | '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{feff}'))
}
fn printable(text: &str, max: usize) -> String {
    text.chars().take(max).map(|c| if visible(c) { c } else { ' ' }).collect()
}

#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
enum Decision {
    Click { window: usize, control: usize },
    Point { window: usize, x: i32, y: i32 },
    Type { window: usize, control: usize, text: String },
    Key { window: usize, control: usize, key: String },
    Focus { window: usize, control: usize },
    Wait {},
    Done { summary: String },
    Blocked { summary: String },
}
#[derive(Debug, PartialEq, Eq)]
enum Next {
    Act(Step),
    Wait,
    End(bool, String),
}
fn decode(reply: &str, screens: &[Snapshot]) -> Result<Next, String> {
    if reply.len() > 8192 {
        return Err("桌面操作回复过长".into());
    }
    let choice: Decision = serde_json::from_str(reply.trim()).map_err(|_| "模型未返回有效的单步操作")?;
    let (w, c, input) = match choice {
        Decision::Click { window, control } => (window, control, Input::Click),
        Decision::Point { window, x, y } => {
            let image = window.checked_sub(1).and_then(|w| screens.get(w)).filter(|s| s.jpeg.is_some()).ok_or("该窗口没有可供定位的图像")?;
            if x < 0 || y < 0 || x as u32 >= image.width || y as u32 >= image.height {
                return Err("图像坐标越界".into());
            }
            let mut hits = image
                .controls
                .iter()
                .enumerate()
                .filter(|(_, c)| c.clickable && c.rect.is_some_and(|[l, t, r, b]| l <= x && x < r && t <= y && y < b));
            let (index, _) = hits.next().ok_or("此处没有可访问的按钮")?;
            if hits.next().is_some() {
                return Err("有多个控件重叠，请按编号定位".into());
            }
            (window, index + 1, Input::Click)
        }
        Decision::Type { window, control, text } => (window, control, Input::Type(text)),
        Decision::Key { window, control, key } => (window, control, Input::Key(key)),
        Decision::Focus { window, control } => (window, control, Input::Focus),
        Decision::Wait {} => return Ok(Next::Wait),
        Decision::Done { summary } => return Ok(Next::End(true, printable(&summary, 1024))),
        Decision::Blocked { summary } => return Ok(Next::End(false, printable(&summary, 1024))),
    };
    let window = w.checked_sub(1).ok_or("无效窗口编号")?;
    let id = c.checked_sub(1).ok_or("无效控件编号")?;
    let control = screens.get(window).and_then(|s| s.controls.get(id)).ok_or("控件编号超出所选范围")?.clone();
    Ok(Next::Act(Step { window, control, input }.resolve(screens)?))
}

fn context(goal: &str, targets: &[Target], screens: &[Snapshot], history: &[String], remaining: usize, image: Option<usize>, mask: impl Fn(&str) -> String) -> String {
    let windows: Vec<_> = targets
        .iter()
        .zip(screens)
        .enumerate()
        .map(|(i, (target, screen))| {
            let controls: Vec<_> = screen
                .controls
                .iter()
                .enumerate()
                .map(|(j, c)| {
                    json!({
                        "id":j+1,"role":c.role,"name":printable(&mask(&c.name),160),"enabled":c.enabled,"focused":c.focused,
                        "clickable":c.clickable,"writable":c.writable,"navigable":c.navigable,"rect":c.rect
                    })
                })
                .collect();
            json!({"id":i+1,"title":printable(&mask(&target.title),140),"controls":controls,"width":screen.width,"height":screen.height})
        })
        .collect();
    let history: Vec<_> = history.iter().map(|entry| mask(entry)).collect();
    json!({"goal":mask(goal),"windows":windows,"history":history,"remaining":remaining,"image_window":image.map(|n|n+1)}).to_string()
}
