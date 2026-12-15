use super::*;
use crate::{now, providers, store, system, BAD, DOWN, MISS};
use rusqlite::Connection;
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
struct Configured {
    http: Http,
    name: String,
    endpoint: String,
    limits: (i64, i64, i64, i64),
}

/// Load every explicitly enabled provider in routing order. The first entry is
/// the primary; the rest are fallbacks for connectivity failure, rate limits
/// and quota exhaustion. No provider is enabled here.
fn configured_all() -> crate::Result<Vec<Configured>> {
    let Ok(state) = Connection::open("gateway.db") else {
        return Ok(vec![]);
    };
    let _ = state.execute_batch(include_str!("../state.sql"));
    let mut out = Vec::new();
    for (row, key, limits) in providers::cloud_providers(&state)? {
        if !valid_endpoint(&row.endpoint) {
            continue;
        }
        let api = if row.kind == "anthropic" {
            Api::Anthropic
        } else {
            Api::OpenAi
        };
        out.push(Configured {
            http: Http {
                api,
                url: row.endpoint.clone(),
                key,
                model: row.model,
            },
            name: row.name,
            endpoint: row.endpoint,
            limits,
        });
    }
    Ok(out)
}

/// Try each configured provider in order. A rate limit, invalid request or
/// exhausted budget moves to the next provider. An ambiguous network result is
/// returned unchanged so the caller can mark the job `unknown` and never send
/// the same external request twice.
struct Fallback {
    targets: Vec<Http>,
    active: std::sync::Mutex<usize>,
}

impl Fallback {
    fn new(targets: Vec<Http>) -> Self {
        Self {
            targets,
            active: std::sync::Mutex::new(0),
        }
    }
}

impl Provider for Fallback {
    fn permitted(&self, db: &Store, prompt: &str) -> bool {
        self.targets.iter().any(|h| h.permitted(db, prompt))
    }
    fn prepare(&self, prompt: &str, tools: bool) -> String {
        let idx = self.active.lock().map(|i| *i).unwrap_or(0);
        self.targets
            .get(idx)
            .or_else(|| self.targets.first())
            .map(|h| h.prepare(prompt, tools))
            .unwrap_or_default()
    }
    fn send(&self, body: &str, timeout: Duration) -> Result<Reply, Failure> {
        if self.targets.is_empty() {
            return Err(Failure::Invalid);
        }
        let start = self.active.lock().map(|i| *i).unwrap_or(0) % self.targets.len();
        let mut last = Failure::Invalid;
        for step in 0..self.targets.len() {
            let idx = (start + step) % self.targets.len();
            let target = &self.targets[idx];
            // The prepared body names the primary model. Replace it for the
            // fallback so the provider receives a model it serves.
            let body = serde_json::from_str::<Value>(body)
                .ok()
                .map(|mut v| {
                    v["model"] = json!(target.model);
                    v.to_string()
                })
                .unwrap_or_else(|| body.to_string());
            match target.send(&body, timeout) {
                Ok(reply) => {
                    if let Ok(mut active) = self.active.lock() {
                        *active = idx;
                    }
                    return Ok(reply);
                }
                Err(e @ (Failure::Rate | Failure::Invalid | Failure::Budget)) => {
                    last = e;
                }
                Err(e) => return Err(e),
            }
        }
        Err(last)
    }
}

fn spawn_loop<P: Provider + Send + 'static>(
    db: Store,
    mut worker: Worker<P>,
    targets: Option<[String; 2]>,
    endpoint: String,
) -> crate::Result<()> {
    std::thread::Builder::new()
        .name("cloud".into())
        .spawn(move || {
            let c = system();
            let mut monitor = Monitor::default();
            loop {
                let ready = db.cloud_control().ok().is_some_and(|(enabled, _)| {
                    enabled
                        && targets.as_ref().is_none_or(|t| {
                            t.iter().all(|url| !db.contains_secret(url).unwrap_or(true))
                        })
                });
                if ready {
                    match &targets {
                        Some([a, b]) => {
                            monitor.poll(&Https, [a, b]);
                        }
                        None => monitor.set_online(reachable_url(&endpoint)),
                    }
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

pub(crate) fn start() -> crate::Result<()> {
    let db = store(Store::open("jarvis.db"))?;
    store(db.recover_cloud(now()?))?;
    let optional = |key: &str| {
        env::var(format!("JARVIS_CLOUD_{key}"))
            .ok()
            .filter(|s| !s.is_empty() && s.len() <= 4096)
    };
    let private: Vec<_> = env::var("JARVIS_CLOUD_PRIVATE")
        .unwrap_or_default()
        .lines()
        .filter(|s| !s.is_empty())
        .map(String::from)
        .collect();
    if private.len() > 64 {
        return Err(BAD);
    }
    // An owner-configured provider takes priority over the legacy env profile.
    // The explicit `jarvis cloud on` switch is still required before any call.
    let configured = configured_all()?;
    if let Some(cfg) = configured.first() {
        let (tokens, micros, call, timeout) = cfg.limits;
        let targets: Vec<Http> = configured.iter().map(|c| c.http.clone()).collect();
        let worker = Worker::new(
            Fallback::new(targets),
            Config {
                provider: cfg.name.clone(),
                policy: Policy::Always,
                private,
                daily_tokens: tokens,
                daily_micros: micros,
                max_call_micros: call,
                timeout_ms: timeout.max(1) as u64,
            },
        );
        let probes = match (optional("PROBE_A"), optional("PROBE_B")) {
            (Some(a), Some(b))
                if a != b && a.starts_with("https://") && b.starts_with("https://") =>
            {
                Some([a, b])
            }
            _ => None,
        };
        return spawn_loop(db, worker, probes, cfg.endpoint.clone());
    }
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
    if targets[0] == targets[1]
        || targets.iter().any(|url| !url.starts_with("https://"))
        || !valid_endpoint(&http.url)
    {
        return Err(BAD);
    }
    let worker = Worker::new(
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
    spawn_loop(db, worker, Some(targets), String::new())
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
