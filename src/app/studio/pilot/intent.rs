//! Treat desktop routing, local execution and model authorization separately.
//! A task may match the router without granting any unattended input. Only
//! the user's own words can authorize a particular action or literal.
use super::{guard, safe_text, Control, Input, Snapshot, Step, KEYS};

const MARK: char = '\u{fffc}';

struct Request<'a> {
    words: String,
    quotes: Vec<&'a str>,
}

fn any(s: &str, terms: &[&str]) -> bool {
    terms.iter().any(|v| s.contains(v))
}

fn starts(s: &str, terms: &[&str]) -> bool {
    terms.iter().any(|v| s.starts_with(v))
}

fn polite(mut s: &str) -> &str {
    for word in ["请", "麻烦", "帮我", "直接", "自动", "please ", "help me "] {
        s = s.strip_prefix(word).unwrap_or(s).trim_start();
    }
    s
}

fn parse(text: &str) -> Option<Request<'_>> {
    if text.is_empty() || text.len() > 4096 || text.contains(['`', MARK]) || !safe_text(text, 1024) {
        return None;
    }
    let mut words = String::with_capacity(text.len());
    let mut quotes = Vec::new();
    let mut pair = None;
    for (i, ch) in text.char_indices() {
        if let Some((end, start)) = pair {
            if ch == end {
                let literal = &text[start..i];
                if literal.trim().is_empty() {
                    return None;
                }
                quotes.push(literal);
                pair = None;
            }
            continue;
        }
        let close = match ch {
            '“' => '”',
            '「' => '」',
            '『' => '』',
            '‘' => '’',
            '"' => '"',
            '\'' if !words.ends_with(|c: char| c.is_ascii_alphanumeric()) => '\'',
            '”' | '」' | '』' => return None,
            _ => {
                words.push(ch);
                continue;
            }
        };
        pair = Some((close, i + ch.len_utf8()));
        words.push(MARK);
    }
    if pair.is_some() {
        return None;
    }
    Some(Request { words, quotes })
}

// Only instructions outside quoted literals request actions or screenshots.
pub(super) fn action_words(goal: &str) -> Option<String> {
    parse(goal).map(|r| r.words.to_ascii_lowercase().replace("输入框", "字段"))
}

const SEE: &[&str] = &[
    "查看",
    "看一下",
    "看看",
    "看下",
    "读取",
    "识别",
    "比较",
    "对比",
    "检查",
    "分析",
    "inspect ",
    "look at ",
    "read ",
    "compare ",
    "读一下",
    "看一眼",
    "看一看",
    "核对",
    "告诉我",
    "check ",
    "show ",
];
const EDIT: &[&str] = &[
    "点击",
    "单击",
    "双击",
    "点一下",
    "按下",
    "按键",
    "键入",
    "聚焦",
    "输入",
    "填写",
    "填入",
    "写入",
    "切换到",
    "切到",
    "选中",
    "翻到",
    "展开",
    "折叠",
    "刷新",
    "click ",
    "type ",
    "enter ",
    "fill ",
    "press ",
    "focus ",
    "switch to ",
    "refresh ",
];
const APPS: &[&str] = &[
    "记事本",
    "计算器",
    "画图",
    "浏览器",
    "设备管理器",
    "任务管理器",
    "资源管理器",
    "notepad",
    "calculator",
    "paint",
    "browser",
    "chrome",
    "edge",
    "firefox",
    "excel",
    "word",
    "vscode",
    "vs code",
    "visual studio",
    "文件管理器",
    "mqttx",
    "sscom",
    "sscom32",
    "vofa+",
    "keil",
    "postman",
    "kicad",
    "zed",
    "wechat",
    "微信",
    "wps",
    "device manager",
    "task manager",
    "cursor",
];
const UI: &[&str] = &[
    "窗口",
    "屏幕",
    "输入框",
    "搜索框",
    "按钮",
    "控件",
    "文本框",
    "标签页",
    "window",
    "screen",
    "界面",
    " text box",
    " field",
    " button",
    " tab ",
    " search box",
];
const NEGATIVE: &[&str] = &[
    "不要",
    "不用",
    "请勿",
    "不想",
    "别给",
    "别让",
    "请别",
    "避免",
    "拒绝",
    "不该",
    "别点",
    "别按",
    "别动",
    "别在",
    "别打开",
    "不许",
    "不允许",
    "先别",
    "禁止",
    "不能",
    "不需要",
    "无需",
    "别帮",
    "暂不",
    "别替",
    "不执行",
    "不操作",
    "不输入",
    "不点击",
    "不修改",
    "不更改",
    "do not ",
    "don't ",
    "don’t ",
    "never ",
    "without ",
    "instead of ",
    "avoid ",
    "not to ",
];

fn readonly(s: &str) -> bool {
    if any(
        s,
        &[
            "只读",
            "只对比",
            "只比较",
            "仅比较",
            "仅对比",
            "仅看",
            "只读取",
            "仅读取",
            "只观察",
            "只检查",
            "仅检查",
            "仅核对",
            "只需识别",
            "仅查看",
            "只查看",
            "只看",
            "只需查看",
            "仅识别",
            "只识别",
            "仅分析",
            "只分析",
            "不操作",
            "不执行",
            "不修改",
            "不更改",
            "禁止操作",
            "不要操作",
            "不要修改",
            "别动",
            "read only",
            "read-only",
            "only inspect",
            "inspect only",
            "only read",
            "only look",
            "no changes",
            "without changing",
        ],
    ) {
        return true;
    }
    // An observation goal grants no mutation even if a label says "refresh".
    let clean = s.replace("输入框", "框").replace("刷新按钮", "按钮");
    any(s, SEE) && (any(s, NEGATIVE) || !any(&clean, EDIT))
}

pub(super) fn read_only(goal: &str) -> bool {
    parse(goal).is_none_or(|r| readonly(&r.words.to_ascii_lowercase()))
}

pub(in crate::app::studio) fn requested(text: &str) -> Option<&str> {
    let s = text.trim();
    let mut goal = s;
    let mut explicit = false;
    for prefix in ["桌面任务", "操作电脑", "控制电脑", "操作桌面", "/desktop ", "/pilot "] {
        if let Some(rest) = s.strip_prefix(prefix) {
            goal = rest.trim_start_matches([' ', '：', ':', '，', ',']);
            explicit = true;
            break;
        }
    }
    let request = parse(goal)?;
    let lower = request.words.to_ascii_lowercase();
    let words = polite(&lower);
    let observation = starts(words, SEE) && readonly(words) && any(words, &["当前窗口", "当前屏幕", "这个窗口", "屏幕上", "前台窗口", "current window", "active window", "current screen"]);
    if starts(words, NEGATIVE)
        || words.starts_with(MARK)
        || !observation && (words.contains(['?', '？']) || words.ends_with(['吗', '么', '呢']) || any(words, &["怎么", "是什么", "是否"]))
        || any(
            words,
            &[
                "如何",
                "为什么",
                "什么意思",
                "能不能",
                "可以吗",
                "教程",
                "示例",
                "解释",
                "伪代码",
                "写代码",
                "编写",
                "用代码",
                "脚本",
                "如何实现",
                "实现一个",
                "函数",
                "快捷键是什么",
                "how to ",
                "how do ",
                "how can ",
                "write code",
                "implement ",
                "example of ",
                "explain ",
                "tutorial ",
                "would you ",
                "can you ",
            ],
        )
        || (any(words, NEGATIVE) && !(any(words, SEE) && readonly(words)))
    {
        return None;
    }
    if explicit {
        return Some(goal);
    }
    if any(
        words,
        &[
            "qccom",
            "git窗口",
            "串口窗口",
            "mqtt窗口",
            "ble窗口",
            "tcp窗口",
            "终端窗口",
            "代码窗口",
            "串口日志",
            "项目窗口",
            "命令分组",
            "代码页面",
            "串口页面",
            "调试页面",
            "串口调试",
            "mqtt 页面",
            "mqtt页面",
            "git 页面",
            "git页面",
            "代码页",
            "搜索文件",
            "窗口列表",
            "列出窗口",
            "所有窗口",
            "list windows",
            "list open windows",
            "show windows",
            "all windows",
        ],
    ) {
        return None;
    }
    // "Windows" and "password" are not references to a window or to Word.
    let scoped = UI.iter().chain(APPS).any(|word| {
        words
            .match_indices(word)
            .any(|(i, _)| !word.is_ascii() || (!words[..i].ends_with(|c: char| c.is_ascii_alphanumeric()) && !words[i + word.len()..].starts_with(|c: char| c.is_ascii_alphanumeric())))
    });
    let direct = starts(words, SEE) || starts(words, EDIT) || starts(words, &["在", "把", "将", "打开", "启动", "进入", "切换", "open ", "launch ", "in ", "on ", "switch ", "go to "]);
    let inspect = any(words, SEE) && scoped;
    let perform = any(words, EDIT) && (scoped || starts(words, &["点击", "点一下", "单击", "click ", "press "]));
    (direct && (perform || inspect)).then_some(goal)
}

const SENSITIVE: &[&str] = &[
    "密码",
    "口令",
    "密钥",
    "凭证",
    "凭据",
    "验证码",
    "安全码",
    "付款",
    "支付",
    "转账",
    "银行",
    "信用卡",
    "登录",
    "授权",
    "提交",
    "删除",
    "清空",
    "命令",
    "终端",
    "脚本",
    "地址栏",
    "password",
    "passcode",
    "passwd",
    "credential",
    "pin code",
    "security code",
    "otp",
    "private key",
    "api key",
    "api_key",
    "token",
    "secret",
    "login",
    "sign in",
    "payment",
    "credit card",
    "submit",
    "delete",
    "address bar",
    "terminal",
    "shell",
    "powershell",
    "cmd.exe",
    "command",
    "javascript",
    "http:",
    "https:",
    "www.",
    "file:",
    "ssh:",
    "ftp:",
];

fn safe_field(c: &Control) -> bool {
    if !matches!(c.role.as_str(), "Edit" | "Document") || !c.enabled {
        return false;
    }
    let label = c.name.trim().to_ascii_lowercase();
    matches!(
        label.as_str(),
        "[edit]"
            | "[document]"
            | "edit"
            | "document"
            | "editor"
            | "text"
            | "text editor"
            | "text area"
            | "text box"
            | "search"
            | "search box"
            | "find"
            | "filter"
            | "文本"
            | "文本编辑器"
            | "文本编辑"
            | "text edit"
            | "edit control"
            | "编辑"
            | "编辑区"
            | "文本编辑区"
            | "文本区域"
            | "文本框"
            | "编辑区域"
            | "编辑器"
            | "输入框"
            | "搜索"
            | "搜索框"
            | "筛选"
            | "查找"
            | "查找内容"
            | "正文"
            | "文档"
    )
}

fn plain_literal(s: &str) -> bool {
    let lower = s.trim().to_ascii_lowercase();
    let head = lower.split_whitespace().next().unwrap_or("");
    !lower.is_empty()
        && safe_text(s, 512)
        && !any(&lower, SENSITIVE)
        && !matches!(
            head,
            "cmd" | "sh" | "bash" | "zsh" | "pwsh" | "run" | "sudo" | "rm" | "del" | "reg" | "curl" | "wget" | "ssh" | "python" | "python3" | "node" | "start" | "shutdown" | "format" | "powershell"
        )
        && s.chars().all(|ch| ch.is_alphanumeric() || " _-，。！？,!?".contains(ch))
        && !(s.trim().len() >= 4 && s.trim().chars().all(|c| c.is_ascii_digit()))
        && guard::mask(s, "", "").1 == 0
}

// Only literal values supplied by the user are eligible. No generated text,
// extraction from window labels, or reuse of the previous request.
fn literal<'a>(r: &'a Request<'a>, clause: &'a str) -> Option<&'a str> {
    let lower = clause.to_ascii_lowercase();
    let s = if let [value] = r.quotes.as_slice() {
        let (a, b) = lower.split_once(MARK)?;
        let after = starts(b.trim(), &["输入", "填入", "写入", "填写"]);
        let before = ["输入", "键入", "填入", "写入", "填写", "type", "enter", "fill", "fill in", "type in", "input"]
            .iter()
            .any(|v| a.trim_end_matches([' ', '：', ':']).ends_with(v));
        if !(before || after && a.trim_end().ends_with(['把', '将'])) {
            return None;
        }
        *value
    } else if r.quotes.is_empty() && r.words.trim() == clause && any(&lower, &["记事本", "notepad"]) {
        let action = ["输入", "键入", "写入", "填入", "type ", "enter "].into_iter().find_map(|v| lower.rfind(v).map(|i| i + v.len()))?;
        let value = clause[action..].trim_start_matches([' ', '：', ':']);
        if !any(&lower[..action], &["记事本", "notepad"])
            || value.chars().count() > 64
            || value.contains([' ', ',', '，', '。', '!', '?'])
            || any(
                value,
                &[
                    "后", "然后", "并", "再", "和", "点击", "执行", "保存", "发送", "复制", "内容", "结果", "窗口", "文件", "按钮", "输入", "一段", "当前", "时间", "文字", "框",
                ],
            )
        {
            return None;
        }
        value
    } else {
        return None;
    };
    plain_literal(s).then_some(s)
}

fn label_group(name: &str, role: &str) -> Option<&'static [&'static str]> {
    let name = if role == "TabItem" { name.strip_suffix(" [unselected]").unwrap_or(name) } else { name };
    let groups: &[&[&str]] = match role {
        "Button" => &[
            &["刷新", "refresh"],
            &["搜索", "search"],
            &["查找", "find"],
            &["上一页", "上页", "previous page"],
            &["下一页", "下页", "next page"],
            &["展开", "expand"],
            &["折叠", "collapse"],
        ],
        "TabItem" => &[
            &["详情", "详细信息", "details"],
            &["常规", "general"],
            &["日志", "logs", "log"],
            &["概览", "overview"],
            &["状态", "status"],
            &["预览", "preview"],
            &["属性", "properties"],
            &["设备", "devices"],
            &["设置", "settings"],
        ],
        _ => return None,
    };
    groups.iter().copied().find(|g| g.contains(&name))
}

fn click_request(r: &Request<'_>, part: &str, c: &Control) -> bool {
    if !c.clickable {
        return false;
    }
    let name = c.name.trim().to_ascii_lowercase();
    let Some(labels) = label_group(&name, &c.role) else {
        return false;
    };
    // A phrase used as text, e.g. "输入点击刷新", never authorizes a click.
    if any(part, &["输入", "填入", "写入", "填写", "键入", "type ", "enter ", "fill "]) {
        return false;
    }
    let mut body = part.trim();
    let mut action = false;
    for verb in ["点击", "单击", "点一下", "按下", "切换到", "切到", "选中", "click ", "switch to ", "select "] {
        if let Some((_, tail)) = part.split_once(verb) {
            body = tail.trim();
            action = true;
            break;
        }
    }
    let body = ["the ", "当前窗口里的", "当前窗口中的", "窗口里的", "窗口中的", "窗口的", "当前窗口的"]
        .iter()
        .find_map(|v| body.strip_prefix(v))
        .unwrap_or(body)
        .trim();
    let body = body.split(" in ").next().unwrap().split(" on ").next().unwrap().trim();
    let body = ["按钮", "标签页", "标签", "选项卡", " button", " tab"].iter().find_map(|s| body.strip_suffix(s)).unwrap_or(body).trim();
    let body = if body.chars().eq([MARK]) && r.quotes.len() == 1 && action {
        r.quotes[0].to_ascii_lowercase()
    } else {
        body.to_owned()
    };
    labels.contains(&body.as_str()) && (action || c.role == "Button" && starts(&body, &["刷新", "展开", "折叠", "refresh", "expand", "collapse"]))
}

fn key_request(s: &str) -> Option<&'static str> {
    let (_, key) = s.rsplit_once("按下").or_else(|| s.rsplit_once("press ")).or_else(|| s.rsplit_once('按'))?;
    let name = key.trim().trim_end_matches('键');
    let zh = ["上", "下", "左", "右", "行首", "行尾", "向上翻页", "向下翻页"];
    KEYS.iter()
        .zip(zh)
        .find_map(|(&key, alias)| (key.eq_ignore_ascii_case(name) || name.trim_start_matches("方向").trim_start_matches("向") == alias || name == alias).then_some(key))
}

fn unambiguous(screens: &[Snapshot], mut predicate: impl FnMut(&Control) -> bool) -> bool {
    screens.iter().flat_map(|s| &s.controls).filter(|c| predicate(c)).take(2).count() == 1
}

fn clauses(words: &str) -> Vec<String> {
    let mut parts = words.to_owned();
    for sep in ["，", "。", ",", "；", ";", "然后", "接着", "并且", "并", "再", " and then ", " then ", " and "] {
        parts = parts.replace(sep, "\n");
    }
    parts.split('\n').map(str::trim).filter(|s| !s.is_empty()).map(str::to_owned).collect()
}

fn allows(r: &Request<'_>, part: &str, step: &Step, screens: &[Snapshot]) -> Option<Step> {
    let lower = part.to_ascii_lowercase();
    let s = polite(&lower);
    let c = &step.control;
    let mut resolved = step.resolve(screens).ok()?;
    if c != &resolved.control {
        return None;
    }
    match &step.input {
        Input::Click if click_request(r, s, c) && unambiguous(screens, |other| other.enabled && click_request(r, s, other)) => {}
        Input::Type(text) | Input::Fill(text)
            if safe_field(c)
                && literal(r, part) == Some(text.as_str())
                && (screens.len() == 1 || any(&r.words.to_ascii_lowercase(), &["记事本", "notepad", "文本编辑器", "text editor"]))
                && unambiguous(screens, |other| other.enabled && other.writable) =>
        {
            resolved.input = Input::Fill(text.clone());
        }
        Input::Key(key) if c.focused && safe_field(c) && key_request(s) == Some(key.as_str()) => {}
        Input::Focus if safe_field(c) && unambiguous(screens, |other| other.enabled && other.writable) && (any(s, &["聚焦", "focus "]) || literal(r, part).is_some()) => {}
        _ => return None,
    }
    Some(resolved)
}

fn authorized_request(goal: &str) -> Option<Request<'_>> {
    let r = parse(goal)?;
    let words = r.words.to_ascii_lowercase();
    if readonly(&words)
        || any(&words, NEGATIVE)
        || any(&words, SENSITIVE)
        || any(&words, &["如果", "假如", "例如", "比如", "是否", "怎么", "如何", "if ", "when ", "unless ", "example ", "don't "])
        || words.contains(['?', '？'])
    {
        return None;
    }
    Some(r)
}

pub(super) fn automatic(goal: &str, step: &Step, screens: &[Snapshot]) -> Option<Step> {
    let r = authorized_request(goal)?;
    clauses(&r.words).iter().find_map(|part| allows(&r, part, step, screens))
}

pub(super) fn local(goal: &str, screens: &[Snapshot]) -> Option<Step> {
    let r = authorized_request(goal)?;
    let parts = clauses(&r.words);
    let part = match &parts[..] {
        [part] => part,
        [open, action] if matches!(polite(&open.to_ascii_lowercase()), "打开记事本" | "启动记事本" | "open notepad" | "launch notepad") => action,
        _ => return None,
    };
    let lower = part.to_ascii_lowercase();
    let s = polite(&lower);
    let verb_count = EDIT
        .iter()
        .filter(|v| !matches!(**v, "刷新" | "展开" | "折叠" | "refresh "))
        .map(|v| s.matches(v).count())
        .sum::<usize>();
    if any(s, SEE)
        || any(
            s,
            &[
                "之后",
                "随后",
                "保存",
                "记录",
                "返回",
                "完成后",
                "告诉我",
                "继续",
                "并",
                "两次",
                "多次",
                "重复",
                "twice",
                "after ",
                "before ",
                "save ",
                "return ",
                " again",
                " and ",
            ],
        )
        || verb_count > 1
    {
        return None;
    }
    let text = literal(&r, part);
    if text.is_some() && s.contains(MARK) {
        let suffix = s.split_once(MARK)?.1.trim();
        if !suffix.is_empty() && !starts(suffix, &["输入到", "键入到", "写入", "填入", "输入记事本", "输入至", "in ", "into ", "to "]) {
            return None;
        }
    }
    let key = key_request(s);
    let mut result = None;
    for (window, screen) in screens.iter().enumerate() {
        for c in &screen.controls {
            if !c.enabled {
                continue;
            }
            let input = if c.clickable && click_request(&r, s, c) {
                Input::Click
            } else if let Some(value) = text.filter(|_| c.writable) {
                Input::Type(value.into())
            } else if let Some(key) = key.filter(|_| c.navigable) {
                Input::Key(key.into())
            } else if c.writable && any(s, &["聚焦", "focus "]) {
                Input::Focus
            } else {
                continue;
            };
            let candidate = Step { window, control: c.clone(), input };
            if let Some(step) = allows(&r, part, &candidate, screens) {
                if result.replace(step).is_some() {
                    return None;
                }
            }
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    fn control(name: &str, role: &str) -> Control {
        Control {
            key: format!("{role}:{name}"),
            name: name.into(),
            role: role.into(),
            enabled: true,
            focused: false,
            clickable: role == "Button" || role == "TabItem",
            navigable: role == "Edit",
            writable: role == "Edit",
            rect: Some([0, 0, 80, 20]),
        }
    }
    fn screen(controls: Vec<Control>) -> Snapshot {
        Snapshot {
            controls,
            jpeg: None,
            width: 640,
            height: 480,
        }
    }
    fn task() -> Vec<Snapshot> {
        vec![screen(vec![
            control("文本编辑器", "Edit"),
            control("刷新", "Button"),
            control("日志 [unselected]", "TabItem"),
            control("删除", "Button"),
        ])]
    }
    #[test]
    fn direct_requests_and_explanations_are_distinct() {
        for goal in [
            "请帮我在当前窗口点击刷新",
            "帮我对比两个窗口的版本号",
            "帮我对比记事本和计算器窗口的版本号",
            "打开记事本输入你好",
            "打开记事本，在空白编辑区输入“QCCOM 你好”",
            "识别当前窗口，告诉我版本号",
            "看看当前窗口有什么？",
            "看一下当前屏幕显示是否正确",
            "在记事本输入 Hello",
            "查看当前窗口，只读不操作。",
            "把“ABC”输入到记事本",
            "Please click Refresh in Notepad",
            "Open Notepad and type \"Hello\"",
            "Type \"Hi\" in Notepad",
            "Look at the current window",
            "帮我看看当前屏幕",
            "在 MQTTX 点击刷新",
            "打开记事本并输入“不要点击刷新”",
        ] {
            assert_eq!(requested(goal), Some(goal), "{goal}");
        }
        for goal in [
            "不要点击当前窗口的刷新",
            "请别在记事本输入“删除”",
            "帮我分析代码里的函数",
            "请用代码实现点击窗口按钮",
            "“请点击刷新”",
            "说一说在窗口中点击按钮是什么意思",
            "检查本机 IP 和局域网设备",
            "打开记事本",
            "查看 Windows 版本",
            "查看本机端口",
            "比较两路日志",
            "窗口列表",
            "识别图标",
            "读取串口日志",
            "切换到 COM3",
            "打开 MQTT 页面",
            "在代码页搜索文件",
            "在编辑器里查找 main",
            "查看本机磁盘空间",
            "怎么点击按钮？",
            "点击按钮\n粘贴其他内容",
            "点击“刷新”按钮可以吗",
            "在记事本输入“未闭合",
            "show password",
            "what is a text field",
            "explain how to click Refresh in this window",
        ] {
            assert_eq!(requested(goal), None, "{goal}");
        }
    }
    #[test]
    fn only_exact_words_from_this_user_can_fill_an_empty_editor() {
        let screens = task();
        for (goal, text) in [
            ("打开记事本输入你好", "你好"),
            ("在记事本输入 Hello", "Hello"),
            ("打开记事本，在空白编辑区输入“QCCOM 你好”", "QCCOM 你好"),
            ("在记事本键入“QCCOM-350”", "QCCOM-350"),
            ("把“ABC”输入到记事本", "ABC"),
            ("Open Notepad and type \"Hello\"", "Hello"),
            ("Type \"Hi\" in Notepad", "Hi"),
            ("帮我在记事本输入“不要点击刷新”", "不要点击刷新"),
        ] {
            let step = local(goal, &screens).unwrap_or_else(|| panic!("{goal}"));
            assert_eq!(step.input, Input::Fill(text.into()));
            let mut proposal = step.clone();
            proposal.input = Input::Type(text.into());
            assert_eq!(automatic(goal, &proposal, &screens), Some(step), "{goal}");
            proposal.input = Input::Type("Other".into());
            assert!(automatic(goal, &proposal, &screens).is_none(), "{goal}");
        }
        for goal in [
            "打开记事本输入“https://example.com”",
            "打开记事本输入“rm -rf”",
            "输入“sk-xxxxxxxxxx”",
            "打开记事本输入密码",
            "打开记事本输入“123456”",
            "在记事本输入“x”并保存",
            "把“x”与“y”写入记事本",
            "在记事本输入当前时间",
            "输入“a”并点击刷新按钮",
            "在记事本输入“b”再打开网页",
            "请不要输入“a”",
            "请在终端输入“a”",
        ] {
            assert!(local(goal, &screens).is_none(), "{goal}");
        }
        for label in ["Password", "口令", "地址栏", "验证码", "Payment", "Command line"] {
            let sensitive = vec![screen(vec![control(label, "Edit")])];
            assert_eq!(local("输入“x”", &sensitive), None);
        }
        let pair = vec![screen(vec![control("版本", "Text")]), screens[0].clone()];
        let editor = Step {
            window: 1,
            control: pair[1].controls[0].clone(),
            input: Input::Type("abc".into()),
        };
        assert!(matches!(automatic("检查两个窗口，然后在记事本输入“abc”", &editor, &pair), Some(Step { input: Input::Fill(_), .. })));
        assert_eq!(automatic("输入“abc”", &editor, &pair), None);
        let mut many = screens.clone();
        many.push(screen(vec![control("备注", "Edit")]));
        assert_eq!(local("在记事本输入“Hello”", &many), None);
    }
    #[test]
    fn read_only_negations_and_captions_do_not_grant_actions() {
        let screens = task();
        let mut proposed = Step {
            window: 0,
            control: screens[0].controls[1].clone(),
            input: Input::Click,
        };
        for goal in [
            "查看当前窗口，只读不操作。",
            "识别当前窗口，告诉我版本号",
            "看看当前窗口有什么？",
            "看一下当前屏幕显示是否正确",
            "只查看屏幕中的刷新按钮",
            "查看内容，不要点击刷新",
            "Read the current window, do not click Refresh",
            "仅识别当前窗口中的‘点击刷新’",
        ] {
            assert!(read_only(goal), "{goal}");
            assert!(automatic(goal, &proposed, &screens).is_none(), "{goal}");
        }
        for goal in ["在当前窗口点击刷新", "帮我点击窗口里的刷新按钮", "Click Refresh in Notepad", "点击“刷新”按钮"] {
            assert_eq!(local(goal, &screens), Some(proposed.clone()), "{goal}");
        }
        assert_eq!(local("在当前窗口切到日志标签页", &screens).unwrap().control.role, "TabItem");
        for goal in [
            "点击刷新，然后对比窗口",
            "点击刷新并告诉我结果",
            "点击刷新两次",
            "点击删除",
            "不要点击刷新",
            "在记事本输入“点击刷新”",
            "如果成功就点击刷新",
            "点击刷新按钮后提交",
        ] {
            assert_ne!(local(goal, &screens), Some(proposed.clone()), "{goal}");
        }
        assert_eq!(automatic("点击刷新，然后对比窗口", &proposed, &screens), Some(proposed.clone()));
        assert!(automatic("在记事本输入“点击刷新”", &proposed, &screens).is_none());
        assert!(automatic("在记事本输入点击刷新", &proposed, &screens).is_none());
        let mut duplicate = screens.clone();
        duplicate[0].controls.push(control("refresh", "Button"));
        assert!(automatic("点击刷新", &proposed, &duplicate).is_none());
        proposed.control = screens[0].controls[3].clone();
        assert_eq!(automatic("点击删除", &proposed, &screens), None);
        proposed.control = screens[0].controls[1].clone();
        proposed.control.rect = None;
        assert!(automatic("点击刷新", &proposed, &screens).is_none());
    }
    #[test]
    fn actions_require_direct_local_authority_and_matching_focus() {
        let mut screens = task();
        assert!(local("按下右键", &screens).is_none());
        screens[0].controls[0].focused = true;
        assert_eq!(local("在当前窗口按下向右键", &screens).map(|s| s.input), Some(Input::Key("Right".into())));
        assert_eq!(local("press PageDown", &screens).map(|s| s.input), Some(Input::Key("PageDown".into())));
        for goal in ["按下回车键", "按下 Ctrl+X", "press Enter", "按下 Win+R"] {
            assert!(local(goal, &screens).is_none());
        }
    }
}
