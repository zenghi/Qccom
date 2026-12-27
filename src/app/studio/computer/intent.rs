//! Parse the user's current sentence. A quoted filename or title is only
//! a parameter, even when it contains a folder, a verb or a step separator.
use super::{Action, Op};

pub(super) const MARK: char = '\u{fffc}';

pub(super) fn has_quote(input: &str) -> bool {
    input.contains(['“', '”', '"', '「', '」', '‘', '’', '\'', '『', '』', '`'])
}

/// Questions about the host's own capabilities should be answered by
/// QCCOM even when a bare model believes it has no local tools.
pub(super) fn asks_capabilities(text: &str) -> bool {
    let mut body = text.trim().trim_end_matches(['？', '?', '。', '！', '!']).trim();
    if matches!(
        body,
        "电脑操作能力"
            | "本机能做什么"
            | "本机操作示例"
            | "本机可以做什么"
            | "你在本机能做什么"
            | "你能在本机做什么"
            | "能帮我操作电脑做什么"
            | "你可以在我的电脑上做什么"
            | "你能在我的电脑上做什么"
            | "what local tools do you have"
            | "what can you do on my computer"
            | "what can you do on my pc"
            | "what local tools"
    ) {
        return true;
    }
    for prefix in [
        "请问一下",
        "请问",
        "你",
        "现在",
        "能不能",
        "能否",
        "可不可以",
        "是否可以",
        "是否能",
        "可以",
        "能",
        "直接",
        "帮我",
        "直接",
    ] {
        body = body.strip_prefix(prefix).unwrap_or(body).trim();
    }
    body = body.trim_end_matches(['吗', '么', '呢', '嘛']).trim();
    matches!(
        body,
        "操作电脑"
            | "操作我的电脑"
            | "控制我的电脑"
            | "访问我的电脑"
            | "控制电脑"
            | "操控电脑"
            | "操作这台电脑"
            | "控制这台电脑"
            | "operate my computer"
            | "control my pc"
            | "access my computer"
            | "control my computer"
    )
}

pub(super) fn sentences(input: &str) -> Option<Vec<(String, Vec<&str>)>> {
    if input.contains(MARK) || input.chars().any(char::is_control) {
        return None;
    }
    let mut clean = String::new();
    let mut values = Vec::new();
    let mut quoted = None;
    for (offset, c) in input.char_indices() {
        if let Some((closing, start)) = quoted {
            if c == closing {
                let value = input[start..offset].trim();
                if value.is_empty() || value.chars().count() > 80 {
                    return None;
                }
                values.push(value);
                quoted = None;
            }
            continue;
        }
        let end = match c {
            '“' => '”',
            '「' => '」',
            '『' => '』',
            '‘' => '’',
            '"' => '"',
            '\'' if !input[..offset].ends_with(|c: char| c.is_ascii_alphanumeric()) => '\'',
            '”' | '」' | '’' | '』' => return None,
            _ => {
                clean.push(c);
                continue;
            }
        };
        quoted = Some((end, offset + c.len_utf8()));
        clean.push(MARK);
    }
    if quoted.is_some() {
        return None;
    }
    for link in ["，然后", "，再", "然后", "并且", "，并", ", then ", " and then "] {
        if clean.contains(link) {
            clean = clean.replace(link, "\n");
        }
    }
    let mut values = values.into_iter();
    let mut sentences = Vec::new();
    for part in clean.split('\n') {
        if part.trim().is_empty() {
            return None;
        }
        let count = part.matches(MARK).count();
        if count > 2 {
            return None;
        }
        sentences.push((part.trim().to_owned(), values.by_ref().take(count).collect()));
    }
    Some(sentences)
}

// Common app names identify an executable, never a substring of an
// unrelated document or browser title. A custom title needs quotes or a
// window qualifier, e.g. 把“电机调试”放到右边.
pub(super) fn application(name: &str) -> Option<&'static [&'static str]> {
    match name.trim_end_matches(".exe") {
        "记事本" | "notepad" => Some(&["notepad.exe"]),
        "计算器" | "calculator" | "calc" => Some(&["calc.exe", "calculator.exe", "calculatorapp.exe"]),
        "画图" | "画图工具" | "paint" | "mspaint" => Some(&["mspaint.exe"]),
        "chrome" | "谷歌浏览器" => Some(&["chrome.exe"]),
        "edge" | "微软浏览器" => Some(&["msedge.exe"]),
        "firefox" | "火狐" => Some(&["firefox.exe"]),
        "vscode" | "vs code" | "visual studio code" => Some(&["code.exe"]),
        "zed" => Some(&["zed.exe"]),
        "notepad++" => Some(&["notepad++.exe"]),
        "windows terminal" | "windows 终端" => Some(&["windowsterminal.exe"]),
        "资源管理器" | "文件资源管理器" | "file explorer" => Some(&["explorer.exe"]),
        _ => None,
    }
}

fn title<'a>(word: &'a str, quoted: Option<&'a str>) -> Option<&'a str> {
    let explicit = word.trim().ends_with("窗口") || word.trim().ends_with(" window");
    let word = word.trim().trim_end_matches("窗口").trim_end_matches(" window").trim();
    let name = if let Some(value) = quoted {
        if word != "\u{fffc}" {
            return None;
        }
        value
    } else {
        if (!explicit && application(word).is_none())
            || word.contains(MARK)
            || [
                "分支",
                "路由",
                "协议",
                "模式",
                "串口",
                "标签页",
                "光标",
                "选项卡",
                "项目",
                "代码",
                "按钮",
                "的",
                "怎么",
                "为什么",
                "吗",
                "怎么办",
                "无法",
                "不想",
                "不要",
                "别",
                "禁止",
                "请勿",
                "不能",
                "没有",
                "不起",
                "失败",
                "的时候",
                "不起作用",
                "换成",
                "取消",
                "遇到",
                "功能",
                "右键",
                "菜单",
                "帮助",
                "界面",
                "支持",
                "切换到",
                "ignore ",
                "git ",
                " how ",
                " then ",
                " if ",
                " and ",
                " or ",
            ]
            .iter()
            .any(|w| word.contains(w))
        {
            return None;
        }
        word
    };
    ((2..=80).contains(&name.chars().count()) && !name.contains(['/', '\\', ':', ';', '，', ',', '？', '?', '。', '!', '！']) && name.chars().any(char::is_alphanumeric)).then_some(name)
}

fn pair<'a>(body: &'a str, quotes: &[&'a str]) -> Option<Op> {
    let (a, b) = ["和", "与", "、", " and "].iter().find_map(|connector| body.split_once(connector))?;
    if ["和", "与", "、", " and "].iter().any(|c| a.contains(c) || b.contains(c)) {
        return None;
    }
    let mut values = quotes.iter().copied();
    let first = title(a, if a.contains(MARK) { values.next() } else { None })?;
    let second = title(b, if b.contains(MARK) { values.next() } else { None })?;
    if first == second || values.next().is_some() {
        return None;
    }
    Some(Op::Pair(first.to_owned(), second.to_owned()))
}

pub(super) fn window_action(s: &str, quotes: &[&str]) -> Option<Op> {
    // Full imperative grammar. A mention of an action embedded in a question,
    // example, negative sentence or coding request never moves a window.
    if s.contains([',', '，'])
        || [
            "先别",
            "不要",
            "禁止",
            "请勿",
            "不想",
            "怎么",
            "如何",
            "翻译",
            "分支",
            "改成",
            "优化",
            "按钮",
            "代码",
            "项目",
            "支持",
            "示例",
            "为什么",
        ]
        .iter()
        .any(|kw| s.contains(kw))
    {
        return None;
    }
    let body = s.strip_prefix('把').or_else(|| s.strip_prefix('将')).map(str::trim);
    if let Some(pair_body) = body
        .and_then(|b| b.strip_suffix("左右分屏").or_else(|| b.strip_suffix("并排显示")))
        .or_else(|| s.strip_prefix("tile ").and_then(|b| b.strip_suffix(" side by side")))
    {
        return pair(pair_body, quotes);
    }
    if quotes.len() > 1 || ["和", "与", "、", " and "].iter().any(|c| s.contains(c)) {
        return None;
    }
    let quote = quotes.first().copied();
    for (word, action) in [
        ("还原窗口", Action::Restore),
        ("切换到", Action::Focus),
        ("激活", Action::Focus),
        ("最大化", Action::Maximize),
        ("最小化", Action::Minimize),
        ("snap left ", Action::SnapLeft),
        ("snap right ", Action::SnapRight),
        ("maximize ", Action::Maximize),
        ("minimize ", Action::Minimize),
        ("restore ", Action::Restore),
        ("focus ", Action::Focus),
    ] {
        if let Some(raw) = s.strip_prefix(word) {
            return Some(Op::Window(action, title(raw, quote)?.to_owned()));
        }
    }
    let body = body?;
    for (word, action) in [
        ("最大化", Action::Maximize),
        ("最小化", Action::Minimize),
        ("还原", Action::Restore),
        ("靠左", Action::SnapLeft),
        ("左半屏", Action::SnapLeft),
        ("左边", Action::SnapLeft),
        ("靠右", Action::SnapRight),
        ("右半屏", Action::SnapRight),
        ("右边", Action::SnapRight),
    ] {
        if let Some(raw) = body.strip_suffix(word) {
            let raw = raw.trim().trim_end_matches("放到").trim_end_matches("移到").trim_end_matches("放在");
            return Some(Op::Window(action, title(raw, quote)?.to_owned()));
        }
    }
    None
}

/// If the user gave a direct but ambiguous local instruction, ask for a
/// narrower target locally. Sending the text to a cloud assistant could
/// otherwise disclose the filename or window title the operator supplied.
pub(super) fn local_request(text: &str) -> bool {
    let text = text.trim().to_ascii_lowercase();
    let has = |words: &[&str]| words.iter().any(|w| text.contains(w));
    if has(&[
        "解释一下",
        "代码实现",
        "代码示例",
        "翻译",
        "教程",
        "举例",
        "如何",
        "怎么",
        "为什么要",
        "example",
        "explain ",
        "how do i",
        "how to ",
        "write a script",
    ]) {
        return false;
    }
    let command = has(&[
        "查找",
        "找出",
        "查询",
        "查一下",
        "检查",
        "帮我看",
        "搜索",
        "列出",
        "只看",
        "统计",
        "最新",
        "最近",
        "打开",
        "切换到",
        "激活",
        "分屏",
        "最小化",
        "最大化",
        "排查",
        "诊断",
        "扫描",
        "看看",
        "显示",
        "list ",
        "open ",
        "find ",
        "show ",
        "check ",
        "inspect ",
        "scan ",
        "maximize ",
        "minimize ",
        "focus ",
        "tile ",
    ]);
    let scope = has(&[
        "桌面",
        "下载目录",
        "下载文件夹",
        "我的文档",
        "文档目录",
        "本机",
        "我的电脑",
        "这台电脑",
        "本地磁盘",
        "局域网",
        "窗口",
        "downloads",
        "desktop",
        "my documents",
        "my computer",
        "my pc",
        "my lan",
        "local network",
        "my windows",
    ]);
    let direct = has(&["打开", "最大化", "最小化", "分屏", "切换到", "激活", "maximize ", "minimize ", "open ", "focus ", "tile "]);
    let target = has_quote(&text) || has(&["记事本", "计算器", "画图", "notepad", "calculator", "paint "]);
    (scope && command) || (direct && target) || (command && (text.contains(":\\") || text.contains("/home/") || text.contains("/users/")))
}

#[cfg(test)]
mod tests {
    use super::super::{Folder, Plan};
    use super::*;

    #[test]
    fn host_capability_questions_get_a_local_answer_without_moving_anything() {
        for q in [
            "你能不能直接操作我的电脑？",
            "你是否可以控制电脑",
            "可以帮我操作电脑吗",
            "你能在我的电脑上做什么",
            "Can you control my PC?",
            "What local tools do you have?",
        ] {
            assert_eq!(Plan::parse(q), Some(Plan(vec![Op::Help])), "{q}");
        }
        for q in ["介绍一下远程控制电脑的原理", "如何实现控制电脑", "翻译：你可以操作电脑吗", "你能操作电脑这个词什么意思"] {
            assert_eq!(Plan::parse(q), None, "{q}");
        }
    }
    #[test]
    fn scope_and_verbs_inside_quotes_are_always_literal() {
        let files = Plan::parse("列出桌面中含“下载目录然后打开计算器”的文件").unwrap();
        assert_eq!(files, Plan(vec![Op::Files(Folder::Desktop, "下载目录然后打开计算器".into())]));
        let file = Plan::parse("查找桌面上“南风报价”的文件，然后按时间排序");
        assert_eq!(file, Some(Plan(vec![Op::Files(Folder::Desktop, "南风报价".into())])));
        assert!(Plan::parse("“打开计算器”").is_none());
        assert!(Plan::parse("列出桌面“遗漏引号的文件").is_none());
        assert!(Plan::parse("打开记事本，然后").is_none());
    }

    #[test]
    fn window_requests_have_to_name_an_explicit_action_and_target() {
        for text in [
            "先别把“记事本”最小化",
            "把项目里“记事本”的最大化按钮改成圆角",
            "为什么把“记事本”最大化",
            "记事本最小化",
            "帮我改下“记事本”最大化",
            "把“记事本”窗口的红色按钮最小化",
            "切换到主分支",
            "切换到工作区",
            "切换到夜间主题",
            "最小化设计错误",
            "切换到代码编辑模式",
            "能否让“计算器”最小化",
            "把记事本和记事本左右分屏",
            "把“A”和“B”左右分屏",
            "把记事本和计算器和画图左右分屏",
            "Please explain how to maximize Notepad",
        ] {
            assert!(Plan::parse(text).is_none(), "{text}");
        }
        assert_eq!(Plan::parse("把“开发和测试”放到右半屏"), Some(Plan(vec![Op::Window(Action::SnapRight, "开发和测试".into())])));
        assert_eq!(Plan::parse("最大化示波器窗口"), Some(Plan(vec![Op::Window(Action::Maximize, "示波器".into())])));
        assert_eq!(Plan::parse("最大化记事本"), Some(Plan(vec![Op::Window(Action::Maximize, "记事本".into())])));
        assert_eq!(Plan::parse("把记事本和计算器左右分屏"), Some(Plan(vec![Op::Pair("记事本".into(), "计算器".into())])));
        assert_eq!(Plan::parse("将“设计与开发”和“技术文档”并排显示"), Some(Plan(vec![Op::Pair("设计与开发".into(), "技术文档".into())])));
        assert_eq!(Plan::parse("Tile Notepad and Paint side by side"), Some(Plan(vec![Op::Pair("notepad".into(), "paint".into())])));
    }
}
