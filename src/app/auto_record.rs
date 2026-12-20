//! Auto recording belongs to a successful serial open, not to the selected
//! tab or the current value of the preference. Each reopen gets a new file.
use super::*;
use crate::record::auto::Writer;
use std::io;
use std::thread::JoinHandle;

pub(super) struct RecordingJob {
    slot: usize,
    generation: u64,
    worker: JoinHandle<io::Result<()>>,
}

impl RecordingJob {
    fn finish(self) -> io::Result<()> {
        self.worker.join().unwrap_or_else(|_| Err(io::Error::other(t("录制线程异常退出"))))
    }
}

impl App {
    pub(super) fn start_serial_recording(&mut self, port: &str) {
        if !self.s.auto_record_serial || self.buf.recording_path().is_some() || self.connected.is_some() {
            return;
        }
        // Also cap jobs waiting for a stalled drive across repeated opens.
        const MAX_JOBS: usize = 32;
        if self.recording_jobs.len() >= MAX_JOBS {
            self.poll_recordings();
        }
        if self.recording_jobs.len() >= MAX_JOBS {
            self.recording_failed(io::Error::other(t("录制任务过多，请检查存储设备")));
            return;
        }
        match Writer::start(&self.s.auto_record_dir, port) {
            Ok((writer, worker)) => {
                self.flush_paused_rx();
                self.buf.start_auto_recording(writer, self.s.encoding);
                self.recording_jobs.push(RecordingJob {
                    slot: self.session_slot,
                    generation: self.conn_gen,
                    worker,
                });
            }
            Err(e) => self.recording_failed(e),
        }
    }

    pub(super) fn stop_serial_recording(&mut self) {
        if self.buf.auto_recording() {
            self.flush_paused_rx();
            if let Err(e) = self.buf.stop_recording(self.s.encoding) {
                self.recording_failed(e);
            }
        }
    }

    pub(super) fn flush_paused_rx(&mut self) {
        if !self.pause_buf.is_empty() {
            let d = std::mem::take(&mut self.pause_buf);
            self.buf.push_rx(&d, self.s.encoding);
        }
    }

    pub(super) fn poll_recordings(&mut self) {
        for i in (0..self.recording_jobs.len()).rev() {
            if !self.recording_jobs[i].worker.is_finished() {
                continue;
            }
            let job = self.recording_jobs.swap_remove(i);
            let (slot, generation) = (job.slot, job.generation);
            if let Err(e) = job.finish() {
                let message = tf("录制写入失败：{}", &[&e]);
                // A slow disk error may arrive after the user has reconnected.
                // Never stop the new recorder or inject errors into its log.
                if self.serial_tabs.contains(&slot) {
                    self.with_session(slot, |app| {
                        if generation == app.conn_gen {
                            app.stop_serial_recording();
                            if app.buf.recording_path().is_none() {
                                app.buf.sys(message.clone());
                            }
                        }
                    });
                }
                self.toast(message, ERR());
            }
        }
        if !self.recording_jobs.is_empty() {
            self.ctx.request_repaint_after(Duration::from_millis(500));
        }
    }

    pub(super) fn finish_recordings(&mut self) {
        // All active and background buffers must have dropped their senders.
        for job in self.recording_jobs.drain(..) {
            if let Err(e) = job.finish() {
                eprintln!("Recording write failed on exit: {e}");
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::record::tests::TempDir;
    use std::fs;

    fn app(dir: &TempDir) -> App {
        let cc = eframe::CreationContext::_new_kittest(egui::Context::default());
        let settings = Settings {
            telemetry: false,
            auto_update: false,
            auto_record_dir: dir.0.clone(),
            auto_record_serial: true,
            ..Default::default()
        };
        App::with_settings(&cc, settings, vec![], vec![])
    }

    fn open(app: &mut App, port: &str, bytes: &[u8]) {
        app.s.port = port.to_owned();
        app.ports_seen = false;
        app.conn_gen += 1;
        let (cmd, _commands) = mpsc::channel();
        app.conn = Some(Connection { cmd });
        app.evt_tx.send(Evt::Opened(app.conn_gen, port.to_owned())).unwrap();
        app.evt_tx.send(Evt::Data(app.conn_gen, bytes.to_vec())).unwrap();
        app.handle_events();
        app.handle_events();
    }

    #[test]
    fn opt_in_settings_round_trip_and_older_settings_remain_disabled() {
        let mut s: Settings = serde_json::from_str("{}").unwrap();
        assert!(!s.auto_record_serial && s.auto_record_dir.as_os_str().is_empty());
        s.auto_record_serial = true;
        s.auto_record_dir = PathBuf::from("设备日志");
        let saved: Settings = serde_json::from_value(serde_json::to_value(&s).unwrap()).unwrap();
        assert!(saved.auto_record_serial);
        assert_eq!(saved.auto_record_dir, s.auto_record_dir);
    }

    #[test]
    fn first_rx_manual_stop_and_reopen_keep_separate_files() {
        let dir = TempDir::new();
        let mut app = app(&dir);
        app.buf.push_rx(b"before", Encoding::Utf8);
        open(&mut app, "COM3", b"+CSQ: 27,99\r\nOK");
        assert!(app.buf.auto_recording());
        app.toggle_record();
        app.evt_tx.send(Evt::Opened(app.conn_gen, "COM3".into())).unwrap();
        app.handle_events();
        assert!(app.buf.recording_path().is_none());
        app.append_rx(b"after\n".to_vec());
        app.disconnect();
        app.quiet_open = true;
        open(&mut app, "COM3", b"boot2");
        app.evt_tx.send(Evt::Closed(app.conn_gen, Some("gone".into()))).unwrap();
        app.handle_events();
        assert!(app.buf.recording_path().is_none());
        app.finish_recordings();
        let files: Vec<_> = fs::read_dir(&dir.0).unwrap().map(|entry| fs::read_to_string(entry.unwrap().path()).unwrap()).collect();
        assert_eq!(files.len(), 2);
        let first = files.iter().find(|s| s.contains("+CSQ: 27,99")).unwrap();
        assert!(first.contains(" RX OK"));
        assert!(!first.contains("before") && !first.contains("after") && !first.contains("boot2"));
        assert_eq!(files.iter().filter(|s| s.contains(" RX boot2")).count(), 1);
    }

    #[test]
    fn other_transports_and_preexisting_manual_recording_are_untouched() {
        let dir = TempDir::new();
        let mut app = app(&dir);
        app.s.transport = Transport::TcpClient;
        open(&mut app, "TCP", b"net\n");
        assert!(app.buf.recording_path().is_none());
        app.disconnect();
        app.s.transport = Transport::Serial;
        let manual = dir.0.join("manual.log");
        app.buf.start_recording(manual.clone(), Encoding::Utf8).unwrap();
        open(&mut app, "COM1", b"manual\n");
        app.disconnect();
        assert_eq!(app.buf.recording_path(), Some(manual.as_path()));
        app.toggle_record();
        assert!(app.recording_jobs.is_empty());
        assert!(fs::read_to_string(manual).unwrap().contains(" RX manual"));
    }

    #[test]
    fn closing_app_flushes_paused_and_background_recordings() {
        let dir = TempDir::new();
        let mut app = app(&dir);
        open(&mut app, "COM1", b"first");
        app.evt_tx.send(Evt::Data(app.conn_gen, b"-A".to_vec())).unwrap();
        let side = app.new_serial_log_slot();
        app.use_session(side);
        app.paused = true;
        open(&mut app, "COM2", b"second");
        app.evt_tx.send(Evt::Data(app.conn_gen, b"-B".to_vec())).unwrap();
        eframe::App::on_exit(&mut app, None);
        let files: Vec<_> = fs::read_dir(&dir.0).unwrap().map(|entry| fs::read_to_string(entry.unwrap().path()).unwrap()).collect();
        assert_eq!(files.len(), 2);
        assert!(files.iter().any(|s| s.contains(" RX first-A") && !s.contains(" RX second")));
        assert!(files.iter().any(|s| s.contains(" RX second-B") && !s.contains(" RX first")));
    }

    #[test]
    fn queued_tail_survives_unplug_disconnect_stop_and_tab_close() {
        for action in ["unplug", "disconnect", "stop", "close"] {
            let dir = TempDir::new();
            let mut app = app(&dir);
            open(&mut app, "COM3", b"boot\n");
            let gen = app.conn_gen;
            app.evt_tx.send(Evt::Data(gen.wrapping_sub(1), b"stale\n".to_vec())).unwrap();
            // More items than the normal per-frame event limit.
            for _ in 0..140 {
                app.evt_tx.send(Evt::Data(gen, b"row\n".to_vec())).unwrap();
            }
            app.evt_tx.send(Evt::Data(gen, b"LAST".to_vec())).unwrap();
            match action {
                "unplug" => app.on_ports(vec![]),
                "disconnect" => app.disconnect(),
                "stop" => app.toggle_record(),
                _ => {
                    let slot = app.session_slot;
                    let other = app.new_serial_log_slot();
                    app.use_session(other);
                    app.close_serial_tab(slot);
                }
            }
            app.evt_tx.send(Evt::Data(gen, b"late\n".to_vec())).unwrap();
            app.handle_events();
            assert!(app.buf.recording_path().is_none());
            app.finish_recordings();
            let file = fs::read_dir(&dir.0).unwrap().next().unwrap().unwrap().path();
            let log = fs::read_to_string(file).unwrap();
            assert_eq!(log.matches(" RX row").count(), 140, "{action}");
            assert_eq!(log.matches(" RX LAST").count(), 1, "{action}");
            assert!(!log.contains("stale") && !log.contains("late"), "{action}");
        }
    }

    #[test]
    fn invalid_recording_directory_does_not_block_serial_rx() {
        let dir = TempDir::new();
        let mut app = app(&dir);
        app.s.auto_record_dir = dir.0.join("unusable");
        fs::write(&app.s.auto_record_dir, b"old").unwrap();
        open(&mut app, "COM1", b"first\n");
        let start = Instant::now();
        while !app.recording_jobs.is_empty() && start.elapsed() < Duration::from_secs(5) {
            app.buf.flush_recording().unwrap();
            app.poll_recordings();
            std::thread::sleep(Duration::from_millis(1));
        }
        app.buf.flush_recording().unwrap();
        assert!(app.connected.is_some() && app.buf.recording_path().is_none());
        assert!(app.toast.as_ref().is_some_and(|(s, _, _)| s.contains("unusable")));
        assert!(app.buf.lines.iter().any(|l| l.plain == "first"));
        assert_eq!(fs::read(&app.s.auto_record_dir).unwrap(), b"old");
    }
}
