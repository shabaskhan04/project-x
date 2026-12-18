//! Minimal platform boundary for Stage 00.
use std::{
    collections::HashMap,
    fmt,
    fs::File,
    io::Read,
    net::{SocketAddr, TcpStream},
    path::PathBuf,
    time::{Duration, Instant},
};

#[derive(Clone)]
pub struct Secret<T>(T);
impl<T> Secret<T> {
    pub fn expose_mut(&mut self) -> &mut T {
        &mut self.0
    }
    pub fn new(value: T) -> Self {
        Self(value)
    }
    pub fn expose(&self) -> &T {
        &self.0
    }
}
impl<T> fmt::Debug for Secret<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("***")
    }
}
impl<T> fmt::Display for Secret<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("***")
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum Error {
    Unavailable,
    TooLarge,
    InvalidPcm,
}
const MAX_BYTES: usize = 65536;
pub const MAX_SAMPLES: usize = MAX_BYTES / 2;

pub trait Clock {
    fn sleep_ms(&self, ms: u64);
    fn unix_seconds(&self) -> Option<i64>;
    fn elapsed_ms(&self) -> u128;
}
pub trait Proc {
    fn android(&self, _args: &[&str]) -> Result<String, Error> {
        Err(Error::Unavailable)
    }
    /// Run one closed root shell line built from fixed words and numbers.
    fn root(&self, _command: &str) -> Result<String, Error> {
        Err(Error::Unavailable)
    }
    fn timezone(&self) -> Option<String> {
        None
    }
    fn pid(&self) -> u32;
}
pub trait Net {
    fn embeddings(&self, _port: u16, _body: &[u8]) -> Result<Vec<u8>, Error> {
        Err(Error::Unavailable)
    }
    fn reachable(&self, addr: SocketAddr) -> bool;
}
pub trait Fs {
    fn read(&self, path: &str) -> Result<Vec<u8>, Error>;
}
pub trait Audio {
    /// Read one completed signed 16-bit little-endian PCM recording.
    fn capture(&self) -> Result<Vec<i16>, Error>;
}

pub struct System {
    start: Instant,
    pcm: PathBuf,
}
impl System {
    pub fn protect_process() -> Result<(), Error> {
        let limit = libc::rlimit {
            rlim_cur: 0,
            rlim_max: 0,
        };
        // The kernel copies this initialized limit. Disable piped core dumps too.
        unsafe {
            if libc::prctl(libc::PR_SET_DUMPABLE, 0) != 0
                || libc::setrlimit(libc::RLIMIT_CORE, &limit) != 0
            {
                return Err(Error::Unavailable);
            }
        }
        Ok(())
    }
    pub fn new(pcm: PathBuf) -> Self {
        Self {
            start: Instant::now(),
            pcm,
        }
    }
}
impl Clock for System {
    fn sleep_ms(&self, ms: u64) {
        std::thread::sleep(Duration::from_millis(ms))
    }
    fn unix_seconds(&self) -> Option<i64> {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .ok()?
            .as_secs()
            .try_into()
            .ok()
    }
    fn elapsed_ms(&self) -> u128 {
        self.start.elapsed().as_millis()
    }
}
impl Proc for System {
    fn android(&self, args: &[&str]) -> Result<String, Error> {
        use std::os::fd::AsRawFd;
        use std::os::unix::fs::OpenOptionsExt;
        use std::process::{Command, Stdio};
        let Some((&program, argv)) = args.split_first() else {
            return Err(Error::Unavailable);
        };
        if !cfg!(target_os = "android")
            || !matches!(
                program,
                "settings" | "cmd" | "input" | "am" | "svc" | "dumpsys" | "df" | "ip" | "screencap"
            )
        {
            return Err(Error::Unavailable);
        }
        let capture = args == ["screencap", "-p"];
        let mut child = Command::new(format!("/system/bin/{program}"))
            .args(argv)
            .env_clear()
            .env("PATH", "/system/bin")
            .env("ANDROID_ROOT", "/system")
            .env("ANDROID_DATA", "/data")
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|_| Error::Unavailable)?;
        let start = self.elapsed_ms();
        let result = (|| {
            let mut stdout = child.stdout.take().ok_or(Error::Unavailable)?;
            let mut stderr = child.stderr.take().ok_or(Error::Unavailable)?;
            for fd in [stdout.as_raw_fd(), stderr.as_raw_fd()] {
                // SAFETY: these are live, exclusively owned pipe read ends.
                if unsafe { libc::fcntl(fd, libc::F_SETFL, libc::O_NONBLOCK) } < 0 {
                    return Err(Error::Unavailable);
                }
            }
            let mut bytes = Vec::new();
            let limit = if capture { 8 * 1024 * 1024 } else { 32768 };
            let mut buf = [0; 8192];
            loop {
                if self.elapsed_ms() - start >= 700 {
                    return Err(Error::Unavailable);
                }
                match stderr.read(&mut buf) {
                    Ok(0) => (),
                    Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => (),
                    _ => return Err(Error::Unavailable),
                }
                match stdout.read(&mut buf) {
                    Ok(0) => {
                        if let Some(status) = child.try_wait().map_err(|_| Error::Unavailable)? {
                            if !status.success() || !matches!(stderr.read(&mut buf), Ok(0)) {
                                return Err(Error::Unavailable);
                            }
                            break;
                        }
                    }
                    Ok(n) => {
                        if bytes.len() + n > limit {
                            return Err(Error::TooLarge);
                        }
                        bytes.extend_from_slice(&buf[..n]);
                        continue;
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => (),
                    _ => return Err(Error::Unavailable),
                }
                self.sleep_ms(5);
            }
            if capture {
                if !bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
                    return Err(Error::Unavailable);
                }
                use std::io::Write;
                let mut f = std::fs::OpenOptions::new()
                    .write(true)
                    .create_new(true)
                    .mode(0o600)
                    .open("jarvis-screen.png")
                    .map_err(|_| Error::Unavailable)?;
                f.write_all(&bytes).map_err(|_| Error::Unavailable)?;
                return Ok(String::new());
            }
            String::from_utf8(bytes).map_err(|_| Error::Unavailable)
        })();
        if result.is_err() {
            let _ = child.kill();
            let _ = child.wait();
        }
        result
    }
    fn root(&self, command: &str) -> Result<String, Error> {
        use std::os::fd::AsRawFd;
        use std::process::{Command, Stdio};
        if !cfg!(target_os = "android") || command.is_empty() || command.len() > 256 {
            return Err(Error::Unavailable);
        }
        let mut tokens = command.split(' ');
        if !matches!(
            tokens.next(),
            Some("cmd" | "settings" | "am" | "input" | "monkey" | "date")
        ) || !tokens.all(|token| {
            !token.is_empty()
                && token
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"._:-=/%+,".contains(&b))
        }) {
            return Err(Error::Unavailable);
        }
        let mut child = Command::new("su")
            .args(["-c", command])
            .env_clear()
            .env(
                "PATH",
                "/system/bin:/system/xbin:/sbin:/vendor/bin:/product/bin",
            )
            .env("ANDROID_ROOT", "/system")
            .env("ANDROID_DATA", "/data")
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|_| Error::Unavailable)?;
        let start = self.elapsed_ms();
        let result = (|| {
            let mut stdout = child.stdout.take().ok_or(Error::Unavailable)?;
            let mut stderr = child.stderr.take().ok_or(Error::Unavailable)?;
            for fd in [stdout.as_raw_fd(), stderr.as_raw_fd()] {
                // SAFETY: these are live, exclusively owned pipe read ends.
                if unsafe { libc::fcntl(fd, libc::F_SETFL, libc::O_NONBLOCK) } < 0 {
                    return Err(Error::Unavailable);
                }
            }
            let mut bytes = Vec::new();
            let mut buf = [0; 4096];
            loop {
                if self.elapsed_ms() - start >= 2000 {
                    return Err(Error::Unavailable);
                }
                match stderr.read(&mut buf) {
                    Ok(0) => (),
                    Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => (),
                    _ => return Err(Error::Unavailable),
                }
                match stdout.read(&mut buf) {
                    Ok(0) => {
                        if let Some(status) = child.try_wait().map_err(|_| Error::Unavailable)? {
                            if !status.success() || !matches!(stderr.read(&mut buf), Ok(0)) {
                                return Err(Error::Unavailable);
                            }
                            break;
                        }
                    }
                    Ok(n) => {
                        if bytes.len() + n > 32768 {
                            return Err(Error::TooLarge);
                        }
                        bytes.extend_from_slice(&buf[..n]);
                        continue;
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => (),
                    _ => return Err(Error::Unavailable),
                }
                self.sleep_ms(5);
            }
            String::from_utf8(bytes).map_err(|_| Error::Unavailable)
        })();
        if result.is_err() {
            let _ = child.kill();
            let _ = child.wait();
        }
        result
    }
    #[cfg(target_os = "android")]
    fn timezone(&self) -> Option<String> {
        unsafe extern "C" {
            fn __system_property_get(
                name: *const std::ffi::c_char,
                value: *mut std::ffi::c_char,
            ) -> i32;
        }
        let mut buf = [0u8; 92];
        // SAFETY: constant NUL-terminated name and Android PROP_VALUE_MAX writable bytes.
        let n = unsafe {
            __system_property_get(c"persist.sys.timezone".as_ptr(), buf.as_mut_ptr().cast())
        };
        (n > 0).then(|| {
            std::str::from_utf8(buf.get(..n as usize)?)
                .ok()
                .map(String::from)
        })?
    }
    fn pid(&self) -> u32 {
        std::process::id()
    }
}
impl Net for System {
    fn embeddings(&self, port: u16, body: &[u8]) -> Result<Vec<u8>, Error> {
        use std::io::Write;
        let deadline = Instant::now() + Duration::from_secs(5);
        let request = || -> std::io::Result<Vec<u8>> {
            let mut s =
                TcpStream::connect_timeout(&([127, 0, 0, 1], port).into(), Duration::from_secs(1))?;
            s.set_write_timeout(Some(Duration::from_secs(1)))?;
            write!(s,"POST /v1/embeddings HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",body.len())?;
            s.write_all(body)?;
            let mut response = Vec::new();
            let mut buf = [0; 4096];
            while response.len() <= 256 * 1024 {
                s.set_read_timeout(Some(deadline.saturating_duration_since(Instant::now())))?;
                let n = s.read(&mut buf)?;
                if n == 0 {
                    break;
                }
                response.extend_from_slice(&buf[..n]);
            }
            Ok(response)
        };
        let bytes = request().map_err(|_| Error::Unavailable)?;
        if bytes.len() > 256 * 1024 || !bytes.starts_with(b"HTTP/1.1 200 ") {
            return Err(Error::Unavailable);
        }
        let start = bytes
            .windows(4)
            .position(|b| b == b"\r\n\r\n")
            .ok_or(Error::Unavailable)?
            + 4;
        Ok(bytes[start..].to_vec())
    }
    fn reachable(&self, addr: SocketAddr) -> bool {
        TcpStream::connect_timeout(&addr, Duration::from_secs(2)).is_ok()
    }
}
impl Fs for System {
    fn read(&self, path: &str) -> Result<Vec<u8>, Error> {
        if !std::fs::metadata(path)
            .map_err(|_| Error::Unavailable)?
            .is_file()
        {
            return Err(Error::Unavailable);
        }
        let file = File::open(path).map_err(|_| Error::Unavailable)?;
        let mut bytes = Vec::new();
        file.take(MAX_BYTES as u64 + 1)
            .read_to_end(&mut bytes)
            .map_err(|_| Error::Unavailable)?;
        if bytes.len() > MAX_BYTES {
            return Err(Error::TooLarge);
        }
        Ok(bytes)
    }
}
impl Audio for System {
    fn capture(&self) -> Result<Vec<i16>, Error> {
        let bytes = self.read(self.pcm.to_str().ok_or(Error::Unavailable)?)?;
        let (samples, tail) = bytes.as_chunks::<2>();
        if !tail.is_empty() {
            return Err(Error::InvalidPcm);
        }
        Ok(samples.iter().copied().map(i16::from_le_bytes).collect())
    }
}

#[derive(Default)]
pub struct Fake {
    pub wall: i64,
    pub timezone: Option<String>,
    pub elapsed_ms: u128,
    pub pid: u32,
    pub online: bool,
    pub files: HashMap<String, Vec<u8>>,
    pub samples: Vec<i16>,
}
impl Clock for Fake {
    fn sleep_ms(&self, _ms: u64) {}
    fn unix_seconds(&self) -> Option<i64> {
        Some(self.wall)
    }
    fn elapsed_ms(&self) -> u128 {
        self.elapsed_ms
    }
}
impl Proc for Fake {
    fn timezone(&self) -> Option<String> {
        self.timezone.clone()
    }
    fn pid(&self) -> u32 {
        self.pid
    }
}
impl Net for Fake {
    fn reachable(&self, _: SocketAddr) -> bool {
        self.online
    }
}
impl Fs for Fake {
    fn read(&self, path: &str) -> Result<Vec<u8>, Error> {
        let bytes = self.files.get(path).ok_or(Error::Unavailable)?;
        if bytes.len() > MAX_BYTES {
            return Err(Error::TooLarge);
        }
        Ok(bytes.clone())
    }
}
impl Audio for Fake {
    fn capture(&self) -> Result<Vec<i16>, Error> {
        if self.samples.len() > MAX_SAMPLES {
            return Err(Error::TooLarge);
        }
        Ok(self.samples.clone())
    }
}

/// Process-wide coordinator for the heavy local workers: speech recognition,
/// local language-model inference and local embeddings. Only one may run at a
/// time on the 2 GB phone, and a caller can require a minimum free-memory
/// margin before it starts.
pub mod heavy {
    use std::sync::{Mutex, MutexGuard};

    static HEAVY: Mutex<()> = Mutex::new(());

    pub struct Permit(#[allow(dead_code)] MutexGuard<'static, ()>);

    fn available_kb() -> Option<u64> {
        let text = std::fs::read_to_string("/proc/meminfo").ok()?;
        text.lines()
            .find_map(|l| l.strip_prefix("MemAvailable:"))?
            .split_whitespace()
            .next()?
            .parse()
            .ok()
    }

    /// Block until the shared heavy slot is free. Returns `None` if the
    /// required free memory is not available. Dropping the permit releases it.
    pub fn acquire(min_mb: u64) -> Option<Permit> {
        if min_mb > 0 {
            let kb = available_kb()?;
            if kb < min_mb.saturating_mul(1024) + 100 * 1024 {
                return None;
            }
        }
        HEAVY.lock().ok().map(Permit)
    }
}

#[cfg(test)]
mod heavy_tests {
    #[test]
    fn heavy_permits_are_serialized() {
        let first = super::heavy::acquire(0).expect("first permit");
        let done = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let flag = done.clone();
        let join = std::thread::spawn(move || {
            let _second = super::heavy::acquire(0).expect("second permit");
            flag.store(true, std::sync::atomic::Ordering::SeqCst);
        });
        std::thread::sleep(std::time::Duration::from_millis(50));
        assert!(!done.load(std::sync::atomic::Ordering::SeqCst));
        drop(first);
        join.join().unwrap();
        assert!(done.load(std::sync::atomic::Ordering::SeqCst));
    }
}
