#[test]
fn restricted_project_draft_stays_off_remote_models() {
    let mut app = fixture();
    let ctx = app.ctx.clone();
    let project = PathBuf::from("customer-A");
    app.gitv.s.root = project.display().to_string();
    app.s.local_ai_projects.push(project);
    app.studio_review("confidential".into());
    assert!(app.studio.private_draft);
    app.gitv.s.root = "another-project".into();
    assert!(!app.local_project());
    app.studio.send(&ctx, app.studio_root(), false, false);
    assert!(app.studio.in_flight.is_none());
    assert!(app.studio.note.contains("仅限本机模型"));
    app.studio.send(&ctx, None, true, true);
    assert!(app.studio.in_flight.is_none());
    assert!(app.studio.events.is_empty());
}

use super::*;

pub(super) fn fixture() -> App {
    let ctx = egui::Context::default();
    let cc = eframe::CreationContext::_new_kittest(ctx);
    App::with_settings(
        &cc,
        Settings {
            telemetry: false,
            auto_update: false,
            tour_seen: true,
            ..Default::default()
        },
        vec![],
        vec![],
    )
}

#[test]
fn scene_is_local_and_bound_to_project_and_broker() {
    let mut app = fixture();
    app.s.net.mqtt.pass = "mqtt-private".into();
    app.s.net.mqtt.subs = vec!["lab/+/temperature".into()];
    app.studio.profile.key = "model-private".into();
    app.studio.input = "draft-private".into();
    app.on_rx(b"sensor-private\r\n".to_vec());
    let scene = app.capture_scene("board A".into());
    let data = serde_json::to_string(&scene).unwrap();
    assert!(!data.contains("private"));
    let mut scene: Scene = serde_json::from_str(&data).unwrap();
    app.s.net.mqtt.subs.clear();
    let host = app.s.net.mqtt.host.clone();
    app.s.net.mqtt.host = "different.invalid".into();
    app.restore_scene(&scene).unwrap();
    assert!(app.s.net.mqtt.subs.is_empty());
    app.s.net.mqtt.host = host;
    app.restore_scene(&scene).unwrap();
    assert_eq!(app.s.net.mqtt.subs, scene.subs);
    assert_eq!(app.s.net.mqtt.pass, "mqtt-private");
    assert_eq!(app.studio.input, "draft-private");
    assert!(app.conn.is_none() && app.reconnect.is_none());
    scene.project = Some("another/project".into());
    assert!(app.restore_scene(&scene).is_err());
}

#[test]
fn previews_cannot_outlive_window_selection_or_project() {
    let mut app = fixture();
    app.studio.target = Some(Target {
        handle: 123,
        pid: 1,
        title: "fixture".into(),
    });
    app.prepare_action(Action::Focus, false).unwrap();
    let p = app.studio.pending.take().unwrap();
    app.studio.target = None;
    assert!(app.apply_action(p).unwrap_err().contains("目标窗口"));
    let dir = tempfile::tempdir().unwrap();
    app.gitv.s.root = dir.path().display().to_string();
    assert!(app.prepare_action(Action::Status, true).is_err());
    app.studio.context = app.studio_root();
    app.prepare_action(Action::Status, true).unwrap();
    assert!(app.studio.job.is_none());
    let p = app.studio.pending.take().unwrap();
    app.gitv.s.root.clear();
    assert!(app.apply_action(p).is_err());
    assert!(app.studio.job.is_none());
}

#[test]
fn all_studio_tabs_at_narrow_and_wide_sizes() {
    let mut app = fixture();
    let ctx = app.ctx.clone();
    app.studio.loaded = true;
    app.studio.open = true;
    for (w, h) in [(480., 370.), (480., 520.), (840., 740.), (1440., 960.)] {
        for tab in [Tab::Agent, Tab::Ask, Tab::Review, Tab::Trace, Tab::Retest, Tab::Scene, Tab::Desktop, Tab::Pilot, Tab::Models] {
            app.studio.tab = tab;
            for _ in 0..2 {
                let out = ctx.run(
                    egui::RawInput {
                        screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(w, h))),
                        ..Default::default()
                    },
                    |ctx| app.studio_ui(ctx),
                );
                assert!(!out.shapes.is_empty());
            }
        }
    }
}

#[test]
#[ignore = "Accelerated RX stress test, equivalent volume of 30 min 115200 8N1"]
fn serial_rx_30min_equivalent_with_studio() {
    let mut app = fixture();
    app.studio.open = true;
    let count = 115_200 / 10 * 1800;
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("raw.bin");
    app.connected_at = Some(Instant::now());
    app.studio.capture.start((app.session_slot, app.conn_gen, app.connected_at), path.clone()).unwrap();
    let mut data = Vec::with_capacity(count + 180);
    let mut seq = 0u32;
    while data.len() < count {
        let mark = data.len();
        data.extend_from_slice(format!("#{seq:08} 信号 \r\n").as_bytes());
        data.extend_from_slice(b"AT+CSQ\r\r\n+CSQ: 27,99\r\n\r\nOK\r\n+CREG: 1,5\r\n+CGATT: 1\r\n\xff\x00\x02\xfe");
        let sum = data[mark..].iter().fold(0u8, |a, b| a.wrapping_add(*b));
        data.extend_from_slice(format!(" {sum:02X}\r\n").as_bytes());
        seq += 1;
    }
    data.truncate(count);
    let start = app.rx_bytes;
    let mut row = app.buf.total();
    let mut n = 0;
    for chunk in data.chunks(2039) {
        app.on_rx(chunk.to_vec());
        while row < app.buf.completed_end() {
            let bytes = &app.buf.get(row).unwrap().raw;
            assert_eq!(&data[n..n + bytes.len()], bytes);
            n += bytes.len();
            row += 1;
        }
        app.buf.committed.clear();
    }
    if let Some(last) = app.buf.get(row) {
        assert_eq!(&data[n..], last.raw.as_slice());
        n += last.raw.len();
    }
    assert_eq!(n, count);
    assert_eq!(app.rx_bytes - start, count as u64);
    app.studio.capture.shutdown();
    let raw = std::fs::read(path).unwrap();
    assert_eq!(raw.len(), data.len());
    assert!(raw == data, "raw capture differs from injected stream");
}

#[test]
fn derived_logs_never_lose_the_project_restriction() {
    let mut app = fixture();
    app.gitv.s.root = "customer".into();
    app.s.ai_logs_local.push("customer".into());
    app.studio_log_review("build log".into(), false);
    assert!(app.studio.safety.log && app.studio.private_draft);
    app.gitv.s.root = "other".into();
    app.studio.private_draft = false;
    app.studio_log_review("trace".into(), true);
    assert!(app.studio.private_draft);
}
#[test]
fn project_restrictions_follow_attached_data() {
    let mut a = fixture();
    let root = PathBuf::from("project");
    a.gitv.s.root = "project".into();
    a.s.ai_logs_local.push(root.clone());
    assert!(!a.draft_must_stay_local(true, false));
    assert!(a.draft_must_stay_local(false, true));
    a.studio.safety.log = true;
    a.studio.input = "log".into();
    a.enforce_draft_policy();
    a.gitv.s.root = "other".into();
    assert!(a.studio.private_draft);
    a.gitv.s.root = "project".into();
    a.s.ai_logs_local.clear();
    a.s.ai_code_local.push(root.clone());
    assert!(a.draft_must_stay_local(true, false));
    assert!(!a.draft_must_stay_local(false, true));
    a.s.ai_attachments_local.push(root);
    assert!(a.draft_must_stay_local(false, true));
    assert!(!a.draft_must_stay_local(false, false));
}

#[test]
fn changing_destination_invalidates_approved_preview() {
    let mut a = fixture();
    let st = &mut a.studio;
    st.profile = Profile::preset(0);
    st.profile.key = "fake-local-test-token".into();
    st.input = "test device-id=123456; AT+CSQ".into();
    st.preview_question(None, false).unwrap();
    let p = st.safety.preview.as_ref().unwrap();
    assert!(!p.body.contains("123456") && p.body.contains("AT+CSQ"));
    st.safety.approval = true;
    st.profile.model.push_str("-changed");
    st.send(&a.ctx, None, false, false);
    assert!(st.in_flight.is_none() && st.safety.preview.is_none());
}
