//! 轻量语法高亮：一个通用的词法扫描器 + 每种语言一张关键字表。
//! 不追求编译器级精确，追求快和够用（C/C++、Rust、Python、JS/TS、Go、Java、Shell、JSON、Makefile…）。

use crate::i18n::t;
use eframe::egui::{text::LayoutJob, Color32, FontId, TextFormat};
use regex_lite::Regex;
use serde::{Deserialize, Serialize};
use std::{ops::Range, sync::OnceLock};

mod embedded;
mod identifiers;
pub mod keywords;

pub mod samples;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Lang {
    C,
    Rust,
    Python,
    Js,
    Go,
    Java,
    Shell,
    Json,
    Xml,
    Make,
    Ini,
    Markdown,
    Asm,
    Kconfig,
    Dts,
    Ld,
    Lua,
    Rhai,
    Verilog,
    Vhdl,
    Plain,
}

// Shared by language detection and the optional desktop file associations.
pub const EMBEDDED_TYPES: &[(Lang, &[&str])] = &[
    (
        Lang::C,
        &[
            "c", "h", "cc", "cpp", "cxx", "c++", "hh", "hpp", "hxx", "h++", "inl", "ipp", "tpp", "tcc", "txx", "cppm", "ixx", "cu", "cuh", "ino", "pde",
        ],
    ),
    (Lang::Rust, &["rs"]),
    (Lang::Json, &["json", "jsonc", "json5", "code-workspace"]),
    (Lang::Asm, &["s", "asm", "inc", "a51", "s51", "pio"]),
    (Lang::Dts, &["dts", "dtsi", "overlay"]),
    (Lang::Ld, &["ld", "lds", "icf", "sct", "x", "lcf", "lsl", "xcl"]),
    (Lang::Make, &["mk", "mak", "cmake"]),
    (Lang::Ini, &["ini", "toml", "cfg", "conf", "yaml", "yml", "ioc"]),
    (Lang::Xml, &["xml", "svd", "pdsc", "uvproj", "uvprojx", "uvoptx", "ewp", "eww", "ewd", "launch", "cproject", "project"]),
    (Lang::Markdown, &["md", "markdown"]),
    (Lang::Plain, &["txt", "rst"]),
    (Lang::Python, &["py"]),
    (Lang::Shell, &["sh", "bat", "cmd", "ps1"]),
];

impl Lang {
    pub fn from_path(p: &std::path::Path) -> Lang {
        let name = p.file_name().and_then(|n| n.to_str()).unwrap_or("").to_ascii_lowercase();
        if name == "makefile" || name == "gnumakefile" || name.ends_with(".mk") || name == "cmakelists.txt" || name.ends_with(".cmake") {
            return Lang::Make;
        }
        if name == "kconfig" || name.starts_with("kconfig.") || name.starts_with("kconfig-") {
            return Lang::Kconfig;
        }
        if name == ".config" || name == "defconfig" || name.ends_with("_defconfig") || name == "sdkconfig" || name.starts_with("sdkconfig.") {
            return Lang::Ini;
        }
        let ext = name.rsplit_once('.').map_or("", |(_, e)| e);
        if let Some((language, _)) = EMBEDDED_TYPES.iter().find(|(_, extensions)| extensions.contains(&ext)) {
            return *language;
        }
        match ext {
            "cs" | "m" => Lang::C,
            "pyw" => Lang::Python,
            "js" | "mjs" | "cjs" | "ts" | "tsx" | "jsx" | "vue" => Lang::Js,
            "go" => Lang::Go,
            "java" | "kt" | "kts" | "scala" | "groovy" | "gradle" => Lang::Java,
            "bash" | "zsh" => Lang::Shell,
            "properties" | "env" => Lang::Ini,
            "lua" => Lang::Lua,
            "rhai" => Lang::Rhai,
            "v" | "vh" | "sv" | "svh" => Lang::Verilog,
            "vhd" | "vhdl" => Lang::Vhdl,
            _ => Lang::Plain,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Lang::C => "C / C++",
            Lang::Rust => "Rust",
            Lang::Python => "Python",
            Lang::Js => "JavaScript / TS",
            Lang::Go => "Go",
            Lang::Java => "Java / Kotlin",
            Lang::Shell => "Shell",
            Lang::Json => "JSON",
            Lang::Xml => "XML",
            Lang::Make => "Makefile / CMake",
            Lang::Ini => t("配置文件"),
            Lang::Markdown => "Markdown",
            Lang::Asm => t("汇编"),
            Lang::Kconfig => "Kconfig",
            Lang::Dts => "Device Tree",
            Lang::Ld => t("链接脚本"),
            Lang::Lua => "Lua",
            Lang::Rhai => "Rhai",
            Lang::Verilog => "Verilog / SystemVerilog",
            Lang::Vhdl => "VHDL",
            Lang::Plain => t("纯文本"),
        }
    }

    pub fn completion_words(self) -> impl Iterator<Item = &'static str> {
        let spec = self.spec();
        let functions = if self == Lang::Rhai { embedded::RHAI_API } else { &[] };
        spec.kw.iter().chain(spec.ty).chain(spec.consts).chain(functions).copied()
    }

    fn spec(self) -> Spec {
        let c_like = Spec {
            line: &["//"],
            block: Some(("/*", "*/")),
            strings: &['"', '\''],
            hash_pre: false,
            kw: &[],
            ty: &[],
            consts: &["true", "false", "NULL", "nullptr"],
        };
        match self {
            Lang::C => Spec {
                hash_pre: true,
                kw: C_KW,
                ty: C_TY,
                ..c_like
            },
            Lang::Rust => Spec {
                kw: RUST_KW,
                ty: RUST_TY,
                consts: &["true", "false", "None", "Some", "Ok", "Err", "Self"],
                strings: &['"'],
                ..c_like
            },
            Lang::Js => Spec {
                kw: JS_KW,
                ty: JS_TY,
                strings: &['"', '\'', '`'],
                consts: &["true", "false", "null", "undefined", "this", "NaN"],
                ..c_like
            },
            Lang::Go => Spec {
                kw: GO_KW,
                ty: GO_TY,
                strings: &['"', '\'', '`'],
                consts: &["true", "false", "nil", "iota"],
                ..c_like
            },
            Lang::Java => Spec {
                kw: JAVA_KW,
                ty: JAVA_TY,
                consts: &["true", "false", "null", "this", "super"],
                ..c_like
            },
            Lang::Python => Spec {
                line: &["#"],
                block: None,
                strings: &['"', '\''],
                hash_pre: false,
                kw: PY_KW,
                ty: PY_TY,
                consts: &["True", "False", "None", "self", "cls"],
            },
            Lang::Shell => Spec {
                line: &["#", "REM ", "rem ", "::"],
                block: None,
                strings: &['"', '\''],
                hash_pre: false,
                kw: SH_KW,
                ty: &[],
                consts: &["true", "false"],
            },
            Lang::Make => Spec {
                line: &["#"],
                block: None,
                strings: &['"', '\''],
                hash_pre: false,
                kw: MAKE_KW,
                ty: &[],
                consts: &[],
            },
            Lang::Json => Spec {
                line: &["//"],
                block: Some(("/*", "*/")),
                strings: &['"'],
                hash_pre: false,
                kw: &[],
                ty: &[],
                consts: &["true", "false", "null"],
            },
            Lang::Xml => Spec {
                line: &[],
                block: Some(("<!--", "-->")),
                strings: &['"', '\''],
                hash_pre: false,
                kw: &[],
                ty: &[],
                consts: &[],
            },
            Lang::Ini => Spec {
                line: &["#", ";"],
                block: None,
                strings: &['"', '\''],
                hash_pre: false,
                kw: &[],
                ty: &[],
                consts: &["true", "false", "yes", "no", "on", "off"],
            },
            Lang::Asm => Spec {
                line: &[";", "@", "//"],
                block: Some(("/*", "*/")),
                strings: &['"', '\''],
                hash_pre: true,
                kw: &[],
                ty: &[],
                consts: &[],
            },
            Lang::Kconfig => Spec {
                line: &["#"],
                block: None,
                strings: &['"'],
                hash_pre: false,
                kw: KCONFIG_KW,
                ty: &["bool", "tristate", "string", "hex", "int"],
                consts: &["y", "n", "m"],
            },
            Lang::Dts => Spec {
                hash_pre: true,
                kw: DTS_KW,
                ty: &[],
                consts: &["okay", "disabled", "reserved", "fail"],
                strings: &['"'],
                ..c_like
            },
            Lang::Ld => Spec {
                kw: LD_KW,
                ty: &[],
                consts: &[],
                strings: &['"'],
                ..c_like
            },
            Lang::Lua => Spec {
                line: &["--"],
                block: Some(("--[[", "]]")),
                kw: embedded::LUA_KW,
                consts: &["true", "false", "nil"],
                ..c_like
            },
            Lang::Rhai => Spec {
                kw: embedded::RHAI_KW,
                strings: &['"', '\'', '`'],
                consts: &["true", "false", "this"],
                ..c_like
            },
            Lang::Verilog => Spec {
                kw: embedded::VERILOG_KW,
                ty: embedded::VERILOG_TY,
                strings: &['"'],
                consts: &["null", "this", "super"],
                ..c_like
            },
            Lang::Vhdl => Spec {
                line: &["--"],
                kw: embedded::VHDL_KW,
                ty: embedded::VHDL_TY,
                strings: &['"'],
                consts: &["true", "false", "null"],
                ..c_like
            },
            Lang::Markdown | Lang::Plain => Spec {
                line: &[],
                block: None,
                strings: &[],
                hash_pre: false,
                kw: &[],
                ty: &[],
                consts: &[],
            },
        }
    }

    /// 支持跳转定义 / 宏悬浮的语言
    /// 行注释前缀（Ctrl+/ 用）
    pub fn line_comment(self) -> Option<&'static str> {
        match self {
            Lang::Asm => Some(";"),
            _ => self.spec().line.first().copied(),
        }
    }

    pub fn block_comment(self) -> Option<(&'static str, &'static str)> {
        self.spec().block
    }

    pub fn is_code(self) -> bool {
        !matches!(self, Lang::Plain | Lang::Markdown | Lang::Json | Lang::Ini | Lang::Xml)
    }
}

struct Spec {
    line: &'static [&'static str],
    block: Option<(&'static str, &'static str)>,
    strings: &'static [char],
    hash_pre: bool,
    kw: &'static [&'static str],
    ty: &'static [&'static str],
    consts: &'static [&'static str],
}

const C_KW: &[&str] = &[
    "auto",
    "break",
    "case",
    "const",
    "continue",
    "default",
    "do",
    "else",
    "enum",
    "extern",
    "for",
    "goto",
    "if",
    "inline",
    "register",
    "restrict",
    "return",
    "sizeof",
    "static",
    "struct",
    "switch",
    "typedef",
    "union",
    "volatile",
    "while",
    "_Bool",
    "_Static_assert",
    "class",
    "namespace",
    "template",
    "typename",
    "public",
    "private",
    "protected",
    "virtual",
    "override",
    "new",
    "delete",
    "try",
    "catch",
    "throw",
    "using",
    "operator",
    "constexpr",
    "noexcept",
    "explicit",
    "friend",
    "mutable",
    "static_cast",
    "reinterpret_cast",
    "const_cast",
    "dynamic_cast",
    "__attribute__",
    "__asm",
    "__asm__",
    "asm",
    "__IO",
    "__I",
    "__O",
    "__STATIC_INLINE",
    "__weak",
    "__packed",
    "__inline",
    "__irq",
];
const C_TY: &[&str] = &[
    "void",
    "char",
    "short",
    "int",
    "long",
    "float",
    "double",
    "signed",
    "unsigned",
    "bool",
    "size_t",
    "ssize_t",
    "uint8_t",
    "uint16_t",
    "uint32_t",
    "uint64_t",
    "int8_t",
    "int16_t",
    "int32_t",
    "int64_t",
    "uintptr_t",
    "intptr_t",
    "u8",
    "u16",
    "u32",
    "u64",
    "s8",
    "s16",
    "s32",
    "s64",
    "BOOL",
    "BYTE",
    "WORD",
    "DWORD",
    "UINT",
    "INT",
    "CHAR",
    "FILE",
    "string",
    "std",
    "vector",
    "map",
    "auto",
    "wchar_t",
    "ptrdiff_t",
    "off_t",
];
const RUST_KW: &[&str] = &[
    "as", "async", "await", "break", "const", "continue", "crate", "dyn", "else", "enum", "extern", "fn", "for", "if", "impl", "in", "let", "loop", "match", "mod", "move", "mut", "pub", "ref",
    "return", "static", "struct", "super", "trait", "type", "unsafe", "use", "where", "while", "self",
];
const RUST_TY: &[&str] = &[
    "u8", "u16", "u32", "u64", "u128", "usize", "i8", "i16", "i32", "i64", "i128", "isize", "f32", "f64", "bool", "char", "str", "String", "Vec", "Option", "Result", "Box", "Rc", "Arc", "HashMap",
    "HashSet", "VecDeque",
];
const JS_KW: &[&str] = &[
    "async",
    "await",
    "break",
    "case",
    "catch",
    "class",
    "const",
    "continue",
    "default",
    "delete",
    "do",
    "else",
    "export",
    "extends",
    "finally",
    "for",
    "from",
    "function",
    "if",
    "import",
    "in",
    "instanceof",
    "let",
    "new",
    "of",
    "return",
    "static",
    "switch",
    "throw",
    "try",
    "typeof",
    "var",
    "void",
    "while",
    "yield",
    "interface",
    "type",
    "enum",
    "implements",
    "public",
    "private",
    "protected",
    "readonly",
    "as",
];
const JS_TY: &[&str] = &["string", "number", "boolean", "any", "unknown", "never", "object", "Array", "Promise", "Map", "Set", "Record"];
const GO_KW: &[&str] = &[
    "break",
    "case",
    "chan",
    "const",
    "continue",
    "default",
    "defer",
    "else",
    "fallthrough",
    "for",
    "func",
    "go",
    "goto",
    "if",
    "import",
    "interface",
    "map",
    "package",
    "range",
    "return",
    "select",
    "struct",
    "switch",
    "type",
    "var",
];
const GO_TY: &[&str] = &[
    "bool", "byte", "error", "float32", "float64", "int", "int8", "int16", "int32", "int64", "rune", "string", "uint", "uint8", "uint16", "uint32", "uint64", "uintptr",
];
const JAVA_KW: &[&str] = &[
    "abstract",
    "break",
    "case",
    "catch",
    "class",
    "continue",
    "default",
    "do",
    "else",
    "enum",
    "extends",
    "final",
    "finally",
    "for",
    "if",
    "implements",
    "import",
    "instanceof",
    "interface",
    "new",
    "package",
    "private",
    "protected",
    "public",
    "return",
    "static",
    "switch",
    "synchronized",
    "throw",
    "throws",
    "try",
    "while",
    "fun",
    "val",
    "var",
    "when",
    "object",
    "override",
    "data",
    "companion",
];
const JAVA_TY: &[&str] = &[
    "boolean", "byte", "char", "double", "float", "int", "long", "short", "void", "String", "Integer", "List", "Map", "Int", "Unit", "Any",
];
const PY_KW: &[&str] = &[
    "and", "as", "assert", "async", "await", "break", "class", "continue", "def", "del", "elif", "else", "except", "finally", "for", "from", "global", "if", "import", "in", "is", "lambda",
    "nonlocal", "not", "or", "pass", "raise", "return", "try", "while", "with", "yield",
];
const PY_TY: &[&str] = &["int", "float", "str", "bytes", "bool", "list", "dict", "set", "tuple", "object", "print", "len", "range", "open"];
const SH_KW: &[&str] = &[
    "if", "then", "else", "elif", "fi", "for", "while", "do", "done", "case", "esac", "in", "function", "return", "export", "local", "echo", "set", "call", "goto", "exit", "cd", "source",
];
const KCONFIG_KW: &[&str] = &[
    "config",
    "menuconfig",
    "choice",
    "endchoice",
    "menu",
    "endmenu",
    "if",
    "endif",
    "source",
    "rsource",
    "osource",
    "orsource",
    "comment",
    "mainmenu",
    "default",
    "depends",
    "on",
    "select",
    "imply",
    "help",
    "prompt",
    "range",
    "visible",
    "def_bool",
    "def_tristate",
    "def_int",
    "def_hex",
    "def_string",
    "option",
    "modules",
    "optional",
    "transitional",
];

const DTS_KW: &[&str] = &["compatible", "reg", "status", "interrupts", "interrupt-parent", "clocks", "label", "phandle"];

const LD_KW: &[&str] = &[
    "SECTIONS",
    "MEMORY",
    "ENTRY",
    "KEEP",
    "ALIGN",
    "PROVIDE",
    "PROVIDE_HIDDEN",
    "ORIGIN",
    "LENGTH",
    "AT",
    "ADDR",
    "SIZEOF",
    "LOADADDR",
    "INCLUDE",
    "OUTPUT_FORMAT",
    "OUTPUT_ARCH",
    "SEARCH_DIR",
    "GROUP",
    "ASSERT",
    "FILL",
    "NOLOAD",
    "ABSOLUTE",
    "DEFINED",
    "SORT",
    "SORT_BY_NAME",
    "SORT_BY_ALIGNMENT",
    "EXCLUDE_FILE",
    "COMMON",
    "INPUT",
    "OUTPUT",
    "STARTUP",
    "TARGET",
    "INSERT",
    "AFTER",
    "BEFORE",
    "MAX",
    "MIN",
    "DISCARD",
    "COPY",
    "INFO",
    "OVERLAY",
    "CONSTRUCTORS",
    "NEXT",
    "BLOCK",
    // IAR .icf / Keil .sct
    "define",
    "symbol",
    "region",
    "block",
    "place",
    "in",
    "at",
    "start",
    "end",
    "with",
    "alignment",
    "size",
    "initialize",
    "by",
    "copy",
    "do",
    "not",
    "readonly",
    "readwrite",
    "zeroinit",
    "first",
    "last",
    "export",
    "keep",
    "mem",
    "from",
    "to",
];

const MAKE_KW: &[&str] = &[
    "ifeq",
    "ifneq",
    "ifdef",
    "ifndef",
    "else",
    "endif",
    "include",
    "define",
    "endef",
    "export",
    "override",
    "PHONY",
    "add_executable",
    "add_library",
    "target_link_libraries",
    "set",
    "project",
    "cmake_minimum_required",
    "include_directories",
    "target_include_directories",
    "if",
    "endif",
    "foreach",
    "endforeach",
    "config",
    "menu",
    "endmenu",
    "bool",
    "tristate",
    "depends",
    "select",
    "help",
    "default",
];

/// 高亮配色：深色接近 VS Code Dark+，浅色接近 Light+，都和本程序的主题色协调
pub mod pal {
    use super::Lang;
    use eframe::egui::Color32;
    use serde::{Deserialize, Serialize};
    use std::{
        cell::{Cell, RefCell},
        collections::BTreeMap,
    };

    macro_rules! palette {
        ($($name:ident: $label:literal, $dark:expr, $light:expr;)*) => {
            #[allow(non_camel_case_types)]
            #[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
            pub enum Role { $($name),* }

            impl Role {
                pub const ALL: &'static [Self] = &[$(Self::$name),*];
                pub fn label(self) -> &'static str {
                    match self { $(Self::$name => crate::i18n::t($label)),* }
                }
                pub fn color(self) -> Color32 {
                    match self { $(Self::$name => $name()),* }
                }
                pub fn default_rgb(self, light: bool) -> [u8; 3] {
                    let theme = crate::theme::pal();
                    if theme.light == light {
                        return self.for_palette(theme);
                    }
                    self.base_rgb(light)
                }
                fn base_rgb(self, light: bool) -> [u8; 3] {
                    match self { $(Self::$name => if light { $light } else { $dark }),* }
                }
            }

            type Resolved = [[u8; 3]; Role::ALL.len()];
            thread_local! {
                static ACTIVE: Cell<[Resolved; 2]> = const { Cell::new([[$($dark),*], [$($light),*]]) };
            }
            $(
                #[allow(non_snake_case)]
                pub fn $name() -> Color32 {
                    let [r, g, b] = ACTIVE.with(|p| p.get()[crate::theme::is_light() as usize][Role::$name as usize]);
                    Color32::from_rgb(r, g, b)
                }
            )*
        }
    }

    const fn rgb(color: Color32) -> [u8; 3] {
        [color.r(), color.g(), color.b()]
    }

    palette! {
        CANVAS: "编辑器背景", rgb(crate::theme::DARK.bg0), rgb(crate::theme::LIGHT.bg0);
        TEXT: "普通文本", [0xd4, 0xd8, 0xe0], [0x1f, 0x23, 0x28];
        KW: "关键字", [0xc5, 0x86, 0xc0], [0xaf, 0x00, 0xdb];
        TY: "类型", [0x4e, 0xc9, 0xb0], [0x26, 0x7f, 0x99];
        FUNC: "函数调用", [0xdc, 0xdc, 0xaa], [0x79, 0x5e, 0x26];
        DEFINITION: "函数定义", [0x95, 0xe6, 0xb4], [0x08, 0x66, 0x48];
        METHOD: "方法调用", [0xd4, 0xad, 0xff], [0x73, 0x3f, 0xa2];
        VARIABLE: "普通变量", [0xc4, 0xd7, 0xef], [0x2b, 0x42, 0x63];
        PARAM: "函数参数", [0xff, 0xb3, 0x97], [0x9d, 0x40, 0x23];
        FIELD: "成员字段", [0x7f, 0xd4, 0xfa], [0x00, 0x5c, 0x92];
        STR: "字符串", [0xce, 0x91, 0x78], [0xa3, 0x15, 0x15];
        NUM: "数值", [0xb5, 0xce, 0xa8], [0x09, 0x86, 0x58];
        COMMENT: "注释", [0x6a, 0x99, 0x55], [0x00, 0x80, 0x00];
        PRE: "预处理指令", [0xc5, 0x86, 0xc0], [0xaf, 0x00, 0xdb];
        MACRO: "宏", [0x4f, 0xc1, 0xff], [0x00, 0x70, 0xc1];
        CONST: "常量", [0x56, 0x9c, 0xd6], [0x00, 0x00, 0xff];
        PUNCT: "标点符号", [0x9d, 0xa5, 0xb4], [0x5a, 0x63, 0x70];
        HEAD: "标题", [0x2d, 0xe2, 0xe6], [0x08, 0x7f, 0x8c];
        VAR: "属性（JSON / XML）", [0x9c, 0xdc, 0xfe], [0x00, 0x10, 0x80];
        GUIDE: "缩进参考线", [0x40, 0x46, 0x52], [0xd3, 0xd7, 0xde];
        GUIDE_ON: "当前缩进参考线", [0x70, 0x78, 0x86], [0x93, 0x9a, 0xa6];
        BRACKET: "匹配括号", [0x88, 0x90, 0x9c], [0xb4, 0xb9, 0xc2];
    }

    impl Role {
        // Keep classic Light/Dark exactly as they were. Resolve the other defaults once
        // when switching palettes, before applying the user's per-role overrides.
        fn for_palette(self, p: &crate::theme::Palette) -> [u8; 3] {
            let base = self.base_rgb(p.light);
            if p.bg0 == crate::theme::DARK.bg0 || p.bg0 == crate::theme::LIGHT.bg0 {
                return base;
            }
            rgb(match self {
                Self::CANVAS => p.bg0,
                Self::TEXT => p.log_text,
                Self::KW | Self::PRE => p.violet,
                Self::TY | Self::HEAD => p.accent,
                Self::FUNC => p.warn,
                Self::NUM => p.ok,
                Self::COMMENT => p.text3,
                Self::CONST | Self::MACRO => p.debug,
                Self::GUIDE => p.line,
                Self::GUIDE_ON => p.line_hi.lerp_to_gamma(p.accent, 0.38),
                Self::PUNCT => p.text2,
                _ => return base,
            })
        }
    }

    pub type Overrides = BTreeMap<Role, [u8; 3]>;

    #[derive(Clone, Default, Serialize, Deserialize)]
    #[serde(default)]
    struct LanguageColors {
        dark: Overrides,
        light: Overrides,
    }

    #[derive(Clone, Default, Serialize, Deserialize)]
    #[serde(default)]
    pub struct CodeColors {
        pub dark: Overrides,
        pub light: Overrides,
        #[serde(skip_serializing_if = "super::keywords::Keywords::is_empty")]
        pub keywords: super::keywords::Keywords,
        #[serde(skip_serializing_if = "BTreeMap::is_empty")]
        languages: BTreeMap<Lang, LanguageColors>,
    }

    // Resolve overrides once per palette change. Views take a small snapshot
    // so split editors with different languages never share a mutable mode.
    #[derive(Clone, Copy)]
    pub struct Syntax(Resolved);

    thread_local! {
        static BY_LANGUAGE: RefCell<BTreeMap<Lang, [Resolved; 2]>> = const { RefCell::new(BTreeMap::new()) };
    }

    impl Role {
        pub fn syntax(self) -> bool {
            !matches!(self, Self::CANVAS | Self::GUIDE | Self::GUIDE_ON | Self::BRACKET)
        }
    }

    impl Syntax {
        pub fn current(lang: Option<Lang>) -> Self {
            let mode = crate::theme::is_light() as usize;
            let local = lang.and_then(|lang| BY_LANGUAGE.with(|p| p.borrow().get(&lang).map(|v| v[mode])));
            Self(local.unwrap_or_else(|| ACTIVE.with(|p| p.get()[mode])))
        }

        pub fn get(&self, role: Role) -> Color32 {
            let [r, g, b] = self.0[role as usize];
            Color32::from_rgb(r, g, b)
        }

        pub fn color(&self, tok: super::Tok) -> Color32 {
            self.get(super::role(tok))
        }
    }

    #[test]
    fn themed_syntax_follows_canvas_and_keeps_classic_defaults() {
        for (mode, _) in crate::theme::choices() {
            let Some(p) = crate::theme::sample(mode) else { continue };
            assert_eq!(Role::CANVAS.for_palette(p), rgb(p.bg0));
            if matches!(mode, "dark" | "light") {
                for &role in Role::ALL {
                    assert_eq!(role.for_palette(p), role.base_rgb(p.light));
                }
            } else {
                for role in [
                    Role::TEXT,
                    Role::KW,
                    Role::TY,
                    Role::NUM,
                    Role::COMMENT,
                    Role::FUNC,
                    Role::DEFINITION,
                    Role::METHOD,
                    Role::PARAM,
                    Role::VARIABLE,
                    Role::FIELD,
                ] {
                    let [r, g, b] = role.for_palette(p);
                    assert!(
                        crate::theme::contrast(crate::theme::luminance(Color32::from_rgb(r, g, b)), crate::theme::luminance(p.bg0)) >= 4.5,
                        "{mode} {}",
                        role.label()
                    );
                }
            }
        }
    }

    impl CodeColors {
        pub fn overrides(&self, lang: Option<Lang>, light: bool) -> Option<&Overrides> {
            match lang {
                None => Some(if light { &self.light } else { &self.dark }),
                Some(lang) => self.languages.get(&lang).map(|v| if light { &v.light } else { &v.dark }),
            }
        }

        pub fn update(&mut self, lang: Option<Lang>, light: bool, change: impl FnOnce(&mut Overrides)) {
            if let Some(lang) = lang {
                let entry = self.languages.entry(lang).or_default();
                change(if light { &mut entry.light } else { &mut entry.dark });
                if entry.dark.is_empty() && entry.light.is_empty() {
                    self.languages.remove(&lang);
                }
            } else {
                change(if light { &mut self.light } else { &mut self.dark });
            }
        }

        pub fn inherited(&self, lang: Option<Lang>, light: bool, role: Role) -> [u8; 3] {
            lang.and_then(|_| self.overrides(None, light)?.get(&role).copied()).unwrap_or_else(|| role.default_rgb(light))
        }

        pub fn apply(&self) {
            self.keywords.apply();
            let resolved = std::array::from_fn(|mode| {
                let overrides = if mode == 1 { &self.light } else { &self.dark };
                std::array::from_fn(|i| {
                    let role = Role::ALL[i];
                    overrides.get(&role).copied().unwrap_or_else(|| role.default_rgb(mode == 1))
                })
            });
            ACTIVE.with(|p| p.set(resolved));
            BY_LANGUAGE.with(|cache| {
                let mut cache = cache.borrow_mut();
                cache.clear();
                for (&lang, overrides) in &self.languages {
                    let mut colors = resolved;
                    for (mode, entries) in [&overrides.dark, &overrides.light].into_iter().enumerate() {
                        for (&role, &rgb) in entries {
                            if role.syntax() {
                                colors[mode][role as usize] = rgb;
                            }
                        }
                    }
                    cache.insert(lang, colors);
                }
            });
        }
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Tok {
    Text,
    Kw,
    Ty,
    Func,
    Definition,
    Method,
    Variable,
    Param,
    Field,
    Str,
    Property,
    Num,
    Comment,
    Pre,
    Macro,
    Const,
    Punct,
    Head,
}

pub fn role(t: Tok) -> pal::Role {
    match t {
        Tok::Text => pal::Role::TEXT,
        Tok::Kw => pal::Role::KW,
        Tok::Ty => pal::Role::TY,
        Tok::Func => pal::Role::FUNC,
        Tok::Definition => pal::Role::DEFINITION,
        Tok::Method => pal::Role::METHOD,
        Tok::Variable => pal::Role::VARIABLE,
        Tok::Param => pal::Role::PARAM,
        Tok::Field => pal::Role::FIELD,
        Tok::Str => pal::Role::STR,
        Tok::Property => pal::Role::VAR,
        Tok::Num => pal::Role::NUM,
        Tok::Comment => pal::Role::COMMENT,
        Tok::Pre => pal::Role::PRE,
        Tok::Macro => pal::Role::MACRO,
        Tok::Const => pal::Role::CONST,
        Tok::Punct => pal::Role::PUNCT,
        Tok::Head => pal::Role::HEAD,
    }
}

pub fn color(t: Tok) -> Color32 {
    role(t).color()
}

pub fn minimap_color(syntax: &pal::Syntax, t: Tok) -> Color32 {
    let role = role(t);
    let color = syntax.get(role);
    let [r, g, b] = role.default_rgb(crate::theme::is_light());
    if color != Color32::from_rgb(r, g, b) {
        return color;
    }
    match t {
        Tok::Comment | Tok::Pre | Tok::Kw => color,
        Tok::Ty => syntax.get(pal::Role::KW),
        _ => crate::theme::TEXT3(),
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum LogPreset {
    #[default]
    None,
    DeviceLog,
    Json,
    At,
    C,
}

impl LogPreset {
    pub const ALL: [Self; 5] = [Self::None, Self::DeviceLog, Self::Json, Self::At, Self::C];

    pub fn name(self) -> &'static str {
        match self {
            Self::None => t("无"),
            Self::DeviceLog => t("设备日志"),
            Self::Json => Lang::Json.name(),
            Self::At => t("AT 指令"),
            Self::C => Lang::C.name(),
        }
    }

    /// Presets style the visible payload only. Bound work for long unbroken lines.
    pub fn for_each_color(self, text: &str, mut paint: impl FnMut(Range<usize>, Color32)) {
        const MAX_HIGHLIGHT_BYTES: usize = 16 * 1024;
        let text = &text[..text.floor_char_boundary(MAX_HIGHLIGHT_BYTES)];
        let lang = match self {
            Self::None => return,
            Self::Json => Lang::Json,
            Self::C => Lang::C,
            Self::DeviceLog | Self::At => {
                let offset = if self == Self::At { at_prefix(text, &mut paint) } else { 0 };
                log_fields(&text[offset..], offset, paint);
                return;
            }
        };
        // A log fragment is not a translation unit. Keep its lightweight
        // lexical highlighting independent of identifier and scope analysis.
        for (start, end, token) in lex(text, lang, false) {
            if token == Tok::Text {
                continue;
            }
            paint(start..end, color(token));
        }
    }
}

fn at_prefix(text: &str, paint: &mut impl FnMut(Range<usize>, Color32)) -> usize {
    static PREFIX: OnceLock<Regex> = OnceLock::new();
    let rx = PREFIX.get_or_init(|| {
        Regex::new(concat!(
            r"(?i)^[ \t]*(?:(\+(?:CME|CMS) ERROR|ERROR|NO CARRIER|NO ANSWER|BUSY)\b",
            r"|(OK|CONNECT|RING)\b",
            r"|(AT(?:[+^#%&][A-Z0-9_]+|[A-Z][A-Z0-9]*)?\??|\+[A-Z][A-Z0-9_]*))"
        ))
        .expect("valid AT command pattern")
    });
    let Some(captures) = rx.captures(text) else { return 0 };
    let (prefix, color) = if let Some(failure) = captures.get(1) {
        (failure, crate::theme::ERR())
    } else if let Some(status) = captures.get(2) {
        (status, crate::theme::OK())
    } else {
        (captures.get(3).expect("matched AT command"), pal::KW())
    };
    paint(prefix.range(), color);
    prefix.end()
}

fn log_fields(text: &str, offset: usize, mut paint: impl FnMut(Range<usize>, Color32)) {
    static FIELDS: OnceLock<Regex> = OnceLock::new();
    let rx = FIELDS.get_or_init(|| {
        Regex::new(concat!(
            r#""(?:\\.|[^"\\])*"|'(?:\\.|[^'\\])*'"#,
            r"|\b[A-Za-z_][A-Za-z0-9_.-]*[ \t]*=",
            r"|\b[0-9]{2}:[0-9]{2}:[0-9]{2}(?:\.[0-9]+)?\b",
            r"|\b(?:true|false|null)\b",
            r"|\b0[xX][0-9A-Fa-f]+\b|[+-]?\b[0-9]+(?:\.[0-9]+)?(?:[eE][+-]?[0-9]+)?\b"
        ))
        .expect("valid device log field pattern")
    });
    for field in rx.find_iter(text) {
        let value = field.as_str();
        let start = offset + field.start();
        let mut end = offset + field.end();
        let color = if let Some(key) = value.strip_suffix('=') {
            end = start + key.trim_end().len();
            pal::VAR()
        } else {
            match value.as_bytes()[0] {
                b'"' | b'\'' => pal::STR(),
                b't' | b'f' | b'n' => pal::CONST(),
                _ if value.contains(':') => pal::COMMENT(),
                _ => pal::NUM(),
            }
        };
        paint(start..end, color);
    }
}

pub fn is_ident_start(c: char) -> bool {
    c == '_' || c.is_alphabetic() || c == '$'
}
pub fn is_ident(c: char) -> bool {
    c == '_' || c.is_alphanumeric() || c == '$'
}

/// 把整份文本切成 (字节范围, 记号类型)
pub fn tokenize(text: &str, lang: Lang) -> Vec<(usize, usize, Tok)> {
    let classify = matches!(lang, Lang::C | Lang::Rust | Lang::Python | Lang::Js | Lang::Go | Lang::Java | Lang::Lua | Lang::Rhai);
    let mut tokens = lex(text, lang, classify);
    if classify {
        identifiers::classify(text, lang, &mut tokens);
    }
    tokens
}

fn lex(text: &str, lang: Lang, classify: bool) -> Vec<(usize, usize, Tok)> {
    let sp = lang.spec();
    let b = text.as_bytes();
    let mut out: Vec<(usize, usize, Tok)> = Vec::with_capacity(text.len() / 4);
    let mut push = |s: usize, e: usize, t: Tok| {
        if e > s {
            if let Some(last) = out.last_mut() {
                if last.2 == t && last.1 == s && !(classify && t == Tok::Punct && (identifiers::delimiter(b[s]) || identifiers::delimiter(b[s - 1]))) {
                    last.1 = e;
                    return;
                }
            }
            out.push((s, e, t));
        }
    };
    let mut i = 0;
    let mut line_start = true;
    let mut in_pre = false;
    let n = b.len();
    while i < n {
        let c = b[i];
        if c == b'\n' {
            // 预处理行以反斜杠续行
            if in_pre && !(i > 0 && (b[i - 1] == b'\\' || (b[i - 1] == b'\r' && i > 1 && b[i - 2] == b'\\'))) {
                in_pre = false;
            }
            push(i, i + 1, Tok::Text);
            i += 1;
            line_start = true;
            continue;
        }
        if c == b' ' || c == b'\t' || c == b'\r' {
            push(i, i + 1, Tok::Text);
            i += 1;
            continue;
        }
        let rest = &text[i..];
        // Markdown 标题、列表
        if lang == Lang::Markdown {
            let end = rest.find('\n').map_or(n, |k| i + k);
            let t = if line_start && c == b'#' {
                Tok::Head
            } else if line_start && rest.starts_with("```") {
                Tok::Str
            } else if line_start && (rest.starts_with("- ") || rest.starts_with("* ") || rest.starts_with("> ")) {
                Tok::Kw
            } else {
                Tok::Text
            };
            push(i, end, t);
            i = end;
            line_start = false;
            continue;
        }
        if lang == Lang::Ini && line_start && c == b'[' {
            let end = rest.find('\n').map_or(n, |k| i + k);
            push(i, end, Tok::Head);
            i = end;
            continue;
        }
        // 语言专有的记号优先，例如 Lua 的 --[[...]]、Verilog 的 8'hFF。
        if let Some((len, kind)) = embedded::special(lang, rest) {
            push(i, i + len, kind);
            i += len;
            line_start = false;
            continue;
        }
        // 块注释
        if let Some((open, close)) = sp.block {
            if rest.starts_with(open) {
                let end = rest[open.len()..].find(close).map_or(n, |k| i + open.len() + k + close.len());
                push(i, end, Tok::Comment);
                i = end;
                line_start = false;
                continue;
            }
        }
        // 行注释
        if sp.line.iter().any(|p| rest.starts_with(p)) && !(sp.hash_pre && c == b'#' && line_start) {
            let end = rest.find('\n').map_or(n, |k| i + k);
            push(i, end, Tok::Comment);
            i = end;
            continue;
        }
        // 预处理指令 #include #define …
        if sp.hash_pre && c == b'#' && line_start {
            let mut j = i + 1;
            while j < n && (b[j] == b' ' || b[j] == b'\t') {
                j += 1;
            }
            while j < n && (b[j] as char).is_ascii_alphabetic() {
                j += 1;
            }
            push(i, j, Tok::Pre);
            let word = text[i + 1..j].trim();
            if word == "include" || word == "import" {
                // <stdio.h> 当字符串
                let end = text[j..].find('\n').map_or(n, |k| j + k);
                let seg = &text[j..end];
                if let Some(a) = seg.find(['<', '"']) {
                    let close = if seg.as_bytes()[a] == b'<' { '>' } else { '"' };
                    let z = seg[a + 1..].find(close).map_or(seg.len(), |k| a + k + 2);
                    push(j, j + a, Tok::Text);
                    push(j + a, j + z, Tok::Str);
                    i = j + z;
                    continue;
                }
            }
            in_pre = true;
            i = j;
            line_start = false;
            continue;
        }
        line_start = false;
        // 字符串
        if sp.strings.contains(&(c as char)) {
            // Rust 的生命周期 'a 不是字符串
            if lang == Lang::Rust && c == b'\'' && i + 2 < n && b[i + 2] != b'\'' && !(b[i + 1] == b'\\') {
                push(i, i + 1, Tok::Punct);
                i += 1;
                continue;
            }
            let q = c;
            let triple = lang == Lang::Python && rest.len() >= 3 && rest.as_bytes()[1] == q && rest.as_bytes()[2] == q;
            let mut j = i + if triple { 3 } else { 1 };
            while j < n {
                if b[j] == b'\\' && lang != Lang::Vhdl {
                    j += 2;
                    continue;
                }
                if triple {
                    if b[j] == q && j + 2 < n && b[j + 1] == q && b[j + 2] == q {
                        j += 3;
                        break;
                    }
                } else if b[j] == q {
                    j += 1;
                    break;
                } else if b[j] == b'\n' && q != b'`' {
                    break;
                }
                j += 1;
            }
            let j = j.min(n);
            let key = lang == Lang::Json && text[j..].trim_start().starts_with(':');
            push(i, j, if key { Tok::Property } else { Tok::Str });
            i = j;
            continue;
        }
        // 数字
        let range_dots = matches!(lang, Lang::Lua | Lang::Rhai);
        if c.is_ascii_digit() || (c == b'.' && i + 1 < n && b[i + 1].is_ascii_digit() && !(range_dots && i > 0 && b[i - 1] == b'.')) {
            let mut j = i + 1;
            while j < n && (b[j].is_ascii_alphanumeric() || b[j] == b'.' || b[j] == b'_' || ((b[j] == b'+' || b[j] == b'-') && matches!(b[j - 1], b'e' | b'E'))) {
                if range_dots && b[j] == b'.' && b.get(j + 1) == Some(&b'.') {
                    break;
                }
                j += 1;
            }
            push(i, j, Tok::Num);
            i = j;
            continue;
        }
        let ch = rest.chars().next().unwrap();
        if is_ident_start(ch) {
            let len = rest.find(|c: char| !is_ident(c)).unwrap_or(rest.len());
            let w = &rest[..len];
            let j = i + len;
            // 后面紧跟 ( 的是函数
            let mut k = j;
            while k < n && (b[k] == b' ' || b[k] == b'\t') {
                k += 1;
            }
            let call = k < n && b[k] == b'(';
            let in_list = |words: &[&str]| {
                if lang == Lang::Vhdl {
                    words.iter().any(|word| w.eq_ignore_ascii_case(word))
                } else {
                    words.contains(&w)
                }
            };
            let t = if lang == Lang::Xml && (text[..i].ends_with('<') || text[..i].ends_with("</")) {
                Tok::Ty
            } else if lang == Lang::Xml && b.get(k) == Some(&b'=') {
                Tok::Property
            } else if in_pre && lang == Lang::C {
                if w == "defined" {
                    Tok::Pre
                } else {
                    Tok::Macro
                }
            } else if in_list(sp.kw) {
                Tok::Kw
            } else if in_list(sp.ty) || (lang == Lang::C && w.ends_with("_t") && w.len() > 2) {
                Tok::Ty
            } else if in_list(sp.consts) {
                Tok::Const
            } else if lang == Lang::Rust && k < n && b[k] == b'!' {
                Tok::Macro
            } else if lang != Lang::Vhdl && lang.is_code() && w.len() > 1 && w.chars().all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_') && w.chars().any(|c| c.is_ascii_uppercase()) {
                Tok::Macro
            } else if call {
                Tok::Func
            } else if lang == Lang::Make && k < n && (b[k] == b'=' || b[k] == b':') {
                Tok::Ty
            } else if (lang == Lang::Rust || lang == Lang::Go || lang == Lang::Java || lang == Lang::Js) && ch.is_uppercase() {
                Tok::Ty
            } else if classify {
                Tok::Variable
            } else {
                Tok::Text
            };
            push(i, j, t);
            i = j;
            continue;
        }
        // Makefile 变量 $(VAR) ${VAR}
        if (lang == Lang::Make || lang == Lang::Shell) && c == b'$' {
            let mut j = i + 1;
            if j < n && (b[j] == b'(' || b[j] == b'{') {
                let close = if b[j] == b'(' { b')' } else { b'}' };
                while j < n && b[j] != close && b[j] != b'\n' {
                    j += 1;
                }
                j = (j + 1).min(n);
            } else {
                while j < n && (b[j].is_ascii_alphanumeric() || b[j] == b'_') {
                    j += 1;
                }
            }
            push(i, j, Tok::Macro);
            i = j;
            continue;
        }
        let l = ch.len_utf8();
        push(i, i + l, if ch.is_ascii_punctuation() { Tok::Punct } else { Tok::Text });
        i += l;
    }
    out
}

pub fn layout(text: &str, lang: Lang, font: FontId) -> LayoutJob {
    layout_with(text, lang, font, pal::Syntax::current(Some(lang)))
}

pub fn layout_with(text: &str, lang: Lang, font: FontId, syntax: pal::Syntax) -> LayoutJob {
    layout_tokens(text, lang, font, syntax, &tokenize(text, lang))
}

pub fn layout_tokens(text: &str, lang: Lang, font: FontId, syntax: pal::Syntax, tokens: &[(usize, usize, Tok)]) -> LayoutJob {
    let mut job = LayoutJob {
        text: text.to_string(),
        ..Default::default()
    };
    job.wrap.max_width = f32::INFINITY;
    let mut keywords = keywords::Paint::current(lang);
    for &(s, e, t) in tokens {
        let mut add = |start, end, color| {
            job.sections.push(eframe::egui::text::LayoutSection {
                leading_space: 0.0,
                byte_range: start..end,
                format: TextFormat {
                    font_id: font.clone(),
                    color,
                    italics: t == Tok::Comment,
                    ..Default::default()
                },
            });
        };
        if let Some(paint) = keywords.as_mut() {
            paint.sections(text, (s, e, t), syntax.color(t), add);
        } else {
            add(s, e, syntax.color(t));
        }
    }
    if job.sections.is_empty() {
        job.sections.push(eframe::egui::text::LayoutSection {
            leading_space: 0.0,
            byte_range: 0..text.len(),
            format: TextFormat {
                font_id: font,
                color: syntax.get(pal::Role::TEXT),
                ..Default::default()
            },
        });
    }
    job
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn language_colors_inherit_themes_without_leaking_across_panes_or_logs() {
        use pal::{CodeColors, Role, Syntax};
        let mut colors: CodeColors = serde_json::from_str(r#"{"dark":{"KW":[1,2,3]},"light":{"KW":[1,2,3]}}"#).unwrap();
        for light in [true, false] {
            colors.update(Some(Lang::Python), light, |map| {
                map.insert(Role::KW, [92, 166, 205]);
            });
        }
        let saved = serde_json::to_string(&colors).unwrap();
        let mut loaded: CodeColors = serde_json::from_str(&saved).unwrap();
        loaded.apply();
        let py = Syntax::current(Some(Lang::Python));
        let shared = Color32::from_rgb(1, 2, 3);
        let custom = Color32::from_rgb(92, 166, 205);
        assert_eq!(Syntax::current(Some(Lang::C)).color(Tok::Kw), shared);
        assert_eq!(color(Tok::Kw), shared);
        assert_eq!(py.color(Tok::Kw), custom);
        assert_eq!(py.color(Tok::Str), color(Tok::Str));
        assert_eq!(minimap_color(&py, Tok::Kw), custom);
        assert_eq!(layout("def read():", Lang::Python, FontId::monospace(13.)).sections[0].format.color, custom);
        loaded.update(Some(Lang::Python), crate::theme::is_light(), |map| map.clear());
        loaded.apply();
        assert_eq!(Syntax::current(Some(Lang::Python)).color(Tok::Kw), shared);
        assert!(!loaded.overrides(Some(Lang::Python), !crate::theme::is_light()).unwrap().is_empty());
        CodeColors::default().apply();
    }

    #[test]
    fn custom_code_colors_update_cached_tokens_and_layout() {
        let settings: crate::codeview::CodeSettings = serde_json::from_str("{}").unwrap();
        let mut colors = settings.colors;
        let source = "return 8;";
        let cached = tokenize(source, Lang::C);
        let keyword = pal::Role::KW;
        assert!(colors.dark.is_empty() && colors.light.is_empty());
        let original = color(cached[0].2);
        colors.dark.insert(keyword, [31, 75, 99]);
        colors.light.insert(keyword, [31, 75, 99]);
        let saved = serde_json::to_string(&colors).unwrap();
        serde_json::from_str::<pal::CodeColors>(&saved).unwrap().apply();
        let expected = Color32::from_rgb(31, 75, 99);
        assert_eq!(color(cached[0].2), expected);
        assert_eq!(layout(source, Lang::C, FontId::monospace(14.0)).sections[0].format.color, expected);
        pal::CodeColors::default().apply();
        assert_eq!(color(cached[0].2), original);
    }

    fn preset_spans(preset: LogPreset, text: &str) -> Vec<(&str, Color32)> {
        let mut spans = Vec::new();
        preset.for_each_color(text, |range, color| spans.push((&text[range], color)));
        spans
    }

    #[test]
    fn log_presets_keep_utf8_ranges_and_distinguish_fields() {
        let text = r#"12:34:56.123 [INFO] 温度 temp=-2.5 enabled=true name="主板" addr=0xFF"#;
        assert!(preset_spans(LogPreset::None, text).is_empty());
        assert_eq!(
            preset_spans(LogPreset::DeviceLog, text),
            [
                ("12:34:56.123", pal::COMMENT()),
                ("temp", pal::VAR()),
                ("-2.5", pal::NUM()),
                ("enabled", pal::VAR()),
                ("true", pal::CONST()),
                ("name", pal::VAR()),
                (r#""主板""#, pal::STR()),
                ("addr", pal::VAR()),
                ("0xFF", pal::NUM()),
            ]
        );
        let text = r#"{"状态": "正常", "count": 42}"#;
        let json = preset_spans(LogPreset::Json, text);
        assert!(json.contains(&(r#""状态""#, pal::VAR())));
        assert!(json.contains(&(r#""正常""#, pal::STR())));
        assert!(json.contains(&("42", pal::NUM())));
        assert!(preset_spans(LogPreset::C, "int x = 0xAB;").contains(&("int", pal::TY())));
    }

    #[test]
    fn at_preset_distinguishes_command_reply_and_error() {
        assert_eq!(
            preset_spans(LogPreset::At, r#"  AT+NAME="主板",1"#),
            [("AT+NAME", pal::KW()), (r#""主板""#, pal::STR()), ("1", pal::NUM())]
        );
        assert_eq!(preset_spans(LogPreset::At, "OK"), [("OK", crate::theme::OK())]);
        assert_eq!(preset_spans(LogPreset::At, "+CME ERROR: 3"), [("+CME ERROR", crate::theme::ERR()), ("3", pal::NUM())]);
    }

    fn kinds(src: &str, lang: Lang) -> Vec<(String, Tok)> {
        tokenize(src, lang)
            .into_iter()
            .filter(|t| t.2 != Tok::Text && t.2 != Tok::Punct)
            .map(|(s, e, t)| (src[s..e].to_string(), t))
            .collect()
    }

    #[test]
    fn c_tokens() {
        let k = kinds("#define LED_PIN 13\nstatic int foo(void) { return 0x1F; } // hi\n/* a */ char *s = \"x\\\"y\";", Lang::C);
        assert!(k.contains(&("#define".into(), Tok::Pre)));
        assert!(k.contains(&("LED_PIN".into(), Tok::Macro)));
        assert!(k.contains(&("foo".into(), Tok::Definition)));
        assert!(k.contains(&("0x1F".into(), Tok::Num)));
        assert!(k.contains(&("// hi".into(), Tok::Comment)));
        assert!(k.contains(&("\"x\\\"y\"".into(), Tok::Str)));
        assert!(k.contains(&("static".into(), Tok::Kw)));
        assert!(k.contains(&("int".into(), Tok::Ty)));
    }

    #[test]
    fn include_and_continuation() {
        let k = kinds("#include <stdio.h>\n#define A(x) \\\n  ((x) + 1)\nint b;", Lang::C);
        assert!(k.contains(&("<stdio.h>".into(), Tok::Str)));
        assert!(k.contains(&("int".into(), Tok::Ty)));
    }
}
