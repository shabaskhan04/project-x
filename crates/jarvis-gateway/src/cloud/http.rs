use super::*;
use std::io::BufRead;
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Api {
    OpenAi,
    Anthropic,
}

/// Built-in profiles only select the API format and HTTPS endpoint. The owner
/// must still supply KEY, MODEL and an explicit zero-cost entitlement. No
/// profile enables paid overage or automatic upgrades.
pub fn provider_profile(name: &str) -> Option<(Api, &'static str)> {
    Some(match name {
        "groq" => (
            Api::OpenAi,
            "https://api.groq.com/openai/v1/chat/completions",
        ),
        "openai" => (Api::OpenAi, "https://api.openai.com/v1/chat/completions"),
        "openrouter" => (Api::OpenAi, "https://openrouter.ai/api/v1/chat/completions"),
        "google" | "gemini" => (
            Api::OpenAi,
            "https://generativelanguage.googleapis.com/v1beta/openai/chat/completions",
        ),
        "xai" => (Api::OpenAi, "https://api.x.ai/v1/chat/completions"),
        "cerebras" => (Api::OpenAi, "https://api.cerebras.ai/v1/chat/completions"),
        "anthropic" => (Api::Anthropic, "https://api.anthropic.com/v1/messages"),
        _ => return None,
    })
}

/// HTTPS endpoint, or loopback HTTP for a local llama.cpp-compatible server.
pub fn valid_endpoint(url: &str) -> bool {
    if url.is_empty() || url.len() > 1024 || url.contains('@') || url.chars().any(char::is_control)
    {
        return false;
    }
    if url.starts_with("https://") {
        return true;
    }
    let rest = match url
        .strip_prefix("http://127.0.0.1:")
        .or_else(|| url.strip_prefix("http://[::1]:"))
    {
        Some(r) => r,
        None => return false,
    };
    let (port, path) = rest.split_once('/').unwrap_or((rest, ""));
    !port.is_empty()
        && port.len() <= 5
        && port.bytes().all(|b| b.is_ascii_digit())
        && !path.chars().any(char::is_control)
}

pub fn reachable_url(url: &str) -> bool {
    if !valid_endpoint(url) {
        return false;
    }
    if url.starts_with("http://") {
        return true;
    }
    agent(Duration::from_secs(3)).get(url).call().is_ok()
}
#[derive(Clone)]
pub struct Http {
    pub api: Api,
    pub url: String,
    pub key: Secret<String>,
    pub model: String,
}

pub(crate) fn agent(timeout: Duration) -> ureq::Agent {
    #[allow(deprecated)]
    let _ = rustls::crypto::ring::default_provider().install_default();
    ureq::Agent::config_builder()
        .proxy(None)
        .max_redirects(0)
        .http_status_as_error(false)
        .timeout_global(Some(timeout))
        .build()
        .into()
}
/// Check that the network can open a TLS connection and get an HTTP answer.
/// Any status counts because reachability is the question, not service health.
pub fn reachable_https(url: &str) -> bool {
    url.starts_with("https://") && agent(Duration::from_secs(3)).get(url).call().is_ok()
}
pub struct Https;
impl Reachability for Https {
    fn check(&self, url: &str) -> bool {
        url.starts_with("https://")
            && agent(Duration::from_secs(3))
                .get(url)
                .call()
                .is_ok_and(|r| r.status() == 204)
    }
}
impl Http {
    fn body(&self, text: &str, tools: bool) -> Value {
        let mut v = json!({"model":self.model,"messages":[{"role":"user","content":text}],"max_tokens":512});
        if tools {
            v["tools"]=Value::Array(["read_file","write_file","list_dir","run","mcp_call"].into_iter().map(|name|{
 let props=match name{
 "run"=>json!({"command":{"type":"string","enum":["ls","wc"]}}),
 "list_dir"=>json!({}),
 "mcp_call"=>json!({"server":{"type":"string"},"tool":{"type":"string"},"arguments":{"type":"string","description":"JSON object, use {} for @list"}}),
 "write_file"=>json!({"path":{"type":"string"},"text":{"type":"string"}}),
 _=>json!({"path":{"type":"string"}})
 };
 let schema=json!({"type":"object","required":props.as_object().map(|o|o.keys().collect::<Vec<_>>()),"properties":props,"additionalProperties":false});
 match self.api{
 Api::OpenAi=>json!({"type":"function","function":{"name":name,"parameters":schema}}),
 Api::Anthropic=>json!({"name":name,"input_schema":schema})
 }
 }).collect());
        }
        v
    }
    fn parse(&self, v: &Value) -> Result<Reply, Failure> {
        let text = |v: &Value| v.as_str().map(String::from).ok_or(Failure::Unknown);
        match self.api {
            Api::OpenAi => {
                let m = &v["choices"][0]["message"];
                if !m["tool_calls"].is_null() {
                    let f = &m["tool_calls"][0]["function"];
                    return Ok(Reply::Tool(
                        text(&f["name"])?,
                        serde_json::from_str(&text(&f["arguments"])?)
                            .map_err(|_| Failure::Invalid)?,
                    ));
                }
                Ok(Reply::Answer(text(&m["content"])?))
            }
            Api::Anthropic => {
                let blocks = v["content"].as_array().ok_or(Failure::Unknown)?;
                if let Some(b) = blocks.iter().find(|b| b["type"] == "tool_use") {
                    return Ok(Reply::Tool(text(&b["name"])?, b["input"].clone()));
                }
                Ok(Reply::Answer(text(&v["content"][0]["text"])?))
            }
        }
    }
}
impl Http {
    /// Incremental server-sent-events reader for conversational answers.
    /// Only complete text deltas are emitted. Tool-call deltas are never
    /// executed. If a provider answers a stream request with plain JSON, that
    /// single response is used as the non-streaming fallback. A failure after
    /// the request was sent is never repeated (it could be billable).
    pub(crate) fn stream(
        &self,
        body: &str,
        timeout: Duration,
        cancelled: &dyn Fn() -> bool,
        emit: &mut dyn FnMut(&str) -> bool,
    ) -> Result<Reply, Failure> {
        if !valid_endpoint(&self.url) || self.key.expose().is_empty() {
            return Err(Failure::Invalid);
        }
        let mut v: Value = serde_json::from_str(body).map_err(|_| Failure::Invalid)?;
        v["stream"] = json!(true);
        let req = agent(timeout)
            .post(&self.url)
            .header("content-type", "application/json");
        let req = match self.api {
            Api::OpenAi => req.header("authorization", format!("Bearer {}", self.key.expose())),
            Api::Anthropic => req
                .header("x-api-key", self.key.expose())
                .header("anthropic-version", "2023-06-01"),
        };
        let mut res = req
            .send(v.to_string().as_bytes())
            .map_err(|_| Failure::Unknown)?;
        match res.status().as_u16() {
            429 => return Err(Failure::Rate),
            200 => {}
            400..=407 | 409..=428 | 430..=499 => return Err(Failure::Invalid),
            _ => return Err(Failure::Unknown),
        }
        let sse = res
            .headers()
            .get("content-type")
            .and_then(|h| h.to_str().ok())
            .is_some_and(|h| h.to_ascii_lowercase().contains("text/event-stream"));
        if !sse {
            // Non-streaming fallback on the same request (never a second one).
            let bytes = res
                .body_mut()
                .with_config()
                .limit(32768)
                .read_to_vec()
                .map_err(|_| Failure::Unknown)?;
            let parsed =
                self.parse(&serde_json::from_slice(&bytes).map_err(|_| Failure::Unknown)?)?;
            if let Reply::Answer(text) = &parsed {
                if cancelled() || text.len() > 16384 || !emit(text) {
                    return Err(Failure::Unknown);
                }
            }
            return Ok(parsed);
        }
        let mut reader =
            std::io::BufReader::new(res.body_mut().with_config().limit(65536).reader());
        let mut line = String::new();
        let mut out = String::new();
        let mut emitted = false;
        let mut tool = false;
        loop {
            if cancelled() {
                return Err(Failure::Unknown);
            }
            line.clear();
            let n = reader.read_line(&mut line).map_err(|_| Failure::Unknown)?;
            if n == 0 {
                break;
            }
            if line.len() > 16384 || out.len() > 16384 {
                return Err(Failure::Invalid);
            }
            let trimmed = line.trim();
            let Some(data) = trimmed.strip_prefix("data:") else {
                continue;
            };
            let data = data.trim();
            if data.is_empty() {
                continue;
            }
            if data == "[DONE]" {
                break;
            }
            let Ok(event) = serde_json::from_str::<Value>(data) else {
                continue;
            };
            let mut delta: Option<&str> = None;
            match self.api {
                Api::OpenAi => {
                    let choice = &event["choices"][0];
                    let d = &choice["delta"];
                    if d["tool_calls"].as_array().is_some_and(|a| !a.is_empty()) {
                        tool = true;
                    }
                    if let Some(s) = d["content"].as_str() {
                        delta = Some(s);
                    } else if let Some(s) = choice["message"]["content"].as_str() {
                        delta = Some(s);
                    }
                    if choice["finish_reason"].is_string()
                        && choice["finish_reason"].as_str() != Some("stop")
                        && choice["finish_reason"].as_str() != Some("length")
                    {
                        tool = true;
                    }
                }
                Api::Anthropic => match event["type"].as_str() {
                    Some("content_block_delta") => {
                        delta = event["delta"]["text"].as_str();
                    }
                    Some("content_block_start")
                        if event["content_block"]["type"].as_str() == Some("tool_use") =>
                    {
                        tool = true;
                    }
                    Some("message_stop") => break,
                    Some("error") => {
                        return Err(if emitted {
                            Failure::Unknown
                        } else {
                            Failure::Invalid
                        });
                    }
                    _ => {}
                },
            }
            if let Some(chunk) = delta.filter(|s| !s.is_empty()) {
                if out.len().saturating_add(chunk.len()) > 16384 {
                    return Err(Failure::Invalid);
                }
                out.push_str(chunk);
                if !emit(chunk) {
                    return Err(Failure::Unknown);
                }
                emitted = true;
            }
        }
        if tool {
            return Err(if emitted {
                Failure::Unknown
            } else {
                Failure::Invalid
            });
        }
        if !emitted || out.is_empty() {
            return Err(Failure::Invalid);
        }
        Ok(Reply::Answer(out))
    }
}
impl Provider for Http {
    fn stream_send(
        &self,
        body: &str,
        timeout: Duration,
        cancelled: &dyn Fn() -> bool,
        emit: &mut dyn FnMut(&str) -> bool,
    ) -> Result<Reply, Failure> {
        self.stream(body, timeout, cancelled, emit)
    }
    fn permitted(&self, db: &Store, prompt: &str) -> bool {
        let key = self.key.expose();
        !key.is_empty()
            && !prompt.contains(key)
            && [key, &self.model, &self.url]
                .iter()
                .all(|v| !db.contains_secret(v).unwrap_or(true))
    }
    fn prepare(&self, prompt: &str, tools: bool) -> String {
        self.body(prompt, tools).to_string()
    }
    fn send(&self, body: &str, timeout: Duration) -> Result<Reply, Failure> {
        if !valid_endpoint(&self.url) || self.key.expose().is_empty() {
            return Err(Failure::Invalid);
        }
        let req = agent(timeout)
            .post(&self.url)
            .header("content-type", "application/json");
        let req = match self.api {
            Api::OpenAi => req.header("authorization", format!("Bearer {}", self.key.expose())),
            Api::Anthropic => req
                .header("x-api-key", self.key.expose())
                .header("anthropic-version", "2023-06-01"),
        };
        let mut res = req.send(body).map_err(|_| Failure::Unknown)?;
        match res.status().as_u16() {
            429 => Err(Failure::Rate),
            200 => {
                let bytes = res
                    .body_mut()
                    .with_config()
                    .limit(32768)
                    .read_to_vec()
                    .map_err(|_| Failure::Unknown)?;
                self.parse(&serde_json::from_slice(&bytes).map_err(|_| Failure::Unknown)?)
            }
            400..=407 | 409..=428 | 430..=499 => Err(Failure::Invalid),
            _ => Err(Failure::Unknown),
        }
    }
}

#[cfg(test)]
mod profile_tests {
    use super::*;
    #[test]
    fn profiles_pin_api_format_and_https_endpoints() {
        for name in ["groq", "openai", "xai", "cerebras"] {
            let (api, url) = provider_profile(name).unwrap();
            assert_eq!(api, Api::OpenAi);
            assert!(url.starts_with("https://"));
        }
        assert_eq!(
            provider_profile("anthropic"),
            Some((Api::Anthropic, "https://api.anthropic.com/v1/messages"))
        );
        assert!(provider_profile("paid-auto").is_none());
    }
}
