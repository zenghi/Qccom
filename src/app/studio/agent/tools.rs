use super::*;

pub(super) fn spec(read_only: bool) -> Vec<Value> {
    let mut all = explore::tools();
    let mut tool = |name: &str, description: &str, properties: Value, required: &[&str]| {
        all.push(json!({"name":name,"description":description,"parameters":{"type":"object","properties":properties,"required":required,"additionalProperties":false}}))
    };
    let path = json!({"type":"string","description":"Exact repository-relative source file path using /."});
    let text = json!({"type":"string"});
    tool(
        "update_plan",
        "Keep the user informed. Send the full ordered checklist and count of completed leading steps. Do not claim verification unless the tool passed.",
        json!({
           "steps":{"type":"array","items":text,"minItems":1,"maxItems":10},"completed":{"type":"integer","minimum":0,"maximum":10}
        }),
        &["steps", "completed"],
    );
    tool(
        "read_file",
        "Read up to 200 lines from the latest draft or tracked file. Copy exact lines, excluding header, to edit_file.",
        json!({
          "path":path,"start":{"type":"integer","minimum":1,"description":"First line, default 1"},"lines":{"type":"integer","minimum":1,"maximum":200}
        }),
        &["path"],
    );
    tool(
        "outline",
        "Symbol index for a source file. Returns approximate definitions, signatures and 1-based lines. Use before reading large files.",
        json!({"path":path}),
        &["path"],
    );
    if !read_only {
        tool(
            "edit_file",
            "Propose one unique replacement in the latest version after read_file. Exact text including indentation, no redactions. Empty after removes the matching block. No disk writes.",
            json!({"path":path,"before":text,"after":text}),
            &["path", "before", "after"],
        );
        tool(
            "create_file",
            "Draft a new source file or test in an existing permitted directory. Never overwrite a file.",
            json!({"path":path,"content":text}),
            &["path", "content"],
        );
        tool(
            "verify",
            "Ask the operator to run an offline Cargo check/test or a CMake build in a disposable copy with all drafts. Run this separately after edits.",
            json!({"command":{"type":"string","enum":["cargo_check","cargo_test","cmake_build"]}}),
            &["command"],
        );
    }
    all
}

pub(super) fn title(c: &Call) -> String {
    let name = match c.name.as_str() {
        "list_files" => "浏览工程",
        "search_code" => "搜索代码",
        "git_changes" => "核对 Git 变更",
        "git_history" => "查看提交",
        "update_plan" => "更新计划",
        "read_file" => "读取代码",
        "outline" => "索引符号",
        "edit_file" => "修改草稿",
        "create_file" => "新增文件",
        "verify" => "副本验证",
        _ => "未知操作",
    };
    let arg = ["path", "query", "command", "prefix"].into_iter().find_map(|k| c.args[k].as_str()).unwrap_or("");
    if arg.is_empty() {
        t(name).to_string()
    } else {
        format!("{}  ·  {}", t(name), arg.chars().take(120).collect::<String>())
    }
}
fn parse<T: serde::de::DeserializeOwned>(args: &Value) -> Result<T, String> {
    serde_json::from_value(args.clone()).map_err(|_| "Invalid tool arguments. Check the names, types and required parameters.".to_owned())
}
pub(super) fn plan(args: &Value) -> Result<(Vec<String>, usize), String> {
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Plan {
        steps: Vec<String>,
        completed: usize,
    }
    let p: Plan = parse(args)?;
    if p.steps.is_empty() || p.steps.len() > 10 || p.completed > p.steps.len() || p.steps.iter().any(|s| s.trim().is_empty() || s.len() > 300 || s.chars().any(char::is_control)) {
        return Err("Expected 1–10 short steps and a valid completed count".into());
    }
    Ok((p.steps, p.completed))
}
pub(super) fn verification(c: &Call) -> Result<Option<Action>, String> {
    if c.name != "verify" {
        return Ok(None);
    }
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Verify {
        command: String,
    }
    let cmd: Verify = parse(&c.args)?;
    Ok(Some(match cmd.command.as_str() {
        "cargo_test" => Action::Test,
        "cargo_check" => Action::Check,
        "cmake_build" => Action::Build,
        _ => return Err("Verification command is not permitted".into()),
    }))
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Read {
    path: String,
    start: Option<usize>,
    lines: Option<usize>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Edit {
    path: String,
    before: String,
    after: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Create {
    path: String,
    content: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Outline {
    path: String,
}

fn editable(text: &str) -> Result<(), String> {
    if text.contains("[已隐藏]") || text.contains("[脱敏内容过长") || text.chars().any(|v| matches!(v,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}')) {
        return Err("Do not edit redacted content or inject directional controls.".to_owned());
    }
    Ok(())
}
pub(super) fn run(ws: &mut Workspace, c: &Call, approved: Option<Action>, cancel: Arc<AtomicBool>) -> Result<String, String> {
    ws.check_revision()?;
    match c.name.as_str() {
        "verify" => {
            let command = verification(c)?.ok_or("缺少操作")?;
            if approved.as_ref() != Some(&command) {
                return Err("没有本次验证授权".into());
            }
            ws.verify(command, cancel)
        }
        "read_file" => {
            let arg: Read = parse(&c.args)?;
            let start = arg.start.unwrap_or(1);
            let lines = arg.lines.unwrap_or(100);
            if start == 0 || !(1..=200).contains(&lines) {
                return Err("start >= 1, lines in 1..200".into());
            }
            let doc = ws.inspect(&arg.path)?;
            let count = doc.split_inclusive('\n').count();
            if start > count.max(1) {
                return Err(format!("File has {count} lines"));
            }
            let mut text = String::new();
            let mut n = 0;
            for line in doc.split_inclusive('\n').skip(start - 1).take(lines) {
                if text.len() + line.len() > 16 * 1024 {
                    if n == 0 {
                        return Err("Line exceeds 16 KiB".into());
                    }
                    break;
                }
                text.push_str(line);
                n += 1;
            }
            ws.enroll(&arg.path, Some(&doc))?;
            Ok(format!("{} · from line {start}, {n} of {count} lines\n{text}", arg.path))
        }
        "outline" => {
            let arg: Outline = parse(&c.args)?;
            let text = ws.inspect(&arg.path)?;
            let mut syms = Vec::new();
            if matches!(
                arg.path.rsplit('.').next().unwrap_or_default().to_lowercase().as_str(),
                "h" | "c" | "cpp" | "cxx" | "cc" | "hpp" | "ino"
            ) {
                crate::cindex::parse_c(&text, 0, &mut syms)
            } else {
                crate::cindex::parse_generic(&text, 0, &mut syms)
            }
            let mut out = String::new();
            for s in syms.iter().take(100) {
                out.push_str(&format!("L{}  {:?}  {}   {}\n", s.line + 1, s.kind, s.name, s.sig.chars().take(160).collect::<String>()));
                if out.len() > 8192 {
                    break;
                }
            }
            Ok(format!("{} · {} symbols (limited preview)\n{out}", arg.path, syms.len()))
        }
        "edit_file" => {
            let arg: Edit = parse(&c.args)?;
            editable(&arg.before)?;
            editable(&arg.after)?;
            ws.edit(&arg.path, &arg.before, &arg.after)
        }
        "create_file" => {
            let arg: Create = parse(&c.args)?;
            editable(&arg.content)?;
            ws.create(&arg.path, &arg.content)
        }
        "list_files" | "search_code" | "git_history" | "git_changes" => explore::run(ws, &c.name, &c.args, &cancel),
        _ => Err("Unsupported tool".into()),
    }
}
