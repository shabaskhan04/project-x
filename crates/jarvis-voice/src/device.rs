use super::*;
use std::{fs::File, os::unix::fs::OpenOptionsExt, thread};

pub trait AudioIn {
    fn record(&self, stop: &AtomicBool) -> Result<Vec<u8>>;
}
pub enum Mic {
    Tiny,
    Termux,
    None,
}
struct Temp(String);
impl Temp {
    fn create(ext: &str) -> Result<(Self, File)> {
        let name = std::env::current_dir()
            .map_err(|_| Unavailable)?
            .join(format!(".voice-{}.{ext}", std::process::id()));
        let s = name.to_str().ok_or(Invalid)?.to_owned();
        let f = File::options()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(name)
            .map_err(|_| Unavailable)?;
        Ok((Self(s), f))
    }
}
impl Drop for Temp {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}
impl AudioIn for Mic {
    fn record(&self, stop: &AtomicBool) -> Result<Vec<u8>> {
        let io = Pipes::default();
        let clock = System::new(Default::default());
        match self {
            Self::None => Err(Unavailable),
            Self::Termux => {
                let (file, f) = Temp::create("m4a")?;
                drop(f);
                io.run(
                    "termux-microphone-record",
                    &[
                        "-f", &file.0, "-l", "30", "-r", "16000", "-c", "1", "-e", "aac",
                    ],
                    &[],
                    4096,
                    4,
                )?;
                while !stop.load(Ordering::Acquire) && clock.elapsed_ms() < 30000 {
                    clock.sleep_ms(20)
                }
                io.run("termux-microphone-record", &["-q"], &[], 4096, 4)?;
                io.run(
                    "ffmpeg",
                    &[
                        "-v", "error", "-f", "mov", "-i", &file.0, "-ar", "16000", "-ac", "1",
                        "-f", "s16le", "pipe:1",
                    ],
                    &[],
                    MAX,
                    10,
                )
            }
            Self::Tiny => {
                let mut child = Command::new("tinycap")
                    .args(["-", "-c", "1", "-r", "16000", "-b", "16", "-t", "30"])
                    .env_remove("JARVIS_BOT_TOKEN")
                    .stdout(Stdio::piped())
                    .stderr(Stdio::null())
                    .spawn()
                    .map_err(|_| Unavailable)?;
                let result = (|| {
                    let mut out = child.stdout.take().ok_or(Unavailable)?;
                    nonblock(&out)?;
                    let mut p = Vec::new();
                    let mut last = 0;
                    while !stop.load(Ordering::Acquire)
                        && clock.elapsed_ms() < 30000
                        && p.len() < MAX
                    {
                        let mut buf = [0; 3200];
                        match out.read(&mut buf) {
                            Ok(0) => break,
                            Ok(n) => {
                                if buf[..n]
                                    .as_chunks::<2>()
                                    .0
                                    .iter()
                                    .filter(|b| {
                                        i16::from_le_bytes([b[0], b[1]]).unsigned_abs() > 500
                                    })
                                    .count()
                                    > 12
                                {
                                    last = p.len() + n
                                }
                                p.extend_from_slice(&buf[..n]);
                                if last > 0 && p.len() > last + 32000 {
                                    break;
                                }
                            }
                            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                                clock.sleep_ms(10)
                            }
                            _ => return Err(Unavailable),
                        }
                    }
                    p.truncate(MAX);
                    if p.starts_with(b"RIFF") && p.len() >= 44 {
                        p.drain(..44);
                    }
                    trim(&p)
                })();
                let _ = child.kill();
                let _ = child.wait();
                result
            }
        }
    }
}
impl Local {
    pub fn private_play(&self, pcm: &[u8]) -> Result<()> {
        self.proc
            .run(
                "tinyplay",
                &["-", "-c", "1", "-r", "16000", "-b", "16"],
                pcm_data(pcm)?,
                4096,
                35,
            )
            .map(|_| ())
    }
}
impl AudioOut for Local {
    fn play(&self, p: &[u8]) -> Result<()> {
        match self.private_play(p) {
            Ok(()) => return Ok(()),
            Err(Cancelled) => return Err(Cancelled),
            _ => (),
        }
        let (file, mut f) = Temp::create("wav")?;
        f.write_all(&wav(p)?).map_err(|_| Unavailable)?;
        drop(f);
        let termux = self
            .proc
            .run("termux-media-player", &["play", &file.0], &[], 4096, 4)
            .is_ok();
        if !termux {
            self.proc
                .run("cmd", &["media", "play", &file.0], &[], 4096, 4)?;
        }
        let clock = System::new(Default::default());
        while clock.elapsed_ms() < (p.len() / 32 + 150) as u128 {
            if self.proc.0.load(Ordering::Acquire) {
                let io = Pipes::default();
                let _ = if termux {
                    io.run("termux-media-player", &["stop"], &[], 4096, 2)
                } else {
                    io.run("cmd", &["media", "dispatch", "stop"], &[], 4096, 2)
                };
                return Err(Cancelled);
            }
            clock.sleep_ms(10)
        }
        Ok(())
    }
}
fn cue() {
    let io = Pipes::default();
    if io
        .run("cmd", &["vibrator", "vibrate", "50"], &[], 4096, 2)
        .is_err()
    {
        let _ = std::fs::write("/sys/class/timed_output/vibrator/enable", b"50");
    }
}
pub fn buttons(
    device: &str,
    key: u16,
    tap: bool,
    mic: Mic,
    mut handle: impl FnMut(Vec<u8>, Pipes) + Send,
) -> Result<()> {
    let suffix = device.strip_prefix("/dev/input/event").ok_or(Invalid)?;
    if suffix.is_empty() || !suffix.bytes().all(|b| b.is_ascii_digit()) {
        return Err(Invalid);
    }
    let mut root = Command::new("su")
        .args(["-c", &format!("getevent -t {device}")])
        .env_remove("JARVIS_BOT_TOKEN")
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| Unavailable)?;
    let result = thread::scope(|scope| {
        let mut stream = root.stdout.take().ok_or(Unavailable)?;
        nonblock(&stream)?;
        let (tx, rx) = std::sync::mpsc::sync_channel::<(Arc<AtomicBool>, Pipes)>(1);
        scope.spawn(move || {
            for (stop, proc) in rx {
                if stop.load(Ordering::Acquire) {
                    continue;
                }
                cue();
                if let Ok(p) = mic.record(&stop) {
                    handle(p, proc)
                }
            }
        });
        let clock = System::new(Default::default());
        let mut button = Button::default();
        button.tap = tap;
        let mut line = Vec::new();
        let mut stop = Arc::new(AtomicBool::new(false));
        let mut cancel = Arc::new(AtomicBool::new(false));
        let mut buf = [0; 512];
        loop {
            let n = match stream.read(&mut buf) {
                Ok(0) => break,
                Ok(n) => n,
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                    clock.sleep_ms(10);
                    0
                }
                _ => break,
            };
            for b in buf[..n].iter().copied().chain([0]) {
                let pressed = match b {
                    0 => None,
                    b'\n' => {
                        let k = std::str::from_utf8(&line).ok().and_then(|s| event(s, key));
                        line.clear();
                        k
                    }
                    _ => {
                        if line.len() < 256 {
                            line.push(b)
                        }
                        continue;
                    }
                };
                match button.tick(pressed, clock.elapsed_ms() as u64) {
                    Action::Interrupt => cancel.store(true, Ordering::Release),
                    Action::Start => {
                        cancel.store(true, Ordering::Release);
                        cancel = Arc::new(AtomicBool::new(false));
                        stop = Arc::new(AtomicBool::new(false));
                        let _ = tx.try_send((stop.clone(), Pipes(cancel.clone())));
                    }
                    Action::Stop => stop.store(true, Ordering::Release),
                    Action::Idle => (),
                }
            }
        }
        stop.store(true, Ordering::Release);
        cancel.store(true, Ordering::Release);
        Err(Unavailable)
    });
    let _ = root.kill();
    let _ = root.wait();
    result
}
