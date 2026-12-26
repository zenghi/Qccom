//! Link one live report to one pending agent call. Retest remains the sole
//! owner of the serial permit. A proposal is only a local form template.
use super::*;

#[derive(Clone, PartialEq, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(in crate::app::studio) struct Proposal {
    pub query: String,
    #[serde(default)]
    pub expect: String,
}
impl Proposal {
    pub fn schema() -> Value {
        json!({
            "name":"device_retest",
            "description":"Only if requested by the user: propose ONE supported AT query for operator review. Never send it yourself. Operator must validate an offline sample, select the device, authorize a real query and confirm a summary. Never repeat declined/failed hardware actions. A passing query does not verify firmware, deployment, or a draft.",
            "parameters":{
                "type":"object","additionalProperties":false,"required":["query"],
                "properties":{
                    "query":{"type":"string","enum":QUERIES},
                    "expect":{"type":"string","description":"Optional expected complete AT reply line, e.g. +CGATT: 1. Omit for the default response prefix or OK. A final * matches a nonempty suffix."}
                }
            }
        })
    }
    pub fn parse(args: &Value) -> Result<Self, String> {
        let mut p: Self = serde_json::from_value(args.clone()).map_err(|_| "Only query and optional expect are accepted.")?;
        if !QUERIES.contains(&p.query.as_str()) {
            return Err("Unsupported AT query. No bytes sent.".into());
        }
        let default = expected_line(&p.query);
        if p.expect.is_empty() {
            p.expect = default.clone();
        }
        if p.expect != default {
            let prefix = default.strip_suffix(" *").ok_or("This query accepts OK only.")?;
            if p.expect.len() > 160
                || !p.expect.bytes().all(|b| b.is_ascii_graphic() || b == b' ')
                || !p.expect.strip_prefix(prefix).is_some_and(|s| !s.trim().is_empty())
                || p.expect.strip_suffix('*').unwrap_or(&p.expect).contains('*')
            {
                return Err("Expected one short printable AT response line for the requested query.".into());
            }
        }
        Ok(p)
    }
    fn matches(&self, case: &Plan) -> bool {
        case.count == 1 && !case.exact_hex && case.query == self.query && case.expect == self.expect
    }
}

pub(super) struct Bridge {
    id: u128,
    proposal: Proposal,
    saved: Box<Retest>,
}
impl Retest {
    pub(in crate::app::studio) fn linked_id(&self) -> Option<u128> {
        self.link.as_ref().map(|x| x.id)
    }
    pub(in crate::app::studio) fn open_link(&mut self, id: u128, proposal: Proposal) -> Result<(), String> {
        if let Some(link) = self.link.as_ref() {
            return if link.id == id && link.proposal == proposal {
                Ok(())
            } else {
                Err(t("已有其他设备任务").into())
            };
        }
        if self.io.is_some() || self.approval.is_some() || self.active.is_some() {
            return Err(t("请先结束当前复测").into());
        }
        let plan = Plan {
            query: proposal.query.clone(),
            expect: proposal.expect.clone(),
            ..Plan::default()
        };
        plan.validate()?;
        // Do not reuse an offline result, board identity, authorization or
        // previous hardware report. Manual templates are restored on exit.
        let saved = Box::new(std::mem::take(self));
        self.plan = plan;
        self.link = Some(Bridge { id, proposal, saved });
        Ok(())
    }
    pub(in crate::app::studio) fn close_link(&mut self) {
        let Some(link) = self.link.take() else { return };
        if self.active.is_some() || self.approval.is_some() {
            self.stop(t("任务已暂停，设备授权已撤销"));
        }
        let reports = std::mem::take(&mut self.finished);
        *self = *link.saved;
        for r in reports.into_iter().rev() {
            self.save_report(r);
        }
    }
    pub(super) fn check_link(&self) -> Result<(), String> {
        if let Some(link) = &self.link {
            if !link.proposal.matches(&self.plan) || !self.finished.is_empty() {
                return Err(t("请核对本次请求，禁止改写或重复执行").into());
            }
        }
        Ok(())
    }
    pub(in crate::app::studio) fn linked_result(&self, id: u128, project: &std::path::Path) -> Option<Result<String, String>> {
        let link = self.link.as_ref()?;
        if link.id != id || self.active.is_some() || self.approval.is_some() || self.finished.len() != 1 {
            return None;
        }
        let report = self.finished.front()?;
        if report.bridge_id != Some(id) || !link.proposal.matches(&report.case) || report.device.as_ref()?.project.as_deref() != Some(project) || report.offline_sha256.is_none() {
            return None;
        }
        report.agent_summary()
    }
    pub(in crate::app::studio) fn manual_result(&self, project: &std::path::Path) -> Option<Result<String, String>> {
        if self.link.is_some() || self.active.is_some() || self.approval.is_some() {
            return None;
        }
        let report = self.finished.front()?;
        if report.bridge_id.is_some() || report.device.as_ref()?.project.as_deref() != Some(project) {
            return None;
        }
        report.agent_summary()
    }
}

// Never forward raw bytes, exception strings, identifiers, MQTT names/bodies,
// hash digests, device labels or operator-supplied metadata to the model.
impl Report {
    fn agent_summary(&self) -> Option<Result<String, String>> {
        if self.device.is_none() || self.stopped_at.is_none() || matches!(self.state, ResultText::Waiting) || !QUERIES.contains(&self.case.query.as_str()) {
            return None;
        }
        let mut passed = matches!(self.state, ResultText::Passed) && self.records.len() == self.case.count as usize;
        let mut records = Vec::new();
        for r in &self.records {
            let ok = matches!(r.result, ResultText::Passed) && r.ack && r.fault.is_none() && r.rejected_bytes == 0;
            passed &= ok;
            let mut v = json!({"ack":r.ack,"rx_bytes":r.raw.len(),"elapsed_ms":r.elapsed_ms,
             "passed":ok,"driver_fault":r.fault.is_some(),"overflow":r.rejected_bytes>0,
             "mqtt_observed":r.mqtt.is_some(),"mqtt_matched":r.mqtt.as_ref().map(|p|p.as_slice()==self.case.payload.as_bytes())});
            if self.case.query == "AT+CSQ" && r.ack && !self.case.exact_hex {
                if let Some(signal) = r
                    .hits
                    .first()
                    .and_then(|i| r.raw.get(*i..))
                    .and_then(|b| b.split_inclusive(|&x| x == b'\n').next())
                    .and_then(|b| std::str::from_utf8(trim_eol(b)).ok())
                    .and_then(evidence::csq)
                {
                    v["signal"] = json!(signal);
                }
            }
            records.push(v);
        }
        let summary = json!({"source":"authorized_serial","query":self.case.query,"assertions_passed":passed,
          "firmware_verified":false,"draft_deployment_verified":false,"mqtt_check":!self.case.topic.is_empty(),"rounds":records})
        .to_string();
        Some(if passed { Ok(summary) } else { Err(summary) })
    }
}
