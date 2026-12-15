use super::*;
use serde_json::{json, Value};
use socket2::{Domain, SockAddr, Socket, Type};
use std::{
    io::{self, BufRead, BufReader, Read, Write},
    time::{Duration, Instant},
};

const LIMIT: usize = 1024 * 1024;
pub(crate) struct Deadline {
    pub(crate) socket: Socket,
    pub(crate) end: Instant,
}
impl Deadline {
    fn remaining(&self) -> io::Result<Duration> {
        self.end
            .checked_duration_since(Instant::now())
            .ok_or(io::ErrorKind::TimedOut.into())
    }
}
impl Read for Deadline {
    fn read(&mut self, b: &mut [u8]) -> io::Result<usize> {
        self.socket.set_read_timeout(Some(self.remaining()?))?;
        self.socket.read(b)
    }
}
impl Write for Deadline {
    fn write(&mut self, b: &[u8]) -> io::Result<usize> {
        self.socket.set_write_timeout(Some(self.remaining()?))?;
        self.socket.write(b)
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}
fn line(input: &mut impl BufRead) -> io::Result<String> {
    let mut text = String::new();
    input.take(65536).read_line(&mut text)?;
    if !text.ends_with('\n') {
        return Err(io::ErrorKind::UnexpectedEof.into());
    }
    Ok(text.trim_end().to_owned())
}
pub trait ModelNet: Net {
    fn healthy(&self, s: &Spec) -> bool {
        self.http(s, &s.probe, None, None).is_ok()
    }
    fn http(
        &self,
        s: &Spec,
        path: &str,
        body: Option<&[u8]>,
        event: Option<&mut dyn FnMut(Value)>,
    ) -> io::Result<Vec<u8>>;
}
impl ModelNet for System {
    fn http(
        &self,
        s: &Spec,
        path: &str,
        body: Option<&[u8]>,
        mut event: Option<&mut dyn FnMut(Value)>,
    ) -> io::Result<Vec<u8>> {
        let invalid = io::ErrorKind::InvalidData;
        let addr = match s.port {
            Some(port) => SockAddr::from(std::net::SocketAddr::from(([127, 0, 0, 1], port))),
            None => SockAddr::unix(s.socket.as_deref().ok_or(invalid)?)?,
        };
        let socket = Socket::new(
            if s.port.is_some() {
                Domain::IPV4
            } else {
                Domain::UNIX
            },
            Type::STREAM,
            None,
        )?;
        socket.connect_timeout(&addr, Duration::from_millis(250))?;
        let mut conn = Deadline {
            socket,
            end: Instant::now() + Duration::from_secs(if body.is_some() { 60 } else { 1 }),
        };
        let method = if body.is_some() { "POST" } else { "GET" };
        let bytes = body.unwrap_or_default();
        if bytes.len() > LIMIT {
            return Err(invalid.into());
        }
        let mime = if path == "/transcribe" {
            "application/octet-stream"
        } else {
            "application/json"
        };
        write!(conn,"{method} {path} HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\nContent-Type: {mime}\r\nContent-Length: {}\r\n\r\n",bytes.len())?;
        conn.write_all(bytes)?;
        let mut input = BufReader::new(conn);
        let status = line(&mut input)?;
        if !status.starts_with("HTTP/1.") || status.split_whitespace().nth(1) != Some("200") {
            return Err(invalid.into());
        }
        let mut length = None;
        let mut chunked = false;
        let mut headers = 0;
        loop {
            let h = line(&mut input)?.to_ascii_lowercase();
            if h.is_empty() {
                break;
            }
            headers += h.len();
            if headers > 65536 {
                return Err(invalid.into());
            }
            if let Some(n) = h.strip_prefix("content-length:") {
                length = Some(n.trim().parse::<usize>().map_err(|_| invalid)?)
            }
            if let Some(t) = h.strip_prefix("transfer-encoding:") {
                if t.trim() != "chunked" {
                    return Err(invalid.into());
                }
                chunked = true;
            }
        }
        if body.is_none() {
            return Ok(Vec::new());
        }
        let mut total = 0;
        let mut result = Vec::new();
        let mut pending = Vec::new();
        let mut buf = [0; 4096];
        loop {
            let mut left = if chunked {
                let size = usize::from_str_radix(&line(&mut input)?, 16).map_err(|_| invalid)?;
                if size == 0 {
                    break;
                }
                size
            } else {
                length.unwrap_or(LIMIT + 1)
            };
            while left > 0 {
                let count = left.min(buf.len());
                let n = input.read(&mut buf[..count])?;
                if n == 0 {
                    if chunked || length.is_some() {
                        return Err(invalid.into());
                    }
                    break;
                }
                total += n;
                if total > LIMIT {
                    return Err(invalid.into());
                }
                left -= n;
                if let Some(emit) = event.as_mut() {
                    for &byte in &buf[..n] {
                        if byte != b'\n' {
                            pending.push(byte);
                            continue;
                        }
                        let text = std::str::from_utf8(&pending).map_err(|_| invalid)?.trim();
                        if let Some(data) = text.strip_prefix("data:") {
                            if data.trim() == "[DONE]" {
                                return Ok(result);
                            }
                            let v: Value = serde_json::from_str(data).map_err(|_| invalid)?;
                            if v.get("error").is_some() {
                                return Err(invalid.into());
                            }
                            let done = v["stop"] == true;
                            emit(v);
                            if done {
                                return Ok(result);
                            }
                        }
                        pending.clear();
                    }
                } else {
                    result.extend_from_slice(&buf[..n]);
                }
            }
            if !chunked {
                break;
            }
            if !line(&mut input)?.is_empty() {
                return Err(invalid.into());
            }
        }
        if event.is_some() {
            return Err(invalid.into());
        }
        Ok(result)
    }
}

#[derive(Clone, Copy)]
pub struct Endpoint<'a> {
    pub(crate) spec: &'a Spec,
    pub(crate) net: &'a dyn ModelNet,
}
pub struct LlmClient<'a>(pub Endpoint<'a>);
pub struct SttClient<'a>(pub Endpoint<'a>);
pub struct TtsClient<'a>(pub Endpoint<'a>);
pub enum Constraint<'a> {
    Grammar(&'a str),
    Schema(&'a Value),
}
pub struct Chat<'a> {
    pub prompt: &'a str,
    pub constraint: Option<Constraint<'a>>,
    pub lora: &'a [(u32, f32)],
    pub probabilities: u8,
}
fn post(s: Endpoint<'_>, path: &str, data: &[u8]) -> Result<Vec<u8>, Failure> {
    if data.len() > LIMIT {
        return Err(Failure::Invalid);
    }
    s.net
        .http(s.spec, path, Some(data), None)
        .map_err(|_| Failure::Unavailable)
}
impl LlmClient<'_> {
    /// Input must be a non-vault, token-budgeted prompt. Output is untrusted.
    pub fn chat(&self, c: Chat, mut emit: impl FnMut(Value)) -> Result<(), Failure> {
        if c.prompt.len() > 65536 || c.lora.len() > 32 || c.lora.iter().any(|(_, s)| !s.is_finite())
        {
            return Err(Failure::Invalid);
        }
        let adapters = c
            .lora
            .iter()
            .map(|(id, scale)| json!({"id":id,"scale":scale}))
            .collect::<Vec<_>>();
        let mut payload = json!({"prompt":c.prompt,"stream":true,"n_predict":256,"n_probs":c.probabilities,"lora":adapters});
        match c.constraint {
            Some(Constraint::Grammar(g)) if g.len() <= 65536 => payload["grammar"] = json!(g),
            Some(Constraint::Schema(v)) => payload["json_schema"] = v.clone(),
            Some(_) => return Err(Failure::Invalid),
            None => {}
        }
        let mut sent = false;
        self.0
            .net
            .http(
                self.0.spec,
                "/completion",
                Some(payload.to_string().as_bytes()),
                Some(&mut |v| {
                    sent = true;
                    emit(v)
                }),
            )
            .map(|_| ())
            .map_err(|_| {
                if sent {
                    Failure::Interrupted
                } else {
                    Failure::Unavailable
                }
            })
    }
    pub fn embed(&self, text: &str) -> Result<Vec<f32>, Failure> {
        if text.len() > 65536 {
            return Err(Failure::Invalid);
        }
        let bytes = post(
            self.0,
            "/v1/embeddings",
            json!({"input":text}).to_string().as_bytes(),
        )?;
        #[derive(Deserialize)]
        struct Row {
            embedding: Vec<f32>,
        }
        #[derive(Deserialize)]
        struct Response {
            data: Vec<Row>,
        }
        let mut response: Response =
            serde_json::from_slice(&bytes).map_err(|_| Failure::Unavailable)?;
        response
            .data
            .pop()
            .map(|r| r.embedding)
            .filter(|v| !v.is_empty() && v.iter().all(|x| x.is_finite()))
            .ok_or(Failure::Unavailable)
    }
}
impl SttClient<'_> {
    pub fn transcribe(&self, pcm: &[i16]) -> Result<String, Failure> {
        if pcm.len() > LIMIT / 2 {
            return Err(Failure::Invalid);
        }
        let data: Vec<_> = pcm.iter().flat_map(|x| x.to_le_bytes()).collect();
        #[derive(Deserialize)]
        struct Transcript {
            text: String,
        }
        serde_json::from_slice::<Transcript>(&post(self.0, "/transcribe", &data)?)
            .map(|t| t.text)
            .map_err(|_| Failure::Unavailable)
    }
}
impl TtsClient<'_> {
    pub fn synthesize(&self, text: &str) -> Result<Vec<i16>, Failure> {
        if text.len() > 65536 {
            return Err(Failure::Invalid);
        }
        let data = post(
            self.0,
            "/synthesize",
            json!({"text":text}).to_string().as_bytes(),
        )?;
        if data.is_empty() || !data.len().is_multiple_of(2) {
            return Err(Failure::Unavailable);
        }
        Ok(data
            .as_chunks::<2>()
            .0
            .iter()
            .copied()
            .map(i16::from_le_bytes)
            .collect())
    }
}
