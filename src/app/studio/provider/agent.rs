//! Native tool turns. Only complete, correlated calls leave the transport.
//! Inputs and results are masked by the task owner before entering this history.
//! The provider's continuation state stays in memory and never becomes reply text.
use super::{checked_response, Profile, Usage, Wire};
use serde_json::{json, Value};
use std::collections::HashSet;
use std::io::Read;

const MAX_BYTES: usize = 1024 * 1024;
const MAX_CALLS: usize = 16;
const INVALID: &str = "模型回复不完整或工具调用格式不正确，未执行本轮操作";

#[derive(Clone, Debug)]
pub(in crate::app::studio) struct Call {
    pub id: String,
    pub name: String,
    pub args: Value,
}

#[derive(Debug, Default)]
pub(in crate::app::studio) struct Reply {
    pub text: String,
    pub calls: Vec<Call>,
    pub usage: Usage,
}

#[derive(Clone)]
enum Turn {
    User(String),
    Assistant(Vec<Value>),
    Results(Vec<(String, String)>),
}

#[derive(Clone, Default)]
pub(in crate::app::studio) struct Conversation {
    target: Option<(Wire, String, String)>,
    turns: Vec<Turn>,
    used: HashSet<String>,
    pending: HashSet<String>,
    invalid: bool,
}

impl Conversation {
    pub fn user(&mut self, text: &str) {
        self.invalid |= !self.pending.is_empty();
        self.turns.push(Turn::User(text.to_owned()));
    }

    pub fn result(&mut self, id: &str, body: &str) {
        if !self.pending.remove(id) {
            self.invalid = true;
            return;
        }
        let item = (id.to_owned(), body.to_owned());
        if let Some(Turn::Results(batch)) = self.turns.last_mut() {
            batch.push(item);
        } else {
            self.turns.push(Turn::Results(vec![item]));
        }
    }

    fn check(&self, p: &Profile) -> Result<Wire, String> {
        p.validate(false)?;
        let wire = p.provider().3;
        if self
            .target
            .as_ref()
            .is_some_and(|(w, endpoint, model)| *w != wire || *endpoint != p.endpoint(false) || *model != p.model)
        {
            return Err("模型或服务地址已切换，请新建任务".into());
        }
        if self.invalid || !self.pending.is_empty() || !matches!(self.turns.last(), Some(Turn::User(_) | Turn::Results(_))) {
            return Err("任务上下文缺少输入或工具结果不匹配".into());
        }
        Ok(wire)
    }

    fn history(&self, wire: Wire, instructions: &str) -> Vec<Value> {
        let mut out = Vec::new();
        if wire == Wire::Chat {
            out.push(json!({"role":"system","content":instructions}));
        }
        for turn in &self.turns {
            match turn {
                Turn::User(s) => out.push(json!({"role":"user","content":s})),
                Turn::Assistant(items) => out.extend(items.iter().cloned()),
                Turn::Results(batch) => match wire {
                    Wire::Chat => out.extend(batch.iter().map(|(id, s)| json!({"role":"tool","tool_call_id":id,"content":s}))),
                    Wire::Responses => out.extend(batch.iter().map(|(id, s)| json!({"type":"function_call_output","call_id":id,"output":s}))),
                    Wire::Messages => {
                        // All tool results must be the first blocks in the *same* next user message.
                        let blocks: Vec<_> = batch.iter().map(|(id, s)| json!({"type":"tool_result","tool_use_id":id,"content":s})).collect();
                        out.push(json!({"role":"user","content":blocks}));
                    }
                },
            }
        }
        out
    }

    pub fn request(&self, profile: &Profile, instructions: &str, tools: &[Value]) -> Result<Value, String> {
        let wire = self.check(profile)?;
        let model = profile.model.trim();
        let items = self.history(wire, instructions);
        let mut body = match wire {
            Wire::Chat => json!({"model":model,"stream":false,"messages":items}),
            Wire::Responses => json!({"model":model,"stream":false,"store":false,"instructions":instructions,"include":["reasoning.encrypted_content"],"input":items}),
            Wire::Messages => json!({"model":model,"stream":false,"system":instructions,"max_tokens":4096,"messages":items}),
        };
        if !tools.is_empty() {
            body["tools"] = Value::Array(
                tools
                    .iter()
                    .map(|f| match wire {
                        Wire::Chat => json!({"type":"function","function":f}),
                        Wire::Responses => json!({"type":"function","name":f["name"],"description":f["description"],"parameters":f["parameters"],"strict":false}),
                        Wire::Messages => json!({"name":f["name"],"description":f["description"],"input_schema":f["parameters"]}),
                    })
                    .collect(),
            );
        }
        if body.to_string().len() > MAX_BYTES {
            return Err("任务上下文已超过 1 MiB，请缩小范围或新建任务".into());
        }
        Ok(body)
    }

    pub fn send(&mut self, profile: &Profile, body: Value) -> Result<Reply, String> {
        self.send_with_timeout(profile, body, std::time::Duration::from_secs(90))
    }

    pub fn send_with_timeout(&mut self, profile: &Profile, body: Value, timeout: std::time::Duration) -> Result<Reply, String> {
        self.send_bounded(profile, body, timeout, MAX_BYTES)
    }

    // A single approved window image can enlarge the outgoing request. The
    // reply limit, completeness checks and restrictions on tools never change.
    pub(super) fn send_bounded(&mut self, profile: &Profile, body: Value, timeout: std::time::Duration, request_limit: usize) -> Result<Reply, String> {
        let wire = self.check(profile)?;
        let bytes = serde_json::to_vec(&body).map_err(|_| "任务请求构造失败")?;
        if body["stream"] != false || body["model"] != profile.model.trim() || bytes.len() > request_limit || !body[if wire == Wire::Responses { "input" } else { "messages" }].is_array() {
            return Err("模型请求已更改或超出上限，请重新预览".into());
        }
        let response = checked_response(profile.connection(false)?.timeout(timeout).send_bytes(&bytes))?;
        if response.header("Content-Type").is_some_and(|s| s.to_ascii_lowercase().starts_with("text/event-stream")) {
            return Err("任务模式要求非流式工具回复".into());
        }
        let mut raw = Vec::new();
        response.into_reader().take((MAX_BYTES + 1) as u64).read_to_end(&mut raw).map_err(|_| "读取任务回复失败")?;
        if raw.len() > MAX_BYTES {
            return Err("任务回复超过 1 MiB".into());
        }
        let data: Value = serde_json::from_slice(&raw).map_err(|_| INVALID)?;
        let (reply, items) = Reply::parse(&data, wire)?;
        for call in &reply.calls {
            let offered = body["tools"].as_array().is_some_and(|a| {
                a.iter().any(|f| {
                    let func = if wire == Wire::Chat { &f["function"] } else { f };
                    func["name"].as_str() == Some(call.name.as_str())
                })
            });
            if !offered || self.used.contains(&call.id) {
                return Err("模型返回了未授权或重复的工具调用".into());
            }
        }
        // Do not mutate the conversation until the whole reply passes validation.
        self.target = Some((wire, profile.endpoint(false), profile.model.clone()));
        self.turns.push(Turn::Assistant(items));
        self.pending.extend(reply.calls.iter().map(|c| c.id.clone()));
        self.used.extend(self.pending.iter().cloned());
        Ok(reply)
    }
}

impl Reply {
    // Probes and actual task requests must agree on which tool turns
    // are complete. Decoding alone never changes a conversation.
    fn parse(data: &Value, wire: Wire) -> Result<(Self, Vec<Value>), String> {
        let mut reply = Reply::default();
        reply.usage.read(data);
        if !data["error"].is_null() || !data["incomplete_details"].is_null() {
            return Err(INVALID.into());
        }
        let items = match wire {
            Wire::Chat => reply.chat(data)?,
            Wire::Responses => reply.responses(data)?,
            Wire::Messages => reply.messages(data)?,
        };
        if reply.text.len() > 128 * 1024 || reply.calls.is_empty() && reply.text.trim().is_empty() {
            return Err("任务回复为空或超过文本上限".into());
        }
        Ok((reply, items))
    }

    pub(super) fn confirms_probe(data: &Value, wire: Wire) -> bool {
        Self::parse(data, wire).is_ok_and(|(reply, _)| matches!(reply.calls.as_slice(), [one] if one.name=="qccom_ping" && one.args.as_object().is_some_and(|a| a.is_empty())))
    }

    fn call(&mut self, id: &Value, name: &Value, args: &Value, encoded: bool) -> Result<(), String> {
        let id = id.as_str().ok_or(INVALID)?;
        let name = name.as_str().ok_or(INVALID)?;
        if self.calls.len() >= MAX_CALLS
            || !(1..=512).contains(&id.len())
            || !id.bytes().all(|b| b.is_ascii_graphic())
            || self.calls.iter().any(|c| c.id == id)
            || !(1..=128).contains(&name.len())
            || !name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
        {
            return Err(INVALID.into());
        }
        let args = if encoded {
            let s = args.as_str().ok_or(INVALID)?;
            if s.len() > 48 * 1024 {
                return Err(INVALID.into());
            }
            serde_json::from_str::<Value>(s).map_err(|_| INVALID)?
        } else {
            if args.to_string().len() > 48 * 1024 {
                return Err(INVALID.into());
            }
            args.clone()
        };
        if !args.is_object() {
            return Err(INVALID.into());
        }
        self.calls.push(Call {
            id: id.into(),
            name: name.into(),
            args,
        });
        Ok(())
    }

    fn chat(&mut self, data: &Value) -> Result<Vec<Value>, String> {
        let [choice] = data["choices"].as_array().ok_or(INVALID)?.as_slice() else {
            return Err(INVALID.into());
        };
        let m = &choice["message"];
        if m["role"] != "assistant" || !m["refusal"].is_null() || !m["function_call"].is_null() {
            return Err(INVALID.into());
        }
        match &m["content"] {
            Value::Null => (),
            Value::String(text) => self.text.clone_from(text),
            Value::Array(parts) => {
                for part in parts {
                    if part["type"] != "text" {
                        return Err(INVALID.into());
                    }
                    self.text.push_str(part["text"].as_str().ok_or(INVALID)?);
                }
            }
            _ => return Err(INVALID.into()),
        }
        let mut replay = json!({"role":"assistant","content":m["content"]});
        if !m["tool_calls"].is_null() {
            let mut calls = Vec::new();
            for tool in m["tool_calls"].as_array().ok_or(INVALID)? {
                if tool["type"] != "function" {
                    return Err(INVALID.into());
                }
                let f = &tool["function"];
                self.call(&tool["id"], &f["name"], &f["arguments"], true)?;
                let mut record = json!({"id":tool["id"],"type":"function","function":{"name":f["name"],"arguments":f["arguments"]}});
                if let Some(signature) = tool.pointer("/extra_content/google/thought_signature").and_then(Value::as_str) {
                    record["extra_content"] = json!({"google":{"thought_signature":signature}});
                }
                calls.push(record);
            }
            if !calls.is_empty() {
                replay["tool_calls"] = Value::Array(calls);
                // DeepSeek thinking models require this field to continue a tool turn.
                if let Some(state) = m["reasoning_content"].as_str() {
                    replay["reasoning_content"] = json!(state);
                }
            }
        }
        if choice["finish_reason"] != if self.calls.is_empty() { "stop" } else { "tool_calls" } {
            return Err(INVALID.into());
        }
        Ok(vec![replay])
    }

    fn responses(&mut self, data: &Value) -> Result<Vec<Value>, String> {
        if data["status"] != "completed" {
            return Err(INVALID.into());
        }
        let mut replay = Vec::new();
        for item in data["output"].as_array().ok_or(INVALID)? {
            if !item["status"].is_null() && item["status"] != "completed" {
                return Err(INVALID.into());
            }
            match item["type"].as_str() {
                Some("reasoning") => {
                    // With store=false no previous_response_id is needed or retained.
                    if let Some(state) = item["encrypted_content"].as_str() {
                        replay.push(json!({"type":"reasoning","summary":[],"encrypted_content":state}));
                    }
                }
                Some("function_call") => {
                    self.call(&item["call_id"], &item["name"], &item["arguments"], true)?;
                    replay.push(json!({"type":"function_call","call_id":item["call_id"],"name":item["name"],"arguments":item["arguments"]}));
                }
                Some("message") if item["role"] == "assistant" => {
                    let mut text = String::new();
                    for part in item["content"].as_array().ok_or(INVALID)? {
                        if part["type"] != "output_text" {
                            return Err(INVALID.into());
                        }
                        text.push_str(part["text"].as_str().ok_or(INVALID)?);
                    }
                    self.text.push_str(&text);
                    let mut message = json!({"role":"assistant","content":text});
                    if matches!(item["phase"].as_str(), Some("commentary" | "final_answer")) {
                        message["phase"] = item["phase"].clone();
                    }
                    replay.push(message);
                }
                _ => return Err(INVALID.into()),
            }
        }
        Ok(replay)
    }

    fn messages(&mut self, data: &Value) -> Result<Vec<Value>, String> {
        if data["role"] != "assistant" {
            return Err(INVALID.into());
        }
        let mut blocks = Vec::new();
        for part in data["content"].as_array().ok_or(INVALID)? {
            match part["type"].as_str() {
                Some("text") => {
                    let text = part["text"].as_str().ok_or(INVALID)?;
                    self.text.push_str(text);
                    blocks.push(json!({"type":"text","text":text}));
                }
                Some("tool_use") => {
                    self.call(&part["id"], &part["name"], &part["input"], false)?;
                    blocks.push(json!({"type":"tool_use","id":part["id"],"name":part["name"],"input":part["input"]}));
                }
                Some("thinking") if part["thinking"].is_string() && part["signature"].is_string() => blocks.push(part.clone()),
                Some("redacted_thinking") if part["data"].is_string() => blocks.push(part.clone()),
                _ => return Err(INVALID.into()),
            }
        }
        if data["stop_reason"] != if self.calls.is_empty() { "end_turn" } else { "tool_use" } {
            return Err(INVALID.into());
        }
        Ok(vec![json!({"role":"assistant","content":blocks})])
    }
}

#[cfg(test)]
pub(in crate::app::studio) mod tests {
    use super::*;
    use std::{
        io::{BufRead, BufReader, Write},
        net::TcpListener,
        thread::JoinHandle,
    };

    pub(in crate::app::studio) fn server(wire: Wire, responses: Vec<Value>) -> (Profile, JoinHandle<Vec<Value>>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let p = Profile::custom(wire, format!("http://{}/v1", listener.local_addr().unwrap()), "fixture".into(), "local-fixture-key".into());
        let task = std::thread::spawn(move || {
            let mut received = vec![];
            for answer in responses {
                let (mut stream, _) = listener.accept().unwrap();
                let mut r = BufReader::new(&stream);
                let mut header = String::new();
                let mut len = 0;
                loop {
                    let mut line = String::new();
                    assert!(r.read_line(&mut line).unwrap() > 0);
                    if line == "\r\n" {
                        break;
                    }
                    if let Some((k, v)) = line.split_once(':') {
                        if k.eq_ignore_ascii_case("content-length") {
                            len = v.trim().parse::<usize>().unwrap();
                        }
                    }
                    header.push_str(&line);
                }
                let (suffix, auth) = match wire {
                    Wire::Chat => ("chat/completions", "authorization: bearer"),
                    Wire::Responses => ("responses", "authorization: bearer"),
                    Wire::Messages => ("messages", "x-api-key:"),
                };
                assert!(header.starts_with(&format!("POST /v1/{suffix} ")));
                assert!(header.to_lowercase().contains(&format!("{auth} local-fixture-key")));
                let mut bytes = vec![0; len];
                r.read_exact(&mut bytes).unwrap();
                received.push(serde_json::from_slice(&bytes).unwrap());
                let data = answer.to_string();
                write!(
                    stream,
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{data}",
                    data.len()
                )
                .unwrap();
            }
            received
        });
        (p, task)
    }

    fn tools() -> [Value; 1] {
        [json!({"name":"read","description":"Open source","parameters":{"type":"object","properties":{"path":{"type":"string"}},"required":["path"]}})]
    }

    fn two_turn(wire: Wire, mut first: Value, finish: Value) -> Value {
        first["usage"] = json!({"input_tokens":11,"output_tokens":5});
        let (p, task) = server(wire, vec![first, finish]);
        let mut c = Conversation::default();
        c.user("compare");
        let initial = c.request(&p, "rules", &tools()).unwrap();
        assert_eq!(initial["stream"], false);
        assert!(!initial.to_string().contains(&p.key));
        let reply = c.send(&p, initial.clone()).unwrap();
        assert_eq!(reply.text, "checking");
        assert_eq!(reply.usage.total, Some(16));
        assert_eq!(reply.calls.len(), 2);
        assert_eq!(reply.calls[0].args["path"], "a.c");
        assert_eq!(reply.calls[1].args["path"], "b.c");
        assert!(c.request(&p, "rules", &tools()).is_err());
        c.result("a", "one");
        assert!(c.request(&p, "rules", &tools()).is_err());
        let mut bad = c.clone();
        bad.result("a", "duplicate");
        bad.result("b", "two");
        assert!(bad.request(&p, "rules", &tools()).is_err());
        c.result("b", "two");
        let mut other = p.clone();
        other.base.push_str("/different");
        assert!(c.request(&other, "rules", &tools()).is_err());
        let next = c.request(&p, "rules", &tools()).unwrap();
        let done = c.send(&p, next.clone()).unwrap();
        assert!(done.calls.is_empty());
        assert_eq!(done.text, "done");
        assert_eq!(task.join().unwrap(), vec![initial, next.clone()]);
        next
    }

    #[test]
    fn chat_replays_reasoning_and_correlated_results() {
        let body = two_turn(
            Wire::Chat,
            json!({
            "choices":[{"finish_reason":"tool_calls","message":{"role":"assistant","content":"checking","reasoning_content":"opaque",
            "tool_calls":[
                {"id":"a","type":"function","function":{"name":"read","arguments":"{\"path\":\"a.c\"}"},"extra_content":{"google":{"thought_signature":"signature"}}},
                {"id":"b","type":"function","function":{"name":"read","arguments":"{\"path\":\"b.c\"}"}}
            ]}}]}),
            json!({"choices":[{"finish_reason":"stop","message":{"role":"assistant","content":"done"}}]}),
        );
        assert_eq!(body["messages"][0]["role"], "system");
        assert_eq!(body["tools"][0]["function"]["name"], "read");
        assert_eq!(body["messages"][2]["reasoning_content"], "opaque");
        assert_eq!(body["messages"][2]["tool_calls"][0]["extra_content"]["google"]["thought_signature"], "signature");
        assert_eq!(body["messages"][3], json!({"role":"tool","tool_call_id":"a","content":"one"}));
        assert_eq!(body["messages"][4]["tool_call_id"], "b");
    }

    #[test]
    fn stateless_responses_replays_encrypted_state_and_call_ids() {
        let body = two_turn(
            Wire::Responses,
            json!({"status":"completed","output":[
                {"type":"reasoning","encrypted_content":"opaque"},
                {"type":"message","role":"assistant","content":[{"type":"output_text","text":"checking"}]},
                {"id":"item-a","call_id":"a","type":"function_call","name":"read","arguments":"{\"path\":\"a.c\"}"},
                {"id":"item-b","call_id":"b","type":"function_call","name":"read","arguments":"{\"path\":\"b.c\"}"}
            ]}),
            json!({"status":"completed","output":[{"type":"message","role":"assistant","content":[{"type":"output_text","text":"done"}]}]}),
        );
        assert_eq!(body["instructions"], "rules");
        assert_eq!(body["store"], false);
        assert_eq!(body["tools"][0]["type"], "function");
        assert_eq!(body["input"][1]["encrypted_content"], "opaque");
        assert_eq!(body["input"][3]["call_id"], "a");
        assert_eq!(body["input"][5], json!({"type":"function_call_output","call_id":"a","output":"one"}));
        assert_eq!(body["input"][6]["call_id"], "b");
    }

    #[test]
    fn anthropic_messages_batches_multiple_tool_results() {
        let body = two_turn(
            Wire::Messages,
            json!({"role":"assistant","stop_reason":"tool_use","content":[
                {"type":"thinking","thinking":"opaque","signature":"signed"},
                {"type":"text","text":"checking"},
                {"id":"a","type":"tool_use","name":"read","input":{"path":"a.c"}},
                {"id":"b","type":"tool_use","name":"read","input":{"path":"b.c"}}
            ]}),
            json!({"role":"assistant","stop_reason":"end_turn","content":[{"type":"text","text":"done"}]}),
        );
        assert_eq!(body["system"], "rules");
        assert_eq!(body["tools"][0]["input_schema"]["type"], "object");
        assert_eq!(body["messages"][1]["content"][0]["signature"], "signed");
        assert_eq!(
            body["messages"][2],
            json!({"role":"user","content":[
                {"type":"tool_result","tool_use_id":"a","content":"one"},
                {"type":"tool_result","tool_use_id":"b","content":"two"}
            ]})
        );
    }

    #[test]
    fn incomplete_duplicate_unadvertised_or_malformed_calls_leave_history_unchanged() {
        let call = json!({"id":"a","type":"function","function":{"name":"read","arguments":"{}"}});
        let valid = json!({"choices":[{"finish_reason":"tool_calls","message":{"role":"assistant","tool_calls":[call]}}]});
        let mut unknown = valid.clone();
        unknown["choices"][0]["message"]["tool_calls"][0]["function"]["name"] = json!("unknown");
        let mut malformed = valid.clone();
        malformed["choices"][0]["message"]["tool_calls"][0]["function"]["arguments"] = json!("[]");
        let mut duplicate = valid.clone();
        duplicate["choices"][0]["message"]["tool_calls"] = json!([call, call]);
        let mut short = valid.clone();
        short["choices"][0]["finish_reason"] = json!("length");
        for (wire, bad) in [
            (Wire::Chat, unknown),
            (Wire::Chat, malformed),
            (Wire::Chat, duplicate),
            (Wire::Chat, short),
            (
                Wire::Responses,
                json!({"status":"incomplete","output":[{"type":"function_call","name":"read","arguments":"{}","call_id":"a"}]}),
            ),
            (
                Wire::Messages,
                json!({"role":"assistant","stop_reason":"max_tokens","content":[{"id":"a","type":"tool_use","name":"read","input":{}}]}),
            ),
        ] {
            let (p, task) = server(wire, vec![bad]);
            let mut c = Conversation::default();
            c.user("test");
            let before = c.request(&p, "rules", &tools()).unwrap();
            assert!(c.send(&p, before.clone()).is_err());
            assert_eq!(c.request(&p, "rules", &tools()).unwrap(), before);
            assert_eq!(task.join().unwrap().len(), 1);
        }
    }
}
