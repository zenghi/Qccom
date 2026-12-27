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
        if read_only {
            "Read up to 200 lines of a tracked file or existing draft. Cite the relative path and line range as evidence."
        } else {
            "Read up to 200 lines from the latest draft or tracked file. Copy exact lines, excluding header, to edit_file."
        },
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
    tool(
        "detect_build",
        "List supported verification commands for this project's tracked files and report missing executables. No build is started. Inspect before requesting verification.",
        json!({}),
        &[],
    );
    if !read_only {
        let line = json!({"type":"integer","minimum":1,"description":"Optional 1-based line where before starts. Use for repeated text. Exact match still required."});
        tool(
            "edit_file",
            "Draft exact replacements in one file after read_file. Preserve indentation. Empty after removes text. Use also for up to seven additional non-overlapping blocks in the same pre-edit version. All succeed or none do. Never edit redactions. No disk writes.",
            json!({"path":path,"before":text,"after":text,"start_line":line,
                "also":{"type":"array","maxItems":7,"items":{"type":"object","properties":{"before":text,"after":text,"start_line":line},"required":["before","after"],"additionalProperties":false}}}),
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
            "Ask the operator to run one detected profile on a disposable copy with all drafts. Run separately after edits. No custom commands, install, upload or flash steps.",
            json!({"command":{"type":"string","enum":Verification::ALL.map(Verification::key)}}),
            &["command"],
        );
        all.push(super::device::spec());
    }
    all
}

pub(super) fn title(c: &Call) -> String {
    let name = match c.name.as_str() {
        "list_files" => "浏览工程",
        "rank_sources" => "定位相关源码",
        "search_code" => "搜索代码",
        "git_changes" => "核对 Git 变更",
        "git_history" => "查看提交",
        "update_plan" => "更新计划",
        "read_file" => "读取代码",
        "outline" => "索引符号",
        "edit_file" => "修改草稿",
        "create_file" => "新增文件",
        "verify" => "副本验证",
        "detect_build" => "检测构建工具",
        "device_retest" => "设备复测",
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
/// Verification profiles are separate from desktop actions. The model chooses a
/// fixed name; neither paths, arguments nor shell fragments are model inputs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Verification {
    Check,
    Test,
    Build,
    CTest,
    Make,
    Ninja,
    Python,
    Node,
    Go,
}
type Step = (&'static str, &'static [&'static str]);
const CONFIGURE: Step = ("cmake", &["-S", ".", "-B", "build", "-DFETCHCONTENT_FULLY_DISCONNECTED=ON"]);
const COMPILE: Step = ("cmake", &["--build", "build"]);
const PYTHON: &str = if cfg!(windows) { "python" } else { "python3" };

impl Verification {
    pub(super) const ALL: [Self; 9] = [Self::Check, Self::Test, Self::Build, Self::CTest, Self::Make, Self::Ninja, Self::Python, Self::Node, Self::Go];

    pub(super) fn key(self) -> &'static str {
        match self {
            Self::Check => "cargo_check",
            Self::Test => "cargo_test",
            Self::Build => "cmake_build",
            Self::CTest => "cmake_test",
            Self::Make => "make_build",
            Self::Ninja => "ninja_build",
            Self::Python => "python_unittest",
            Self::Node => "node_test",
            Self::Go => "go_test",
        }
    }

    pub fn title(self) -> &'static str {
        match self {
            Self::Check => "cargo check --offline",
            Self::Test => "cargo test --offline",
            Self::Build => "cmake -S . -B build -DFETCHCONTENT_FULLY_DISCONNECTED=ON → cmake --build build",
            Self::CTest => "cmake -S . -B build -DFETCHCONTENT_FULLY_DISCONNECTED=ON → cmake --build build → ctest --test-dir build --output-on-failure --no-tests=error",
            Self::Make => "make all",
            Self::Ninja => "ninja all",
            Self::Python if cfg!(windows) => "python -I -B -m unittest discover",
            Self::Python => "python3 -I -B -m unittest discover",
            Self::Node => "node --test --test-reporter=tap",
            Self::Go => "go test -mod=readonly ./...",
        }
    }

    fn steps(self) -> &'static [Step] {
        match self {
            Self::Check => &[("cargo", &["check", "--offline"])],
            Self::Test => &[("cargo", &["test", "--offline"])],
            Self::Build => &[CONFIGURE, COMPILE],
            Self::CTest => &[CONFIGURE, COMPILE, ("ctest", &["--test-dir", "build", "--output-on-failure", "--no-tests=error"])],
            // Do not use an implicit default target: some firmware projects upload by default.
            Self::Make => &[("make", &["all"])],
            Self::Ninja => &[("ninja", &["all"])],
            Self::Python => &[(PYTHON, &["-I", "-B", "-m", "unittest", "discover"])],
            Self::Node => &[("node", &["--test", "--test-reporter=tap"])],
            Self::Go => &[("go", &["test", "-mod=readonly", "./..."])],
        }
    }

    pub(super) fn supports(self, ws: &Workspace) -> bool {
        match self {
            Self::Check | Self::Test => ws.has_input("Cargo.toml"),
            Self::Build | Self::CTest => ws.has_input("CMakeLists.txt"),
            Self::Make => ["GNUmakefile", "makefile", "Makefile"].iter().any(|p| ws.has_input(p)),
            Self::Ninja => ws.has_input("build.ninja"),
            Self::Python => ws.paths().any(|p| p.ends_with(".py")),
            Self::Node => ws.has_input("package.json") || ws.paths().any(|p| p.ends_with(".js") || p.ends_with(".mjs") || p.ends_with(".cjs")),
            Self::Go => ws.has_input("go.mod"),
        }
    }

    fn detect(ws: &Workspace) -> String {
        let profiles = Self::ALL
            .into_iter()
            .filter(|v| v.supports(ws))
            .map(|v| {
                let mut missing = Vec::new();
                for &(exe, _) in v.steps() {
                    if !missing.contains(&exe) && desktop::agent_binary(exe, &ws.root).is_none() {
                        missing.push(exe);
                    }
                }
                json!({"command":v.key(),"steps":v.title(),"missing_executables":missing})
            })
            .collect::<Vec<_>>();
        json!({"candidates":profiles,"scope":"Tracked project root and drafts. Detection uses filenames and PATH only. No programs were run. Targets and test availability are unverified."})
            .to_string()
    }

    pub(super) fn execute(self, ws: &Workspace, temp: &Path, cancel: Arc<AtomicBool>, attempt: Option<&mut super::repair::Attempt>) -> Result<String, String> {
        if !self.supports(ws) {
            return Err(format!("当前工程未检测到对应的构建文件 · {}", self.key()));
        }
        // Resolve the executables against the host PATH before running any build step.
        let steps = self
            .steps()
            .iter()
            .map(|&(exe, args)| {
                let path = desktop::agent_binary(exe, &ws.root).ok_or_else(|| format!("缺少工具，请检查 PATH · {exe}"))?;
                Ok::<_, String>((path, args))
            })
            .collect::<Result<Vec<_>, _>>()?;
        if let Some(attempt) = attempt {
            attempt.check(ws, temp, &steps, &cancel)?;
        }
        let mut out = String::new();
        for (program, args) in steps {
            out = desktop::agent_step(&program, args, temp, &ws.root, cancel.clone())?;
        }
        if self.empty_run(&out) {
            return Err(format!("没有发现可运行的测试 · {}\n{out}", self.key()));
        }
        Ok(out)
    }

    fn empty_run(self, output: &str) -> bool {
        match self {
            Self::Test => {
                // Cargo may print a separate empty doc-test suite after unit
                // tests. Count all harness summaries before judging the run.
                let mut summaries = output
                    .lines()
                    .filter_map(|l| {
                        let line = l.trim().strip_prefix("test result: ok. ")?;
                        let (n, _) = line.split_once(" passed;")?;
                        n.parse::<usize>().ok()
                    })
                    .peekable();
                summaries.peek().is_some() && summaries.all(|n| n == 0)
            }
            Self::Python => output.lines().any(|l| l.trim().starts_with("Ran 0 tests ")),
            Self::Node => output.lines().any(|l| l.trim() == "# tests 0"),
            Self::Go => output.contains("[no test files]") && !output.lines().any(|l| l.starts_with("ok ") || l.starts_with("ok\t")),
            Self::CTest => output.contains("No tests were found"),
            _ => false,
        }
    }
}
pub(super) fn verification(c: &Call) -> Result<Option<Verification>, String> {
    if c.name != "verify" {
        return Ok(None);
    }
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Verify {
        command: String,
    }
    let cmd: Verify = parse(&c.args)?;
    Verification::ALL
        .into_iter()
        .find(|action| action.key() == cmd.command)
        .map(Some)
        .ok_or_else(|| "Verification command is not permitted".into())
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
    start_line: Option<usize>,
    #[serde(default)]
    also: Vec<workspace::Replacement>,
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
    if text.contains("[已隐藏]")
        || text.contains("[脱敏内容过长")
        || text.contains("[脱敏结果过长")
        || text.contains("[内容已截断]")
        || text.chars().any(|v| matches!(v,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}'))
    {
        return Err("Do not edit redacted content or inject directional controls.".to_owned());
    }
    Ok(())
}
pub(super) fn run(ws: &mut Workspace, c: &Call, approved: Option<Verification>, cancel: Arc<AtomicBool>, attempt: Option<&mut super::repair::Attempt>) -> Result<String, String> {
    ws.check_revision()?;
    match c.name.as_str() {
        "detect_build" if c.args == json!({}) => Ok(Verification::detect(ws)),
        "verify" => {
            let command = verification(c)?.ok_or("缺少操作")?;
            if approved.as_ref() != Some(&command) {
                return Err("没有本次验证授权".into());
            }
            ws.verify_guarded(command, cancel, attempt)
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
            let mut edits = arg.also;
            edits.insert(
                0,
                workspace::Replacement {
                    before: arg.before,
                    after: arg.after,
                    start_line: arg.start_line,
                },
            );
            for edit in &edits {
                editable(&edit.before)?;
                editable(&edit.after)?;
            }
            let output = ws.edit_blocks(&arg.path, &edits)?;
            Ok(super::repair::draft_feedback(ws, &arg.path, output, &cancel))
        }
        "create_file" => {
            let arg: Create = parse(&c.args)?;
            editable(&arg.content)?;
            let output = ws.create(&arg.path, &arg.content)?;
            Ok(super::repair::draft_feedback(ws, &arg.path, output, &cancel))
        }
        "rank_sources" | "list_files" | "search_code" | "git_history" | "git_changes" => explore::run(ws, &c.name, &c.args, &cancel),
        _ => Err("Unsupported tool".into()),
    }
}

#[cfg(test)]
mod verification_tests {
    use super::*;
    use std::fs;

    fn call(key: &str) -> Call {
        Call {
            id: "agent-test".into(),
            name: "verify".into(),
            args: json!({"command":key}),
        }
    }

    #[test]
    fn shown_profile_equals_executed_argv_and_requires_its_own_grant() {
        let schema = spec(false);
        let keys = schema.iter().find(|s| s["name"] == "verify").unwrap()["parameters"]["properties"]["command"]["enum"]
            .as_array()
            .unwrap();
        assert_eq!(keys.len(), Verification::ALL.len());
        for profile in Verification::ALL {
            assert!(keys.contains(&json!(profile.key())));
            let actual = profile.steps().iter().map(|(bin, args)| format!("{bin} {}", args.join(" "))).collect::<Vec<_>>().join(" → ");
            assert_eq!(profile.title(), actual);
            assert_eq!(verification(&call(profile.key())).unwrap(), Some(profile));
        }
        assert!(verification(&call("make upload")).is_err());
        let mut invalid = call("node_test");
        invalid.args["args"] = json!(["--eval"]);
        assert!(verification(&invalid).is_err());
        assert!(spec(true).iter().any(|s| s["name"] == "detect_build"));
        assert!(!spec(true).iter().any(|s| s["name"] == "verify"));
    }

    #[test]
    fn detection_reads_no_build_script_and_ignores_untracked_or_nested_descriptors() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        crate::git::git(root, &["init", "-q"]).unwrap();
        fs::create_dir(root.join("subdir")).unwrap();
        for path in ["subdir/Cargo.toml", "Makefile", "build.ninja", "go.mod", "CMakeLists.txt", "test_io.py", "package.json"] {
            fs::write(root.join(path), "sensitive-custom-content").unwrap();
        }
        crate::git::git(root, &["add", "-f", "."]).unwrap();
        fs::write(root.join("Cargo.toml"), "[package]").unwrap();
        let mut ws = Workspace::new(root).unwrap();
        let cancel = Arc::new(AtomicBool::new(false));
        let detect = Call {
            id: "find".into(),
            name: "detect_build".into(),
            args: json!({}),
        };
        let output = run(&mut ws, &detect, None, cancel.clone(), None).unwrap();
        for key in ["make_build", "ninja_build", "cmake_build", "cmake_test", "go_test", "python_unittest", "node_test"] {
            assert!(output.contains(key), "{key}");
        }
        assert!(!output.contains("cargo_test"));
        assert!(!output.contains("sensitive-custom-content"));
        assert!(!output.contains(&root.display().to_string()));
        assert!(run(&mut ws, &call("go_test"), None, cancel.clone(), None).unwrap_err().contains("授权"));
        assert!(run(&mut ws, &call("make_build"), Some(Verification::Ninja), cancel, None).unwrap_err().contains("授权"));
        assert!(ws.inspect("CMakeLists.txt").is_err());
    }

    #[test]
    fn empty_test_suites_are_not_evidence() {
        let empty = "test result: ok. 0 passed; 0 failed; 2 ignored";
        assert!(Verification::Test.empty_run(empty));
        assert!(!Verification::Test.empty_run(&format!("test result: ok. 1 passed; 0 failed\n{empty}")));
        assert!(!Verification::Test.empty_run(&format!("{empty}\ntest result: ok. 3 passed; 0 failed")));
        assert!(Verification::Python.empty_run("Ran 0 tests in 0.001s"));
        assert!(Verification::Node.empty_run("TAP version 13\n# tests 0\n"));
        assert!(Verification::Go.empty_run("?\tmod/a\t[no test files]"));
        assert!(!Verification::Go.empty_run("?\tmod/a\t[no test files]\nok  \tmod/b\t1.0s"));
        assert!(Verification::CTest.empty_run("No tests were found!!!"));
    }
}
