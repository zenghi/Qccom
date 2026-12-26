//! Model API requests. No project contents, previous answers or machine state
//! are added behind the user's back. Credentials stay bound to the configured origin.
pub(super) mod agent;
use super::*;
use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Read};
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize, Default)]
pub(crate) enum Wire {
    #[default]
    Chat,
    Responses,
    Messages,
}
pub(super) type Provider = (&'static str, &'static str, &'static str, Wire);
use Wire::*;
pub(super) const PROVIDERS: &[Provider] = &[
    ("DeepSeek", "https://api.deepseek.com", "deepseek-chat", Chat),
    ("OpenAI", "https://api.openai.com/v1", "gpt-4.1-mini", Responses),
    ("Anthropic Claude", "https://api.anthropic.com/v1", "claude-sonnet-4-5", Messages),
    ("Google Gemini", "https://generativelanguage.googleapis.com/v1beta/openai", "gemini-2.5-flash", Chat),
    ("阿里云 · 千问", "https://dashscope.aliyuncs.com/compatible-mode/v1", "qwen-plus", Chat),
    ("智谱 GLM", "https://open.bigmodel.cn/api/paas/v4", "glm-4-flash", Chat),
    ("Kimi · 月之暗面", "https://api.moonshot.cn/v1", "moonshot-v1-8k", Chat),
    ("豆包 · 火山方舟", "https://ark.cn-beijing.volces.com/api/v3", "doubao-seed-1-6-250615", Chat),
    ("MiniMax", "https://api.minimaxi.com/v1", "MiniMax-M2", Chat),
    ("硅基流动", "https://api.siliconflow.cn/v1", "deepseek-ai/DeepSeek-V3", Chat),
    ("腾讯混元", "https://api.hunyuan.cloud.tencent.com/v1", "hunyuan-turbos-latest", Chat),
    ("百度千帆", "https://qianfan.baidubce.com/v2", "ernie-4.5-turbo-128k", Chat),
    ("讯飞星火", "https://spark-api-open.xf-yun.com/v1", "generalv3.5", Chat),
    ("Z.AI", "https://api.z.ai/api/paas/v4", "glm-4.5", Chat),
    ("xAI · Grok", "https://api.x.ai/v1", "grok-4", Chat),
    ("OpenRouter", "https://openrouter.ai/api/v1", "openai/gpt-4.1-mini", Chat),
    ("Mistral", "https://api.mistral.ai/v1", "mistral-small-latest", Chat),
    ("Groq", "https://api.groq.com/openai/v1", "llama-3.3-70b-versatile", Chat),
    ("Cohere", "https://api.cohere.com/compatibility/v1", "command-a-03-2025", Chat),
    ("Together", "https://api.together.xyz/v1", "meta-llama/Llama-3.3-70B-Instruct-Turbo", Chat),
    ("Ollama", "http://127.0.0.1:11434/v1", "qwen3:8b", Chat),
    ("LM Studio", "http://127.0.0.1:1234/v1", "local-model", Chat),
    ("vLLM / llama.cpp", "http://127.0.0.1:8000/v1", "", Chat),
    ("自定义 · Chat Completions", "", "", Chat),
    ("自定义 · Responses", "", "", Responses),
    ("自定义 · Anthropic", "", "", Messages),
];
#[derive(Clone, Serialize, Deserialize)]
pub(super) struct Profile {
    pub name: String,
    pub base: String,
    pub model: String,
    #[serde(skip)]
    pub key: String,
    #[serde(default)]
    sealed: Vec<u8>,
    #[serde(default)]
    pub stream: bool,
}
impl Default for Profile {
    fn default() -> Self {
        Self::preset(0)
    }
}
impl Profile {
    pub fn custom(wire: Wire, base: String, model: String, key: String) -> Self {
        let name = PROVIDERS.iter().find(|p| p.1.is_empty() && p.3 == wire).expect("custom protocol").0;
        Self {
            name: name.into(),
            base,
            model,
            key,
            stream: false,
            sealed: Vec::new(),
        }
    }
    pub fn preset(i: usize) -> Self {
        let (name, base, model, _) = PROVIDERS[i];
        Self {
            name: name.into(),
            base: base.into(),
            model: model.into(),
            key: String::new(),
            sealed: vec![],
            stream: true,
        }
    }
    pub fn provider(&self) -> Provider {
        PROVIDERS.iter().find(|p| p.0 == self.name).copied().unwrap_or(PROVIDERS[0])
    }
    fn config_path() -> PathBuf {
        crate::data_dir().join("studio").join("provider.json")
    }
    pub fn load() -> Self {
        let Some(mut p) = std::fs::read(Self::config_path()).ok().and_then(|v| serde_json::from_slice::<Self>(&v).ok()) else {
            return Self::default();
        };
        let (name, base, _, _) = p.provider();
        if name != p.name || !base.is_empty() && base != p.base {
            return Self::default();
        }
        #[cfg(windows)]
        if !p.sealed.is_empty() {
            if let Ok(bytes) = mqtt_ui::dpapi(&p.sealed, false) {
                if let Ok((id, host, key)) = serde_json::from_slice::<(String, String, String)>(&bytes) {
                    if id == p.name && host == p.base {
                        p.key = key
                    }
                }
            }
        }
        p.sealed.clear();
        p
    }
    pub fn save(&self, remember: bool) -> Result<(), String> {
        self.validate_address()?;
        let mut p = self.clone();
        p.sealed.clear();
        if remember && !p.key.is_empty() {
            #[cfg(windows)]
            {
                p.sealed = mqtt_ui::dpapi(&serde_json::to_vec(&(&p.name, &p.base, &p.key)).map_err(|e| e.to_string())?, true)?;
            }
            #[cfg(not(windows))]
            return Err("当前平台仅支持本次会话使用密钥".into());
        }
        crate::history::save_file(&Self::config_path(), &serde_json::to_vec(&p).map_err(|e| e.to_string())?)
    }
    pub fn forget(&mut self) -> Result<(), String> {
        self.change_host();
        // Always clear a saved key, even if the URL is currently half edited.
        let mut disk = Self::load();
        disk.change_host();
        disk.save(false)
    }
    pub fn change_host(&mut self) {
        self.key.clear();
        self.sealed.clear();
    }
    pub(super) fn validate_address(&self) -> Result<bool, String> {
        let address = self.base.trim_end_matches('/');
        let (protocol, path) = address.split_once("://").ok_or("请填写有效的 API 根地址")?;
        let authority = path.split('/').next().unwrap_or_default();
        let host = authority
            .strip_prefix("[::1]")
            .map(|s| ("::1", s))
            .unwrap_or_else(|| authority.split_once(':').map_or((authority, ""), |(n, _)| (n, &authority[n.len()..])));
        let local = matches!(host.0, "127.0.0.1" | "localhost" | "::1");
        if host.0.is_empty()
            || !local && !host.0.bytes().all(|c| c.is_ascii_alphanumeric() || matches!(c, b'.' | b'-'))
            || !host.1.is_empty() && !host.1.strip_prefix(':').is_some_and(|v| v.parse::<u16>().is_ok_and(|p| p > 0))
            || !(protocol == "https" || protocol == "http" && local)
            || address.contains(['#', '?', '@', '\\'])
            || address.chars().any(|c| c.is_whitespace() || c.is_control())
        {
            return Err("请使用 HTTPS，只有本机接口可以使用 HTTP".into());
        }
        if !self.key.is_empty() && (address.contains(&self.key) || self.model.contains(&self.key)) {
            return Err("API Key 只能填入密钥框".into());
        }
        Ok(local)
    }
    pub(super) fn validate(&self, list: bool) -> Result<(), String> {
        let local = self.validate_address()?;
        if !local && self.key.trim().is_empty() {
            return Err("请填写 API Key".into());
        }
        if self.key.bytes().any(|c| !(33..=126).contains(&c)) {
            return Err("密钥包含空格或无效字符".into());
        }
        if !list && self.model.trim().is_empty() {
            return Err("请填写模型或部署 ID".into());
        }
        Ok(())
    }
    pub(super) fn endpoint(&self, list: bool) -> String {
        let suffix = if list {
            "/models"
        } else {
            match self.provider().3 {
                Chat => "/chat/completions",
                Responses => "/responses",
                Messages => "/messages",
            }
        };
        let base = self.base.trim_end_matches('/');
        let root = ["/chat/completions", "/responses", "/messages"].iter().find_map(|s| base.strip_suffix(s)).unwrap_or(base);
        format!("{root}{suffix}")
    }
    pub(super) fn body(&self, prompt: &str) -> Value {
        let model = self.model.trim();
        let stream = self.stream;
        match self.provider().3 {
            Chat => json!({"model":model,"messages":[{"role":"user","content":prompt}],"stream":stream}),
            Responses => json!({"model":model,"input":prompt,"stream":stream,"store":false}),
            Messages => json!({"model":model,"max_tokens":4096,"messages":[{"role":"user","content":prompt}],"stream":stream}),
        }
    }
    #[cfg(test)]
    pub fn request(&self, prompt: &str, list: bool, emit: impl FnMut(String) -> bool) -> Result<Vec<String>, String> {
        self.perform(prompt, list, None, &mut Usage::default(), emit)
    }
    pub(super) fn connection(&self, list: bool) -> Result<ureq::Request, String> {
        let url = self.endpoint(list);
        #[allow(unused_mut)]
        let mut builder = ureq::AgentBuilder::new()
            .redirects(0)
            .timeout(Duration::from_secs(90))
            .timeout_connect(Duration::from_secs(12))
            .try_proxy_from_env(crate::api::use_proxy(&url));
        #[cfg(windows)]
        {
            builder = builder.tls_connector(std::sync::Arc::new(native_tls::TlsConnector::new().map_err(|_| "系统 TLS 初始化失败")?));
        }
        let mut req = builder.build().request(if list { "GET" } else { "POST" }, &url).set("Content-Type", "application/json");
        if self.provider().3 == Messages {
            req = req.set("anthropic-version", "2023-06-01").set("x-api-key", &self.key);
        } else if !self.key.is_empty() {
            req = req.set("Authorization", &format!("Bearer {}", self.key));
        }
        Ok(req)
    }
    pub fn perform(&self, prompt: &str, list: bool, probe: Option<Probe>, usage: &mut Usage, mut emit: impl FnMut(String) -> bool) -> Result<Vec<String>, String> {
        self.validate(list)?;
        let req = self.connection(list)?;
        let res = if list {
            req.call()
        } else {
            let mut b = self.body(prompt);
            if probe == Some(Probe::Tool) {
                add_probe(&mut b, self.provider().3);
            }
            req.send_string(&b.to_string())
        };
        let res = checked_response(res)?;
        let stream = res.header("Content-Type").is_some_and(|s| s.starts_with("text/event-stream"));
        // Tool probes explicitly request one non-streaming no-op. Some
        // gateways ignore stream=false and always send assistant text as SSE.
        // A completed text stream cannot attest a structured tool call.
        if probe == Some(Probe::Tool) && stream {
            return Err("服务返回了流式内容，未确认结构化工具调用".into());
        }
        if probe == Some(Probe::Stream) && !stream {
            return Err("服务返回了普通响应，未确认流式支持".into());
        }
        let mut reader = BufReader::new(res.into_reader().take(4 * 1024 * 1024 + 1));
        if !list && stream {
            let mut bytes = 0;
            let mut finished = false;
            for line in reader.lines() {
                let line = line.map_err(|_| "读取流式响应失败")?;
                let Some(data) = line.strip_prefix("data:").map(str::trim) else { continue };
                if data == "[DONE]" {
                    finished = true;
                    break;
                }
                let v: Value = serde_json::from_str(data).map_err(|_| "模型返回的事件格式无效")?;
                usage.read(&v);
                if v.get("error").is_some_and(|v| !v.is_null())
                    || matches!(v.pointer("/choices/0/finish_reason").and_then(Value::as_str), Some("length" | "content_filter"))
                    || matches!(v.pointer("/delta/stop_reason").and_then(Value::as_str), Some("max_tokens" | "refusal"))
                    || matches!(v["type"].as_str(), Some("error" | "response.failed" | "response.incomplete"))
                {
                    return Err("服务端中断了回复".into());
                }
                if matches!(v["type"].as_str(), Some("message_stop" | "response.completed")) {
                    finished = true;
                    break;
                }
                let text = v
                    .pointer("/choices/0/delta/content")
                    .or_else(|| v.pointer("/delta/text"))
                    .or_else(|| if v["type"] == "response.output_text.delta" { v.get("delta") } else { None })
                    .and_then(Value::as_str)
                    .unwrap_or("");
                if !text.is_empty() {
                    bytes += text.len();
                    if bytes > 256 * 1024 {
                        return Err("响应超过 256 KiB".into());
                    }
                    if !emit(text.into()) {
                        return Err("已取消".into());
                    }
                }
            }
            if bytes == 0 || !finished {
                return Err("回复不完整，可关闭流式输出后重试".into());
            }
        } else {
            let mut bytes = Vec::new();
            reader.read_to_end(&mut bytes).map_err(|_| "读取失败")?;
            if bytes.len() > 4 * 1024 * 1024 {
                return Err("响应过大".into());
            }
            let data: Value = serde_json::from_slice(&bytes).map_err(|_| "服务没有返回有效 JSON")?;
            if data.get("error").is_some_and(|e| !e.is_null())
                || matches!(data["status"].as_str(), Some("failed" | "incomplete" | "cancelled"))
                || matches!(data.pointer("/choices/0/finish_reason").and_then(Value::as_str), Some("length" | "content_filter"))
                || matches!(data["stop_reason"].as_str(), Some("max_tokens" | "refusal"))
            {
                return Err("回复不完整，未采纳任何操作".into());
            }
            usage.read(&data);
            if probe == Some(Probe::Tool) {
                return if confirms_probe(&data, self.provider().3) {
                    Ok(Vec::new())
                } else {
                    Err("服务未返回指定的结构化工具调用".into())
                };
            }
            if list {
                let names: Vec<_> = data["data"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|v| v["id"].as_str())
                    .filter(|s| s.len() <= 160)
                    .take(1024)
                    .map(str::to_owned)
                    .collect();
                if names.is_empty() {
                    return Err("服务没有提供模型列表，可手填部署 ID".into());
                }
                return Ok(names);
            }
            let text = match self.provider().3 {
                Chat => data.pointer("/choices/0/message/content").and_then(Value::as_str).unwrap_or("").to_owned(),
                Messages => texts(&data["content"]),
                Responses => data["output"].as_array().into_iter().flatten().map(|v| texts(&v["content"])).collect::<String>(),
            };
            if text.is_empty() || text.len() > 256 * 1024 {
                return Err("回复为空或超过 256 KiB".into());
            }
            if !emit(text) {
                return Err("已取消".into());
            }
        }
        Ok(Vec::new())
    }
}
fn checked_response(res: Result<ureq::Response, ureq::Error>) -> Result<ureq::Response, String> {
    match res {
        Ok(r) if (200..300).contains(&r.status()) => Ok(r),
        Ok(r) | Err(ureq::Error::Status(_, r)) => {
            let msg = match r.status() {
                401 | 403 => "密钥或账户权限无效，请检查模型权限",
                429 => "限流或余额不足，请稍后手动重试",
                408 | 504 => "模型请求超时，请稍后重试",
                300..=399 => "服务返回重定向，已阻止转发鉴权信息",
                404 => "接口或模型不存在，请检查基础地址和模型 ID",
                500..=599 => "模型服务异常，草稿已保留",
                _ => "请检查服务地址、模型和请求格式",
            };
            Err(format!("HTTP {} · {msg}", r.status()))
        }
        Err(ureq::Error::Transport(e)) if e.to_string().to_ascii_lowercase().contains("timed out") => Err("连接超时，草稿已保留".into()),
        Err(_) => Err("无法连接模型服务，请检查网络、代理和证书".into()),
    }
}
fn texts(v: &Value) -> String {
    v.as_array().into_iter().flatten().filter_map(|x| x["text"].as_str()).collect::<Vec<_>>().join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn no_cross_origin_credentials() {
        for i in 0..PROVIDERS.len() {
            let mut p = Profile::preset(i);
            p.key = "secret-api-key".into();
            if !p.base.is_empty() {
                assert!(p.validate(true).is_ok(), "{i}")
            }
            assert!(!serde_json::to_string(&p).unwrap().contains("secret-api-key"));
            p.change_host();
            assert!(p.key.is_empty());
            for addr in [
                "http://localhost:8@other.org",
                "http://localhost.evil",
                "http://127.0.0.1:8.xyz",
                "http://[::1]x",
                "https://bad\\@name",
                "https://h:1#frag",
                "http://host",
            ] {
                p.base = addr.into();
                p.key = "test".into();
                assert!(p.validate(false).is_err(), "{addr}")
            }
        }
    }
    #[test]
    fn keys_are_never_part_of_saved_urls_or_redirected() {
        use std::{io::Write, net::TcpListener};
        let mut p = Profile::preset(0);
        p.key = "sample-secret".into();
        for s in ["https://site.invalid/?key=value", "https://a:b@site.invalid", "https://site.invalid/sample-secret"] {
            p.base = s.into();
            assert!(p.validate_address().is_err());
        }
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let other = TcpListener::bind("127.0.0.1:0").unwrap();
        let destination = other.local_addr().unwrap();
        p.base = format!("http://{}", listener.local_addr().unwrap());
        let task = std::thread::spawn(move || {
            let (mut socket, _) = listener.accept().unwrap();
            let mut reader = BufReader::new(socket.try_clone().unwrap());
            loop {
                let mut line = String::new();
                if reader.read_line(&mut line).unwrap() == 0 || line == "\r\n" {
                    break;
                }
            }
            write!(
                socket,
                "HTTP/1.1 307 Temporary Redirect\r\nLocation: http://{destination}/models\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
            )
            .unwrap();
        });
        assert!(p.request("", true, |_| true).unwrap_err().contains("307"));
        task.join().unwrap();
        other.set_nonblocking(true).unwrap();
        assert_eq!(other.accept().unwrap_err().kind(), std::io::ErrorKind::WouldBlock);
    }
    #[test]
    fn protocols_and_streaming() {
        use std::{io::Write, net::TcpListener};
        for (i, res, answer) in [
            (0, "data: {\"choices\":[{\"delta\":{\"content\":\"hello\"}}]}\n\ndata: [DONE]\n\n", "hello"),
            (1, "{\"output\":[{\"content\":[{\"text\":\"OK\"}]}]}", "OK"),
            (2, "{\"content\":[{\"text\":\"收到\"}]}", "收到"),
        ] {
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            let mut p = Profile::preset(i);
            p.base = format!("http://{}", listener.local_addr().unwrap());
            p.key = "test-secret".into();
            let expected = p.endpoint(false);
            let task = std::thread::spawn(move || {
                let (mut socket, _) = listener.accept().unwrap();
                let mut r = BufReader::new(socket.try_clone().unwrap());
                let mut head = String::new();
                let mut n = 0;
                loop {
                    let mut s = String::new();
                    r.read_line(&mut s).unwrap();
                    if s == "\r\n" || s.is_empty() {
                        break;
                    }
                    if let Some((k, v)) = s.split_once(':') {
                        if k.eq_ignore_ascii_case("content-length") {
                            n = v.trim().parse::<usize>().unwrap()
                        }
                    }
                    head += &s;
                }
                let mut buf = vec![0; n];
                r.read_exact(&mut buf).unwrap();
                assert!(head.contains(expected.split_once("://").unwrap().1.split_once('/').unwrap().1));
                assert!(head.contains("test-secret"));
                assert!(String::from_utf8(buf).unwrap().contains("test-prompt"));
                let mime = if i == 0 { "text/event-stream" } else { "application/json" };
                write!(socket, "HTTP/1.1 200 OK\r\nContent-Type: {mime}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{res}", res.len()).unwrap()
            });
            let mut out = String::new();
            p.request("test-prompt", false, |t| {
                out += &t;
                true
            })
            .unwrap();
            task.join().unwrap();
            assert_eq!(out, answer)
        }
    }
}

#[derive(Default, Debug, Clone, PartialEq)]
pub(super) struct Usage {
    pub input: Option<u64>,
    pub output: Option<u64>,
    pub total: Option<u64>,
}
impl Usage {
    fn read(&mut self, value: &Value) {
        let Some(v) = value.get("usage").or_else(|| value.pointer("/response/usage")).or_else(|| value.pointer("/message/usage")) else {
            return;
        };
        let fetch = |a: &str, b: &str| v[a].as_u64().or_else(|| v[b].as_u64());
        self.input = fetch("input_tokens", "prompt_tokens").or(self.input);
        self.output = fetch("output_tokens", "completion_tokens").or(self.output);
        self.total = v["total_tokens"].as_u64().or_else(|| self.input?.checked_add(self.output?)).or(self.total);
    }
    pub fn label(&self) -> String {
        let n = |v: Option<u64>| v.map_or_else(|| "—".to_owned(), |v| v.to_string());
        format!("输入 {}  ·  输出 {}  ·  合计 {} tokens", n(self.input), n(self.output), n(self.total))
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) enum Probe {
    Text,
    Stream,
    Tool,
}
fn add_probe(b: &mut Value, wire: Wire) {
    let schema = json!({"type":"object","properties":{},"required":[],"additionalProperties":false});
    let func = json!({"name":"qccom_ping","description":"Report compatibility only. No side effects.","parameters":schema});
    match wire {
        Chat => {
            b["tools"] = json!([{"type":"function","function":func}]);
            b["tool_choice"] = json!({"type":"function","function":{"name":"qccom_ping"}});
        }
        Messages => {
            b["tools"] = json!([{"name":"qccom_ping","description":"Compatibility check","input_schema":schema}]);
            b["tool_choice"] = json!({"type":"tool","name":"qccom_ping"});
        }
        Responses => {
            let mut f = func;
            f["type"] = json!("function");
            b["tools"] = json!([f]);
            b["tool_choice"] = json!({"type":"function","name":"qccom_ping"});
        }
    }
}
fn confirms_probe(v: &Value, wire: Wire) -> bool {
    match wire {
        Chat => v.pointer("/choices/0/message/tool_calls/0/function/name").is_some_and(|v| v == "qccom_ping"),
        Responses => v["output"].as_array().is_some_and(|a| a.iter().any(|r| r["type"] == "function_call" && r["name"] == "qccom_ping")),
        Messages => v["content"].as_array().is_some_and(|a| a.iter().any(|r| r["type"] == "tool_use" && r["name"] == "qccom_ping")),
    }
}
#[derive(Default)]
pub(super) struct Probes {
    binding: (String, String, String),
    result: [Option<Result<(), String>>; 3],
    running: Option<(Probe, Receiver<Result<(), String>>)>,
}
impl Probes {
    pub fn unsupported(&self, p: &Profile, kind: Probe) -> bool {
        self.binding.0 == p.name && self.binding.1 == p.endpoint(false) && self.binding.2 == p.model && matches!(self.result[kind as usize], Some(Err(_)))
    }
    pub fn poll(&mut self, ctx: &egui::Context) {
        let Some((what, inbox)) = &self.running else { return };
        match inbox.try_recv() {
            Err(mpsc::TryRecvError::Empty) => {
                ctx.request_repaint_after(Duration::from_millis(150));
                return;
            }
            Ok(ans) => self.result[*what as usize] = Some(ans),
            Err(_) => self.result[*what as usize] = Some(Err("检测已中断".into())),
        }
        self.running = None;
    }
    pub fn ui(&mut self, ui: &mut egui::Ui, p: &Profile, local_only: bool) {
        let key = (p.name.clone(), p.endpoint(false), p.model.clone());
        if key != self.binding {
            *self = Self { binding: key, ..Default::default() };
        }
        ui.collapsing(t("能力检测 · 可能产生费用"), |ui| {
            ui.weak(t("每次点击仅发送一个固定测试请求。工具探测使用空操作，不发送工程内容。"));
            if self.running.is_some() && ui.button(t("停止检测")).clicked() {
                self.running = None;
            }
            for (probe, label) in [(Probe::Text, "文本对话"), (Probe::Stream, "流式输出"), (Probe::Tool, "工具调用")] {
                ui.horizontal_wrapped(|ui| {
                    let slot = &mut self.result[probe as usize];
                    if ui.add_enabled(self.running.is_none(), egui::Button::new(t(label))).clicked() {
                        *slot = None;
                        if local_only && p.validate_address() != Ok(true) {
                            *slot = Some(Err("此工程只允许本机请求".into()));
                            return;
                        }
                        let (tx, rx) = mpsc::channel();
                        self.running = Some((probe, rx));
                        let mut p = p.clone();
                        p.stream = probe == Probe::Stream;
                        std::thread::spawn(move || {
                            let prompt = if probe == Probe::Tool { "Call qccom_ping once." } else { "Reply OK." };
                            let r = p.perform(prompt, false, Some(probe), &mut Usage::default(), |_| true).map(|_| ());
                            let _ = tx.send(r);
                        });
                    }
                    if self.running.as_ref().is_some_and(|(id, _)| probe == *id) {
                        ui.spinner();
                    } else {
                        match slot {
                            None => ui.weak(t("未检测")),
                            Some(Ok(())) => ui.colored_label(OK(), t("已通过")),
                            Some(Err(s)) => ui.colored_label(WARN(), s.as_str()),
                        };
                    }
                });
            }
        });
    }
}

#[cfg(test)]
mod capabilities {
    use super::*;
    #[test]
    fn usage_and_tool_reply_are_protocol_specific() {
        let mut usage = Usage::default();
        usage.read(&json!({"message":{"usage":{"input_tokens":12,"output_tokens":1}}}));
        usage.read(&json!({"usage":{"output_tokens":18}}));
        assert_eq!(usage.total, Some(30));
        usage.read(&json!({"response":{"usage":{"input_tokens":4,"output_tokens":8,"total_tokens":12}}}));
        assert_eq!(usage.total, Some(12));
        for wire in [Chat, Messages, Responses] {
            let mut b = json!({});
            add_probe(&mut b, wire);
            assert!(!confirms_probe(&b, wire));
        }
        assert!(confirms_probe(&json!({"content":[{"type":"tool_use","name":"qccom_ping"}]}), Messages));
        assert!(confirms_probe(&json!({"output":[{"type":"function_call","name":"qccom_ping"}]}), Responses));
        assert!(confirms_probe(&json!({"choices":[{"message":{"tool_calls":[{"function":{"name":"qccom_ping"}}]}}]}), Chat));
    }
    #[test]
    fn text_only_sse_cannot_pass_a_tool_probe() {
        use std::{io::Write, net::TcpListener};
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let server = std::thread::spawn(move || {
            for _ in 0..3 {
                let (mut peer, _) = listener.accept().unwrap();
                let mut r = BufReader::new(peer.try_clone().unwrap());
                let mut len = 0;
                loop {
                    let mut line = String::new();
                    if r.read_line(&mut line).unwrap() == 0 || line == "\r\n" {
                        break;
                    }
                    if let Some((name, n)) = line.split_once(':') {
                        if name.eq_ignore_ascii_case("content-length") {
                            len = n.trim().parse().unwrap();
                        }
                    }
                }
                let mut body = vec![0; len];
                r.read_exact(&mut body).unwrap();
                let req: Value = serde_json::from_slice(&body).unwrap();
                assert_eq!(req["stream"], false);
                assert!(req["tools"].to_string().contains("qccom_ping"));
                let res = "data: {\"choices\":[{\"delta\":{\"content\":\"qccom_ping\"}}]}\n\ndata: [DONE]\n\n";
                write!(
                    peer,
                    "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{res}",
                    res.len()
                )
                .unwrap();
            }
        });
        for wire in [Chat, Messages, Responses] {
            let p = Profile::custom(wire, url.clone(), "model".into(), "mock-api-key".into());
            let result = p.perform("Call qccom_ping once.", false, Some(Probe::Tool), &mut Usage::default(), |_| {
                panic!("text from a probe reached the assistant")
            });
            assert!(result.unwrap_err().contains("未确认结构化工具调用"));
        }
        server.join().unwrap();
    }
    #[test]
    fn no_silent_retry_and_no_partial_plan_after_auth_rate_limit_or_broken_stream() {
        use std::{io::Write, net::TcpListener};
        for (status, expect) in [(401, "密钥"), (429, "限流"), (504, "超时"), (200, "不完整"), (201, "已取消")] {
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            let mut p = Profile::default();
            p.base = format!("http://{}", listener.local_addr().unwrap());
            let th = std::thread::spawn(move || {
                let (mut s, _) = listener.accept().unwrap();
                let mut reader = BufReader::new(s.try_clone().unwrap());
                let mut n = 0;
                loop {
                    let mut line = String::new();
                    if reader.read_line(&mut line).unwrap() == 0 || line == "\r\n" {
                        break;
                    }
                    if let Some((k, v)) = line.split_once(':') {
                        if k.eq_ignore_ascii_case("content-length") {
                            n = v.trim().parse().unwrap();
                        }
                    }
                }
                reader.read_exact(&mut vec![0; n]).unwrap();
                let body = "data: {\"choices\":[{\"delta\":{\"content\":\"answer\"}}]}\n\n";
                write!(
                    s,
                    "HTTP/1.1 {status} Test\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                )
                .unwrap();
            });
            assert!(p.request("diagnose", false, |_| status != 201).unwrap_err().contains(expect));
            th.join().unwrap();
        }
    }
}
