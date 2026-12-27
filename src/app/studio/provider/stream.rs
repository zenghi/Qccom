//! A provider may split one JSON event over multiple SSE data fields.
//! Keep completed text separate from a partial or interrupted tool response.
use super::{t, Usage, Value};
use std::io::BufRead;

pub(super) fn event_stream(mime: &str) -> bool {
    mime.split(';').next().is_some_and(|v| v.trim().eq_ignore_ascii_case("text/event-stream"))
}

pub(super) fn receive(reader: impl BufRead, usage: &mut Usage, mut emit: impl FnMut(String) -> bool) -> Result<(), String> {
    let mut bytes = 0;
    let mut payload = String::new();
    let mut error = false;
    // Also dispatch a final event at EOF. Some compatible gateways omit
    // the blank line after [DONE]. EOF alone is never a completion marker.
    for (n, line) in reader.lines().chain(std::iter::once(Ok(String::new()))).enumerate() {
        let line = line.map_err(|_| "读取流式响应失败")?;
        let line = if n == 0 { line.trim_start_matches('\u{feff}') } else { &line };
        if !line.is_empty() {
            let (field, value) = line.split_once(':').unwrap_or((line, ""));
            let value = value.strip_prefix(' ').unwrap_or(value);
            match field {
                "data" => {
                    if !payload.is_empty() {
                        payload.push('\n');
                    }
                    payload.push_str(value);
                }
                "event" => error = value.trim() == "error",
                _ => (),
            }
            continue;
        }
        if error {
            return Err(t("服务端中断了回复").into());
        }
        let data = payload.trim();
        if !data.is_empty() {
            let finished = decode(data, usage, &mut bytes, &mut emit)?;
            if finished {
                if bytes > 0 {
                    return Ok(());
                }
                break;
            }
        }
        payload.clear();
    }
    Err(t("回复不完整，可关闭流式输出后重试").into())
}

fn decode(data: &str, usage: &mut Usage, bytes: &mut usize, emit: &mut impl FnMut(String) -> bool) -> Result<bool, String> {
    let done = data == "[DONE]" || data.ends_with("\n[DONE]");
    let data = if done { data.strip_suffix("[DONE]").unwrap_or(data) } else { data };
    let mut terminal = false;
    // Accept adjacent complete JSON values as used by gateways that omit
    // blank separators. Invalid or truncated JSON is never skipped.
    for value in serde_json::Deserializer::from_str(data).into_iter::<Value>() {
        let v = value.map_err(|_| "模型返回的事件格式无效")?;
        usage.read(&v);
        if v.get("error").is_some_and(|v| !v.is_null())
            || matches!(v.pointer("/choices/0/finish_reason").and_then(Value::as_str), Some("length" | "content_filter"))
            || matches!(v.pointer("/delta/stop_reason").and_then(Value::as_str), Some("max_tokens" | "refusal"))
            || matches!(v.pointer("/response/status").and_then(Value::as_str), Some("failed" | "incomplete" | "cancelled"))
            || matches!(v["type"].as_str(), Some("error" | "response.failed" | "response.incomplete" | "response.cancelled"))
        {
            return Err(t("服务端中断了回复").into());
        }
        if matches!(v["type"].as_str(), Some("message_stop" | "response.completed")) {
            terminal = true;
            continue;
        }
        let text = v
            .pointer("/choices/0/delta/content")
            .or_else(|| v.pointer("/delta/text"))
            .or_else(|| if v["type"] == "response.output_text.delta" { v.get("delta") } else { None })
            .and_then(Value::as_str)
            .unwrap_or("");
        if !text.is_empty() {
            if terminal {
                return Err("模型返回的事件格式无效".into());
            }
            *bytes += text.len();
            if *bytes > 256 * 1024 {
                return Err(t("响应超过 256 KiB").into());
            }
            if !emit(text.into()) {
                return Err(t("已取消").into());
            }
        }
    }
    Ok(terminal || done)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::studio::{Profile, Wire};
    use std::io::{BufReader, Read, Write};
    #[test]
    fn multiline_utf8_sse_on_each_wire_consumes_each_delta_once() {
        for (wire, chunk, end) in [
            (Wire::Chat, "{\"choices\":\r\ndata: [{\"delta\":{\"content\":\"温度\"}}]}", "[DONE]"),
            (
                Wire::Responses,
                "{\"type\":\"response.output_text.delta\",\r\ndata: \"delta\":\"温度\"}",
                "{\"type\":\"response.completed\"}",
            ),
            (
                Wire::Messages,
                "{\"type\":\"content_block_delta\",\r\ndata:\"delta\":{\"text\":\"温度\"}}",
                "{\"type\":\"message_stop\"}",
            ),
        ] {
            let body = format!("\u{feff}: ping\r\n\r\nevent: message\r\ndata: {chunk}\r\n\r\ndata:\r\n\r\ndata: {chunk}\r\n\r\ndata: {end}");
            let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
            let mut profile = Profile::custom(wire, format!("http://{}/v1/models/", listener.local_addr().unwrap()), "fixture".into(), "fixture-only".into());
            profile.stream = true;
            let server = std::thread::spawn(move || {
                let (mut peer, _) = listener.accept().unwrap();
                let mut r = BufReader::new(peer.try_clone().unwrap());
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
                }
                let mut b = vec![0; len];
                r.read_exact(&mut b).unwrap();
                assert_eq!(serde_json::from_slice::<Value>(&b).unwrap()["stream"], true);
                write!(
                    peer,
                    "HTTP/1.1 200 OK\r\nContent-Type: Text/Event-Stream; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                )
                .unwrap();
            });
            let mut chunks = Vec::new();
            profile
                .request("mock", false, |part| {
                    chunks.push(part);
                    true
                })
                .unwrap();
            assert_eq!(chunks, ["温度", "温度"]);
            server.join().unwrap();
        }
    }

    #[test]
    fn malformed_completion_oversize_and_cancellation_never_pass() {
        let part = "data: {\"delta\":{\"text\":\"x\"}}\n";
        for end in [
            "",
            "data: {broken}\n\n",
            "event: error\ndata: {}\n\n",
            "data: {\"type\":\"response.completed\",\"response\":{\"status\":\"incomplete\"}}\n\n",
        ] {
            let s = format!("{part}\n{end}");
            assert!(receive(s.as_bytes(), &mut Usage::default(), |_| true).is_err());
        }
        let mut text = String::new();
        let adjacent = format!("{part}{part}data: [DONE]\n");
        receive(adjacent.as_bytes(), &mut Usage::default(), |piece| {
            text.push_str(&piece);
            true
        })
        .unwrap();
        assert_eq!(text, "xx");
        let answer = format!("{part}\ndata: [DONE]\n\n");
        assert!(receive(answer.as_bytes(), &mut Usage::default(), |_| false).is_err());
        let large = format!("data: {{\"delta\":{{\"text\":\"{}\"}}}}\n\ndata: [DONE]\n", "a".repeat(256 * 1024 + 1));
        assert!(receive(large.as_bytes(), &mut Usage::default(), |_| true).is_err());
        assert!(!event_stream("text/event-streaming"));
    }
}
