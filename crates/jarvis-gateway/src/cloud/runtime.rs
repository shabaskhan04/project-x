use super::*;
use crate::{now, store, system, BAD, DOWN, MISS};
use std::env;
pub(crate) fn control(args: &[&str]) -> crate::Result<()> {
    let db = store(Store::open("jarvis.db"))?;
    match args {
        ["off"] => store(db.set_cloud(false)),
        ["on"] => store(db.set_cloud(true)),
        ["approve", id] => store(db.approve_cloud(id.parse().map_err(|_| BAD)?)),
        ["result", id] => {
            let answer = store(db.cloud_result(id.parse().map_err(|_| BAD)?))?.ok_or(MISS)?;
            println!("{}", json!(answer));
            Ok(())
        }
        ["agent", key, task, chunks @ ..]
            if chunks.len() <= 2 && !key.is_empty() && key.len() <= 64 && task.len() <= 4096 =>
        {
            let snapshots = chunks
                .iter()
                .map(|id| store(db.cloud_snapshot(id.parse().map_err(|_| BAD)?)))
                .collect::<crate::Result<Vec<_>>>()?;
            let payload = json!({"task":task,"snapshot":snapshots}).to_string();
            if store(db.contains_secret(key))?
                || store(db.contains_secret(task))?
                || payload.len() > 4096
                || store(db.contains_secret(&payload))?
            {
                return Err(BAD);
            }
            store(db.job(&format!("agent-{key}"), "agent", &payload, now()?))
        }
        _ => Err(BAD),
    }
}
/// Live checks for the services this process is configured to use. A missing
/// configuration reports null (unknown), not a guessed online state.
pub(crate) fn service_reachability() -> Value {
    let telegram = env::var("JARVIS_BOT_TOKEN")
        .ok()
        .filter(|s| !s.is_empty() && s.len() <= 4096)
        .map(|_| reachable_https("https://api.telegram.org"));
    let probes: Vec<String> = ["JARVIS_CLOUD_PROBE_A", "JARVIS_CLOUD_PROBE_B"]
        .iter()
        .filter_map(|k| env::var(k).ok())
        .filter(|u| u.starts_with("https://") && u.len() <= 4096)
        .collect();
    let cloud = if probes.is_empty() {
        None
    } else {
        Some(probes.iter().any(|u| Https.check(u)))
    };
    json!({"telegram":telegram,"cloud":cloud})
}
pub(crate) fn start() -> crate::Result<()> {
    let db = store(Store::open("jarvis.db"))?;
    store(db.recover_cloud(now()?))?;
    let policy = match env::var("JARVIS_CLOUD_POLICY").as_deref() {
        Ok("always") => Policy::Always,
        Ok("ask") => Policy::Ask,
        _ => return Ok(()),
    };
    let get = |key: &str| {
        env::var(format!("JARVIS_CLOUD_{key}"))
            .ok()
            .filter(|s| !s.is_empty() && s.len() <= 4096)
            .ok_or(BAD)
    };
    let number = |k| get(k)?.parse::<i64>().ok().filter(|n| *n > 0).ok_or(BAD);
    let targets = [get("PROBE_A")?, get("PROBE_B")?];
    let optional = |key: &str| {
        env::var(format!("JARVIS_CLOUD_{key}"))
            .ok()
            .filter(|s| !s.is_empty() && s.len() <= 4096)
    };
    let profile = optional("PROFILE")
        .map(|p| http::provider_profile(&p).ok_or(BAD))
        .transpose()?;
    let api = match optional("API").as_deref() {
        Some("openai") => Api::OpenAi,
        Some("anthropic") => Api::Anthropic,
        Some(_) => return Err(BAD),
        None => profile.ok_or(BAD)?.0,
    };
    let url = match optional("URL") {
        Some(url) => url,
        None => profile.ok_or(BAD)?.1.to_string(),
    };
    let http = Http {
        api,
        url,
        model: get("MODEL")?,
        key: Secret::new(get("KEY")?),
    };
    let private: Vec<_> = env::var("JARVIS_CLOUD_PRIVATE")
        .unwrap_or_default()
        .lines()
        .filter(|s| !s.is_empty())
        .map(String::from)
        .collect();
    if private.len() > 64
        || targets[0] == targets[1]
        || targets.iter().any(|url| !url.starts_with("https://"))
        || !http.url.starts_with("https://")
    {
        return Err(BAD);
    }
    let mut worker = Worker::new(
        http,
        Config {
            provider: optional("PROFILE").unwrap_or_else(|| "custom".into()),
            policy,
            private,
            daily_tokens: number("TOKENS")?,
            daily_micros: number("MICROS")?,
            max_call_micros: number("CALL_MICROS")?,
            timeout_ms: number("TIMEOUT_MS")? as u64,
        },
    );
    std::thread::Builder::new()
        .name("cloud".into())
        .spawn(move || {
            let c = system();
            let mut monitor = Monitor::default();
            loop {
                if let Ok((true, _)) = db.cloud_control().map(|(enabled, id)| {
                    (
                        enabled
                            && targets
                                .iter()
                                .all(|url| !db.contains_secret(url).unwrap_or(true)),
                        id,
                    )
                }) {
                    monitor.poll(&Https, [&targets[0], &targets[1]]);
                    if worker.tick(&db, &c, &monitor).is_err() {
                        eprintln!("Cloud queue unavailable")
                    }
                } else {
                    monitor = Monitor::default()
                }
                let _ = notify(&db, &c);
                c.sleep_ms(30000);
            }
        })
        .map_err(|_| DOWN)?;
    Ok(())
}

trait Notification {
    fn replace(&self, key: &str, text: &str) -> bool;
}
impl Notification for jarvis_core::System {
    fn replace(&self, key: &str, text: &str) -> bool {
        use std::process::{Command, Stdio};
        let Ok(mut child) = Command::new("/system/bin/cmd")
            .env_clear()
            .args(["notification", "post", key, text])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
        else {
            return false;
        };
        for _ in 0..40 {
            match child.try_wait() {
                Ok(Some(status)) => return status.success(),
                Ok(None) => self.sleep_ms(50),
                Err(_) => break,
            }
        }
        let _ = child.kill();
        let _ = child.wait();
        false
    }
}
fn notify(db: &Store, sink: &impl Notification) -> jarvis_storage::Result<()> {
    if let Some((key, text)) = db.cloud_notice()? {
        let preview: String = text.chars().filter(|c| !c.is_control()).take(512).collect();
        let message = format!("Jarvis {key} · {preview}");
        if !db.contains_secret(&message)? && sink.replace(&key, &message) {
            db.cloud_notified(&key)?
        }
    }
    Ok(())
}
#[test]
fn notification_once() {
    struct Phone(std::cell::Cell<u32>);
    impl Notification for Phone {
        fn replace(&self, key: &str, text: &str) -> bool {
            assert!(key == "cloud-1" && text.contains("test answer"));
            self.0.set(self.0.get() + 1);
            true
        }
    }
    let db = Store::open(":memory:").unwrap();
    db.queue_question("test", 1).unwrap();
    db.claim_cloud(1, None).unwrap();
    db.finish_cloud(1, 2, "done", "test answer").unwrap();
    let phone = Phone(std::cell::Cell::new(0));
    notify(&db, &phone).unwrap();
    notify(&db, &phone).unwrap();
    assert_eq!(phone.0.get(), 1);
}
