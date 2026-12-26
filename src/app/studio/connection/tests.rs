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
                    r#"{"choices":[{"message":{"tool_calls":[{"function":{"name":"qccom_ping"}}]}}]}"#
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
