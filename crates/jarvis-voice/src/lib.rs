#[cfg(test)]
mod tests;
use jarvis_core::{Clock, Secret, System};
use jarvis_services::{threads, ResourceGovernor};
use std::{
    io::{Read, Write},
    process::{Command, Stdio},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
};
mod words;
pub use words::normalize;
mod button;
pub use button::*;

#[derive(Debug, PartialEq, Eq)]
pub enum Error {
    Unavailable,
    Busy,
    Invalid,
    Cancelled,
}
pub type Result<T> = std::result::Result<T, Error>;
use Error::*;
const MAX: usize = 32000 * 30;
pub struct Transcript {
    pub text: Secret<String>,
    pub confident: bool,
}
pub trait Stt {
    fn listen(&mut self, pcm: &[u8], cores: u32) -> Result<Transcript>;
}
pub trait Tts {
    fn speak(&self, text: &str) -> Result<Vec<u8>>;
}
pub trait AudioOut {
    fn play(&self, pcm: &[u8]) -> Result<()>;
}
pub trait Proc {
    fn run(
        &self,
        bin: &str,
        args: &[&str],
        data: &[u8],
        limit: usize,
        seconds: u64,
    ) -> Result<Vec<u8>>;
}
#[derive(Default)]
pub struct Pipes(pub Arc<AtomicBool>);
impl Proc for Pipes {
    fn run(
        &self,
        bin: &str,
        args: &[&str],
        data: &[u8],
        limit: usize,
        seconds: u64,
    ) -> Result<Vec<u8>> {
        if self.0.load(Ordering::Acquire) {
            return Err(Cancelled);
        }
        let mut child = Command::new(bin)
            .args(args)
            .env_remove("JARVIS_BOT_TOKEN")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|_| Unavailable)?;
        let clock = System::new(Default::default());
        let result = (|| {
            let input = child.stdin.take().ok_or(Unavailable)?;
            let mut output = child.stdout.take().ok_or(Unavailable)?;
            nonblock(&input)?;
            nonblock(&output)?;
            let mut src = data;
            let mut sink = Vec::new();
            // Drop the owned file descriptor on EOF.
            let mut owned = Some(input);
            loop {
                if self.0.load(Ordering::Acquire) {
                    return Err(Cancelled);
                }
                if clock.elapsed_ms() >= u128::from(seconds) * 1000 {
                    return Err(Unavailable);
                }
                if src.is_empty() {
                    owned.take();
                }
                if let Some(w) = owned.as_mut() {
                    match w.write(src) {
                        Ok(n) => src = &src[n..],
                        Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => (),
                        _ => return Err(Unavailable),
                    }
                }
                let mut buf = [0; 16384];
                match output.read(&mut buf) {
                    Ok(0) => {
                        if let Some(status) = child.try_wait().map_err(|_| Unavailable)? {
                            return if status.success() && src.is_empty() {
                                Ok(sink)
                            } else {
                                Err(Unavailable)
                            };
                        }
                    }
                    Ok(n) => {
                        if sink.len() + n > limit {
                            return Err(Invalid);
                        }
                        sink.extend_from_slice(&buf[..n]);
                        continue;
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => (),
                    _ => return Err(Unavailable),
                }
                clock.sleep_ms(2);
            }
        })();
        if result.is_err() {
            let _ = child.kill();
            let _ = child.wait();
        }
        result
    }
}
fn nonblock(file: &impl std::os::fd::AsRawFd) -> Result<()> {
    // SAFETY: borrowed descriptor stays open throughout fcntl.
    if unsafe { libc::fcntl(file.as_raw_fd(), libc::F_SETFL, libc::O_NONBLOCK) } < 0 {
        Err(Unavailable)
    } else {
        Ok(())
    }
}
fn pcm_data(p: &[u8]) -> Result<&[u8]> {
    if p.is_empty() || p.len() > MAX || !p.len().is_multiple_of(2) {
        Err(Invalid)
    } else {
        Ok(p)
    }
}
pub fn trim(p: &[u8]) -> Result<Vec<u8>> {
    let p = pcm_data(p)?;
    let voiced = |frame: &&[u8]| {
        frame
            .as_chunks::<2>()
            .0
            .iter()
            .filter(|v| i16::from_le_bytes([v[0], v[1]]).unsigned_abs() > 500)
            .count()
            > 12
    };
    let mut frames = p.chunks(640).enumerate().filter(|(_, f)| voiced(f));
    let first = frames.next().ok_or(Invalid)?.0;
    let last = frames.next_back().map_or(first, |v| v.0);
    Ok(p[first.saturating_sub(8) * 640..p.len().min((last + 9) * 640)].to_vec())
}
fn wav(p: &[u8]) -> Result<Vec<u8>> {
    let n = pcm_data(p)?.len() as u32;
    Ok([
        b"RIFF".as_slice(),
        &(36 + n).to_le_bytes(),
        b"WAVEfmt \x10\0\0\0\x01\0\x01\0\x80\x3e\0\0\0\x7d\0\0\x02\0\x10\0data",
        &n.to_le_bytes(),
        p,
    ]
    .concat())
}
fn convert(data: &[u8], format: &str) -> Result<Vec<u8>> {
    Pipes::default().run(
        "ffmpeg",
        &[
            "-v",
            "error",
            "-protocol_whitelist",
            "pipe",
            "-f",
            format,
            "-i",
            "pipe:0",
            "-ar",
            "16000",
            "-ac",
            "1",
            "-f",
            "s16le",
            "pipe:1",
        ],
        data,
        MAX,
        12,
    )
}
pub fn decode(data: &[u8]) -> Result<Vec<u8>> {
    if data.len() > 2_000_000
        || !data.starts_with(b"OggS")
        || !data
            .get(..128.min(data.len()))
            .is_some_and(|b| b.windows(8).any(|w| w == b"OpusHead"))
    {
        return Err(Invalid);
    }
    convert(data, "ogg")
}
pub fn encode(p: &[u8]) -> Result<Vec<u8>> {
    Pipes::default().run(
        "ffmpeg",
        &[
            "-v", "error", "-f", "s16le", "-ar", "16000", "-ac", "1", "-i", "pipe:0", "-c:a",
            "libopus", "-b:a", "24k", "-f", "opus", "pipe:1",
        ],
        pcm_data(p)?,
        256000,
        12,
    )
}
pub struct Local {
    pub proc: Pipes,
    model: String,
}
impl Local {
    pub fn new(model: String) -> Self {
        Self {
            proc: Pipes::default(),
            model,
        }
    }
    pub fn pipeline<T>(
        &mut self,
        p: &[u8],
        reply: impl FnOnce(&Self, Transcript) -> Result<T>,
    ) -> Result<T> {
        let fs = System::new(Default::default());
        static GOV: std::sync::Mutex<Option<ResourceGovernor>> = std::sync::Mutex::new(None);
        let mut state = GOV.lock().map_err(|_| Busy)?;
        let gov = state.get_or_insert_with(ResourceGovernor::default);
        let available = gov.sample(&fs).ok_or(Busy)?;
        if gov.pressure || gov.headroom(available) < 180 * 1024 {
            return Err(Busy);
        }
        drop(state);
        turn(self, p, threads(&fs), reply)
    }
}
impl Stt for Local {
    fn listen(&mut self, p: &[u8], cores: u32) -> Result<Transcript> {
        let out = self.proc.run(
            "whisper-cli",
            &[
                "-m",
                &self.model,
                "-t",
                &cores.clamp(1, 64).to_string(),
                "-np",
                "-ojf",
                "-of",
                "-",
                "-",
            ],
            &wav(p)?,
            262144,
            60,
        )?;
        let json: serde_json::Value = serde_json::from_slice(&out).map_err(|_| Invalid)?;
        parse_transcript(&json)
    }
}

fn parse_transcript(json: &serde_json::Value) -> Result<Transcript> {
    let mut text = String::new();
    let mut evidence = String::new();
    let mut count = 0;
    let mut score = 0.;
    for seg in json["transcription"].as_array().ok_or(Invalid)? {
        text.push_str(seg["text"].as_str().ok_or(Invalid)?);
        for token in seg["tokens"].as_array().ok_or(Invalid)? {
            let word = token["text"].as_str().ok_or(Invalid)?;
            if !word.starts_with("[_") {
                evidence.push_str(word);
                score += token["p"]
                    .as_f64()
                    .filter(|p| (0.0..=1.0).contains(p))
                    .ok_or(Invalid)?;
                count += 1;
            }
        }
    }
    let s = text.trim().trim_end_matches(['.', '?', '!']);
    if s.is_empty() || s.len() > 1024 {
        return Err(Invalid);
    }
    Ok(Transcript {
        text: Secret::new(s.to_owned()),
        confident: count > 0 && score >= 0.8 * count as f64 && evidence.trim() == text.trim(),
    })
}
fn turn<S: Stt, T>(
    engine: &mut S,
    p: &[u8],
    cores: u32,
    reply: impl FnOnce(&S, Transcript) -> Result<T>,
) -> Result<T> {
    // The governor and the shared heavy-process slot cover capture and STT
    // only. Router, memory, embedding, cloud and TTS run after they are free.
    let transcript = {
        let _guard = ResourceGovernor::voice_turn().ok_or(Busy)?;
        let _heavy = jarvis_core::heavy::acquire(180).ok_or(Busy)?;
        engine.listen(&trim(p)?, cores)?
    };
    reply(engine, transcript)
}
pub fn stream(tts: &impl Tts, out: &impl AudioOut, text: &str) -> Result<()> {
    if text.len() > 4096 {
        return Err(Invalid);
    }
    for sentence in text.split_inclusive(['.', '!', '?']) {
        if !sentence.trim().is_empty() {
            out.play(&tts.speak(sentence)?)?
        }
    }
    Ok(())
}
impl Tts for Local {
    fn speak(&self, text: &str) -> Result<Vec<u8>> {
        if text.len() > 4096 {
            return Err(Invalid);
        }
        let input = normalize(text);
        if let Ok(model) = std::env::var("JARVIS_PIPER") {
            if let Ok(data) = self.proc.run(
                "piper",
                &["--model", &model, "--output_file", "-"],
                format!("{input}\n").as_bytes(),
                MAX * 3,
                25,
            ) {
                if let Ok(pcm) = convert(&data, "wav") {
                    return Ok(pcm);
                }
            }
        }
        self.espeak(&input)
    }
}
impl Local {
    pub fn espeak(&self, input: &str) -> Result<Vec<u8>> {
        let data = self.proc.run(
            "espeak-ng",
            &["--stdin", "--stdout"],
            input.as_bytes(),
            MAX * 2,
            10,
        )?;
        convert(&data, "wav")
    }
}
pub struct Cloud<'a> {
    pub endpoint: &'a str,
    pub online: bool,
    pub allow_public: bool,
}
impl Cloud<'_> {
    // Deliberately separate from private microphone and reply paths.
    fn post_public(&self, path: &str, mime: &str, body: &[u8]) -> Result<Vec<u8>> {
        if !self.online || !self.allow_public || !self.endpoint.starts_with("https://") {
            return Err(Unavailable);
        }
        #[allow(deprecated)] // Same ring provider as the gateway.
        let _ = rustls::crypto::ring::default_provider().install_default();
        let agent: ureq::Agent = ureq::Agent::config_builder()
            .proxy(None)
            .max_redirects(0)
            .timeout_global(Some(std::time::Duration::from_secs(15)))
            .build()
            .into();
        agent
            .post(format!("{}/{path}", self.endpoint))
            .header("content-type", mime)
            .send(body)
            .map_err(|_| Unavailable)?
            .body_mut()
            .with_config()
            .limit(MAX as u64)
            .read_to_vec()
            .map_err(|_| Invalid)
    }
    pub fn public_stt(&self, pcm: &[u8]) -> Result<Transcript> {
        let bytes = self.post_public("stt", "audio/wav", &wav(&trim(pcm)?)?)?;
        if bytes.len() > 1024 {
            return Err(Invalid);
        }
        Ok(Transcript {
            text: Secret::new(String::from_utf8(bytes).map_err(|_| Invalid)?),
            confident: false,
        })
    }
    pub fn public_tts(&self, text: &str) -> Result<Vec<u8>> {
        if text.len() > 1024 {
            return Err(Invalid);
        }
        let p = self.post_public("tts", "text/plain", normalize(text).as_bytes())?;
        pcm_data(&p)?;
        Ok(p)
    }
}
mod device;
pub use device::*;
