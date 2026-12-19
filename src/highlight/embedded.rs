//! 脚本和 HDL 的词表，以及通用扫描器无法区分的注释、字符串和数字。
use super::{Lang, Tok};

pub(super) const LUA_KW: &[&str] = &[
    "and", "break", "do", "else", "elseif", "end", "for", "function", "goto", "if", "in", "local", "not", "or", "repeat", "return", "then", "until", "while",
];

pub(super) const RHAI_KW: &[&str] = &[
    "as", "break", "catch", "const", "continue", "do", "else", "export", "fn", "for", "if", "import", "in", "let", "loop", "private", "return", "switch", "throw", "try", "until", "while",
];

// 注册在 script.rs 的函数。仅用于补全，着色仍按函数调用处理。
pub(super) const RHAI_API: &[&str] = &["send", "sendln", "send_hex", "wait", "wait_re", "read_line", "log", "sleep", "dtr", "rts", "clear", "now"];

#[rustfmt::skip]
pub(super) const VERILOG_KW: &[&str] = &[
    "accept_on", "alias", "always", "always_comb", "always_ff", "always_latch", "and", "assert", "assign", "assume", "automatic",
    "before", "begin", "bind", "bins", "binsof", "break", "buf", "bufif0", "bufif1", "case", "casex", "casez", "cell", "checker",
    "class", "clocking", "cmos", "config", "const", "constraint", "context", "continue", "cover", "covergroup", "coverpoint", "cross",
    "deassign", "default", "defparam", "design", "disable", "dist", "do", "edge", "else", "end", "endcase", "endchecker", "endclass",
    "endclocking", "endconfig", "endfunction", "endgenerate", "endgroup", "endinterface", "endmodule", "endpackage", "endprimitive",
    "endprogram", "endproperty", "endspecify", "endsequence", "endtable", "endtask", "enum", "eventually", "expect", "export",
    "extends", "extern", "final", "first_match", "for", "force", "foreach", "forever", "fork", "forkjoin", "function", "generate",
    "global", "highz0", "highz1", "if", "iff", "ifnone", "ignore_bins", "illegal_bins", "implements", "implies", "import", "incdir",
    "include", "initial", "inout", "input", "inside", "instance", "interface", "intersect", "join", "join_any", "join_none", "large",
    "let", "liblist", "library", "local", "localparam", "macromodule", "matches", "medium", "modport", "module", "nand", "negedge",
    "nettype", "new", "nexttime", "nmos", "nor", "noshowcancelled", "not", "notif0", "notif1", "or", "output", "package", "packed",
    "parameter", "pmos", "posedge", "primitive", "priority", "program", "property", "protected", "pull0", "pull1", "pulldown", "pullup",
    "pulsestyle_ondetect", "pulsestyle_onevent", "pure", "rand", "randc", "randcase", "randsequence", "rcmos", "ref", "reject_on",
    "release", "repeat", "restrict", "return", "rnmos", "rpmos", "rtran", "rtranif0", "rtranif1", "s_always", "s_eventually",
    "s_nexttime", "s_until", "s_until_with", "scalared", "sequence", "showcancelled", "signed", "small", "soft", "solve", "specify",
    "specparam", "static", "strong", "strong0", "strong1", "struct", "supply0", "supply1", "sync_accept_on", "sync_reject_on", "table",
    "tagged", "task", "throughout", "timeprecision", "timeunit", "tran", "tranif0", "tranif1", "type", "typedef", "union", "unique",
    "unique0", "unsigned", "until", "until_with", "untyped", "use", "var", "vectored", "virtual", "wait", "wait_order", "weak", "weak0",
    "weak1", "while", "wildcard", "with", "within", "xnor", "xor",
];

#[rustfmt::skip]
pub(super) const VERILOG_TY: &[&str] = &[
    "bit", "byte", "chandle", "event", "genvar", "int", "integer", "interconnect", "logic", "longint", "real", "realtime",
    "reg", "shortint", "shortreal", "string", "time", "tri", "tri0", "tri1", "triand", "trior", "trireg", "uwire", "void", "wand", "wire", "wor",
];

#[rustfmt::skip]
pub(super) const VHDL_KW: &[&str] = &[
    "abs", "access", "after", "alias", "all", "and", "architecture", "array", "assert", "assume", "assume_guarantee", "attribute",
    "begin", "block", "body", "buffer", "bus", "case", "component", "configuration", "constant", "context", "cover", "default",
    "disconnect", "downto", "else", "elsif", "end", "entity", "exit", "fairness", "file", "for", "force", "function", "generate",
    "generic", "group", "guarded", "if", "impure", "in", "inertial", "inout", "is", "label", "library", "linkage", "literal", "loop",
    "map", "mod", "nand", "new", "next", "nor", "not", "of", "on", "open", "or", "others", "out", "package", "parameter", "port",
    "postponed", "procedure", "process", "property", "protected", "pure", "range", "record", "register", "reject", "release",
    "rem", "report", "restrict", "restrict_guarantee", "return", "rol", "ror", "select", "sequence", "severity", "shared", "signal",
    "sla", "sll", "sra", "srl", "strong", "subtype", "then", "to", "transport", "type", "unaffected", "units", "until", "use",
    "variable", "view", "vmode", "vprop", "vunit", "wait", "when", "while", "with", "xnor", "xor",
];

#[rustfmt::skip]
pub(super) const VHDL_TY: &[&str] = &[
    "bit", "bit_vector", "boolean", "character", "integer", "natural", "positive", "real", "severity_level", "signed", "std_logic",
    "std_logic_vector", "std_ulogic", "std_ulogic_vector", "string", "time", "unsigned", "sfixed", "ufixed",
];

/// Lua 的长括号可含任意个等号。只接受与开头同级的结束符。
fn lua_long(rest: &str) -> Option<(usize, Tok)> {
    let (s, tok) = match rest.strip_prefix("--") {
        Some(s) => (s, Tok::Comment),
        None => (rest, Tok::Str),
    };
    let after = s.strip_prefix('[')?;
    let level = after.bytes().take_while(|&b| b == b'=').count();
    let body = after[level..].strip_prefix('[')?;
    let end = body.match_indices(']').find(|(i, _)| {
        let tail = &body[i + 1..];
        tail.starts_with(&after[..level]) && tail.as_bytes().get(level) == Some(&b']')
    });
    Some((end.map_or(rest.len(), |(i, _)| rest.len() - body.len() + i + level + 2), tok))
}

fn rhai_comment(b: &[u8]) -> usize {
    let mut depth = 1;
    let mut i = 2;
    while i + 1 < b.len() {
        match (b[i], b[i + 1]) {
            (b'/', b'*') => depth += 1,
            (b'*', b'/') => {
                depth -= 1;
                if depth == 0 {
                    return i + 2;
                }
            }
            _ => {
                i += 1;
                continue;
            }
        }
        i += 2;
    }
    b.len()
}

fn decimal_width(b: &[u8]) -> usize {
    b.iter().take_while(|&&c| c.is_ascii_digit() || c == b'_').count()
}

fn verilog(rest: &str) -> Option<(usize, Tok)> {
    if let Some(tail) = rest.strip_prefix('`') {
        let word = &tail[..tail.find(|c: char| !super::is_ident(c)).unwrap_or(tail.len())];
        let tok = match word {
            "define" | "undef" | "include" | "ifdef" | "ifndef" | "else" | "elsif" | "endif" | "timescale" | "default_nettype" | "resetall" | "line" | "pragma" => Tok::Pre,
            _ => Tok::Macro,
        };
        return (!word.is_empty()).then_some((1 + word.len(), tok));
    }
    // 单引号也可出现在类型转换和数组初始化中，只有后面跟有效进制和数字才算数值。
    let b = rest.as_bytes();
    let width = decimal_width(b);
    if b.get(width) != Some(&b'\'') {
        return None;
    }
    let mut i = width + 1;
    if width == 0 && matches!(b.get(i)?.to_ascii_lowercase(), b'0' | b'1' | b'x' | b'z') {
        return Some((i + 1, Tok::Num));
    }
    if b.get(i)?.eq_ignore_ascii_case(&b's') {
        i += 1;
    }
    let base = match b.get(i)?.to_ascii_lowercase() {
        b'b' => 2,
        b'o' => 8,
        b'd' => 10,
        b'h' => 16,
        _ => return None,
    };
    i += 1;
    while matches!(b.get(i), Some(b' ' | b'\t')) {
        i += 1;
    }
    let digits = b[i..]
        .iter()
        .take_while(|&&c| (c as char).is_digit(base) || matches!(c, b'_' | b'x' | b'X' | b'z' | b'Z' | b'?'))
        .count();
    (digits > 0).then_some((i + digits, Tok::Num))
}

fn vhdl(rest: &str) -> Option<(usize, Tok)> {
    if let Some(tail) = rest.strip_prefix('\'') {
        // 区分字符 '1' 和 clk'event、data'length 等属性。
        let ch = tail.chars().next()?;
        return (!matches!(ch, '\r' | '\n') && tail.as_bytes().get(ch.len_utf8()) == Some(&b'\'')).then_some((ch.len_utf8() + 2, Tok::Str));
    }
    let b = rest.as_bytes();
    let mut i = decimal_width(b);
    if b.get(i) == Some(&b'#') {
        // 16#FF#, 2#1010.01#E+2
        i += 1;
        while b.get(i).is_some_and(|c| c.is_ascii_hexdigit() || matches!(c, b'.' | b'_')) {
            i += 1;
        }
        if b.get(i) != Some(&b'#') {
            return None;
        }
        i += 1;
        if b.get(i).is_some_and(|c| c.eq_ignore_ascii_case(&b'e')) {
            let start = i + 1 + usize::from(matches!(b.get(i + 1), Some(b'+' | b'-')));
            let digits = decimal_width(&b[start..]);
            if digits > 0 {
                i = start + digits;
            }
        }
        return Some((i, Tok::Num));
    }
    // 带进制前缀的位串，例如 X"FF" 和 12UB"1010"。
    if matches!(b.get(i)?.to_ascii_lowercase(), b'u' | b's') {
        i += 1;
    }
    if !matches!(b.get(i)?.to_ascii_lowercase(), b'b' | b'o' | b'x' | b'd') || b.get(i + 1) != Some(&b'"') {
        return None;
    }
    i += 2;
    let end = rest[i..].find(['"', '\r', '\n']).map_or(rest.len(), |k| i + k);
    Some((end + usize::from(b.get(end) == Some(&b'"')), Tok::Num))
}

pub(super) fn special(lang: Lang, rest: &str) -> Option<(usize, Tok)> {
    let c = rest.as_bytes()[0];
    match lang {
        Lang::Lua if matches!(c, b'[' | b'-') => lua_long(rest),
        Lang::Rhai if rest.starts_with("/*") => Some((rhai_comment(rest.as_bytes()), Tok::Comment)),
        Lang::Verilog if c.is_ascii_digit() || matches!(c, b'\'' | b'`') => verilog(rest),
        Lang::Vhdl if c.is_ascii_digit() || matches!(c.to_ascii_lowercase(), b'\'' | b'b' | b'o' | b'x' | b'd' | b'u' | b's') => vhdl(rest),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::super::{tokenize, Lang, Tok};
    use std::path::Path;

    fn tokens(src: &str, lang: Lang) -> Vec<(&str, Tok)> {
        let mut next = 0;
        let mut parts = vec![];
        for (a, b, tok) in tokenize(src, lang) {
            assert_eq!(next, a);
            assert!(a < b);
            parts.push((&src[a..b], tok));
            next = b;
        }
        assert_eq!(next, src.len());
        parts
    }

    #[test]
    fn paths_comments_and_completions() {
        for (extensions, lang, prefix, word) in [
            (&["lua"][..], Lang::Lua, "--", "local"),
            (&["rhai"][..], Lang::Rhai, "//", "wait_re"),
            (&["v", "vh", "sv", "svh"][..], Lang::Verilog, "//", "always_ff"),
            (&["vhd", "vhdl"][..], Lang::Vhdl, "--", "std_logic_vector"),
        ] {
            for ext in extensions {
                let name = format!("demo.{}", ext.to_uppercase());
                assert_eq!(Lang::from_path(Path::new(&name)), lang);
            }
            assert_eq!(lang.line_comment(), Some(prefix));
            assert!(lang.completion_words().any(|s| s == word));
        }
    }

    #[test]
    fn lua_multiline_delimiters_and_inline_comments() {
        let parts = tokens("--[=[保留 ]] 文字\n]=]\nlocal s = [[--数据]] .. 'ok' -- finish\nreturn false", Lang::Lua);
        for t in [
            ("--[=[保留 ]] 文字\n]=]", Tok::Comment),
            ("local", Tok::Kw),
            ("[[--数据]]", Tok::Str),
            ("'ok'", Tok::Str),
            ("-- finish", Tok::Comment),
            ("return", Tok::Kw),
            ("false", Tok::Const),
        ] {
            assert!(parts.contains(&t), "{parts:?}");
        }
        assert_eq!(tokens("[==[未结束", Lang::Lua), [("[==[未结束", Tok::Str)]);
    }

    #[test]
    fn rhai_nested_comments_ranges_and_serial_calls() {
        let parts = tokens("/* a /* b */ c */ for n in 0..5 { sendln(`AT+K`); } // test", Lang::Rhai);
        for t in [
            ("/* a /* b */ c */", Tok::Comment),
            ("for", Tok::Kw),
            ("0", Tok::Num),
            ("..", Tok::Punct),
            ("5", Tok::Num),
            ("sendln", Tok::Func),
            ("`AT+K`", Tok::Str),
            ("// test", Tok::Comment),
        ] {
            assert!(parts.contains(&t), "{parts:?}");
        }
    }

    #[test]
    fn verilog_numbers_do_not_swallow_the_following_statement() {
        let parts = tokens(
            "`define MASK 8'hF_F\nalways_ff @(posedge clk) q <= 4'b10xz | 32'sd9 | '1 | 'hAF | `MASK; // ok\nlogic x;",
            Lang::Verilog,
        );
        for num in ["8'hF_F", "4'b10xz", "32'sd9", "'1", "'hAF"] {
            assert!(parts.contains(&(num, Tok::Num)), "{parts:?}");
        }
        for t in [
            ("`define", Tok::Pre),
            ("always_ff", Tok::Kw),
            ("posedge", Tok::Kw),
            ("`MASK", Tok::Macro),
            ("// ok", Tok::Comment),
            ("logic", Tok::Ty),
        ] {
            assert!(parts.contains(&t), "{parts:?}");
        }
    }

    #[test]
    fn vhdl_handles_mixed_case_attributes_and_literals() {
        let src = "SiGnAl data : STD_LOGIC_VECTOR(7 DOWNTO 0); -- note\nIF clk'event AND clk = '1' THEN data <= X\"AF\"; END IF;\n16#FF# 2#1.01#E+3 12UB\"1010\" TrUe";
        let parts = tokens(src, Lang::Vhdl);
        for t in [
            ("SiGnAl", Tok::Kw),
            ("STD_LOGIC_VECTOR", Tok::Ty),
            ("DOWNTO", Tok::Kw),
            ("-- note", Tok::Comment),
            ("AND", Tok::Kw),
            ("'1'", Tok::Str),
            ("THEN", Tok::Kw),
            ("X\"AF\"", Tok::Num),
            ("16#FF#", Tok::Num),
            ("2#1.01#E+3", Tok::Num),
            ("12UB\"1010\"", Tok::Num),
            ("TrUe", Tok::Const),
        ] {
            assert!(parts.contains(&t), "{parts:?}");
        }
    }
}
