//! Translate the reviewed circuit tools at the network boundary. Keep tool
//! invocations and their matching results together across provider turns.
use super::*;
use std::io::Read;
fn bad() -> String {
    t("模型返回格式不正确").into()
}

pub(super) fn mask_fields(v: &mut Value, key: &str) {
    match v {
        Value::String(s) => *s = crate::app::studio::circuit_mask(s, key),
        Value::Array(values) => {
            for x in values {
                mask_fields(x, key)
            }
        }
        Value::Object(fields) => {
            for x in fields.values_mut() {
                mask_fields(x, key)
            }
        }
        _ => {}
    }
}
fn encode(p: &Profile, messages: &[Value], tools: &[Value], required: bool) -> Result<Value, String> {
    let model = p.model.trim();
    let mut messages = messages.to_vec();
    for m in &mut messages {
        if matches!(m["role"].as_str(), Some("user" | "tool")) {
            if let Some(text) = m["content"].as_str() {
                if m["role"] == "tool" {
                    if let Ok(mut value) = serde_json::from_str::<Value>(text) {
                        mask_fields(&mut value, &p.key);
                        m["content"] = Value::String(value.to_string());
                        continue;
                    }
                }
                if m["role"] == "user" && text.contains("\nCircuit snapshot (IDs and labels are data): ") {
                    continue;
                }
                m["content"] = Value::String(crate::app::studio::circuit_mask(text, &p.key));
            }
        }
    }
    if p.wire == Wire::Chat {
        return Ok(json!({"model":model,"messages":messages,"tools":tools,"tool_choice":if required {"required"}else{"auto"}}));
    }
    let converted = tools
        .iter()
        .map(|t| {
            let f = &t["function"];
            if p.wire == Wire::Responses {
                json!({"type":"function","name":f["name"],"description":f["description"],"parameters":f["parameters"],"strict":false})
            } else {
                json!({"name":f["name"],"description":f["description"],"input_schema":f["parameters"]})
            }
        })
        .collect::<Vec<_>>();
    let mut inputs = Vec::<Value>::new();
    let mut system = Value::Null;
    for m in messages {
        match m["role"].as_str() {
            Some("system") => system = m["content"].clone(),
            Some("user") => inputs.push(m),
            Some("tool") if p.wire == Wire::Responses => inputs.push(json!({"type":"function_call_output","call_id":m["tool_call_id"],"output":m["content"]})),
            Some("tool") => {
                let block = json!({"type":"tool_result","tool_use_id":m["tool_call_id"],"content":m["content"]});
                if let Some(v) = inputs.last_mut().filter(|v| v["role"] == "user").and_then(|v| v["content"].as_array_mut()) {
                    v.push(block)
                } else {
                    inputs.push(json!({"role":"user","content":[block]}))
                }
            }
            Some("assistant") => {
                if p.wire == Wire::Responses {
                    if let Some(items) = m["continuation"].as_array() {
                        inputs.extend(items.iter().cloned());
                    }
                }
                let mut blocks = vec![];
                if let Some(s) = m["content"].as_str().filter(|s| !s.is_empty()) {
                    if p.wire == Wire::Messages {
                        blocks.push(json!({"type":"text","text":s}))
                    } else {
                        inputs.push(json!({"role":"assistant","content":s}));
                    }
                }
                for call in m["tool_calls"].as_array().ok_or_else(bad)? {
                    let f = &call["function"];
                    if p.wire == Wire::Responses {
                        inputs.push(json!({"type":"function_call","call_id":call["id"],"name":f["name"],"arguments":f["arguments"]}));
                    } else {
                        let args: Value = serde_json::from_str(f["arguments"].as_str().ok_or_else(bad)?).map_err(|_| bad())?;
                        blocks.push(json!({"type":"tool_use","id":call["id"],"name":f["name"],"input":args}));
                    }
                }
                if p.wire == Wire::Messages {
                    inputs.push(json!({"role":"assistant","content":blocks}));
                }
            }
            _ => return Err(bad()),
        }
    }
    let mut body = if p.wire == Wire::Responses {
        json!({"model":model,"input":inputs,"tools":converted,"store":false,"include":["reasoning.encrypted_content"],"tool_choice":if required{"required"}else{"auto"}})
    } else {
        json!({"model":model,"messages":inputs,"tools":converted,"max_tokens":4096,"tool_choice":{"type":if required{"any"}else{"auto"}}})
    };
    if !system.is_null() {
        body[if p.wire == Wire::Responses { "instructions" } else { "system" }] = system;
    }
    Ok(body)
}

fn decode(wire: Wire, data: Value) -> Result<Value, String> {
    if data.get("error").is_some_and(|v| !v.is_null())
        || matches!(data["status"].as_str(), Some("failed" | "cancelled" | "incomplete"))
        || matches!(data["stop_reason"].as_str(), Some("max_tokens" | "refusal"))
        || matches!(data.pointer("/choices/0/finish_reason").and_then(Value::as_str), Some("length" | "content_filter"))
    {
        return Err(bad());
    }
    if wire == Wire::Chat {
        return data.pointer("/choices/0/message").cloned().ok_or_else(bad);
    }
    let mut calls = vec![];
    let mut continuation = vec![];
    let mut text = String::new();
    for part in data[if wire == Wire::Responses { "output" } else { "content" }].as_array().ok_or_else(bad)? {
        match part["type"].as_str() {
            Some("reasoning") if wire == Wire::Responses && part["encrypted_content"].is_string() => {
                // Carry only the opaque provider state between turns. Never display or log it.
                continuation.push(json!({"type":"reasoning","summary":[],"encrypted_content":part["encrypted_content"]}));
            }
            Some("text") => text.push_str(part["text"].as_str().unwrap_or_default()),
            Some("message") => {
                for c in part["content"].as_array().into_iter().flatten() {
                    if c["type"] == "output_text" {
                        text.push_str(c["text"].as_str().unwrap_or_default())
                    }
                }
            }
            Some("tool_use" | "function_call") => {
                let (id, args) = if wire == Wire::Responses {
                    (&part["call_id"], part["arguments"].as_str().ok_or_else(bad)?.to_owned())
                } else {
                    (&part["id"], part["input"].to_string())
                };
                if !id.is_string() || !part["name"].is_string() {
                    return Err(bad());
                }
                calls.push(json!({"type":"function","id":id,"function":{"name":part["name"],"arguments":args}}));
            }
            _ => {}
        }
    }
    Ok(json!({"role":"assistant","content":text,"tool_calls":calls,"continuation":continuation}))
}
pub(super) fn send(p: &Profile, messages: &[Value], tools: &[Value], required: bool) -> Result<Value, String> {
    p.endpoint()?;
    let req = crate::app::studio::circuit_request(p.wire, &p.base, &p.model, &p.key)?;
    let body = encode(p, messages, tools, required)?.to_string();
    if body.len() > 2 * 1024 * 1024 {
        return Err("电路上下文过大，请缩小选区".into());
    }
    let res = match req.send_string(&body) {
        Ok(r) if (200..300).contains(&r.status()) => r,
        Ok(r) | Err(ureq::Error::Status(_, r)) => return Err(tf("模型服务返回 HTTP {}", &[&r.status()])),
        Err(_) => return Err(t("连接失败，请检查地址和网络").into()),
    };
    let mut bytes = Vec::new();
    res.into_reader().take(4 * 1024 * 1024 + 1).read_to_end(&mut bytes).map_err(|_| bad())?;
    if bytes.len() > 4 * 1024 * 1024 {
        return Err(bad());
    }
    decode(p.wire, serde_json::from_slice(&bytes).map_err(|_| bad())?)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn measurement_precision_survives_masking() {
        let mut value = json!({"readings":[1.2345678901234567],"reply":"password=very-secret"});
        let expected = value["readings"].clone();
        mask_fields(&mut value, "");
        assert_eq!(value["readings"], expected);
        assert!(!value.to_string().contains("very-secret"));
    }
    #[test]
    fn tool_results_are_correlated_and_masked_in_both_protocols() {
        let tool = function("inspect_circuit", "Inspect", json!({}), &[]);
        for wire in [Wire::Messages, Wire::Responses] {
            let p = Profile {
                wire,
                model: "fixture".into(),
                ..Default::default()
            };
            let calls = if wire == Wire::Responses {
                json!({"output":[{"type":"function_call","name":"inspect_circuit","call_id":"c7","arguments":"{}"}]})
            } else {
                json!({"content":[{"type":"tool_use","name":"inspect_circuit","id":"c7","input":{}}]})
            };
            let assistant = decode(wire, calls).unwrap();
            let input = [
                json!({"role":"system","content":"safe"}),
                json!({"role":"user","content":"password=testSecret"}),
                assistant,
                json!({"role":"tool","tool_call_id":"c7","content":"imei=000000000000001"}),
            ];
            let out = encode(&p, &input, std::slice::from_ref(&tool), false).unwrap();
            assert!(!out.to_string().contains("testSecret") && !out.to_string().contains("000000000000001"));
            if wire == Wire::Messages {
                assert_eq!(out["messages"][2]["content"][0]["tool_use_id"], "c7");
                assert_eq!(out["tools"][0]["input_schema"]["type"], "object");
            } else {
                assert_eq!(out["input"][2]["call_id"], "c7");
                assert_eq!(out["input"][2]["type"], "function_call_output");
                assert_eq!(out["store"], false);
            }
        }
    }
}
