use super::*;
use std::{
    io::{BufRead, BufReader, Read, Write},
    net::TcpListener,
};

#[test]
fn switching_connections_never_sends_or_mutates_active_work() {
    let mut app = super::super::tests::fixture();
    let st = &mut app.studio;
    st.loaded = true;
    st.tab = Tab::Ask;
    st.input = "private prompt".into();
    st.profile.key = "first-secret".into();
    app.open_connection();
    let mut s = app.studio.setup.take().unwrap();
    s.select(&app.studio, 1);
    assert!(s.draft.key.is_empty());
    assert!(s.job.is_none());
    s.draft.key = "second-secret".into();
    s.draft.model = "trial".into();
    assert_eq!(app.studio.profile.key, "first-secret");
    s.select(&app.studio, 0);
    assert_eq!(s.draft.key, "first-secret");
    s.select(&app.studio, 1);
    assert_eq!(s.draft.key, "second-secret");
    assert_eq!(s.draft.model, "trial");
    app.studio.setup = Some(s);
    app.exit_connection();
    assert!(app.studio.tab == Tab::Ask);
    assert_eq!(app.studio.profile.key, "first-secret");
    assert_eq!(app.studio.input, "private prompt");
    assert!(app.studio.setup.is_none());
    assert!(app.studio.in_flight.is_none());
}

#[test]
fn pending_checks_cannot_cross_origins_or_project_policy() {
    let st = Studio::default();
    let mut s = Setup::new(&st, Tab::Agent);
    s.draft.key = "synthetic-secret".into();
    s.start(&egui::Context::default(), Test::List, true);
    assert!(s.job.is_none());
    assert!(!s.feedback.as_ref().unwrap().0);
    let (tx, rx) = mpsc::channel();
    s.job = Some(Job {
        test: Test::List,
        target: None,
        started: Instant::now(),
        rx,
    });
    tx.send(Ok(vec!["sensitive-id".into()])).unwrap();
    let before = s.generation;
    s.draft.base = "https://changed.example/v1".into();
    s.change_address();
    s.poll(&egui::Context::default());
    assert!(s.draft.key.is_empty() && s.models.is_empty() && !s.remember);
    assert_ne!(s.generation, before);
    let mut p = Profile::preset(0);
    let mut probes = Probes::default();
    probes.record(&p, Probe::Tool, Err("unavailable".into()));
    assert!(probes.unsupported(&p, Probe::Tool));
    p.key = "different".into();
    assert!(!probes.unsupported(&p, Probe::Tool));
}

#[test]
fn model_list_and_pings_are_isolated_from_question_and_headers() {
    let server = TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}/v1", server.local_addr().unwrap());
    let worker = std::thread::spawn(move || {
        for index in 0..3 {
            let (mut sock, _) = server.accept().unwrap();
            let mut buf = BufReader::new(sock.try_clone().unwrap());
            let mut header = String::new();
            let mut len = 0;
            loop {
                let mut line = String::new();
                if buf.read_line(&mut line).unwrap() == 0 || line == "\r\n" {
                    break;
                }
                if let Some((name, value)) = line.split_once(':') {
                    if name.eq_ignore_ascii_case("content-length") {
                        len = value.trim().parse::<usize>().unwrap();
                    }
                }
                header += &line;
            }
            assert!(header.contains("Bearer fixture-private-token"));
            let mut body = vec![0; len];
            buf.read_exact(&mut body).unwrap();
            let text = String::from_utf8(body).unwrap();
            assert!(!text.contains("customer-project") && !text.contains("fixture-private-token"));
            let r = match index {
                0 => {
                    assert!(header.starts_with("GET /v1/models ") && text.is_empty());
                    r#"{"data":[{"id":"z"},{"id":"a"},{"id":"z"},{"id":"fixture-private-token"},{"id":"\n"}]}"#
                }
                1 => {
                    assert!(header.starts_with("POST /v1/chat/completions ") && text.contains("Reply OK."));
                    r#"{"choices":[{"message":{"content":"OK"}}]}"#
                }
                _ => {
                    assert!(text.contains("qccom_ping"));
                    r#"{"choices":[{"finish_reason":"tool_calls","message":{"role":"assistant","tool_calls":[{"id":"test-ping","type":"function","function":{"name":"qccom_ping","arguments":"{}"}}]}}]}"#
                }
            };
            write!(sock, "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{r}", r.len()).unwrap();
        }
    });
    let mut st = Studio::default();
    st.input = "customer-project".into();
    let mut setup = Setup::new(&st, Tab::Ask);
    setup.replace(Profile::custom(Wire::Chat, base, "chat".into(), "fixture-private-token".into()), false);
    let ctx = egui::Context::default();
    for test in [Test::List, Test::Check(Probe::Text), Test::Check(Probe::Tool)] {
        setup.start(&ctx, test, true);
        let start = Instant::now();
        while setup.job.is_some() {
            assert!(start.elapsed() < Duration::from_secs(8));
            setup.poll(&ctx);
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(setup.feedback.as_ref().unwrap().0);
    }
    assert_eq!(setup.models, ["a", "z"]);
    assert_eq!(st.input, "customer-project");
    assert_eq!(setup.draft.model, "chat");
    worker.join().unwrap();
}

#[test]
fn every_cloud_local_and_custom_profile_accepts_manual_model_ids_offline() {
    let st = Studio::default();
    let mut page = Setup::new(&st, Tab::Agent);
    for (i, &(name, addr, _, _)) in PROVIDERS.iter().enumerate() {
        page.select(&st, i);
        assert_eq!(page.draft.name, name);
        if addr.is_empty() {
            page.draft.base = "https://gateway.example/v1".into();
            page.change_address();
        }
        page.draft.key = "fixture-api-secret".into();
        page.draft.model = format!("vendor/special:{i}-ep");
        page.draft.validate(false).unwrap();
        assert_eq!(page.draft.body("hello")["model"], page.draft.model);
        assert!(page.job.is_none() && page.models.is_empty());
    }
    for i in 0..PROVIDERS.len() {
        page.select(&st, i);
        assert_eq!(page.draft.model, format!("vendor/special:{i}-ep"));
    }
}

#[test]
fn retiring_credentials_scrubs_pending_and_parked_questions() {
    let mut st = Studio::default();
    st.profile.key = "long-fixture-key".into();
    st.input = "payload long-fixture-key".into();
    st.last_draft = Some((st.input.clone(), true, Default::default()));
    st.retire_active_key();
    assert_eq!(st.input, "payload [已隐藏]");
    let (text, restricted, _) = st.last_draft.unwrap();
    assert!(restricted && !text.contains("fixture-key"));
}

#[test]
fn transient_probe_failures_preserve_the_previous_capability_and_stream_choice() {
    let ctx = egui::Context::default();
    let mut setup = Setup::new(&Studio::default(), Tab::Ask);
    let finish = |setup: &mut Setup, kind: Probe, result| {
        let (tx, rx) = mpsc::channel();
        setup.job = Some(Job {
            test: Test::Check(kind),
            target: Some((Role::Main, Probes::identity(&setup.draft))),
            started: Instant::now(),
            rx,
        });
        tx.send(result).unwrap();
        setup.poll(&ctx);
        assert!(setup.job.is_none());
    };
    for kind in [Probe::Stream, Probe::Tool] {
        setup.draft.stream = true;
        finish(&mut setup, kind, Ok(vec![]));
        finish(&mut setup, kind, Err("HTTP 429".into()));
        assert!(!setup.feedback.as_ref().unwrap().0 && !setup.probes.unsupported(&setup.draft, kind));
        assert!(setup.draft.stream);
        finish(
            &mut setup,
            kind,
            Err(provider::RequestError {
                incompatible: true,
                message: "plain text".into(),
            }),
        );
        assert!(setup.probes.unsupported(&setup.draft, kind));
        assert_eq!(setup.draft.stream, kind == Probe::Tool);
        finish(&mut setup, kind, Err("HTTP 504".into()));
        assert!(setup.probes.unsupported(&setup.draft, kind));
        finish(&mut setup, kind, Ok(vec![]));
        assert!(!setup.probes.unsupported(&setup.draft, kind));
    }
}

#[test]
fn three_deployment_probes_route_fixed_requests_without_leaking_other_roles_or_drafts() {
    use serde_json::json;
    let ok = json!({"choices":[{"finish_reason":"stop","message":{"role":"assistant","content":"OK"}}]});
    let (mut profile, server) = provider::agent::tests::server(Wire::Chat, vec![ok.clone(), ok.clone(), ok]);
    profile.model = "main-deploy".into();
    profile.quick_model = "  fast-deploy  ".into();
    profile.review_model = "review-deploy".into();
    profile.stream = true;
    let mut st = Studio::default();
    st.input = "private-task-fixture".into();
    let ctx = egui::Context::default();
    let mut setup = Setup::new(&st, Tab::Ask);
    setup.replace(profile.clone(), false);
    for (role, probe) in [(Role::Main, Probe::Text), (Role::Quick, Probe::Stream), (Role::Review, Probe::Tool)] {
        setup.start_for(&ctx, Test::Check(probe), true, role);
        let now = Instant::now();
        while setup.job.is_some() {
            assert!(now.elapsed() < Duration::from_secs(8));
            setup.poll(&ctx);
            std::thread::sleep(Duration::from_millis(4));
        }
        assert!(setup.feedback.as_ref().unwrap().1.contains(role.label()));
    }
    let requests = server.join().unwrap();
    assert_eq!(requests.len(), 3);
    for (index, model) in ["main-deploy", "fast-deploy", "review-deploy"].into_iter().enumerate() {
        assert_eq!(requests[index]["model"], model);
        assert!(!requests[index].to_string().contains("private-task-fixture"));
    }
    assert_eq!(requests[1]["stream"], true);
    assert!(requests[2].to_string().contains("qccom_ping"));
    let fast = setup.check_profile(Role::Quick);
    let review = setup.check_profile(Role::Review);
    assert!(setup.probes.status(&profile, Probe::Text).unwrap().is_ok());
    assert!(setup.probes.unsupported(&fast, Probe::Stream));
    assert!(setup.probes.unsupported(&review, Probe::Tool));
    assert!(!setup.probes.unsupported(&profile, Probe::Stream));
    assert!(!setup.probes.unsupported(&profile, Probe::Tool));
    assert!(setup.draft.stream);
    st.profile = profile;
    st.probes = setup.probes;
    st.input = "What is UART?".into();
    st.preview_question(None, false).unwrap();
    let preview = st.safety.preview.as_ref().unwrap();
    assert_eq!(preview.model, "fast-deploy");
    assert!(!preview.stream && st.preview_current(preview, &None, false));
    assert_eq!(serde_json::from_str::<serde_json::Value>(&preview.body).unwrap()["stream"], false);
    assert!(st.profile.stream);
}

#[test]
fn stale_role_results_are_discarded_and_empty_roles_share_the_main_checks() {
    let mut setup = Setup::new(&Studio::default(), Tab::Ask);
    setup.draft.quick_model = "quick".into();
    let target = setup.check_profile(Role::Quick);
    let (tx, rx) = mpsc::channel();
    setup.job = Some(Job {
        test: Test::Check(Probe::Tool),
        target: Some((Role::Quick, Probes::identity(&target))),
        started: Instant::now(),
        rx,
    });
    tx.send(Ok(vec![])).unwrap();
    setup.draft.quick_model.clear();
    setup.poll(&egui::Context::default());
    assert!(setup.job.is_none() && setup.feedback.is_none());
    assert!(setup.probes.status(&setup.draft, Probe::Tool).is_none());
    setup.probes.record(&setup.draft, Probe::Text, Ok(()));
    assert!(setup.probes.status(&setup.check_profile(Role::Quick), Probe::Text).unwrap().is_ok());
    assert!(setup.probes.status(&target, Probe::Text).is_none());
}

#[test]
fn saving_a_promoted_quick_model_respects_its_probe_even_with_settings_collapsed() {
    let mut setup = Setup::new(&Studio::default(), Tab::Ask);
    setup.draft.model = "main".into();
    setup.draft.quick_model = "other".into();
    setup.draft.stream = true;
    let other = setup.check_profile(Role::Quick);
    setup.probes.record(&other, Probe::Stream, Err("unsupported".into()));
    assert!(setup.effective_draft().stream);
    setup.draft.model = "other".into();
    assert!(!setup.effective_draft().stream);
    setup.probes.record(&other, Probe::Stream, Ok(()));
    assert!(setup.effective_draft().stream);
}
