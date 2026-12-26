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
        assert!(task.start_tool(&ctx, Some(Verification::Check)).is_err());
        task.start_tool(&ctx, Some(Verification::Test)).unwrap();
        while task.running.is_some() {
            task.poll(&ctx, &p);
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(task.checked, Some((Verification::Test, should_pass)), "{}", task.history.last().unwrap().body);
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

fn team_task(root: &Path, p: &Profile) -> Task {
    let mut task = Task {
        goal: "investigate retries for operator-fixture".into(),
        ..Default::default()
    };
    task.team.enabled = true;
    task.begin(Binding::new(root, p, "operator-fixture").unwrap(), p).unwrap();
    assert_eq!(task.phase, Phase::Team);
    assert_eq!(task.team.members.len(), 3);
    assert!(task.team.waiting() && !task.team.busy());
    assert!(task.request.is_none() && task.network.is_none());
    task
}

fn wait_for_members(ctx: &egui::Context, t: &mut Task, p: &Profile) {
    let start = Instant::now();
    while t.team.busy() {
        assert!(start.elapsed() < Duration::from_secs(20), "investigation did not finish");
        t.poll(ctx, p);
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(t.phase, Phase::Team);
}

#[test]
fn team_three_independent_read_only_investigations_and_selected_handoff() {
    let project = project();
    let ctx = egui::Context::default();
    // Reusing the same provider call ID in three independent conversations is valid.
    // Dispatch one round at a time. Arrival order within each group is arbitrary.
    let mut answers = vec![reply(vec![call("read", "read_file", json!({"path":"src/lib.rs"}))]); 3];
    answers.extend(vec![reply(vec![call("detect", "detect_build", json!({}))]); 3]);
    for id in 0..3 {
        let mut result = done();
        result["choices"][0]["message"]["content"] = json!(format!("finding-{id}\nlocal-fixture-key operator-fixture\nimei=352000000000001"));
        answers.push(result);
    }
    answers.push(done());
    let (p, server) = provider::agent::tests::server(Wire::Chat, answers);
    let mut task = team_task(project.path(), &p);
    assert!(task.combine(&p).is_err());
    for round in 1..=3 {
        for (i, member) in task.team.members.iter().enumerate() {
            let m = &member.task;
            assert_eq!(m.phase, Phase::Preview, "{}", m.note);
            assert!(m.plan_only && m.role == Some(i) && m.team.members.is_empty());
            assert_eq!(m.turns, round - 1);
            assert_eq!(m.calls, round - 1);
            let req = m.request.as_ref().unwrap();
            if round < 3 {
                let tools: Vec<_> = req["tools"].as_array().unwrap().iter().map(|x| x["function"]["name"].as_str().unwrap()).collect();
                assert!(tools.contains(&"read_file") && tools.contains(&"detect_build"));
                for name in ["update_plan", "edit_file", "create_file", "verify", "device_retest"] {
                    assert!(!tools.contains(&name), "{name}");
                }
            } else {
                assert!(req.get("tools").is_none());
            }
        }
        task.team.start(&ctx, &p, true, false).unwrap();
        assert!(task.team.members.iter().all(|m| m.task.phase == Phase::Sending && m.task.network.is_some()));
        assert!(task.team.start(&ctx, &p, true, true).is_err());
        assert!(task.combine(&p).is_err());
        wait_for_members(&ctx, &mut task, &p);
    }
    let mut findings = Vec::new();
    for (i, member) in task.team.members.iter_mut().enumerate() {
        assert_eq!(member.task.phase, Phase::Done, "{}", member.task.note);
        assert_eq!(member.task.turns, 3);
        assert_eq!(member.task.calls, 2);
        assert!(member.task.review.is_empty() && member.task.workspace.as_ref().unwrap().changes().is_empty());
        findings.push(member.report().unwrap().lines().next().unwrap().to_owned());
        member.selected = i != 1;
    }
    task.combine(&p).unwrap();
    assert_eq!(task.phase, Phase::Preview);
    assert!(task.has_ids && task.team.combined);
    assert!(task.network.is_none() && task.pending.is_empty() && task.workspace.is_none());
    assert_eq!((task.turns, task.calls), (0, 0));
    assert!(task.combine(&p).is_err());
    assert!(task.team.start(&ctx, &p, true, true).is_err());
    task.send(&ctx, &p).unwrap();
    advance(&ctx, &mut task, &p);
    assert_eq!(task.phase, Phase::Done);
    let sent = server.join().unwrap();
    assert_eq!(sent.len(), 10);
    for group in sent[..9].chunks_exact(3) {
        let roles = group.iter().map(|req| req["messages"][0]["content"].as_str().unwrap()).collect::<std::collections::HashSet<_>>();
        assert_eq!(roles.len(), 3);
    }
    for (i, req) in sent.iter().enumerate() {
        let body = req.to_string();
        for private in ["client_private", "local-fixture-key", "operator-fixture", "352000000000001"] {
            assert!(!body.contains(private), "request {i} contains {private}");
        }
        let msgs = req["messages"].as_array().unwrap();
        let results = msgs.iter().filter(|m| m["role"] == "tool").count();
        if i < 9 {
            assert_eq!(results, i / 3);
            assert_eq!(body.contains("pub mod retry;"), i >= 3);
            assert_eq!(body.contains("missing_executables"), i >= 6);
        } else {
            assert_eq!(results, 0);
            assert!(!body.contains("pub mod retry;"));
            assert!(body.contains(&findings[0]) && !body.contains(&findings[1]) && body.contains(&findings[2]));
            assert!(body.contains("[已隐藏]"));
        }
    }
}

#[test]
fn team_rejects_entire_batches_with_writes_builds_or_device_actions() {
    let project = project();
    let ctx = egui::Context::default();
    let answers = [
        ("edit_file", json!({"path":"src/retry.rs","before":"{n}","after":"{0}"})),
        ("verify", json!({"command":"cargo_test"})),
        ("device_retest", json!({"query":"AT+CSQ"})),
    ]
    .into_iter()
    .map(|(name, args)| reply(vec![call("read", "read_file", json!({"path":"src/retry.rs"})), call("blocked", name, args)]))
    .collect();
    let (p, server) = provider::agent::tests::server(Wire::Chat, answers);
    let mut t = team_task(project.path(), &p);
    t.team.start(&ctx, &p, true, true).unwrap();
    wait_for_members(&ctx, &mut t, &p);
    assert_eq!(server.join().unwrap().len(), 3);
    for member in &t.team.members {
        let m = &member.task;
        // The provider rejects unadvertised calls before dispatching even the first read.
        assert_eq!(m.phase, Phase::Paused);
        assert!(m.note.contains("未授权"), "{}", m.note);
        assert_eq!(m.calls, 0);
        assert!(m.pending.is_empty() && m.running.is_none() && m.workspace.is_none() && m.checked.is_none());
        assert!(member.report().is_none());
    }
    t.combine(&p).unwrap();
    assert_eq!(t.request.as_ref().unwrap()["messages"].as_array().unwrap().len(), 2);
    assert_eq!(fs::read_to_string(project.path().join("src/retry.rs")).unwrap(), "pub fn seconds(n:u32)->u32{n}\n");
}

#[test]
fn team_enforces_cumulative_tool_limit_and_final_response_only() {
    for (turns, used, count, name, accepted) in [
        (2, 6, 2, "read_file", true),
        (2, 7, 2, "read_file", false),
        (1, 0, 9, "read_file", false),
        (3, 0, 1, "read_file", false),
        (1, 0, 1, "update_plan", false),
        (1, 0, 1, "create_file", false),
        (1, 0, 1, "edit_file", false),
        (1, 0, 1, "verify", false),
        (1, 0, 1, "device_retest", false),
        (1, 0, 1, "shell", false),
    ] {
        let mut m = Task {
            role: Some(0),
            plan_only: true,
            turns,
            calls: used,
            budget: 3,
            ..Default::default()
        };
        let calls = (0..count)
            .map(|i| Call {
                id: i.to_string(),
                name: name.into(),
                args: json!({}),
            })
            .collect();
        m.response(Conversation::default(), Reply { calls, ..Default::default() });
        assert_eq!(m.phase, if accepted { Phase::Working } else { Phase::Failed }, "{name} on turn {turns}");
        assert_eq!(m.pending.len(), if accepted { count } else { 0 });
        assert_eq!(m.calls, used);
    }
}

#[test]
fn team_pause_revokes_every_member_and_discards_pending_network_replies() {
    let project = project();
    let ctx = egui::Context::default();
    let (p, server) = provider::agent::tests::server(Wire::Chat, vec![done(); 3]);
    let mut t = team_task(project.path(), &p);
    t.team.start(&ctx, &p, true, true).unwrap();
    assert_eq!(server.join().unwrap().len(), 3);
    // The replies arrived, but none has been consumed by the UI yet.
    t.pause("stop");
    t.poll(&ctx, &p);
    assert_eq!(t.phase, Phase::Paused);
    assert!(!t.team.busy() && !t.team.waiting() && !t.active());
    for member in &t.team.members {
        let m = &member.task;
        assert_eq!(m.phase, Phase::Paused);
        assert!(m.network.is_none() && m.running.is_none() && member.report().is_none());
        assert!(!m.auto && !m.consecutive && !m.grant);
    }
    assert!(t.combine(&p).is_err());
}

#[test]
fn team_cloud_summary_requires_fresh_authorization_and_excludes_unfinished_reports() {
    let project = project();
    let p = Profile::custom(Wire::Chat, "https://example.com/v1".into(), "test".into(), "fixture".into());
    let mut t = team_task(project.path(), &p);
    for (i, m) in t.team.members.iter_mut().enumerate() {
        let text = match i {
            0 => format!("chosen {}trim-me", "证".repeat(2900)),
            1 => "deselected".into(),
            _ => "incomplete".into(),
        };
        m.task.response(Conversation::default(), Reply { text, ..Default::default() });
        m.selected = i != 1;
        if i == 2 {
            m.task.pause("incomplete");
        }
    }
    t.auto = true;
    t.grant = true;
    t.consecutive = true;
    t.combine(&p).unwrap();
    assert_eq!(t.phase, Phase::Preview);
    assert!(!t.grant && !t.auto && !t.consecutive && t.network.is_none());
    assert!(t.preview_text.contains("chosen"));
    for omitted in ["trim-me", "deselected", "incomplete"] {
        assert!(!t.preview_text.contains(omitted));
    }
    assert!(t.send(&egui::Context::default(), &p).is_err());
}

#[test]
fn policy_change_drops_in_flight_tool_output_even_when_it_has_already_arrived() {
    let project = project();
    let p = Profile::custom(Wire::Chat, "https://example.com/v1".into(), "test".into(), "old-private-key".into());
    let mut app = super::super::tests::fixture();
    app.studio.loaded = true;
    app.studio.open = true;
    app.studio.profile = p.clone();
    app.gitv.s.root = project.path().display().to_string();
    let (tx, rx) = mpsc::sync_channel(1);
    let task = &mut app.studio.agent.task;
    task.binding = Some(Binding::new(project.path(), &p, "").unwrap());
    task.phase = Phase::Working;
    task.pending.push_back(Call {
        id: "read".into(),
        name: "read_file".into(),
        args: json!({"path":"src/lib.rs"}),
    });
    task.running = Some(Running {
        cancel: Arc::new(AtomicBool::new(false)),
        rx,
    });
    tx.send(ToolResult {
        workspace: None,
        diffs: None,
        outcome: Ok("contents with old-private-key".to_owned()),
    })
    .unwrap();
    app.studio.profile.key = "changed".into();
    app.poll_agent(&app.ctx.clone());
    let task = &app.studio.agent.task;
    assert_eq!(task.phase, Phase::Paused);
    assert!(task.running.is_none() && task.pending.is_empty());
    assert!(task.history.last().unwrap().body.contains("discarded"));
    assert!(task.history.iter().all(|e| !e.body.contains("old-private-key")));
}
