//! Model API requests. No project contents, previous answers or machine state
//! are added behind the user's back. Credentials stay bound to the configured origin.
mod accounts;
pub(super) mod agent;
pub(super) mod pilot;
mod stream;
use super::*;
pub(super) use accounts::Accounts;
use serde_json::{json, Value};
#[cfg(test)]
use std::io::BufRead;
use std::io::{BufReader, Read};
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
    ("阶跃星辰 · StepFun", "https://api.stepfun.com/v1", "step-5", Chat),
    ("ZenMux", "https://zenmux.ai/api/v1", "inclusionai/ling-3.2-flash", Chat),
    ("OpenRouter", "https://openrouter.ai/api/v1", "openai/gpt-4.1-mini", Chat),
    ("Mistral", "https://api.mistral.ai/v1", "mistral-small-latest", Chat),
    ("Groq", "https://api.groq.com/openai/v1", "llama-3.3-70b-versatile", Chat),
    ("Cohere", "https://api.cohere.com/compatibility/v1", "command-a-03-2025", Chat),
    ("Together", "https://api.together.xyz/v1", "meta-llama/Llama-3.3-70B-Instruct-Turbo", Chat),
    ("Cerebras", "https://api.cerebras.ai/v1", "gpt-oss-120b", Chat),
    ("SambaNova", "https://api.sambanova.ai/v1", "gpt-oss-120b", Chat),
    ("Fireworks AI", "https://api.fireworks.ai/inference/v1", "accounts/fireworks/models/glm-5p3-flash", Chat),
    ("Hugging Face Router", "https://router.huggingface.co/v1", "Qwen/Qwen3-Coder-30B-A3B-Instruct", Chat),
    ("NVIDIA NIM", "https://integrate.api.nvidia.com/v1", "nvidia/nemotron-3.5-lightning-30b-a3b", Chat),
    ("Novita AI", "https://api.novita.ai/openai/v1", "qwen/qwen3.5-27b", Chat),
    ("DeepInfra", "https://api.deepinfra.com/v1/openai", "Qwen/Qwen3-32B", Chat),
    ("ModelScope · 魔搭", "https://api-inference.modelscope.cn/v1", "Qwen/Qwen3.5-35B-A3B", Chat),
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
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub quick_model: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub review_model: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub recent: Vec<String>,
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
            recent: Vec::new(),
            quick_model: String::new(),
            review_model: String::new(),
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
            recent: Vec::new(),
            quick_model: String::new(),
            review_model: String::new(),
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
        Accounts::load().0
    }
    pub fn change_host(&mut self) {
        self.key.clear();
        self.sealed.clear();
    }
    pub(super) fn validate_address(&self) -> Result<bool, String> {
        let address = self.base.trim_end_matches('/');
        let (protocol, path) = address.split_once("://").ok_or(t("请填写有效的 API 根地址"))?;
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
            return Err(t("请使用 HTTPS，只有本机接口可以使用 HTTP").into());
        }
        if !self.key.is_empty() && (address.contains(&self.key) || [&self.model, &self.quick_model, &self.review_model].iter().any(|m| m.contains(&self.key))) {
            return Err(t("API Key 只能填入密钥框").into());
        }
        Ok(local)
    }
    pub(super) fn validate(&self, list: bool) -> Result<(), String> {
        let local = self.validate_address()?;
        if !local && self.key.trim().is_empty() {
            return Err(t("请填写 API Key").into());
        }
        if self.key.bytes().any(|c| !(33..=126).contains(&c)) {
            return Err(t("密钥包含空格或无效字符").into());
        }
        if !list
            && (self.model.trim().is_empty()
                || [&self.model, &self.quick_model, &self.review_model]
                    .iter()
                    .any(|m| m.chars().count() > 256 || m.chars().any(char::is_control)))
        {
            return Err(t("请填写模型或部署 ID").into());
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
        // Normalize the path only. A valid host may itself be named
        // "responses", "messages" or "models". Never trim the authority.
        let Some((scheme, rest)) = base.split_once("://") else { return format!("{base}{suffix}") };
        let (authority, path) = rest.split_at(rest.find('/').unwrap_or(rest.len()));
        let root = ["/chat/completions", "/responses", "/messages", "/models"].iter().find_map(|s| path.strip_suffix(s)).unwrap_or(path);
        format!("{scheme}://{authority}{root}{suffix}")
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
    pub fn perform(&self, prompt: &str, list: bool, probe: Option<Probe>, usage: &mut Usage, emit: impl FnMut(String) -> bool) -> Result<Vec<String>, String> {
        self.perform_checked(prompt, list, probe, usage, emit).map_err(|e| e.message)
    }
    pub(super) fn perform_checked(&self, prompt: &str, list: bool, probe: Option<Probe>, usage: &mut Usage, mut emit: impl FnMut(String) -> bool) -> Result<Vec<String>, RequestError> {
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
        let stream = res.header("Content-Type").is_some_and(stream::event_stream);
        let mut reader = BufReader::new(res.into_reader().take(4 * 1024 * 1024 + 1));
        if !list && stream {
            // A gateway can report a temporary error in a 200 envelope.
            // Only a completed text reply proves a mismatch. Probe text is
            // never delivered to chat or interpreted as a tool invocation.
            if probe == Some(Probe::Tool) {
                stream::receive(&mut reader, usage, |_| true)?;
                return Err(RequestError::unsupported(t("服务返回了流式内容，未确认结构化工具调用")));
            }
            stream::receive(&mut reader, usage, &mut emit)?;
            if reader.get_ref().limit() == 0 && reader.buffer().is_empty() {
                return Err(t("响应过大").into());
            }
        } else {
            let mut bytes = Vec::new();
            reader.read_to_end(&mut bytes).map_err(|_| "读取失败")?;
            if bytes.len() > 4 * 1024 * 1024 {
                return Err(t("响应过大").into());
            }
            let data: Value = serde_json::from_slice(&bytes).map_err(|_| "服务没有返回有效 JSON")?;
            if data.get("error").is_some_and(|e| !e.is_null())
                || matches!(data["status"].as_str(), Some("failed" | "incomplete" | "cancelled"))
                || matches!(data.pointer("/choices/0/finish_reason").and_then(Value::as_str), Some("length" | "content_filter"))
                || matches!(data["stop_reason"].as_str(), Some("max_tokens" | "refusal"))
            {
                return Err(t("回复不完整，未采纳任何操作").into());
            }
            usage.read(&data);
            if probe == Some(Probe::Tool) {
                let wire = self.provider().3;
                if agent::Reply::confirms_probe(&data, wire) {
                    return Ok(Vec::new());
                }
                let response = match wire {
                    Chat => data.pointer("/choices/0/message").is_some_and(Value::is_object),
                    Messages => data["content"].as_array().is_some_and(|a| !a.is_empty()),
                    Responses => data["output"].as_array().is_some_and(|a| !a.is_empty()),
                };
                return if response {
                    Err(RequestError::unsupported(t("服务未返回指定的结构化工具调用")))
                } else {
                    Err(t("回复不完整，未采纳任何操作").into())
                };
            }
            if list {
                let names = listed_models(&data, &self.key);
                if names.is_empty() {
                    return Err(t("服务没有提供模型列表，可手填部署 ID").into());
                }
                return Ok(names);
            }
            let text = match self.provider().3 {
                Chat => {
                    let content = &data["choices"][0]["message"]["content"];
                    content.as_str().map(str::to_owned).unwrap_or_else(|| texts(content))
                }
                Messages => texts(&data["content"]),
                Responses => data["output"].as_array().into_iter().flatten().map(|v| texts(&v["content"])).collect::<String>(),
            };
            if text.trim().is_empty() || text.len() > 256 * 1024 {
                return Err(t("回复为空或超过 256 KiB").into());
            }
            if probe == Some(Probe::Stream) {
                return Err(RequestError::unsupported(t("服务返回了普通响应，未确认流式支持")));
            }
            if !emit(text) {
                return Err(t("已取消").into());
            }
        }
        Ok(Vec::new())
    }
}
/// Only an actual capability mismatch changes feature availability.
/// Authentication, network and rate-limit problems leave the last
/// completed probe intact and are never automatically retried.
#[derive(Debug)]
pub(super) struct RequestError {
    pub message: String,
    pub incompatible: bool,
}
impl RequestError {
    fn unsupported(reason: &str) -> Self {
        Self {
            message: reason.into(),
            incompatible: true,
        }
    }
}
impl From<String> for RequestError {
    fn from(message: String) -> Self {
        Self { message, incompatible: false }
    }
}
impl From<&str> for RequestError {
    fn from(message: &str) -> Self {
        message.to_owned().into()
    }
}

fn retry_seconds(header: &str) -> Option<u32> {
    let s = header.trim();
    if s.len() > 5 || !s.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    s.parse().ok().filter(|n| (1..=86_400).contains(n))
}

fn checked_response(res: Result<ureq::Response, ureq::Error>) -> Result<ureq::Response, String> {
    match res {
        Ok(r) if (200..300).contains(&r.status()) => Ok(r),
        Ok(r) | Err(ureq::Error::Status(_, r)) => {
            // Only display bounded delay values. Never echo gateway bodies,
            // arbitrary headers or a redirect. No request is retried here.
            if matches!(r.status(), 429 | 503) {
                if let Some(delay) = r.header("Retry-After").and_then(retry_seconds) {
                    let reason = if r.status() == 429 { t("服务限流") } else { t("服务暂不可用") };
                    return Err(format!("HTTP {} · {reason} · {}", r.status(), crate::i18n::tf("{} 秒后可手动重试", &[&delay])));
                }
            }
            let msg = match r.status() {
                401 | 403 => "密钥或账户权限无效，请检查模型权限",
                413 => "请求过大，请缩短正文或减少附件后重试",
                429 => "限流或余额不足，请稍后手动重试",
                408 | 504 => "模型请求超时，请稍后重试",
                300..=399 => "服务返回重定向，已阻止转发鉴权信息",
                404 => "接口或模型不存在，请检查基础地址和模型 ID",
                500..=599 => "模型服务异常，草稿已保留",
                _ => "请检查服务地址、模型和请求格式",
            };
            Err(format!("HTTP {} · {}", r.status(), t(msg)))
        }
        Err(ureq::Error::Transport(e)) if e.to_string().to_ascii_lowercase().contains("timed out") => Err(t("连接超时，草稿已保留").into()),
        Err(_) => Err(t("无法连接模型服务，请检查网络、代理和证书").into()),
    }
}
/// Preserve the deployment's exact ID, including case and version. A
/// display name on a standard OpenAI item is not an addressable model.
fn listed_models(data: &Value, key: &str) -> Vec<String> {
    let (items, native) = if let Some(items) = data["data"].as_array() {
        (items, false)
    } else if let Some(items) = data["models"].as_array() {
        (items, true)
    } else if let Some(items) = data.as_array() {
        (items, false)
    } else {
        return Vec::new();
    };
    let mut seen = std::collections::HashSet::new();
    items
        .iter()
        .filter_map(|v| {
            v.as_str()
                .or_else(|| v.get("id")?.as_str())
                .or_else(|| if native { v.get("model").or_else(|| v.get("name"))?.as_str() } else { None })
        })
        .filter(|id| valid_deployment(id, key) && seen.insert(*id))
        .take(1024)
        .map(str::to_owned)
        .collect()
}
pub(super) fn valid_deployment(id: &str, key: &str) -> bool {
    !id.is_empty()
        && id.trim() == id
        && id.chars().take(257).count() <= 256
        && !id.chars().any(|c| c.is_control() || matches!(c,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}'|'\u{200b}'|'\u{feff}'))
        && (key.is_empty() || !id.contains(key))
}
fn texts(v: &Value) -> String {
    v.as_array()
        .into_iter()
        .flatten()
        .filter(|x| matches!(x["type"].as_str(), None | Some("text" | "output_text")))
        .filter_map(|x| x["text"].as_str())
        .collect::<Vec<_>>()
        .join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn model_discovery_preserves_served_ids_filters_spoofing_and_deduplicates_before_limit() {
        let key = "mock-key";
        for value in [
            json!({"data":[{"id":"Ling-3.3-flash","display_name":"wrong"},{"name":"wrong"},"edge:q4"]}),
            json!({"models":[{"model":"Ling-3.3-flash","name":"wrong"},{"name":"edge:q4"}]}),
            json!(["Ling-3.3-flash",{"id":"edge:q4"},"mock-key-fake","gpt-\u{202e}4","  ","x\n","edge:q4"]),
        ] {
            assert_eq!(listed_models(&value, key), ["Ling-3.3-flash", "edge:q4"]);
        }
        let mut ids = vec![json!("same"); 1040];
        ids.push(json!("last"));
        assert_eq!(listed_models(&Value::Array(ids), key), ["same", "last"]);
        assert!(listed_models(&json!({"other":[{"id":"absent"}]}), key).is_empty());
    }
    #[test]
    fn canonical_api_paths_never_change_the_authority_even_for_single_label_services() {
        for (wire, path) in [(Chat, "/chat/completions"), (Messages, "/messages"), (Responses, "/responses")] {
            for host in [
                "https://responses",
                "https://messages",
                "https://models",
                "https://models:8833",
                "http://[::1]:8080",
                "http://localhost:1234",
            ] {
                for root in ["", "/v1", "/custom/inference/v1"] {
                    for tail in ["", "/", "/models", "/messages/", "/responses", "/chat/completions/"] {
                        let p = Profile::custom(wire, format!("{host}{root}{tail}"), "fixture".into(), "fake-key".into());
                        p.validate(false).unwrap();
                        assert_eq!(p.endpoint(false), format!("{host}{root}{path}"));
                        assert_eq!(p.endpoint(true), format!("{host}{root}/models"));
                    }
                }
            }
        }
    }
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
    b["stream"] = json!(false);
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
// The same provider may route each role to a different deployment. A
// capability only applies to the precise endpoint, credential and model.
pub(super) type ProbeId = (String, String, String, String);
type Checks = [Option<Result<(), String>>; 3];
#[derive(Default, Clone)]
pub(super) struct Probes {
    by_model: std::collections::HashMap<ProbeId, Checks>,
}
impl Probes {
    pub(super) fn identity(p: &Profile) -> ProbeId {
        (p.name.clone(), p.endpoint(false), p.model.trim().to_owned(), crate::history::store::hash_of(p.key.as_bytes()))
    }
    pub(super) fn retain_routes(&mut self, p: &Profile) {
        let (name, url, _, credential) = Self::identity(p);
        let models = [p.model.trim(), p.quick_model.trim(), p.review_model.trim()];
        self.by_model.retain(|(n, u, m, c), _| n == &name && u == &url && c == &credential && models.contains(&m.as_str()));
    }
    pub(super) fn record(&mut self, p: &Profile, kind: Probe, result: Result<(), String>) {
        self.by_model.entry(Self::identity(p)).or_default()[kind as usize] = Some(result);
    }
    pub(super) fn status(&self, p: &Profile, kind: Probe) -> Option<&Result<(), String>> {
        if self.by_model.is_empty() {
            return None;
        }
        self.by_model.get(&Self::identity(p))?[kind as usize].as_ref()
    }
    pub fn unsupported(&self, p: &Profile, kind: Probe) -> bool {
        matches!(self.status(p, kind), Some(Err(_)))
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
            assert!(!agent::Reply::confirms_probe(&b, wire));
        }
    }

    #[test]
    fn compatibility_requires_one_complete_correlated_ping_on_every_protocol() {
        for (wire, ok, path, id, args, finish) in [
            (
                Messages,
                json!({"role":"assistant","stop_reason":"tool_use","content":[{"type":"tool_use","name":"qccom_ping","input":{},"id":"t"}]}),
                "/content",
                "id",
                "/input",
                "/stop_reason",
            ),
            (
                Responses,
                json!({"status":"completed","output":[{"type":"function_call","name":"qccom_ping","call_id":"t","arguments":"{}"}]}),
                "/output",
                "call_id",
                "/arguments",
                "/status",
            ),
            (
                Chat,
                json!({"choices":[{"finish_reason":"tool_calls","message":{"role":"assistant","content":[{"type":"text","text":"ok"}],"tool_calls":[{"id":"t","type":"function","function":{"name":"qccom_ping","arguments":"{}"}}]}}]}),
                "/choices/0/message/tool_calls",
                "id",
                "/function/arguments",
                "/choices/0/finish_reason",
            ),
        ] {
            let mut variants = vec![ok.clone()];
            for case in 0..6 {
                let mut v = ok.clone();
                let calls = v.pointer_mut(path).unwrap().as_array_mut().unwrap();
                match case {
                    0 => calls[0][id] = Value::Null,
                    1 => *calls[0].pointer_mut(args).unwrap() = if wire == Messages { json!([]) } else { json!("[]") },
                    2 => *calls[0].pointer_mut(args).unwrap() = if wire == Messages { json!({"x":1}) } else { json!(r#"{"x":1}"#) },
                    3 => {
                        let mut second = calls[0].clone();
                        second[id] = json!("next");
                        calls.push(second);
                    }
                    4 => *v.pointer_mut(finish).unwrap() = json!("incomplete"),
                    _ => v["incomplete_details"] = json!({"reason":"limited"}),
                }
                variants.push(v);
            }
            let count = variants.len();
            let (mut profile, requests) = agent::tests::server(wire, variants);
            profile.stream = true;
            for n in 0..count {
                let result = profile.perform("Call qccom_ping once.", false, Some(Probe::Tool), &mut Usage::default(), |_| panic!("probe leaked text"));
                assert_eq!(result.is_ok(), n == 0, "case {n}");
            }
            let sent = requests.join().unwrap();
            assert_eq!(sent.len(), count);
            assert!(sent.iter().all(|r| r["stream"] == false && r["tools"].as_array().unwrap().len() == 1));
        }
    }
    #[test]
    fn status_200_gateway_errors_cannot_revoke_capabilities_or_reach_chat() {
        use std::{io::Write, net::TcpListener};
        for (kind, mime, payload, incompatible) in [
            (Probe::Stream, "application/json", r#"{"error":{"type":"overloaded"}}"#, false),
            (Probe::Stream, "application/json", r#"{"choices":[{"message":{"content":"OK"}}]}"#, true),
            (Probe::Tool, "application/json", "{}", false),
            (Probe::Tool, "application/json", r#"{"choices":[{"message":{"content":"OK"}}]}"#, true),
            (Probe::Tool, "text/event-stream", "event: error\ndata: {\"error\":\"busy\"}\n\n", false),
        ] {
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            let url = format!("http://{}", listener.local_addr().unwrap());
            let service = std::thread::spawn(move || {
                let (mut stream, _) = listener.accept().unwrap();
                let mut reader = BufReader::new(stream.try_clone().unwrap());
                let mut len = 0;
                loop {
                    let mut line = String::new();
                    assert!(reader.read_line(&mut line).unwrap() > 0);
                    if line == "\r\n" {
                        break;
                    }
                    if let Some((k, v)) = line.split_once(':') {
                        if k.eq_ignore_ascii_case("content-length") {
                            len = v.trim().parse::<usize>().unwrap();
                        }
                    }
                }
                reader.read_exact(&mut vec![0; len]).unwrap();
                write!(
                    stream,
                    "HTTP/1.1 200 OK\r\nContent-Type: {mime}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{payload}",
                    payload.len()
                )
                .unwrap();
            });
            let mut p = Profile::custom(Chat, url, "test".into(), "fixture".into());
            p.stream = kind == Probe::Stream;
            let err = p
                .perform_checked("probe", false, Some(kind), &mut Usage::default(), |_| panic!("probe output reached chat"))
                .unwrap_err();
            assert_eq!(err.incompatible, incompatible, "{payload}");
            service.join().unwrap();
        }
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
    fn rate_limit_and_overload_hints_use_only_bounded_numeric_delays() {
        for status in [429, 503] {
            for value in ["19", "0", "-5", "9999999", "https://example.invalid/private", "10; token=secret"] {
                let raw = format!("HTTP/1.1 {status} Test\r\nRetry-After: {value}\r\nContent-Length: 0\r\n\r\n");
                let parsed: ureq::Response = raw.parse().unwrap();
                let msg = checked_response(Err(ureq::Error::Status(status, parsed))).unwrap_err();
                assert!(msg.contains(&status.to_string()));
                assert_eq!(msg.contains("19"), value == "19", "{msg}");
                for rejected in ["secret", "private", "9999999", "-5"] {
                    assert!(!msg.contains(rejected), "{msg}");
                }
            }
        }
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
