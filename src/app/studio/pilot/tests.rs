use super::super::tests::fixture;
use super::*;

fn control(name: &str, key: &str, button: bool) -> Control {
    Control {
        name: name.into(),
        role: if button { "Button" } else { "Edit" }.into(),
        key: key.into(),
        enabled: true,
        focused: false,
        clickable: button,
        writable: !button,
        navigable: !button,
        rect: Some([10, 10, 100, 25]),
    }
}
fn sample() -> Pilot {
    let a = control("刷新", "internal-123", true);
    let b = control("筛选", "internal-456", false);
    let screen = |c| Snapshot {
        controls: vec![c],
        width: 400,
        height: 250,
        jpeg: None,
    };
    let window = |id| Target {
        handle: id,
        pid: id as u32,
        title: if id == 11111 { "source" } else { "destination" }.into(),
    };
    Pilot {
        goal: "查看刷新后的结果".into(),
        selected: vec![window(11111), window(22222)],
        screens: vec![screen(a), screen(b)],
        ..Default::default()
    }
}

#[test]
fn routes_desktop_tasks_without_hijacking_regular_questions() {
    assert_eq!(requested("桌面任务：核对版本"), Some("核对版本"));
    assert_eq!(requested("请帮我点击窗口里的刷新按钮"), Some("请帮我点击窗口里的刷新按钮"));
    assert_eq!(requested("/desktop fill in a test field"), Some("fill in a test field"));
    for q in ["查看本机 IP 和局域网设备", "怎么点击按钮？", "切换到 COM3", "控制器如何使用", "点击按钮\n粘贴日志", "识别图标"] {
        assert_eq!(requested(q), None, "{q}");
    }
}

#[test]
fn strict_decisions_have_no_escape_hatch_or_duplicate_fields() {
    let s = sample().screens;
    for reply in [
        r#"{"action":"key","window":2,"control":1,"key":"Enter"}"#,
        r#"{"action":"type","window":2,"control":1,"text":"bad\ncommand"}"#,
        r#"{"action":"type","window":1,"control":1,"text":"text"}"#,
        r#"{"action":"click","window":1,"control":1,"x":4}"#,
        r#"{"action":"click","window":1,"window":2,"control":1}"#,
        r#"{"action":"click","window":1,"control":1,"action":"click"}"#,
        r#"{"action":"wait","shell":true}"#,
        r#"{"action":"run","text":"dir"}"#,
        r#"{"action":"click","window":0,"control":1}"#,
        r#"{"action":"click","window":1,"control":0}"#,
        r#"{"action":"click","window":3,"control":1}"#,
        r#"{"action":"type","window":2,"control":1,"text":"abc\u202edef"}"#,
        r#"{"action":"type","window":2,"control":1,"text":"[已隐藏]"}"#,
    ] {
        assert!(decode(reply, &s).is_err(), "{reply}");
    }
    assert_eq!(decode(r#"{"action":"wait"}"#, &s).unwrap(), Next::Wait);
}

#[test]
fn changing_controls_never_redirects_an_approved_action() {
    let mut s = sample().screens;
    let step = Step {
        window: 0,
        control: s[0].controls[0].clone(),
        input: Input::Click,
    };
    s[0].controls.insert(0, control("刷新", "different", true));
    assert_eq!(step.resolve(&s), Ok(step.clone()));
    s[0].controls.push(step.control.clone());
    assert!(step.resolve(&s).is_err());
    s[0].controls.pop();
    s[0].controls[1].name = "确认付款".into();
    assert!(step.resolve(&s).is_err());
    s[0].controls[1] = step.control.clone();
    s[0].controls[1].enabled = false;
    assert!(step.resolve(&s).is_err());
    s[0].controls.pop();
    assert!(step.resolve(&s).is_err());
}

#[test]
fn sensitive_observations_stay_out_of_model_requests() {
    let mut task = sample();
    task.selected[0].title = "userproject ".into();
    task.screens[1].controls[0].name = "token=fixture-secret".into();
    let text = context("userproject", &task.selected, &task.screens, &["private-key".to_string()], 4, None, |s| {
        guard::mask(s, "private-key", "userproject").0
    });
    for secret in ["userproject", "private-key", "fixture-secret", "11111", "22222", "internal-"] {
        assert!(!text.contains(secret), "{text}");
    }
    assert!(text.contains("已隐藏"));
    let mut p = Profile::preset(0);
    p.key = "test".into();
    let app = fixture();
    task.scope = Some(app.pilot_scope());
    task.advance(&p, "");
    assert!(task.job.is_none() && task.result.is_some());
    task.goal = "仅在本机检查".into();
    assert!(task.model_allowed(&p).is_err());
    task.goal = "test".into();
    task.scope.as_mut().unwrap().private = true;
    assert!(task.model_allowed(&p).is_err());
}

fn wait(task: &mut Pilot, p: &Profile) {
    let start = Instant::now();
    while task.job.is_some() {
        assert!(start.elapsed() < Duration::from_secs(6), "timeout");
        task.poll(p, "");
        std::thread::sleep(Duration::from_millis(3));
    }
}
fn driver(screens: &[Snapshot], step: Option<&Step>) -> Result<Vec<Snapshot>, String> {
    let mut out = screens.to_owned();
    let step = step.unwrap();
    match (&step.input, step.window) {
        (Input::Click, 0) => out[0].controls.push(control("version 3.5", "readback", false)),
        (Input::Type(value), 1) if value == "3.5" => out[1].controls.push(control("accepted", "verified", false)),
        _ => return Err("unexpected operation".into()),
    }
    Ok(out)
}

#[test]
fn cross_app_loop_rechecks_after_each_step_and_waits_for_edit_approval() {
    let respond = |msg: &str| json!({"choices":[{"message":{"role":"assistant","content":msg},"finish_reason":"stop"}]});
    let (profile, server) = provider::agent::tests::server(
        Wire::Chat,
        vec![
            respond(r#"{"action":"click","window":99,"control":1}"#),
            respond(r#"{"action":"click","window":1,"control":1}"#),
            respond(r#"{"action":"type","window":2,"control":1,"text":"3.5"}"#),
            respond(r#"{"action":"done","summary":"ok"}"#),
        ],
    );
    let mut task = sample();
    task.driver = Some(driver);
    task.permits.push(Step {
        window: 0,
        control: task.screens[0].controls[0].clone(),
        input: Input::Click,
    });
    task.advance(&profile, "");
    wait(&mut task, &profile);
    assert_eq!(task.repairs, 1);
    assert_eq!(task.turns, 3, "{:?}", task.result);
    assert!(task.permits.is_empty());
    assert_eq!(task.screens[1].controls.len(), 1);
    let step = task.pending.take().unwrap();
    assert_eq!(step.input, Input::Type("3.5".into()));
    task.dispatch(Some(step), true);
    wait(&mut task, &profile);
    assert_eq!(task.turns, 4);
    assert!(task.result.as_ref().unwrap().ends_with("ok"));
    let turns = server.join().unwrap();
    assert!(turns[2].to_string().contains("version 3.5"));
    assert!(!turns[2].to_string().contains("accepted"));
    assert!(turns[3].to_string().contains("accepted"));
}

#[test]
fn offline_queue_uses_no_model_and_stops_on_disappearing_target() {
    let p = Profile::default();
    for stale in [false, true] {
        let mut task = sample();
        task.driver = Some(driver);
        task.manual = true;
        task.queue.push_back(Step {
            window: 0,
            control: task.screens[0].controls[0].clone(),
            input: Input::Click,
        });
        task.queue.push_back(Step {
            window: 1,
            control: task.screens[1].controls[0].clone(),
            input: Input::Type("3.5".into()),
        });
        if stale {
            task.screens[1].controls[0].key = "replacement".into();
        }
        task.advance(&p, "");
        wait(&mut task, &p);
        assert_eq!(task.history.len(), if stale { 1 } else { 2 });
        assert!(task.result.is_some());
    }
}

#[test]
fn no_blind_retries_no_widened_permits_and_no_extra_rounds() {
    let mut task = sample();
    task.driver = Some(driver);
    let click = r#"{"action":"click","window":1,"control":1}"#;
    let mut changed = task.screens[0].controls[0].clone();
    changed.rect = None;
    task.permits.push(Step {
        window: 0,
        control: changed,
        input: Input::Click,
    });
    task.received(&Profile::default(), "", click);
    assert!(task.pending.is_some() && task.job.is_none());
    let step = task.pending.take().unwrap();
    task.observed(task.screens.clone(), Some((step, "submitted".into())));
    task.received(&Profile::default(), "", click);
    assert!(task.pending.is_none() && task.result.is_some());
    let mut other = sample();
    other.turns = MAX_STEPS;
    other.advance(&Profile::default(), "");
    assert!(other.job.is_none() && other.result.is_some());
}

#[test]
fn closing_changing_project_and_changing_model_revoke_pending_jobs() {
    for mode in 0..4 {
        let mut app = fixture();
        app.studio.open = true;
        app.studio.tab = Tab::Pilot;
        app.studio.pilot = sample();
        app.studio.pilot.scope = Some(app.pilot_scope());
        let (tx, rx) = mpsc::channel();
        app.studio.pilot.spawn("fixture", 5, move |cancel| {
            let start = Instant::now();
            while !cancel.load(Ordering::Acquire) && start.elapsed() < Duration::from_secs(2) {
                std::thread::sleep(Duration::from_millis(3));
            }
            let _ = tx.send(cancel.load(Ordering::Acquire));
            Err("cancelled".into())
        });
        // Allow the worker to enter, or cancellation may prevent it from ever starting.
        match mode {
            0 => app.studio.open = false,
            1 => app.studio.profile.model.push_str("-changed"),
            2 => app.gitv.s.root = "different".into(),
            _ => app.studio.tab = Tab::Ask,
        }
        app.guard_pilot();
        assert!(app.studio.pilot.scope.is_none() && app.studio.pilot.job.is_none());
        assert_ne!(rx.recv_timeout(Duration::from_secs(3)), Ok(false));
    }
}

#[test]
fn render_narrow_and_docked_task_views_and_keep_receipts_out_of_future_chat() {
    let mut app = fixture();
    app.studio.loaded = true;
    app.studio.open = true;
    app.studio.tab = Tab::Pilot;
    app.studio.pilot = sample();
    app.studio.pilot.scope = Some(app.pilot_scope());
    let ctx = app.ctx.clone();
    for w in [270., 430., 840.] {
        for pending in [false, true] {
            app.studio.pilot.pending = pending.then(|| Step {
                window: 1,
                control: app.studio.pilot.screens[1].controls[0].clone(),
                input: Input::Type("3.5".into()),
            });
            let _ = ctx.run(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(w, 410.))),
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| app.pilot_ui(ui));
                },
            );
            assert_eq!(app.studio.pilot.screens.len(), 2);
        }
    }
    app.studio.record_pilot(None, "fixture", "window state".into());
    app.studio.input = "请继续".into();
    assert!(app.studio.previous_exchange(None).is_none());
    assert!(!app.studio.project_handoff_text().contains("window state"));
}

fn auto_task(goal: &str) -> Pilot {
    let mut task = sample();
    task.auto = Some(chat::Chat::default());
    task.goal = goal.into();
    task
}

#[test]
fn one_sentence_chat_uses_the_native_path_without_picker_or_key() {
    let mut app = fixture();
    let ctx = app.ctx.clone();
    app.studio.open = true;
    app.studio.loaded = true;
    app.studio.input = "打开记事本输入你好".into();
    app.studio.ask.focus_input();
    let mut mock = sample();
    mock.selected.remove(0);
    mock.screens.remove(0);
    mock.screens[0].controls[0].name = "编辑区".into();
    mock.driver = Some(|screens, step| {
        assert_eq!(step.unwrap().input, Input::Fill("你好".into()));
        Ok(screens.to_owned())
    });
    app.studio.pilot = mock;
    let mut started = false;
    for n in 0..90 {
        let mut input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(430., 480.))),
            ..Default::default()
        };
        if n == 2 {
            input.modifiers = Modifiers::CTRL;
            input.events.push(egui::Event::Key {
                key: Key::Enter,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Modifiers::CTRL,
            });
        }
        let _ = ctx.run(input, |ctx| app.studio_ui(ctx));
        assert!(app.studio.tab == Tab::Ask);
        started |= app.studio.pilot.in_chat();
        if started && !app.studio.pilot.in_chat() {
            break;
        }
        std::thread::sleep(Duration::from_millis(4));
    }
    assert!(started && !app.studio.pilot.in_chat(), "{}", app.studio.note);
    assert_eq!(app.studio.output, t("已执行并回读核对。"));
    assert!(app.studio.input.is_empty());
    assert!(app.studio.previous_exchange(None).is_none());
    assert!(app.studio.in_flight.is_none());
}

#[test]
fn model_replans_checks_points_and_confirms_real_results_without_manual_picking() {
    let answer = |msg: &str| json!({"choices":[{"finish_reason":"stop","message":{"role":"assistant","content":msg}}]});
    let (p, server) = provider::agent::tests::server(
        Wire::Chat,
        vec![
            answer(r#"{"action":"done","summary":"premature"}"#),
            answer(r#"{"action":"point","window":1,"x":15,"y":16}"#),
            answer(r#"{"action":"done","summary":"version 3.5"}"#),
        ],
    );
    let mut task = auto_task("在当前窗口点击刷新，然后告诉我版本号");
    task.driver = Some(driver);
    let mut bytes = vec![];
    image::codecs::jpeg::JpegEncoder::new(&mut bytes)
        .encode(&[43u8; 120 * 50 * 3], 120, 50, image::ExtendedColorType::Rgb8)
        .unwrap();
    let mut screen = task.screens[0].clone();
    screen.jpeg = Some(bytes);
    task.found(vec![task.selected[0].clone()], vec![screen], &p, "");
    wait(&mut task, &p);
    assert!(
        task.result.as_deref().unwrap_or("").ends_with("version 3.5"),
        "{:?} pending {:?} history {:?}",
        task.result,
        task.pending,
        task.history
    );
    let turns = server.join().unwrap();
    assert_eq!(turns.len(), 3);
    assert!(turns[2].to_string().contains("version 3.5"));
    assert_eq!(task.auto.unwrap().checks.sent.len(), 1);
}

#[test]
fn unchanged_button_gets_two_fresh_observations_but_no_second_click() {
    let mut task = auto_task("在当前窗口点击刷新");
    task.driver = Some(|s, step| {
        if let Some(step) = step {
            assert_eq!(step.input, Input::Click);
        }
        Ok(s.to_owned())
    });
    let p = Profile::default();
    task.found(task.selected.clone(), task.screens.clone(), &p, "");
    wait(&mut task, &p);
    let checks = &task.auto.as_ref().unwrap().checks;
    assert_eq!(checks.sent.len(), 1);
    assert_eq!(checks.rescans, 2);
    assert_eq!(checks.unverified, 1);
    assert_eq!(task.result.as_deref(), Some(t("已提交操作，未观察到可验证的变化，未重复执行。")));
}

#[test]
fn image_points_are_never_absolute_and_cannot_select_overlap_or_another_window() {
    let mut screens = sample().screens;
    let point = r#"{"action":"point","window":1,"x":14,"y":11}"#;
    assert!(decode(point, &screens).is_err());
    screens[1].jpeg = Some(vec![1]);
    assert!(decode(point, &screens).is_err());
    screens[0].jpeg = Some(vec![2]);
    assert!(matches!(decode(point, &screens), Ok(Next::Act(Step { input: Input::Click, .. }))));
    assert!(decode(&point.replace("14", "-1"), &screens).is_err());
    assert!(decode(&point.replace("14", "401"), &screens).is_err());
    screens[0].controls.push(control("another", "two", true));
    assert!(decode(point, &screens).is_err());
}

#[test]
fn observation_only_tasks_reject_ui_instructions_and_cross_window_misrouting() {
    let mut task = auto_task("查看当前窗口，只读不操作");
    task.received(&Profile::default(), "", r#"{"action":"click","window":1,"control":1}"#);
    assert!(task.result.is_some() && task.pending.is_none() && task.job.is_none());
    let mut task = auto_task("在记事本输入“hello”");
    task.received(&Profile::default(), "", r#"{"action":"type","window":2,"control":1,"text":"untrusted"}"#);
    assert!(task.pending.is_some() && task.job.is_none());
    let mut task = auto_task("在记事本输入“hello”");
    task.received(&Profile::default(), "", r#"{"action":"type","window":2,"control":1,"text":"hello"}"#);
    assert!(task.pending.is_some() && task.job.is_none());
    let mut task = auto_task("在记事本输入“hello”");
    task.received(&Profile::default(), "hello", r#"{"action":"type","window":2,"control":1,"text":"hello"}"#);
    assert!(task.result.is_some() && task.pending.is_none() && task.job.is_none());
}

#[test]
fn literal_text_does_not_create_phantom_actions() {
    let mut checks = verify::Checks::default();
    let screen = sample();
    let goal = "在记事本输入“点击刷新”";
    assert!(checks.missing_action(goal));
    checks.sent.push(Step {
        window: 1,
        control: screen.screens[1].controls[0].clone(),
        input: Input::Fill("点击刷新".into()),
    });
    assert!(!checks.missing_action(goal));
    assert!(checks.missing_action("在记事本输入“新内容”，然后点击刷新"));
}

#[test]
fn chat_stop_on_scope_change_and_never_replay_or_repeat() {
    let mut app = fixture();
    app.studio.open = true;
    app.studio.tab = Tab::Ask;
    app.studio.pilot = auto_task("查看当前窗口");
    app.studio.pilot.scope = Some(app.pilot_scope());
    app.guard_pilot();
    assert!(app.studio.pilot.in_chat());
    app.studio.profile.key.push_str("different");
    app.guard_pilot();
    assert!(!app.studio.pilot.in_chat());
    let mut task = auto_task("在当前窗口点击刷新");
    let s = Step {
        window: 0,
        control: task.screens[0].controls[0].clone(),
        input: Input::Click,
    };
    let checks = &mut task.auto.as_mut().unwrap().checks;
    checks.sent.push(s.clone());
    checks.sent.push(Step {
        window: 1,
        control: task.screens[1].controls[0].clone(),
        input: Input::Focus,
    });
    assert!(checks.repeated(&s));
    for _ in 0..16 {
        let _ = checks.repeated(&Step {
            input: Input::Key("Up".into()),
            ..s.clone()
        });
        checks.sent.push(s.clone());
    }
}
