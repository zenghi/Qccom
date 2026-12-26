//! Local assertion runner. Model output and log contents are never commands.
//! Each write has a fresh, short-lived permit checked by the serial worker.
use super::*;

pub(super) mod bridge;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::sync::{Arc, Weak};

const MAX_RX: usize = 64 * 1024;
const QUERIES: &[&str] = &[
    "AT",
    "ATI",
    "AT+CSQ",
    "AT+CGATT?",
    "AT+CGACT?",
    "AT+CFUN?",
    "AT+CREG?",
    "AT+CGREG?",
    "AT+CEREG?",
    "AT+CPIN?",
    "AT+COPS?",
    "AT+CGMR",
];
const CSQ: &[u8] = b"AT+CSQ\r\r\n+CSQ: 27,99\r\n\r\nOK\r\n";

#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Plan {
    query: String,
    crlf: bool,
    expect: String,
    exact_hex: bool,
    count: u32,
    interval_ms: u32,
    timeout_ms: u32,
    topic: String,
    payload: String,
}
impl Default for Plan {
    fn default() -> Self {
        Self {
            query: "AT+CSQ".into(),
            crlf: true,
            expect: "+CSQ: *".into(),
            exact_hex: false,
            count: 1,
            interval_ms: 1000,
            timeout_ms: 3000,
            topic: String::new(),
            payload: String::new(),
        }
    }
}
fn hex(bytes: &[u8]) -> String {
    const DIGITS: &[u8; 16] = b"0123456789ABCDEF";
    let mut out = String::with_capacity(bytes.len() * 3);
    for &b in bytes {
        if !out.is_empty() {
            out.push(' ')
        }
        out.push(DIGITS[(b >> 4) as usize] as char);
        out.push(DIGITS[(b & 15) as usize] as char);
    }
    out
}

fn expected_line(query: &str) -> String {
    if matches!(query, "AT" | "ATI" | "AT+CGMR") {
        "OK".into()
    } else {
        format!("{}: *", query.trim_start_matches("AT").trim_end_matches('?'))
    }
}

fn strict_hex(text: &str) -> Result<Vec<u8>, String> {
    let cleaned: String = text.chars().filter(|c| !c.is_ascii_whitespace()).collect();
    if cleaned.is_empty() || cleaned.len() % 2 != 0 || !cleaned.bytes().all(|v| v.is_ascii_hexdigit()) {
        return Err(t("请填写完整的 HEX 字节").into());
    }
    parse_hex(&cleaned)
}

impl Plan {
    fn tx(&self) -> Vec<u8> {
        format!("{}{}", self.query, if self.crlf { "\r\n" } else { "\r" }).into_bytes()
    }
    fn validate(&self) -> Result<(), String> {
        if !QUERIES.contains(&self.query.as_str())
            || !(1..=10).contains(&self.count)
            || !(250..=10_000).contains(&self.interval_ms)
            || !(500..=30_000).contains(&self.timeout_ms)
            || self.expect.len() > 4096
            || self.topic.len() > 256
            || self.payload.len() > 2048
            || self.topic.is_empty() != self.payload.is_empty()
            || (!self.topic.is_empty() && (!net::mqtt::valid_topic(&self.topic, false) || self.topic.chars().any(char::is_control)))
        {
            return Err(t("检查查询、次数、时限和 MQTT 主题与期望值").into());
        }
        if self.exact_hex {
            strict_hex(&self.expect)?;
        } else if self.expect.trim().is_empty() || self.expect.lines().any(|s| s.trim().is_empty() || s.trim() == "*" || s.contains('\r')) {
            return Err(t("每行输入一条有效断言").into());
        }
        Ok(())
    }
    fn check(&self, bytes: &[u8]) -> Result<Vec<usize>, String> {
        if bytes.is_empty() || bytes.len() > MAX_RX {
            return Err(t("无样本或超过 64 KiB").into());
        }
        if self.exact_hex {
            let want = strict_hex(&self.expect)?;
            if want != bytes {
                let at = want.iter().zip(bytes).position(|(x, y)| x != y).unwrap_or(want.len().min(bytes.len()));
                return Err(tf("首处差异偏移 {}，期望 {} B，实际 {} B", &[&at, &want.len(), &bytes.len()]));
            }
            return Ok(vec![0]);
        }
        let mut offset = 0;
        let mut hits = Vec::new();
        let mut need = self.expect.lines().peekable();
        for raw in bytes.split_inclusive(|v| *v == b'\n') {
            let line = trim_eol(raw);
            if let Some(&s) = need.peek() {
                let ok = if let Some(prefix) = s.strip_suffix('*') {
                    line.starts_with(prefix.as_bytes()) && line.len() > prefix.len()
                } else {
                    line == s.as_bytes()
                };
                if ok {
                    hits.push(offset);
                    need.next();
                }
            }
            offset += raw.len();
        }
        if need.peek().is_some() {
            return Err(tf("未匹配第 {} 条断言", &[&(hits.len() + 1)]));
        }
        Ok(hits)
    }
}

fn trim_eol(line: &[u8]) -> &[u8] {
    let line = line.strip_suffix(b"\n").unwrap_or(line);
    line.strip_suffix(b"\r").unwrap_or(line)
}
fn terminal(bytes: &[u8]) -> Result<bool, String> {
    let mut ok = false;
    for raw in bytes.split_inclusive(|v| *v == b'\n') {
        let l = trim_eol(raw);
        if matches!(l, b"ERROR" | b"BUSY" | b"NO CARRIER" | b"NO ANSWER") || l.starts_with(b"+CME ERROR") || l.starts_with(b"+CMS ERROR") {
            return Err(t("设备返回错误，已停止").into());
        }
        if l == b"OK" && raw.ends_with(b"\n") {
            ok = true;
        }
    }
    Ok(ok)
}

#[derive(Clone, PartialEq)]
struct Device {
    slot: usize,
    generation: u64,
    opened: Instant,
    port: String,
    desc: String,
    cfg: PortConfig,
    project: Option<PathBuf>,
    selected_commit: Option<String>,
    broker: Option<(String, u16, bool, u64, Instant)>,
    pins: (bool, bool),
    case_id: String,
    artifact: String,
}
impl Device {
    fn label(&self) -> String {
        format!("{} · {} {} · {} · #{}", self.port, self.cfg.baud, self.cfg.short(), self.desc, self.generation)
    }
}
struct Approval {
    device: Device,
    expires: Instant,
    plan: Plan,
    board: String,
    firmware: String,
}
#[derive(Default)]
struct Record {
    raw: Vec<u8>,
    mqtt: Option<Vec<u8>>,
    at: String,
    ack: bool,
    ack_us: Option<i64>,
    first_rx_us: Option<i64>,
    last_rx_us: Option<i64>,
    mqtt_us: Option<i64>,
    rejected_bytes: usize,
    fault: Option<(u32, i64)>,
    elapsed_ms: u64,
    hits: Vec<usize>,
    result: ResultText,
}
#[derive(Default)]
enum ResultText {
    #[default]
    Waiting,
    Passed,
    Failed(String),
}
impl ResultText {
    fn label(&self) -> &str {
        match self {
            Self::Waiting => t("等待结果"),
            Self::Passed => t("通过"),
            Self::Failed(s) => s,
        }
    }
}
struct Report {
    bridge_id: Option<u128>,
    case: Plan,
    source: String,
    board: String,
    firmware: String,
    device: Option<Device>,
    records: Vec<Record>,
    state: ResultText,
    offline_sha256: Option<String>,
    stopped_at: Option<String>,
}
impl Report {
    fn export(&self, raw: bool) -> Value {
        let device = self.device.as_ref().map(|d| {
            json!({
                "port":d.port,"descriptor":d.desc,"session":d.generation,"serial":d.cfg,
                "board_user_entered":self.board,"firmware_user_entered":self.firmware,
                "case_id_user_entered":d.case_id,"artifact_sha256_user_entered":d.artifact,
                "dtr":d.pins.0,"rts":d.pins.1,
                "project":d.project.as_ref().map(|path|path.to_string_lossy()),"selected_commit_not_build_proof":d.selected_commit,
                "broker":d.broker.as_ref().map(|b|(&b.0,b.1,b.2,b.3))
            })
        });
        let records: Vec<_> = self
            .records
            .iter()
            .map(|r| {
                let mut value = json!({"at":r.at,"write_acknowledged":r.ack,"elapsed_ms":r.elapsed_ms,
                "write_ack_utc_us":r.ack_us,"first_rx_utc_us":r.first_rx_us,"last_rx_utc_us":r.last_rx_us,
                "mqtt_utc_us":r.mqtt_us,"mqtt_sha256":r.mqtt.as_ref().map(|b|format!("{:x}",Sha256::digest(b))),
                "driver_fault":r.fault.map(|(flags,at)|json!({"flags":flags,"utc_us":at})),
                "rejected_bytes":r.rejected_bytes,
                "rx_len":r.raw.len(),"sha256":format!("{:x}",Sha256::digest(&r.raw)),
                "assertion_offsets":r.hits,"mqtt_observed":r.mqtt.is_some(),
                "passed":matches!(r.result,ResultText::Passed),"outcome":r.result.label()});
                if raw {
                    value["rx_hex"] = json!(hex(&r.raw));
                    value["mqtt_hex"] = json!(r.mqtt.as_ref().map(|b| hex(b)));
                }
                value
            })
            .collect();
        let mut summary = json!({"schema":"qccom.retest.1","mode":if self.device.is_some(){"serial"}else{"offline"},
             "outcome":self.state.label(),"passed":matches!(self.state,ResultText::Passed),
             "requested_by_agent":self.bridge_id.is_some(), "device_verified":false,"query_passed":self.device.is_some()&&matches!(self.state,ResultText::Passed),
             "device_identity":"operator_supplied","driver_flags_supported":cfg!(windows),
             "offline_rx_sha256":self.offline_sha256,"stopped_at":self.stopped_at,
             "template_sha256":format!("{:x}",Sha256::digest(serde_json::to_vec(&self.case).unwrap())) ,
             "query":self.case.query,"tx_hex":hex(&self.case.tx()),"planned_device_rounds":self.case.count,
             "timeout_ms":self.case.timeout_ms,"interval_ms":self.case.interval_ms,
             "includes_originals":raw,"records":records});
        if raw {
            summary["source"] = json!(self.source);
            summary["device"] = json!(device);
            summary["assertions"] = json!(self.case);
        }
        summary
    }
}

enum Phase {
    Gap(Instant),
    Writing(Arc<()>),
    Reading,
}
struct Active {
    report: Report,
    phase: Phase,
    started: Instant,
    deadline: Instant,
    dirty: bool,
    failure: Option<String>,
}

#[derive(Default)]
pub(super) struct Retest {
    link: Option<bridge::Bridge>,
    io: Option<Receiver<Result<FileResult, String>>>,
    plan: Plan,
    board: String,
    firmware: String,
    case_id: String,
    artifact: String,
    sample: String,
    sample_hex: bool,
    mqtt_sample: String,
    source: String,
    offline: Option<Report>,
    approval: Option<Approval>,
    active: Option<Active>,
    finished: VecDeque<Report>,
    show_raw: bool,
    preview: Option<String>,
    notice: String,
}
impl Retest {
    fn changed(&mut self) {
        self.offline = None;
        self.preview = None;
        self.approval = None;
        self.notice.clear();
    }
    fn set_sample(&mut self, b: &[u8], source: String) {
        self.changed();
        self.sample = hex(b);
        self.sample_hex = true;
        self.source = source;
    }
    fn replay(&mut self) -> Result<(), String> {
        self.changed();
        self.plan.validate()?;
        let bytes = if self.sample_hex { strict_hex(&self.sample)? } else { self.sample.as_bytes().to_vec() };
        if bytes.is_empty() || bytes.len() > MAX_RX {
            return Err(t("无样本或超过 64 KiB").into());
        }
        let mut r = Record {
            raw: bytes,
            at: now(),
            mqtt: (!self.plan.topic.is_empty()).then(|| self.mqtt_sample.as_bytes().to_vec()),
            ..Default::default()
        };
        let verdict = evaluate(&self.plan, &mut r, false);
        r.result = outcome(verdict.clone());
        self.offline = Some(Report {
            bridge_id: None,
            case: self.plan.clone(),
            source: self.source.clone(),
            device: None,
            records: vec![r],
            board: String::new(),
            firmware: String::new(),
            state: outcome(verdict),
            offline_sha256: None,
            stopped_at: Some(now()),
        });
        Ok(())
    }
    fn verified(&self) -> bool {
        self.offline.as_ref().is_some_and(|r| r.case == self.plan && matches!(r.state, ResultText::Passed))
    }
    fn stop(&mut self, reason: &str) {
        self.approval = None;
        if let Some(mut a) = self.active.take() {
            let msg = if matches!(a.phase, Phase::Writing(_)) {
                format!("{} · {}", reason, t("写入结果未知，不会重发"))
            } else {
                reason.into()
            };
            if let Some(r) = a.report.records.last_mut().filter(|r| matches!(r.result, ResultText::Waiting)) {
                r.result = ResultText::Failed(msg.clone());
                r.elapsed_ms = a.started.elapsed().as_millis() as u64;
            }
            a.report.state = ResultText::Failed(msg.clone());
            a.report.stopped_at = Some(now());
            self.save_report(a.report);
            self.notice = msg;
        } else {
            self.notice = reason.to_owned()
        }
    }
    fn save_report(&mut self, r: Report) {
        self.preview = None;
        self.show_raw = false;
        self.finished.push_front(r);
        self.finished.truncate(5);
    }
}
fn now() -> String {
    chrono::Local::now().to_rfc3339()
}
fn outcome(v: Result<(), String>) -> ResultText {
    match v {
        Ok(()) => ResultText::Passed,
        Err(e) => ResultText::Failed(e),
    }
}
fn evaluate(case: &Plan, r: &mut Record, live: bool) -> Result<(), String> {
    if live && !r.ack {
        return Err(t("写入结果未知，不会重发").into());
    }
    if !terminal(&r.raw)? && live {
        return Err(t("未收到完整 OK 行").into());
    }
    // A later unsolicited line cannot complete an already terminated reply.
    let frame = if live && !case.exact_hex {
        let mut end = 0;
        for line in r.raw.split_inclusive(|b| *b == b'\n') {
            end += line.len();
            if trim_eol(line) == b"OK" {
                break;
            }
        }
        &r.raw[..end]
    } else {
        r.raw.as_slice()
    };
    r.hits = case.check(frame)?;
    if !case.topic.is_empty() && r.mqtt.as_deref() != Some(case.payload.as_bytes()) {
        return Err(t("MQTT 消息不匹配").into());
    }
    Ok(())
}

impl App {
    fn retest_device(&mut self) -> Result<Device, String> {
        if self.s.transport != Transport::Serial
            || self.session_slot != self.selected_serial
            || !self.serial_tabs.contains(&self.session_slot)
            || self.connected.as_deref() != Some(self.s.port.as_str())
            || self.s.port.is_empty()
            || self.conn.is_none()
            || !self.serial_port_present(&self.s.port)
            || self.s.port.starts_with(crate::circuit::simport::PREFIX)
        {
            return Err(t("请切换到已连接的实体串口").into());
        }
        if self.replay.is_some()
            || self.reconnect.is_some()
            || self.repeat
            || self.seq.is_some()
            || self.receiving()
            || self.xf.run.is_some()
            || self.bridge.is_some()
            || self.mb.open
            || self.s.terminal
            || self.dock.script.is_some()
            || !self.dock.pending.is_empty()
            || self.s.triggers.iter().any(|r| r.on && !r.pat.is_empty() && (!r.reply.is_empty() || !r.script.is_empty()))
        {
            return Err(t("请先关闭终端、定时、脚本、自动应答及其他串口任务").into());
        }
        let opened = self.connected_at.ok_or_else(|| t("未连接").to_owned())?;
        let broker = if self.studio.retest.plan.topic.is_empty() {
            None
        } else {
            let id = sess::slot_of(Transport::Mqtt);
            let binding = self.with_session(id, |a| {
                let m = &a.s.net.mqtt;
                if a.conn.is_none() || a.connected.is_none() || a.reconnect.is_some() {
                    return None;
                }
                Some((m.host.clone(), m.port, m.tls, a.conn_gen, a.connected_at?))
            });
            Some(binding.ok_or_else(|| t("请先连接 MQTT 并订阅目标主题").to_owned())?)
        };
        let desc = self.ports.iter().find(|p| sess::serial_name_eq(&p.name, &self.s.port)).map(|p| p.desc.clone()).unwrap_or_default();
        Ok(Device {
            slot: self.session_slot,
            generation: self.conn_gen,
            opened,
            port: self.s.port.clone(),
            desc,
            cfg: self.s.cfg,
            project: self.studio_root(),
            selected_commit: self.gitv.selected_hash().map(str::to_owned),
            broker,
            pins: (self.s.dtr, self.s.rts),
            case_id: self.studio.retest.case_id.trim().to_owned(),
            artifact: self.studio.retest.artifact.trim().to_ascii_lowercase(),
        })
    }
    fn preview_retest(&mut self) -> Result<(), String> {
        self.check_retest_ticket()?;
        self.studio.retest.check_link()?;
        let device = self.retest_device()?;
        let rt = &mut self.studio.retest;
        rt.plan.validate()?;
        if !device.artifact.is_empty() && (device.artifact.len() != 64 || !device.artifact.as_bytes().iter().all(u8::is_ascii_hexdigit)) {
            return Err(t("产物 SHA-256 应为 64 位十六进制").into());
        }
        if rt.active.is_some() || !rt.verified() || rt.board.trim().is_empty() || rt.firmware.trim().is_empty() {
            return Err(t("请先通过离线断言，再填写设备标识与实测固件版本").into());
        }
        rt.approval = Some(Approval {
            device,
            expires: Instant::now() + Duration::from_secs(30),
            plan: rt.plan.clone(),
            board: rt.board.clone(),
            firmware: rt.firmware.clone(),
        });
        rt.notice.clear();
        Ok(())
    }
    fn start_retest(&mut self) -> Result<(), String> {
        self.check_retest_ticket()?;
        self.studio.retest.check_link()?;
        let binding = self.retest_device();
        let rt = &mut self.studio.retest;
        let invalid = t("目标或参数已变化，授权失效");
        let proof = rt.approval.take().ok_or_else(|| invalid.to_owned())?;
        let start = Instant::now();
        if !rt.verified() || rt.active.is_some() || proof.expires <= start || binding?.ne(&proof.device) || proof.board != rt.board || proof.firmware != rt.firmware || proof.plan != rt.plan {
            return Err(invalid.to_owned());
        }
        proof.plan.validate()?;
        let report = Report {
            bridge_id: rt.linked_id(),
            case: proof.plan,
            source: proof.device.label(),
            board: proof.board,
            firmware: proof.firmware,
            device: Some(proof.device),
            records: vec![],
            state: ResultText::Waiting,
            offline_sha256: rt.offline.as_ref().and_then(|v| v.records.first()).map(|v| format!("{:x}", Sha256::digest(&v.raw))),
            stopped_at: None,
        };
        rt.active = Some(Active {
            report,
            phase: Phase::Gap(start),
            started: start,
            deadline: start + Duration::from_secs(2),
            dirty: false,
            failure: None,
        });
        self.studio.audit(t("已授权本次 AT 查询").into());
        self.ctx.request_repaint();
        Ok(())
    }
    pub(in crate::app) fn retest_busy(&self) -> bool {
        self.studio.retest.active.as_ref().and_then(|a| a.report.device.as_ref()).is_some_and(|d| d.slot == self.session_slot)
    }
    pub(super) fn retest_driver(&mut self, flags: u32, at: i64) {
        let rt = &mut self.studio.retest;
        let affected = rt
            .active
            .as_ref()
            .and_then(|a| a.report.device.as_ref())
            .or_else(|| rt.approval.as_ref().map(|p| &p.device))
            .is_some_and(|d| d.slot == self.session_slot && d.generation == self.conn_gen);
        if affected {
            if let Some(rec) = rt.active.as_mut().and_then(|a| a.report.records.last_mut()).filter(|r| matches!(r.result, ResultText::Waiting)) {
                rec.fault = Some((flags, at));
            }
            rt.stop(&format!("{} 0x{flags:X}", t("驱动报告线路异常，复测已停止")));
        }
    }
    pub(in crate::app) fn retest_disconnected(&mut self) {
        let rt = &mut self.studio.retest;
        let device = rt.active.as_ref().and_then(|a| a.report.device.as_ref()).or_else(|| rt.approval.as_ref().map(|p| &p.device));
        if device.is_some_and(|d| d.slot == self.session_slot || d.broker.is_some() && self.s.transport == Transport::Mqtt) {
            rt.stop(t("连接已断开，授权已撤销"));
        }
    }
    pub(in crate::app) fn retest_sent(&mut self, data: &[u8], permit: &Weak<()>) {
        if !self.retest_busy() {
            return;
        }
        let Some(active) = &mut self.studio.retest.active else { return };
        let Phase::Writing(key) = &active.phase else { return };
        if !Weak::ptr_eq(&Arc::downgrade(key), permit) || data != active.report.case.tx() {
            return;
        }
        active.phase = Phase::Reading;
        let record = active.report.records.last_mut().unwrap();
        record.ack = true;
        record.ack_us = Some(chrono::Utc::now().timestamp_micros());
    }
    // Bounded copies from the event stream, before filtering or terminal handling.
    // No text decoding, I/O, regex or network request runs in the RX path.
    pub(in crate::app) fn retest_rx(&mut self, data: &[u8]) {
        if !self.retest_busy() {
            return;
        }
        let Some(active) = &mut self.studio.retest.active else { return };
        if !matches!(active.phase, Phase::Reading) || active.failure.is_some() {
            return;
        }
        let record = active.report.records.last_mut().unwrap();
        let at = chrono::Utc::now().timestamp_micros();
        record.first_rx_us.get_or_insert(at);
        record.last_rx_us = Some(at);
        let raw = &mut record.raw;
        let room = MAX_RX - raw.len();
        raw.extend_from_slice(&data[..data.len().min(room)]);
        if room < data.len() {
            record.rejected_bytes = data.len() - room;
            active.failure = Some(t("复测副本已溢出，原串口采集继续").into())
        }
        active.dirty = true;
    }
    pub(in crate::app) fn retest_mqtt(&mut self, topic: &str, data: &[u8]) {
        let Some(active) = &mut self.studio.retest.active else { return };
        if active.report.case.topic.is_empty() || topic != active.report.case.topic || !matches!(active.phase, Phase::Reading) {
            return;
        }
        let Some((_, _, _, generation, opened)) = active.report.device.as_ref().and_then(|d| d.broker.as_ref()) else {
            return;
        };
        if self.s.transport != Transport::Mqtt || self.conn_gen != *generation || self.connected_at != Some(*opened) {
            return;
        }
        let r = active.report.records.last_mut().unwrap();
        if r.mqtt.is_none() {
            r.mqtt_us = Some(chrono::Utc::now().timestamp_micros());
            if data.len() > MAX_RX {
                r.rejected_bytes = data.len();
                active.failure = Some(t("复测副本已溢出，原串口采集继续").into())
            } else {
                r.mqtt = Some(data.to_vec());
            }
            active.dirty = true;
        }
    }
    pub(super) fn poll_retest(&mut self, ctx: &egui::Context) {
        if self.studio.retest.active.is_none() && self.studio.retest.approval.is_none() {
            return;
        }
        let allowed = self.studio.open && self.studio.tab == Tab::Retest && self.check_retest_ticket().is_ok();
        let binding = if allowed { self.retest_device().ok() } else { None };
        let rt = &mut self.studio.retest;
        ctx.request_repaint_after(Duration::from_millis(40));
        let now_at = Instant::now();
        if let Some(preview) = &rt.approval {
            if preview.expires <= now_at || Some(&preview.device) != binding.as_ref() || preview.plan != rt.plan {
                rt.stop(t("预览已过期或设备已改变，请重新确认"));
            }
            return;
        }
        let Some(a) = rt.active.as_mut() else { return };
        if !allowed || binding.is_none() || binding != a.report.device || a.report.case != rt.plan || a.report.board != rt.board || a.report.firmware != rt.firmware {
            rt.stop(t("目标或参数已变化，授权失效"));
            return;
        }
        if let Some(msg) = a.failure.take() {
            rt.stop(&msg);
            return;
        }
        if now_at >= a.deadline {
            rt.stop(t("本轮超时，已停止"));
            return;
        }
        let plan = &a.report.case;
        match &a.phase {
            Phase::Gap(start) if now_at >= *start => {
                let Some(conn) = self.conn.as_ref() else {
                    rt.stop(t("未连接"));
                    return;
                };
                let key = Arc::new(());
                a.started = now_at;
                a.deadline = now_at + Duration::from_millis(plan.timeout_ms.into());
                let cmd = Cmd::Retest(plan.tx(), Arc::downgrade(&key), a.deadline);
                if conn.cmd.send(cmd).is_err() {
                    rt.stop(t("未连接"));
                    return;
                }
                a.phase = Phase::Writing(key);
                a.report.records.push(Record { at: now(), ..Default::default() });
            }
            Phase::Reading if a.dirty => {
                a.dirty = false;
                let r = a.report.records.last_mut().unwrap();
                if r.mqtt.as_ref().is_some_and(|v| v != plan.payload.as_bytes()) {
                    rt.stop(t("MQTT 消息不匹配"));
                    return;
                }
                match terminal(&r.raw) {
                    Ok(false) => return,
                    Ok(true) if !plan.topic.is_empty() && r.mqtt.is_none() => return,
                    Ok(true) => {}
                    Err(e) => {
                        rt.stop(&e);
                        return;
                    }
                }
                if let Err(e) = evaluate(plan, r, true) {
                    rt.stop(&e);
                    return;
                }
                r.elapsed_ms = a.started.elapsed().as_millis() as u64;
                r.result = ResultText::Passed;
                if a.report.records.len() >= plan.count as usize {
                    let mut report = rt.active.take().unwrap().report;
                    report.state = ResultText::Passed;
                    report.stopped_at = Some(now());
                    rt.save_report(report);
                    self.studio.audit(t("设备查询与断言完成").into());
                } else {
                    let next = now_at + Duration::from_millis(plan.interval_ms.into());
                    a.phase = Phase::Gap(next);
                    a.deadline = next + Duration::from_secs(2);
                }
            }
            _ => {}
        }
    }
    fn sample_from_log(&mut self) -> Result<(), String> {
        let slot = self.selected_serial;
        let (bytes, name) = self.with_session(slot, |app| -> Result<_, String> {
            let (a, b) = app.sel.ok_or_else(|| t("请先在串口日志中选中 RX 行").to_owned())?;
            let mut bytes = Vec::new();
            for id in a.min(b)..=a.max(b) {
                let l = app.buf.get(id).ok_or_else(|| t("原始日志已不在缓冲区").to_owned())?;
                if l.dir != Dir::Rx {
                    continue;
                }
                if l.raw.len() + bytes.len() > MAX_RX {
                    return Err(t("无样本或超过 64 KiB").into());
                }
                bytes.extend_from_slice(&l.raw);
            }
            if bytes.is_empty() {
                return Err(t("请先在串口日志中选中 RX 行").into());
            }
            Ok((bytes, format!("{} · RX #{}…{}", app.s.port, a, b)))
        })?;
        self.studio.retest.set_sample(&bytes, name);
        Ok(())
    }
}

enum FileResult {
    Template(Plan),
    Data(Vec<u8>, String),
    Saved,
}

fn read_file(path: PathBuf, template: bool) -> Result<FileResult, String> {
    use std::io::Read;
    if !path.is_file() {
        return Err(t("选择文件").into());
    }
    let file = std::fs::File::open(&path).map_err(|e| e.to_string())?;
    let mut bytes = Vec::new();
    file.take((MAX_RX + 1) as u64).read_to_end(&mut bytes).map_err(|e| e.to_string())?;
    if bytes.is_empty() || bytes.len() > MAX_RX {
        return Err(t("无样本或超过 64 KiB").into());
    }
    if template {
        let plan: Plan = serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
        plan.validate()?;
        Ok(FileResult::Template(plan))
    } else {
        Ok(FileResult::Data(bytes, path.file_name().unwrap_or_default().to_string_lossy().to_string()))
    }
}
impl Retest {
    fn job(&mut self, ctx: &egui::Context, op: impl FnOnce() -> Result<FileResult, String> + Send + 'static) {
        let ctx = ctx.clone();
        let (tx, rx) = mpsc::channel();
        self.io = Some(rx);
        self.notice.clear();
        if let Err(e) = std::thread::Builder::new().name("retest-files".into()).spawn(move || {
            let _ = tx.send(op());
            ctx.request_repaint();
        }) {
            self.io = None;
            self.notice = e.to_string();
        }
    }
    fn save(&mut self, ctx: &egui::Context, name: &str, contents: String) {
        if let Some(path) = crate::diagnostics::file_dialog().set_file_name(name).save_file() {
            self.job(ctx, move || crate::history::save_file(&path, contents.as_bytes()).map(|()| FileResult::Saved));
        }
    }
    fn template_ui(&mut self, ui: &mut egui::Ui) {
        let old = self.plan.clone();
        if self.link.is_some() {
            ui.horizontal_wrapped(|ui| {
                ui.monospace(&self.plan.query);
                ui.weak("× 1 →");
                ui.monospace(&self.plan.expect);
            });
            ui.horizontal_wrapped(|ui| {
                ui.selectable_value(&mut self.plan.crlf, false, "CR");
                ui.selectable_value(&mut self.plan.crlf, true, "CRLF");
                ui.label(t("超时"));
                ui.add(egui::DragValue::new(&mut self.plan.timeout_ms).range(500..=30000).suffix(" ms").speed(50));
            });
        } else {
            self.manual_template_ui(ui, &old);
        }
        let p = &mut self.plan;
        egui::CollapsingHeader::new(t("对照 MQTT 消息")).default_open(!p.topic.is_empty()).show(ui, |ui| {
            ui.weak(t("仅读取当前订阅，核对本轮写入确认后收到的第一条同主题消息。留空关闭。"));
            ui.add(egui::TextEdit::singleline(&mut p.topic).desired_width(f32::INFINITY).hint_text("Topic").char_limit(256));
            ui.add(egui::TextEdit::singleline(&mut p.payload).desired_width(f32::INFINITY).hint_text(t("期望消息全文")).char_limit(2048));
        });
        if self.plan != old {
            self.changed()
        }
    }
    fn manual_template_ui(&mut self, ui: &mut egui::Ui, old: &Plan) {
        ui.horizontal_wrapped(|ui| {
            ui.strong(t("测试模板"));
            if ui.small_button(t("载入模板")).clicked() {
                if let Some(path) = crate::diagnostics::file_dialog().add_filter("JSON", &["json"]).pick_file() {
                    self.job(ui.ctx(), move || read_file(path, true));
                }
            }
            if ui.small_button(t("保存模板")).on_hover_text(t("只保存查询和断言，不含样本和设备授权")).clicked() {
                match self.plan.validate() {
                    Ok(()) => self.save(ui.ctx(), "qccom-retest.json", serde_json::to_string_pretty(&self.plan).unwrap()),
                    Err(e) => self.notice = e,
                }
            }
        });
        let p = &mut self.plan;
        ui.horizontal_wrapped(|ui| {
            egui::ComboBox::from_id_salt("at-query").selected_text(&p.query).width(116.).show_ui(ui, |ui| {
                for &s in QUERIES {
                    if ui.selectable_value(&mut p.query, s.into(), s).changed() && !p.exact_hex && p.expect == expected_line(&old.query) {
                        p.expect = expected_line(s);
                    }
                }
            });
            ui.selectable_value(&mut p.crlf, false, "CR");
            ui.selectable_value(&mut p.crlf, true, "CRLF");
            ui.separator();
            ui.selectable_value(&mut p.exact_hex, false, t("按行匹配"));
            ui.selectable_value(&mut p.exact_hex, true, t("HEX 完全相等"));
        });
        ui.add(egui::TextEdit::multiline(&mut p.expect).desired_width(f32::INFINITY).desired_rows(2).char_limit(4096).code_editor());
        ui.weak(if p.exact_hex {
            t("匹配整段原始 RX，包含回显和换行。")
        } else {
            t("每行一条，依次匹配完整行。行尾 * 可匹配非空后缀。")
        });
        ui.horizontal_wrapped(|ui| {
            ui.label(t("次数"));
            ui.add(egui::DragValue::new(&mut p.count).range(1..=10));
            ui.label(t("间隔"));
            ui.add(egui::DragValue::new(&mut p.interval_ms).range(250..=10000).suffix(" ms").speed(50));
            ui.label(t("超时"));
            ui.add(egui::DragValue::new(&mut p.timeout_ms).range(500..=30000).suffix(" ms").speed(50));
        });
    }
    fn sample_ui(&mut self, ui: &mut egui::Ui) -> bool {
        let mut selection = false;
        ui.horizontal_wrapped(|ui| {
            ui.strong(t("离线复测"));
            if ui.small_button(t("读取选中 RX")).clicked() {
                selection = true
            }
            if ui.small_button(t("原始文件")).on_hover_text("≤ 64 KiB").clicked() {
                if let Some(path) = crate::diagnostics::file_dialog().pick_file() {
                    self.job(ui.ctx(), move || read_file(path, false));
                }
            }
            if (self.link.is_none() || self.plan.query == "AT+CSQ") && ui.small_button(t("28 B 示例")).clicked() {
                if self.link.is_none() {
                    self.plan = Plan::default();
                }
                self.set_sample(CSQ, t("内置示例").into());
            }
        });
        ui.horizontal_wrapped(|ui| {
            let text_changed = ui.selectable_value(&mut self.sample_hex, false, t("文本")).changed();
            if ui.selectable_value(&mut self.sample_hex, true, "HEX").changed() || text_changed {
                self.changed();
            }
            ui.weak(&self.source);
        });
        if self.sample.len() > 8192 {
            ui.monospace(format!("{}…", &self.sample.chars().take(160).collect::<String>()));
            if ui.small_button(t("清除样本")).clicked() {
                self.sample.clear();
                self.source.clear();
                self.changed();
            }
        } else if ui
            .add(
                egui::TextEdit::multiline(&mut self.sample)
                    .desired_rows(3)
                    .char_limit(3 * MAX_RX)
                    .desired_width(f32::INFINITY)
                    .hint_text(t("粘贴原始 RX，或从日志读取样本")),
            )
            .changed()
        {
            self.source = t("手动输入").into();
            self.changed();
        }
        if !self.plan.topic.is_empty()
            && ui
                .add(
                    egui::TextEdit::singleline(&mut self.mqtt_sample)
                        .desired_width(f32::INFINITY)
                        .hint_text(t("离线 MQTT 实际消息"))
                        .char_limit(2048),
                )
                .changed()
        {
            self.changed();
        }
        ui.horizontal_wrapped(|ui| {
            if ui.button(t("运行离线断言")).clicked() {
                if let Err(e) = self.replay() {
                    self.notice = e;
                }
            }
            ui.weak(t("不发送数据，实机未验证"));
        });
        if let Some(rep) = &self.offline {
            show_summary(ui, rep);
        }
        selection
    }
    fn reports_ui(&mut self, ui: &mut egui::Ui) {
        if self.offline.is_none() && self.finished.is_empty() {
            return;
        }
        ui.separator();
        ui.strong(t("复测证据"));
        if ui.checkbox(&mut self.show_raw, t("包含原文、设备信息和断言，可能含敏感数据")).changed() {
            self.preview = None;
        }
        for (i, report) in self.offline.iter().chain(self.finished.iter()).enumerate() {
            ui.push_id(i, |ui| {
                ui.horizontal_wrapped(|ui| {
                    let label = if report.device.is_some() { t("设备") } else { t("离线") };
                    ui.label(format!("{} · {} · {}", label, report.case.query, report.state.label()));
                    if ui.small_button(t("预览报告")).clicked() {
                        self.preview = serde_json::to_string_pretty(&report.export(self.show_raw)).ok();
                    }
                });
                if !report.records.is_empty() {
                    ui.collapsing(t("逐轮记录"), |ui| {
                        for (n, r) in report.records.iter().enumerate() {
                            ui.label(format!("#{} · {} · {} ms · {} B · {}", n + 1, r.at, r.elapsed_ms, r.raw.len(), r.result.label()));
                            ui.weak(format!("RX @ {:?}", r.hits));
                            let bytes = &r.raw[..r.raw.len().min(256)];
                            ui.monospace(String::from_utf8_lossy(bytes));
                            ui.monospace(hex(bytes));
                            if r.raw.len() > 256 {
                                ui.weak(t("仅预览前 256 B，完整内容见原文报告"));
                            }
                        }
                    });
                }
            });
        }
        if let Some(text) = &self.preview {
            egui::ScrollArea::vertical().id_salt("retest-preview").max_height(180.).show(ui, |ui| {
                let short: String = text.chars().take(4096).collect();
                ui.monospace(&short);
                if short.len() != text.len() {
                    ui.weak(t("预览已截短，导出将包含全部记录"));
                }
            });
            if ui.button(t("导出 JSON")).clicked() {
                self.save(ui.ctx(), "qccom-report.json", text.clone());
            }
        }
        if self.link.is_none() && ui.small_button(t("清空记录与样本")).clicked() {
            self.finished.clear();
            self.offline = None;
            self.sample.clear();
            self.source.clear();
            self.mqtt_sample.clear();
            self.preview = None;
            self.show_raw = false;
        }
    }
}
fn show_summary(ui: &mut egui::Ui, rep: &Report) {
    let ok = matches!(rep.state, ResultText::Passed);
    let color = if ok { OK() } else { WARN() };
    egui::Frame::new().fill(color.gamma_multiply(0.08)).corner_radius(7.).inner_margin(9.).show(ui, |ui| {
        ui.set_min_width(ui.available_width());
        ui.horizontal_wrapped(|ui| {
            ui.colored_label(color, rep.state.label());
            if let Some(r) = rep.records.last() {
                ui.monospace(format!("RX {} B · {} ms", r.raw.len(), r.elapsed_ms));
                if !r.hits.is_empty() {
                    ui.weak(format!("RX @ {:?}", r.hits));
                }
            }
        });
    });
}

impl App {
    pub(super) fn retest_ui(&mut self, ui: &mut egui::Ui) {
        if self.retest_link_ui(ui) {
            return;
        }
        let rt = &mut self.studio.retest;
        if let Some(res) = ready(&mut rt.io) {
            match res {
                Ok(FileResult::Template(p)) => {
                    rt.changed();
                    rt.plan = p;
                }
                Ok(FileResult::Data(b, name)) => rt.set_sample(&b, name),
                Ok(FileResult::Saved) => rt.notice = t("已保存").into(),
                Err(e) => rt.notice = e,
            }
        }
        if let Some(a) = &rt.active {
            let mut stop = false;
            ui.horizontal_wrapped(|ui| {
                ui.strong(t("设备复测进行中"));
                if ui.button(RichText::new(t("立即停止")).color(ERR())).clicked() {
                    stop = true
                }
            });
            ui.label(&a.report.source);
            let n = a.report.records.len();
            ui.label(format!(
                "{} · {}/{} · {} ms",
                a.report.case.query,
                n,
                a.report.case.count,
                a.deadline.saturating_duration_since(Instant::now()).as_millis()
            ));
            let passed = a.report.records.iter().filter(|r| matches!(r.result, ResultText::Passed)).count();
            ui.add(egui::ProgressBar::new(passed as f32 / a.report.case.count as f32).animate(true));
            show_summary(ui, &a.report);
            if stop {
                rt.stop(t("已手动停止"))
            }
            return;
        }
        if let Some(p) = &rt.approval {
            ui.horizontal_wrapped(|ui| {
                ui.heading(t("核对本次设备授权"));
                ui.weak(format!("{} s", p.expires.saturating_duration_since(Instant::now()).as_secs()));
            });
            ui.strong(p.device.label());
            ui.label(format!("{} · {}", p.board, p.firmware));
            if !p.device.case_id.is_empty() {
                ui.label(&p.device.case_id);
            }
            if !p.device.artifact.is_empty() {
                ui.monospace(&p.device.artifact);
            }
            ui.monospace(format!("{} × {}\nTX  {}", p.plan.query, p.plan.count, hex(&p.plan.tx())));
            ui.label(format!("{} {} ms · {} {} ms", t("间隔"), p.plan.interval_ms, t("超时"), p.plan.timeout_ms));
            ui.monospace(&p.plan.expect);
            if let Some(b) = &p.device.broker {
                ui.label(format!("MQTT {}:{} · {} = {}", b.0, b.1, p.plan.topic, p.plan.payload));
            }
            ui.colored_label(WARN(), t("仅对核实过的 AT 模组执行。写入不可撤销，异常或切换页面即停止。"));
            let mut launch = false;
            let mut cancel = false;
            ui.horizontal_wrapped(|ui| {
                cancel = ui.button(t("取消")).clicked();
                launch = ui.button(t("确认并执行本次查询")).clicked();
            });
            if cancel {
                rt.approval = None;
            }
            if launch {
                if let Err(e) = self.start_retest() {
                    self.studio.retest.notice = e
                }
            }
            return;
        }
        if !rt.notice.is_empty() {
            ui.colored_label(WARN(), &rt.notice);
        }
        if let Some(last) = rt.finished.front() {
            ui.label(format!("{} · {} · {}", last.source, last.board, last.case.query));
            show_summary(ui, last)
        }
        if rt.io.is_some() {
            ui.spinner();
            return;
        }
        if rt.link.is_some() && !rt.finished.is_empty() {
            rt.reports_ui(ui);
            return;
        }
        if rt.link.is_none() {
            self.studio.retry_lab.show(ui);
        }
        rt.template_ui(ui);
        ui.separator();
        let selection = rt.sample_ui(ui);
        ui.separator();
        ui.strong(t("实机回放"));
        ui.weak(t("仅发送选定的 AT 查询。每轮均须收到完整 OK 行，失败不重试。"));
        ui.add(egui::TextEdit::singleline(&mut rt.board).hint_text(t("设备标识或板卡序号")).desired_width(f32::INFINITY).char_limit(96));
        ui.add(egui::TextEdit::singleline(&mut rt.firmware).hint_text(t("实测固件版本")).desired_width(f32::INFINITY).char_limit(96));
        ui.collapsing(t("关联测试用例和构建产物"), |ui| {
            ui.add(egui::TextEdit::singleline(&mut rt.case_id).hint_text(t("测试用例编号")).desired_width(f32::INFINITY).char_limit(96));
            ui.add(egui::TextEdit::singleline(&mut rt.artifact).hint_text("SHA-256").desired_width(f32::INFINITY).char_limit(128));
            ui.weak(t("信息由操作者填写。查询通过只代表本次断言成立，无法证明设备身份或烧录版本。"));
        });
        let preview = ui.add_enabled(rt.verified() && rt.io.is_none(), egui::Button::new(t("预览设备授权"))).clicked();
        rt.reports_ui(ui);
        let action = if selection {
            self.sample_from_log()
        } else if preview {
            self.preview_retest()
        } else {
            Ok(())
        };
        if let Err(e) = action {
            self.studio.retest.notice = e
        }
    }
}

#[cfg(test)]
pub(in crate::app::studio) mod tests {
    use super::*;
    pub(in crate::app::studio) fn fixture() -> (App, Receiver<Cmd>) {
        let cc = eframe::CreationContext::_new_kittest(egui::Context::default());
        let mut a = App::with_settings(
            &cc,
            Settings {
                telemetry: false,
                auto_update: false,
                tour_seen: true,
                ..Default::default()
            },
            vec![],
            vec![],
        );
        a.studio.open = true;
        a.studio.tab = Tab::Retest;
        let (cmd, commands) = mpsc::channel();
        a.conn = Some(Connection { cmd });
        a.s.transport = Transport::Serial;
        a.s.terminal = false;
        a.s.triggers.clear();
        a.s.port = "COM3".into();
        a.connected = Some(a.s.port.clone());
        a.connected_at = Some(Instant::now());
        a.ports_seen = false;
        seed_sample(&mut a);
        (a, commands)
    }
    pub(in crate::app::studio) fn seed_sample(a: &mut App) {
        let r = &mut a.studio.retest;
        r.board = "board-private".into();
        r.firmware = "fw-private".into();
        r.set_sample(CSQ, "fixture".into());
    }
    pub(in crate::app::studio) fn preview(a: &mut App) -> Result<(), String> {
        a.studio.retest.replay()?;
        a.preview_retest()
    }
    pub(in crate::app::studio) fn launch(a: &mut App) -> Result<(), String> {
        a.start_retest()?;
        tick(a);
        Ok(())
    }
    pub(in crate::app::studio) fn tick(a: &mut App) {
        a.poll_retest(&a.ctx.clone())
    }
    pub(in crate::app::studio) fn authorize(a: &mut App, rx: &Receiver<Cmd>) -> Weak<()> {
        a.studio.retest.replay().unwrap();
        a.preview_retest().unwrap();
        assert!(rx.try_recv().is_err());
        a.start_retest().unwrap();
        tick(a);
        let Cmd::Retest(data, permit, deadline) = rx.try_recv().unwrap() else { panic!() };
        assert_eq!(data, b"AT+CSQ\r\n");
        assert!(serial::retest_allowed(&permit, deadline));
        assert!(!serial::retest_allowed(&permit, Instant::now()));
        permit
    }
    pub(in crate::app::studio) fn response(a: &mut App, key: &Weak<()>, bytes: &[u8]) {
        let g = a.conn_gen;
        a.evt_tx.send(Evt::RetestSent(g, b"AT+CSQ\r\n".to_vec(), key.clone())).unwrap();
        for part in bytes.chunks(7) {
            a.evt_tx.send(Evt::Data(g, part.to_vec())).unwrap()
        }
        for _ in 0..8 {
            a.handle_events()
        }
        tick(a);
    }
    #[test]
    fn replay_never_writes_and_reports_the_missing_thirteen_bytes() {
        let (mut a, rx) = fixture();
        assert_eq!(CSQ.len(), 28);
        let r = &mut a.studio.retest;
        r.replay().unwrap();
        let report = r.offline.as_ref().unwrap();
        assert!(r.verified());
        assert_eq!(report.records[0].hits, [9]);
        assert_eq!(report.export(true)["device_verified"], false);
        assert_eq!(report.export(true)["records"][0]["rx_hex"], hex(CSQ));
        r.plan.exact_hex = true;
        r.plan.expect = hex(CSQ);
        let mut shortened = CSQ.to_vec();
        shortened.drain(9..22);
        assert_eq!(shortened.len(), 15);
        r.set_sample(&shortened, "fixture".into());
        r.replay().unwrap();
        assert!(!r.verified());
        assert!(a.preview_retest().is_err());
        assert!(rx.try_recv().is_err());
        assert!(strict_hex("ff中文").is_err());
    }
    #[test]
    fn malformed_or_unapproved_templates_never_execute() {
        let mut p = Plan::default();
        for bad in ["AT+CSQ\rAT+CFUN=0", "AT+CFUN=1", "AT+CSQ;D", " AT+CSQ", "AT+CSQ\n", "AT+CSQ\0"] {
            p.query = bad.into();
            assert!(p.validate().is_err());
        }
        let mut p = Plan::default();
        let mut reply = Record {
            ack: true,
            raw: b"OK\r\n+CSQ: 27,99\r\n".to_vec(),
            ..Default::default()
        };
        assert!(evaluate(&p, &mut reply, true).is_err());
        p.count = 11;
        assert!(p.validate().is_err());
        let mut data = json!(Plan::default());
        data["approved"] = true.into();
        assert!(serde_json::from_value::<Plan>(data).is_err());
    }
    #[test]
    fn selected_port_must_remain_the_same_open_session() {
        let (mut a, rx) = fixture();
        a.studio.retest.replay().unwrap();
        a.preview_retest().unwrap();
        a.conn_gen += 1;
        assert!(a.start_retest().is_err());
        a.preview_retest().unwrap();
        a.s.cfg.baud = 4800;
        assert!(a.start_retest().is_err());
        a.preview_retest().unwrap();
        a.studio.retest.plan.count = 2;
        assert!(a.start_retest().is_err());
        assert!(rx.try_recv().is_err());
    }
    #[test]
    fn active_query_observes_only_its_ack_and_keeps_rx_intact() {
        let (mut a, rx) = fixture();
        let key = authorize(&mut a, &rx);
        assert!(a.retest_busy());
        assert!(!a.write_connection(b"conflict".to_vec(), true));
        a.retest_sent(b"AT+CSQ\r\n", &Weak::new());
        a.retest_rx(b"ERROR\r\n");
        a.session_slot += 1;
        assert!(!a.retest_busy());
        a.retest_sent(b"AT+CSQ\r\n", &key);
        a.retest_rx(b"ERROR\r\n");
        a.session_slot -= 1;
        response(&mut a, &key, CSQ);
        let r = &a.studio.retest.finished[0];
        assert!(matches!(r.state, ResultText::Passed));
        assert!(r.records[0].ack);
        assert_eq!(r.records[0].raw, CSQ);
        assert_eq!((a.rx_bytes, a.tx_bytes), (28, 8));
        assert!(!r.export(false).to_string().contains("private"));
        assert_eq!(r.export(true)["records"][0]["rx_len"], 28);
        assert!(rx.try_recv().is_err());
        assert!(!a.retest_busy());
    }
    #[test]
    fn stop_timeout_disconnect_and_slot_changes_revoke_queued_writes() {
        for action in 0..5 {
            let (mut a, rx) = fixture();
            a.studio.retest.plan.count = 2;
            let key = authorize(&mut a, &rx);
            match action {
                0 => a.studio.retest.stop("cancel"),
                1 => a.studio.retest.active.as_mut().unwrap().deadline = Instant::now(),
                2 => a.disconnect(),
                3 => a.selected_serial += 1,
                _ => a.studio.open = false,
            }
            tick(&mut a);
            assert!(!a.retest_busy());
            assert!(!serial::retest_allowed(&key, Instant::now() + Duration::from_secs(1)));
            assert!(a.studio.retest.active.is_none());
            assert!(matches!(a.studio.retest.finished[0].state, ResultText::Failed(_)));
            assert!(!rx.try_iter().any(|cmd| matches!(cmd, Cmd::Retest(..))));
        }
    }
    #[test]
    fn only_a_passed_round_can_schedule_the_next_write() {
        for failure in [true, false] {
            let (mut a, rx) = fixture();
            a.studio.retest.plan.count = 2;
            let key = authorize(&mut a, &rx);
            response(&mut a, &key, if failure { b"+CSQ: 27,99\r\nERROR\r\n" } else { CSQ });
            assert!(rx.try_recv().is_err());
            if failure {
                assert!(a.studio.retest.active.is_none());
            } else {
                let active = a.studio.retest.active.as_mut().unwrap();
                assert!(matches!(active.phase, Phase::Gap(_)));
                active.phase = Phase::Gap(Instant::now());
                tick(&mut a);
                let Cmd::Retest(_, next, _) = rx.try_recv().unwrap() else { panic!() };
                assert!(!Weak::ptr_eq(&key, &next));
                response(&mut a, &next, CSQ);
                assert_eq!(a.studio.retest.finished[0].records.len(), 2);
                assert!(a.studio.retest.active.is_none());
            }
            tick(&mut a);
            assert!(rx.try_recv().is_err());
        }
    }

    #[test]
    fn driver_fault_revokes_authority_and_preserves_the_failed_round() {
        let (mut a, rx) = fixture();
        let key = authorize(&mut a, &rx);
        a.retest_sent(b"AT+CSQ\r\n", &key);
        a.retest_rx(CSQ);
        a.capture_driver(2, 12345);
        tick(&mut a);
        assert!(!a.retest_busy());
        let out = a.studio.retest.finished[0].export(false);
        assert_eq!(out["passed"], false);
        assert_eq!(out["records"][0]["driver_fault"]["flags"], 2);
        assert_eq!(out["records"][0]["rx_len"], 28);
        assert!(out["records"][0]["write_ack_utc_us"].is_i64());
        assert!(rx.try_recv().is_err());
    }
    #[test]
    fn device_return_does_not_prove_firmware_identity() {
        let (mut a, rx) = fixture();
        a.studio.retest.case_id = "private-test".into();
        a.studio.retest.artifact = "abc".into();
        a.studio.retest.replay().unwrap();
        assert!(a.preview_retest().is_err());
        a.studio.retest.artifact = "a".repeat(64);
        let key = authorize(&mut a, &rx);
        response(&mut a, &key, CSQ);
        let r = &a.studio.retest.finished[0];
        assert_eq!(r.export(true)["device"]["case_id_user_entered"], "private-test");
        let out = r.export(false);
        assert_eq!(out["device_verified"], false);
        assert_eq!(out["query_passed"], true);
        assert_eq!(out["offline_rx_sha256"], out["records"][0]["sha256"]);
        assert!(!out.to_string().contains("private-test"));
    }
    #[test]
    fn overflow_and_mqtt_mismatch_cannot_pass() {
        let (mut a, rx) = fixture();
        let key = authorize(&mut a, &rx);
        a.retest_sent(b"AT+CSQ\r\n", &key);
        a.retest_rx(&vec![b'A'; MAX_RX + 1]);
        tick(&mut a);
        assert_eq!(a.studio.retest.finished[0].records[0].raw.len(), MAX_RX);
        assert!(matches!(a.studio.retest.finished[0].state, ResultText::Failed(_)));
        let r = &mut a.studio.retest;
        r.plan.topic = "board/state".into();
        r.plan.payload = "connected".into();
        r.mqtt_sample = "disconnected".into();
        r.replay().unwrap();
        assert!(!r.verified());
        r.mqtt_sample = "connected".into();
        r.replay().unwrap();
        assert!(r.verified());
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn serial_worker_only_writes_the_live_unexpired_round() {
        use portable_pty::{native_pty_system, PtySize};
        use std::io::{Read, Write};
        let pair = native_pty_system().openpty(PtySize::default()).unwrap();
        let port = pair.master.tty_name().unwrap();
        let (event_tx, event_rx) = mpsc::channel();
        let link = serial::open(3, port.to_str().unwrap(), Default::default(), false, false, event_tx, Default::default()).unwrap();
        let timeout = Duration::from_secs(5);
        assert!(matches!(event_rx.recv_timeout(timeout), Ok(Evt::Opened(3, _))));
        let mut reader = pair.master.try_clone_reader().unwrap();
        let mut writer = pair.master.take_writer().unwrap();
        let (out_tx, out_rx) = mpsc::channel();
        std::thread::spawn(move || {
            let mut bytes = [0u8; 8];
            out_tx.send(reader.read_exact(&mut bytes).map(|_| bytes)).ok();
        });
        let active = Arc::new(());
        let deadline = Instant::now() + timeout;
        link.cmd.send(Cmd::Retest(b"AT+CFUN?\r".to_vec(), Weak::new(), deadline)).unwrap();
        link.cmd.send(Cmd::Retest(b"AT+CPIN?\r".to_vec(), Arc::downgrade(&active), Instant::now())).unwrap();
        link.cmd.send(Cmd::Retest(b"AT+CSQ\r\n".to_vec(), Arc::downgrade(&active), deadline)).unwrap();
        assert_eq!(&out_rx.recv_timeout(timeout).unwrap().unwrap(), b"AT+CSQ\r\n");
        writer.write_all(CSQ).unwrap();
        let mut data = Vec::new();
        let mut acknowledgements = 0;
        while data.len() < CSQ.len() {
            match event_rx.recv_timeout(deadline.saturating_duration_since(Instant::now())).unwrap() {
                Evt::RetestSent(3, bytes, permit) => {
                    acknowledgements += 1;
                    assert!(Weak::ptr_eq(&permit, &Arc::downgrade(&active)));
                    assert_eq!(bytes, b"AT+CSQ\r\n");
                }
                Evt::Data(3, bytes) => data.extend(bytes),
                Evt::Closed(..) => panic!("unexpected close"),
                _ => {}
            }
        }
        assert_eq!(acknowledgements, 1);
        assert_eq!(data, CSQ);
        link.cmd.send(Cmd::Close).unwrap();
    }
}
