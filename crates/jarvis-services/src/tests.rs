use super::*;
use jarvis_core::Fake;
fn memory(p: &mut Fake, kb: u64) {
    p.files.insert(
        "/proc/meminfo".into(),
        format!("MemAvailable: {kb} kB\nSwapFree: 0 kB\n").into_bytes(),
    );
}
pub(super) fn manager() -> ServiceManager<Fake> {
    let mut p = Fake {
        online: true,
        ..Default::default()
    };
    memory(&mut p, 900000);
    let config = ["chat", "embed", "stt", "tts"]
        .iter()
        .enumerate()
        .map(|(i, name)| {
            format!(
                r#"
[{name}]
command="/bin/sleep"
args=["60"]
port={}
probe="/health"
rss_mb=10
warm_s=90
"#,
                8000 + i
            )
        })
        .collect::<String>();
    ServiceManager::new(p, &config).unwrap()
}
impl ServiceProc for Fake {}
impl ModelNet for Fake {
    fn http(
        &self,
        _: &Spec,
        _: &str,
        _: Option<&[u8]>,
        _: Option<&mut dyn FnMut(serde_json::Value)>,
    ) -> std::io::Result<Vec<u8>> {
        Err(std::io::ErrorKind::Unsupported.into())
    }

    fn healthy(&self, _: &Spec) -> bool {
        self.online
    }
}
#[test]
fn admission_lru_and_degrade() {
    let mut m = manager();
    memory(&mut m.platform, 162 * 1024 - 1);
    assert!(m.request(Role::Chat, |_| Ok(())).is_err());
    memory(&mut m.platform, 162 * 1024);
    m.request(Role::Chat, |_| Ok(())).unwrap();
    memory(&mut m.platform, 900000);
    m.platform.elapsed_ms += 1;
    m.request(Role::Embed, |_| Ok(())).unwrap();
    memory(&mut m.platform, 150 * 1024);
    assert!(m.hint(Hint::Reply).is_err());
    assert_eq!(m.state(Role::Chat), State::Cold);
    assert_eq!(m.state(Role::Embed), State::Cold);
    assert_eq!(m.state(Role::Tts), State::Cold);
}
#[test]
fn hints_ttl_and_reap() {
    let mut m = manager();
    m.hint(Hint::Button).unwrap();
    let pid = m.services[&Role::Stt].child.as_ref().unwrap().id();
    m.platform.elapsed_ms = 5000;
    m.tick();
    assert_eq!(m.state(Role::Stt), State::Cold);
    assert_eq!(
        unsafe { libc::waitpid(pid as i32, std::ptr::null_mut(), libc::WNOHANG) },
        -1
    );
    m.hint(Hint::Transcript).unwrap();
    m.request(Role::Chat, |_| Ok(())).unwrap();
    m.platform.elapsed_ms += 89999;
    m.tick();
    assert_eq!(m.state(Role::Chat), State::Idle);
    m.platform.elapsed_ms += 1;
    m.tick();
    assert_eq!(m.state(Role::Chat), State::Cold);
}
#[test]
fn death_restart_and_single_retry() {
    let mut m = manager();
    m.hint(Hint::VoiceNote).unwrap();
    let child = m
        .services
        .get_mut(&Role::Stt)
        .unwrap()
        .child
        .as_mut()
        .unwrap();
    child.kill().unwrap();
    child.wait().unwrap();
    m.tick();
    assert_eq!(m.state(Role::Stt), State::Cold);
    m.platform.elapsed_ms += 1000;
    m.tick();
    assert_eq!(m.state(Role::Stt), State::Idle);
    let mut calls = 0;
    let result: Result<(), _> = m.request(Role::Stt, |_| {
        calls += 1;
        Err(Failure::Unavailable)
    });
    assert_eq!(calls, 2);
    assert_eq!(
        result.unwrap_err().to_string(),
        "Service unavailable. Please try again."
    );
}

use clients::*;
use std::io::{Read, Write};
fn mock(path: &'static str, response: &'static [u8]) -> (Spec, std::thread::JoinHandle<()>) {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let mut s = manager().services.remove(&Role::Chat).unwrap().spec;
    s.port = Some(port);
    (
        s,
        std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            stream
                .set_read_timeout(Some(std::time::Duration::from_secs(2)))
                .unwrap();
            let mut buf = Vec::new();
            let mut b = [0];
            while !buf.ends_with(b"\r\n\r\n") {
                stream.read_exact(&mut b).unwrap();
                buf.push(b[0]);
            }
            let head = String::from_utf8(buf).unwrap();
            assert!(head.starts_with(&format!("POST {path} ")));
            let n = head
                .lines()
                .find_map(|l| l.strip_prefix("Content-Length: "))
                .unwrap()
                .parse()
                .unwrap();
            let mut body = vec![0; n];
            stream.read_exact(&mut body).unwrap();
            if path == "/completion" {
                let v: serde_json::Value = serde_json::from_slice(&body).unwrap();
                assert!(
                    v["lora"][0]["scale"] == 0.5 && v["n_probs"] == 2 && v["grammar"] == "root"
                );
            }
            write!(
                stream,
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n",
                response.len()
            )
            .unwrap();
            stream.write_all(response).unwrap();
        }),
    )
}
#[test]
fn model_servers() {
    let (s, t) = mock(
        "/completion",
        b"data: {\"content\":\"ok\",\"completion_probabilities\":[1]}\n\ndata: [DONE]\n\n",
    );
    let mut chunks = 0;
    LlmClient(Endpoint {
        spec: &s,
        net: &System::new(Default::default()),
    })
    .chat(
        Chat {
            prompt: "hello",
            constraint: Some(Constraint::Grammar("root")),
            lora: &[(1, 0.5)],
            probabilities: 2,
        },
        |v| {
            assert!(v["content"] == "ok" && v["completion_probabilities"][0] == 1);
            chunks += 1
        },
    )
    .unwrap();
    t.join().unwrap();
    assert_eq!(chunks, 1);
    let (s, t) = mock("/v1/embeddings", br#"{"data":[{"embedding":[1.0]}]}"#);
    assert_eq!(
        LlmClient(Endpoint {
            spec: &s,
            net: &System::new(Default::default())
        })
        .embed("test")
        .unwrap(),
        vec![1.]
    );
    t.join().unwrap();
    let (s, t) = mock("/transcribe", br#"{"text":"hello"}"#);
    assert!(
        SttClient(Endpoint {
            spec: &s,
            net: &System::new(Default::default())
        })
        .transcribe(&[0, 1])
        .unwrap()
            == "hello"
    );
    t.join().unwrap();
    let (s, t) = mock("/synthesize", &[1, 0]);
    assert_eq!(
        TtsClient(Endpoint {
            spec: &s,
            net: &System::new(Default::default())
        })
        .synthesize("hello")
        .unwrap(),
        vec![1]
    );
    t.join().unwrap();
}
#[test]
fn pressure_and_power() {
    let mut m = manager();
    let p = &mut m.platform;
    for (key, value) in [
        ("capacity", "19"),
        ("temp", "390"),
        ("status", "Discharging"),
    ] {
        p.files.insert(
            format!("/sys/class/power_supply/battery/{key}"),
            value.as_bytes().to_vec(),
        );
    }
    p.files
        .insert("/proc/vmstat".into(), b"allocstall 2".to_vec());
    m.governor.sample(p);
    assert!(m.governor.defer_background);
    p.files.insert(
        "/sys/class/power_supply/battery/status".into(),
        b"Charging".to_vec(),
    );
    m.governor.sample(p);
    assert!(!m.governor.defer_background);
    p.files
        .insert("/proc/vmstat".into(), b"allocstall 3".to_vec());
    assert!(matches!(m.hint(Hint::Transcript), Err(Failure::Busy)));
}
#[test]
fn evict_only_oldest_then_admit() {
    let mut m = manager();
    m.request(Role::Chat, |_| Ok(())).unwrap();
    m.platform.elapsed_ms += 1;
    m.request(Role::Embed, |_| Ok(())).unwrap();
    memory(&mut m.platform, 174 * 1024);
    m.hint(Hint::Reply).unwrap();
    assert_eq!(m.state(Role::Chat), State::Cold);
    assert_eq!(m.state(Role::Embed), State::Idle);
    assert_eq!(m.state(Role::Tts), State::Idle);
}
#[test]
fn partial_output_never_replayed() {
    let (s, t) = mock(
        "/completion",
        b"data: {\"content\":\"ok\",\"completion_probabilities\":[1]}\n\n",
    );
    let mut m = manager();
    let mut calls = 0;
    let result = m.request(Role::Chat, |_| {
        calls += 1;
        LlmClient(Endpoint {
            spec: &s,
            net: &System::new(Default::default()),
        })
        .chat(
            Chat {
                prompt: "hello",
                constraint: Some(Constraint::Grammar("root")),
                lora: &[(1, 0.5)],
                probabilities: 2,
            },
            |_| {},
        )
    });
    t.join().unwrap();
    assert_eq!(result, Err(Failure::Interrupted));
    assert_eq!(calls, 1);
}
#[test]
fn background_guard_and_stalled_readiness() {
    let mut m = manager();
    assert_eq!(m.background(Role::Embed, |_| Ok(())), Err(Failure::Busy));
    m.platform.online = false;
    let mut calls = 0;
    assert_eq!(
        m.request(Role::Chat, |_| {
            calls += 1;
            Ok(())
        }),
        Err(Failure::Unavailable)
    );
    assert_eq!(calls, 0);
    assert_eq!(m.state(Role::Chat), State::Cold);
}

#[test]
fn killed_in_flight_restarts_before_retry() {
    let mut m = manager();
    m.hint(Hint::Transcript).unwrap();
    let pid = m.services[&Role::Chat].child.as_ref().unwrap().id();
    let mut attempts = 0;
    let result = m.request(Role::Chat, |_| {
        attempts += 1;
        if attempts == 1 {
            assert_eq!(unsafe { libc::kill(pid as i32, libc::SIGKILL) }, 0);
            return Err(Failure::Unavailable);
        }
        Ok(())
    });
    assert_eq!(result, Ok(()));
    assert_eq!(attempts, 2);
    assert_ne!(m.services[&Role::Chat].child.as_ref().unwrap().id(), pid);
    assert_eq!(
        unsafe { libc::waitpid(pid as i32, std::ptr::null_mut(), libc::WNOHANG) },
        -1
    );
}
