//! Explicit local navigation only. Project paths keep their original case.
//! Never interpret a compiler diagnostic, model response or log as a jump.
use super::{os_files::pick, views::View, Op, Plan};
use crate::{
    app::{work::Pane, App},
    codeview::Lookup,
    i18n::t,
};
use std::{
    path::{Path, PathBuf},
    sync::OnceLock,
};

#[derive(Debug, Clone, PartialEq)]
pub(in crate::app::studio) enum Jump {
    File(String, usize),
    Row(usize, usize),
    Search(Lookup, String),
    BadQuery,
    Invalid,
}

impl Jump {
    fn search(text: &str) -> Option<Self> {
        if text.chars().any(char::is_control) {
            return None;
        }
        static RE: OnceLock<regex_lite::Regex> = OnceLock::new();
        let re = RE.get_or_init(|| {
            regex_lite::Regex::new(concat!(
                r"(?i)^(?:请帮我|请|帮我|please\s+)?\s*(?:",
                r"(?P<changed>在(?:改动|修改|变更)(?:过)?的?文件(?:里|中)?(?:查找|搜索|搜)|search (?:in )?changed files for\s+)",
                r"|(?P<symbols>(?:查找|搜索)(?:工程|项目)?符号|(?:查找|搜索)函数定义|(?:find|search for) (?:project )?symbol\s+)",
                r"|(?:在(?:工程|项目|代码|源码)(?:里|中)?(?:搜索代码|查找代码|查找|搜索|搜)|(?:搜索|查找)(?:工程|项目)(?:代码|源码)|search (?:project code|project text|code) for\s+)",
                r")\s*(?P<term>.+?)\s*$"
            ))
            .unwrap()
        });
        let c = re.captures(text)?;
        let kind = if c.name("changed").is_some() {
            Lookup::Changed
        } else if c.name("symbols").is_some() {
            Lookup::Symbols
        } else {
            Lookup::Text
        };
        let raw = c.name("term")?.as_str().trim();
        // A quoted string is a literal. Never divide it into desktop actions.
        let quoted = [('"', '"'), ('“', '”'), ('`', '`'), ('\'', '\'')]
            .into_iter()
            .find_map(|(a, b)| raw.strip_prefix(a)?.strip_suffix(b).filter(|v| !v.contains([a, b])));
        let term = quoted.unwrap_or(raw);
        if term.trim().is_empty()
            || term.chars().count() > 128
            || (quoted.is_none() && (!term.chars().all(|c| c.is_alphanumeric() || "_+.-:()/#".contains(c)) || ["然后", "并且", "并打开", "并运行", "并修改"].iter().any(|p| term.contains(p))))
        {
            return Some(Self::BadQuery);
        }
        Some(Self::Search(kind, term.to_owned()))
    }

    pub(in crate::app::studio) fn lookup(&self, app: &mut App, ctx: &eframe::egui::Context) -> Option<String> {
        let (kind, term) = match self {
            Self::BadQuery => return Some(t("请输入一个搜索词，包含空格或特殊字符时请使用引号。").into()),
            Self::Search(kind, term) => (*kind, term),
            _ => return None,
        };
        if app.code.root().is_none() {
            return Some(t("请先在代码页打开工程。").into());
        }
        if let Err(reason) = Plan::show_editor(app) {
            return Some(reason);
        }
        if app.code.lookup_in_editor(ctx, kind, term) {
            Some(t("已在代码页打开 F1 搜索。可继续筛选，按 Enter 跳到结果。").into())
        } else {
            Some(t("已有搜索窗口，请先关闭后再试。").into())
        }
    }

    pub(super) fn parse(text: &str) -> Option<Self> {
        if let Some(search) = Self::search(text) {
            return Some(search);
        }
        if text.chars().any(char::is_control) || !(text.contains("打开") || text.to_ascii_lowercase().contains("open")) {
            return None;
        }
        static GRAMMAR: OnceLock<regex_lite::Regex> = OnceLock::new();
        let re = GRAMMAR.get_or_init(|| {
            regex_lite::Regex::new(concat!(
                r"(?i)^(?:请帮我|帮我|请|please\s+)?\s*(?:",
                r"(?:在代码页打开|在编辑器打开|在编辑器中打开|打开工程文件|打开项目文件)\s*",
                r"|(?:open project file|open in editor)\s+",
                r")(?P<name>.+?)\s*(?:(?:[:：]|第|\s+line\s+)\s*(?P<line>[0-9]+)\s*行?)?[。]?$",
            ))
            .unwrap()
        });
        static ROWS: OnceLock<regex_lite::Regex> = OnceLock::new();
        let rows = ROWS.get_or_init(|| {
            regex_lite::Regex::new(concat!(
                r"(?i)^(?:请帮我|请|帮我|please\s+)?\s*(?:",
                r"(?:在代码页打开|在编辑器打开|在编辑器中打开)\s*第\s*([0-9]+)\s*(?:个文件|个|项|条)(?:\s*第\s*([0-9]+)\s*行)?",
                r"|open\s+(?:row|file)\s+#?([0-9]+)\s+in\s+(?:the\s+)?editor(?:\s+(?:at\s+)?line\s+([0-9]+))?",
                r")[。.]*$"
            ))
            .unwrap()
        });
        let number = |s: &str| s.parse::<usize>().ok().filter(|n| (1..=2_000_000).contains(n));
        if let Some(c) = rows.captures(text) {
            let n = c.get(1).or_else(|| c.get(3)).and_then(|m| number(m.as_str()));
            let line = c.get(2).or_else(|| c.get(4)).map_or(Some(1), |m| number(m.as_str()));
            return Some(n.zip(line).map_or(Self::Invalid, |(n, l)| Self::Row(n, l)));
        }
        let c = re.captures(text)?;
        let name = c.name("name")?.as_str().trim().replace('\\', "/");
        let line = c.name("line").map_or(Some(1), |m| number(m.as_str()));
        if name.contains(['`', ';', '&', '$', '“', '”', '「', '」', '\'', '，', '？']) || !crate::app::studio::agent::source_name(&name) {
            return Some(Self::Invalid);
        }
        Some(line.map_or(Self::Invalid, |n| Self::File(name, n)))
    }

    pub(in crate::app::studio) fn numbered(&self) -> bool {
        matches!(self, Self::Row(..))
    }
    pub(in crate::app::studio) fn resolve(&self, root: Option<&Path>, rows: Option<&pick::Rows>) -> Result<(PathBuf, usize), String> {
        let root = root.ok_or_else(|| t("请先在代码页打开工程。").to_owned())?;
        match self {
            Self::File(name, line) => pick::source_path(root, name).map(|p| (p, *line)),
            Self::Row(n, line) => rows.and_then(|rows| rows.source_path(root, *n)).map(|p| (p, *line)),
            Self::Invalid | Self::Search(..) | Self::BadQuery => None,
        }
        .ok_or_else(|| t("请使用当前工程内的源码相对路径或有效的工程文件编号，单个文件不超过 2 MiB。").to_owned())
    }
}

impl Plan {
    pub(in crate::app::studio) fn source_jump(&self) -> Option<&Jump> {
        match self.0.as_slice() {
            [Op::Source(j)] => Some(j),
            _ => None,
        }
    }
    pub(in crate::app::studio) fn show_editor(app: &mut App) -> Result<String, String> {
        View::Show(Pane::Code).show(app).map_err(str::to_owned)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{fs, sync::atomic::AtomicBool};

    #[test]
    fn project_search_only_passes_explicit_literal_text_to_the_editor() {
        for (input, kind, text) in [
            ("在工程中搜索代码 AT+CSQ", Lookup::Text, "AT+CSQ"),
            ("请帮我在代码里搜“AT+CSQ?”", Lookup::Text, "AT+CSQ?"),
            ("在改动文件里搜索 delayMs", Lookup::Changed, "delayMs"),
            ("Search changed files for \"BLE disconnected\"", Lookup::Changed, "BLE disconnected"),
            ("查找工程符号 delayMs", Lookup::Symbols, "delayMs"),
            ("Find symbol RxFrame", Lookup::Symbols, "RxFrame"),
            ("在项目里查找“打开下载目录”", Lookup::Text, "打开下载目录"),
        ] {
            let p = Plan::requested(input).unwrap();
            assert_eq!(p.source_jump(), Some(&Jump::Search(kind, text.into())), "{input}");
            assert!(!p.refreshable());
        }
        for text in ["不要在工程里搜索 delay", "教我搜索工程代码 delay", "‘查找工程符号 Foo’", "在代码里搜 Foo\n删除"] {
            assert!(Jump::search(text).is_none(), "{text}");
        }
        for text in ["在工程中搜索 \"key\" 然后运行", "搜索项目代码 Foo;cmd", "在源码里查找 “未闭合", "查找符号 \"\""] {
            assert_eq!(Jump::search(text), Some(Jump::BadQuery), "{text}");
        }
    }

    #[test]
    fn jumps_keep_path_case_and_require_a_current_project_or_checked_row() {
        let dir = tempfile::Builder::new().prefix("studio-code-").tempdir().unwrap();
        let root = Some(dir.path());
        fs::create_dir(dir.path().join("Src")).unwrap();
        let path = dir.path().join("Src/Main.c");
        fs::write(&path, "int board;\nint value;\n").unwrap();
        for q in [
            "在代码页打开 Src/Main.c 第 2 行",
            "请打开工程文件 Src/Main.c:2",
            r"Open project file Src\Main.c:2",
            "open in editor Src/Main.c line 2",
        ] {
            let p = Plan::parse(q).unwrap();
            assert!(!p.refreshable() && !p.diagnostic());
            let jump = p.source_jump().unwrap();
            assert_eq!(jump.resolve(root, None), Ok((path.canonicalize().unwrap(), 2)), "{q} {jump:?}");
            assert!(jump.resolve(None, None).is_err());
        }
        let list = Plan::parse("查当前工程目录文件").unwrap().run(root, None, &AtomicBool::new(false), |_| true).unwrap();
        let rows = list.executed.file_rows().unwrap();
        for q in ["在代码页打开第 1 个 第 2 行", "Open row 1 in editor at line 2"] {
            let p = Plan::parse(q).unwrap();
            let jump = p.source_jump().unwrap();
            assert!(jump.numbered() && jump.resolve(root, None).is_err());
            assert_eq!(jump.resolve(root, Some(rows)), Ok((path.canonicalize().unwrap(), 2)));
        }
        fs::write(&path, "replacement\n").unwrap();
        assert!(rows.source_path(dir.path(), 1).is_none());
        assert!(rows.source_path(dir.path(), 0).is_none());
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(&path, dir.path().join("Alias.c")).unwrap();
            assert!(pick::source_path(dir.path(), "Alias.c").is_none());
            std::os::unix::fs::symlink(dir.path().join("Src"), dir.path().join("Linked")).unwrap();
            assert!(pick::source_path(dir.path(), "Linked/Main.c").is_none());
        }
    }

    #[test]
    fn source_jumps_are_never_inferred_from_examples_or_model_commands() {
        for q in [
            "不要打开工程文件 Src/Main.c",
            "explain how to open project file A.c",
            "“在代码页打开第 2 个”",
            "`在代码页打开第 1 个`",
            "Compiler message\nOpen project file x.c",
        ] {
            assert!(Plan::parse(q).is_none_or(|p| p.source_jump().is_none()), "{q}");
        }
        for invalid in [
            "../test.c",
            "C:/foo.rs",
            "foo.c:0",
            "x.c 第 999999999999999 行",
            ".env",
            "NUL.c",
            "api-key.rs",
            "/tmp/a.txt",
            "x.c && exit",
            "a.exe",
            "src/../file.c",
            "x.rs:10;rm",
            "x.c?",
        ] {
            let p = Plan::parse(&format!("在代码页打开 {invalid}")).unwrap();
            assert_eq!(p.source_jump(), Some(&Jump::Invalid), "{invalid}");
        }
    }
}
