use super::*;
use std::fs;
fn project() -> tempfile::TempDir {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    fs::create_dir(dir.join("src")).unwrap();
    fs::write(dir.join("Cargo.toml"), "[package]\nname=\"qctest\"\nversion=\"0.0.1\"\nedition=\"2021\"\n").unwrap();
    fs::write(dir.join("src/lib.rs"), "pub mod retry;\n// token=client_private\n").unwrap();
    fs::write(dir.join("src/retry.rs"), "pub fn seconds(n:u32)->u32{n}\n").unwrap();
    crate::git::git(dir, &["init", "-q"]).unwrap();
    crate::git::git(dir, &["add", "--", "Cargo.toml", "src"]).unwrap();
    tmp
}
fn call(id: &str, name: &str, args: Value) -> Value {
    json!({"id":id,"type":"function","function":{"name":name,"arguments":args.to_string()}})
}
fn reply(calls: Vec<Value>) -> Value {
    json!({"choices":[{"finish_reason":"tool_calls","message":{"role":"assistant","content":"working","tool_calls":calls}}],"usage":{"total_tokens":100}})
}
fn done() -> Value {
    json!({"choices":[{"finish_reason":"stop","message":{"role":"assistant","content":"done"}}]})
}
fn advance(ctx: &egui::Context, task: &mut Task, p: &Profile) {
    let start = Instant::now();
    while task.active() && !matches!(task.phase, Phase::Verify | Phase::Preview) {
        assert!(start.elapsed() < Duration::from_secs(50), "task stalled at {:?}", task.phase);
        task.poll(ctx, p);
        std::thread::sleep(Duration::from_millis(5));
    }
}
#[test]
fn multi_turn_draft_approval_feedback_and_undo() {
    let project = project();
    let ctx = egui::Context::default();
    let (p, server) = provider::agent::tests::server(
        Wire::Chat,
        vec![
            reply(vec![
                call("a", "update_plan", json!({"steps":["locate","test","fix"],"completed":0})),
                call("b", "search_code", json!({"query":"seconds"})),
                call("c", "read_file", json!({"path":"src/lib.rs"})),
                call("d", "read_file", json!({"path":"src/retry.rs"})),
            ]),
            reply(vec![
                call(
                    "e",
                    "edit_file",
                    json!({"path":"src/lib.rs","before":"pub mod retry;","after":"pub mod retry;\n#[test] fn regression(){assert_eq!(retry::seconds(257),30);}"}),
                ),
                call("f", "verify", json!({"command":"cargo_test"})),
            ]),
            reply(vec![
                call("g", "edit_file", json!({"path":"src/retry.rs","before":"{n}","after":"{n.min(30)}"})),
                call("h", "verify", json!({"command":"cargo_test"})),
            ]),
            done(),
            done(),
        ],
    );
    let mut task = Task {
        goal: "fix the retry cap".into(),
        ..Default::default()
    };
    let binding = Binding::new(project.path(), &p, "").unwrap();
    task.begin(binding.clone(), &p).unwrap();
    assert_eq!(task.phase, Phase::Preview);
    task.send(&ctx, &p).unwrap();
    for should_pass in [false, true] {
        advance(&ctx, &mut task, &p);
        assert_eq!(task.phase, Phase::Verify, "{} {:?}", task.note, task.history.iter().map(|h| &h.body).collect::<Vec<_>>());
        assert!(task.running.is_none());
        assert!(task.start_tool(&ctx, Some(Action::Check)).is_err());
        task.start_tool(&ctx, Some(Action::Test)).unwrap();
        while task.running.is_some() {
            task.poll(&ctx, &p);
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(task.checked, Some((Action::Test, should_pass)), "{}", task.history.last().unwrap().body);
    }
    advance(&ctx, &mut task, &p);
    assert_eq!(task.phase, Phase::Done, "{}", task.note);
    assert_eq!(task.turns, 4);
    assert_eq!(task.calls, 8);
    assert_eq!(task.tokens, 300);
    assert_eq!(task.review.len(), 2);
    assert_eq!(task.plan.len(), 3);
    assert!(!task.auto);
    task.goal = "summarize the tests".into();
    task.begin(binding, &p).unwrap();
    task.send(&ctx, &p).unwrap();
    advance(&ctx, &mut task, &p);
    assert_eq!(task.phase, Phase::Done);
    let sent = server.join().unwrap();
    let body = sent.last().unwrap().to_string();
    assert!(body.contains("fix the retry cap") && body.contains("summarize the tests"));
    assert!(!body.contains("client_private"));
    assert!(sent[2].to_string().contains("FAILED"), "{}", sent[2]["messages"]);
    assert!(sent[3].to_string().contains("test result: ok"));
    let mut app = super::super::tests::fixture();
    app.gitv.s.root = project.path().display().to_string();
    app.studio.agent.task = task;
    let f = project.path().join("src/retry.rs");
    let before = fs::read_to_string(&f).unwrap();
    assert!(!before.contains(".min("));
    assert!(app.write_agent_files(false).is_err());
    app.studio.agent.task.confirm_write = true;
    app.write_agent_files(false).unwrap();
    assert!(fs::read_to_string(&f).unwrap().contains(".min("));
    app.studio.agent.task.confirm_write = true;
    app.write_agent_files(true).unwrap();
    assert_eq!(fs::read_to_string(&f).unwrap(), before);
}
#[test]
fn read_only_never_advertises_write_or_verify_and_cannot_execute_them() {
    let p = Profile::custom(Wire::Chat, "http://localhost:3210/v1".into(), "test".into(), String::new());
    let project = project();
    let mut task = Task {
        plan_only: true,
        goal: "summarize".into(),
        ..Default::default()
    };
    task.begin(Binding::new(project.path(), &p, "").unwrap(), &p).unwrap();
    for name in ["edit_file", "create_file", "verify"] {
        assert!(!task.request.as_ref().unwrap()["tools"].as_array().unwrap().iter().any(|entry| entry["function"]["name"] == name));
        task.pending = VecDeque::from([Call {
            id: "id".into(),
            name: name.into(),
            args: json!({}),
        }]);
        assert!(task.start_tool(&egui::Context::default(), None).is_err());
    }
    assert!(tools::plan(&json!({"steps":["a"],"completed":2})).is_err());
    assert!(tools::verification(&Call {
        id: "a".into(),
        name: "verify".into(),
        args: json!({"command":"cargo_test","extra":true})
    })
    .is_err());
}
#[test]
fn cloud_cannot_auto_start_or_follow_changed_credentials_or_restricted_source() {
    let project = project();
    let mut p = Profile::custom(Wire::Responses, "https://example.com/v1".into(), "test".into(), "fixture".into());
    let mut app = super::super::tests::fixture();
    let root = project.path().to_path_buf();
    app.gitv.s.root = root.display().to_string();
    app.studio.profile = p.clone();
    let mut task = Task {
        goal: "source fixture".into(),
        ..Default::default()
    };
    task.begin(Binding::new(&root, &p, "").unwrap(), &p).unwrap();
    assert!(!task.preview_text.contains("source fixture"));
    assert!(!task.auto);
    assert!(task.send(&app.ctx, &p).is_err());
    assert!(app.agent_policy(&task, &root).is_ok());
    app.s.ai_code_local.push(root.clone());
    assert!(app.agent_policy(&task, &root).is_err());
    task.grant = true;
    p.key = "changed".into();
    assert!(task.send(&app.ctx, &p).is_err());
    task.pause("pause");
    assert!(!task.auto && !task.grant);
    assert!(task.network.is_none());
}
#[test]
fn cloud_continuation_and_round_limits_require_operator_input() {
    let project = project();
    let (p, server) = provider::agent::tests::server(
        Wire::Chat,
        vec![
            reply(vec![call("read", "read_file", json!({"path":"src/retry.rs"}))]),
            reply(vec![call("plan", "update_plan", json!({"steps":["read"],"completed":1}))]),
        ],
    );
    let ctx = egui::Context::default();
    let mut task = Task {
        goal: "review".into(),
        cap: 2,
        ..Default::default()
    };
    task.begin(Binding::new(project.path(), &p, "").unwrap(), &p).unwrap();
    task.auto = false;
    task.send(&ctx, &p).unwrap();
    advance(&ctx, &mut task, &p);
    assert_eq!(task.phase, Phase::Preview);
    assert!(task.preview_text.contains("seconds(n:u32)"));
    task.auto = true;
    task.send(&ctx, &p).unwrap();
    advance(&ctx, &mut task, &p);
    assert_eq!(task.phase, Phase::Paused);
    assert!(!task.auto);
    assert_eq!(server.join().unwrap().len(), 2);
}

#[test]
fn failed_read_does_not_enable_an_edit() {
    let p = project();
    let mut ws = Workspace::new(p.path()).unwrap();
    let flag = Arc::new(AtomicBool::new(false));
    let read = Call {
        id: "a".into(),
        name: "read_file".into(),
        args: json!({"path":"src/retry.rs","start":99}),
    };
    assert!(tools::run(&mut ws, &read, None, flag).is_err());
    assert!(ws.edit("src/retry.rs", "{n}", "{42}").is_err());
}
#[test]
fn dirty_edited_files_cannot_be_replaced_by_task() {
    let p = project();
    let root = p.path().canonicalize().unwrap();
    let file = root.join("src/retry.rs");
    let mut app = super::super::tests::fixture();
    app.code.open_file(&file, None);
    let chosen = ["src/retry.rs".to_owned()];
    app.code.agent_write_guard(&root, &chosen).unwrap();
    let signature = app.code.assist_signature(&file, "{n}").unwrap();
    app.code.assist_edit(&file, "{n}", "{0}".into(), signature, 1.).unwrap();
    assert!(app.code.agent_write_guard(&root, &chosen).is_err());
}
