use super::*;
use crate::{now, providers, store, system, BAD, DOWN, MISS};
use rusqlite::Connection;
use std::env;
#[cfg(test)]
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum TestCloudDecision {
    Answer(String),
    Unavailable(super::CloudReason),
    Retryable(super::CloudReason),
    Failed,
}
#[cfg(test)]
thread_local! {
    static TEST_CLOUD: std::cell::RefCell<Option<TestCloudDecision>> =
        const { std::cell::RefCell::new(None) };
    static TEST_CLOUD_CALLS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}
#[cfg(test)]
pub(crate) fn test_set_cloud(decision: Option<TestCloudDecision>) {
    TEST_CLOUD.with(|c| *c.borrow_mut() = decision);
    TEST_CLOUD_CALLS.with(|c| c.set(0));
}
#[cfg(test)]
pub(crate) fn test_cloud_calls() -> usize {
    TEST_CLOUD_CALLS.with(|c| c.get())
}

#[derive(PartialEq, Eq, Debug)]
pub(crate) enum DirectAnswer {
    Answered(String),
    /// Safe to queue: nothing was sent to the provider.
    Unavailable(super::CloudReason),
    /// Rate/budget/quota stopped the request; safe to queue for later.
    Retryable(super::CloudReason),
    /// A provider call was attempted and failed or is unknown. Never duplicate.
    Failed,
}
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
                || jarvis_storage::looks_secret(key)
                || store(db.contains_secret(task))?
                || jarvis_storage::looks_secret(task)
                || payload.len() > 4096
                || store(db.contains_secret(&payload))?
                || jarvis_storage::looks_secret(&payload)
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

/// Load every explicitly enabled provider in current routing order. The first
/// entry is the selected target; the rest are fallbacks. No provider is enabled
/// here, and nothing from this result is cached across requests.
fn configured_all(path: &str, role: &str) -> crate::Result<Vec<Configured>> {
    let state = Connection::open(path).map_err(|_| DOWN)?;
    state
        .execute_batch(include_str!("../state.sql"))
        .map_err(|_| DOWN)?;
    let mut out = Vec::new();
    for (row, key, limits) in providers::cloud_providers(&state, role)? {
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

/// Live owner-configured providers. Every authorization check, prepare, send
/// and fallback rotation reloads `gateway.db`, so key replacement, model changes,
/// routing changes, provider removal and offline-only mode apply immediately
/// without restarting the gateway. Ambiguous network results are never retried
/// on another provider because the external request may already have run.
struct Managed {
    path: String,
    role: String,
    active: std::sync::Mutex<usize>,
}

impl Managed {
    fn new(path: String, role: String) -> Self {
        Self {
            path,
            role,
            active: std::sync::Mutex::new(0),
        }
    }
    fn load(&self) -> Vec<Configured> {
        configured_all(&self.path, &self.role).unwrap_or_default()
    }
    fn selected<'a>(&self, targets: &'a [Configured]) -> Option<&'a Configured> {
        if targets.is_empty() {
            return None;
        }
        let idx = self.active.lock().map(|i| *i).unwrap_or(0) % targets.len();
        targets.get(idx).or_else(|| targets.first())
    }
}

impl Provider for Managed {
    fn permitted(&self, db: &Store, prompt: &str) -> bool {
        let targets = self.load();
        if targets.is_empty() {
            return false;
        }
        let start = self.active.lock().map(|i| *i).unwrap_or(0) % targets.len();
        for step in 0..targets.len() {
            let at = (start + step) % targets.len();
            if targets[at].http.permitted(db, prompt) {
                if at != start {
                    if let Ok(mut active) = self.active.lock() {
                        *active = at;
                    }
                }
                return true;
            }
        }
        false
    }
    fn prepare(&self, prompt: &str, tools: bool) -> String {
        let targets = self.load();
        self.selected(&targets)
            .map(|c| c.http.prepare(prompt, tools))
            .unwrap_or_default()
    }
    fn send(&self, body: &str, timeout: Duration) -> Result<Reply, Failure> {
        let targets = self.load();
        let target = self
            .selected(&targets)
            .map(|c| c.http.clone())
            .ok_or(Failure::Paused)?;
        target.send(body, timeout)
    }
    fn stream_send(
        &self,
        body: &str,
        timeout: Duration,
        cancelled: &dyn Fn() -> bool,
        emit: &mut dyn FnMut(&str) -> bool,
    ) -> Result<Reply, Failure> {
        for attempt in 0..2 {
            let targets = self.load();
            let target = self
                .selected(&targets)
                .map(|c| c.http.clone())
                .ok_or(Failure::Paused)?;
            let mut emitted = false;
            let result = target.stream(body, timeout, cancelled, &mut |chunk| {
                let ok = emit(chunk);
                if ok {
                    emitted = true;
                }
                ok
            });
            match result {
                Ok(r) => return Ok(r),
                Err(e) => {
                    // Rotate only before any text reached the client, and only
                    // for definite non-execution failures. Unknown failures
                    // are never repeated.
                    let retry = !emitted
                        && attempt == 0
                        && matches!(e, Failure::Rate | Failure::Invalid | Failure::Budget)
                        && self.has_fallback();
                    if retry {
                        self.rotate();
                        continue;
                    }
                    return Err(e);
                }
            }
        }
        Err(Failure::Invalid)
    }
    fn target(&self) -> Option<TargetInfo> {
        let targets = self.load();
        self.selected(&targets).map(|c| TargetInfo {
            provider: c.name.clone(),
            limits: c.limits,
        })
    }
    fn ready(&self) -> bool {
        !self.load().is_empty()
    }
    fn has_fallback(&self) -> bool {
        self.load().len() > 1
    }
    fn rotate(&self) {
        let len = self.load().len();
        if len > 1 {
            if let Ok(mut active) = self.active.lock() {
                *active = active.wrapping_add(1) % len;
            }
        }
    }
    fn endpoint(&self) -> Option<String> {
        let targets = self.load();
        self.selected(&targets).map(|c| c.endpoint.clone())
    }
}

enum Backend {
    Managed(Managed),
    Http(Http),
}
impl Provider for Backend {
    fn permitted(&self, db: &Store, prompt: &str) -> bool {
        match self {
            Self::Managed(p) => p.permitted(db, prompt),
            Self::Http(p) => p.permitted(db, prompt),
        }
    }
    fn prepare(&self, prompt: &str, tools: bool) -> String {
        match self {
            Self::Managed(p) => p.prepare(prompt, tools),
            Self::Http(p) => p.prepare(prompt, tools),
        }
    }
    fn send(&self, body: &str, timeout: Duration) -> Result<Reply, Failure> {
        match self {
            Self::Managed(p) => p.send(body, timeout),
            Self::Http(p) => p.send(body, timeout),
        }
    }
    fn stream_send(
        &self,
        body: &str,
        timeout: Duration,
        cancelled: &dyn Fn() -> bool,
        emit: &mut dyn FnMut(&str) -> bool,
    ) -> Result<Reply, Failure> {
        match self {
            Self::Managed(p) => p.stream_send(body, timeout, cancelled, emit),
            Self::Http(p) => p.stream_send(body, timeout, cancelled, emit),
        }
    }
    fn target(&self) -> Option<TargetInfo> {
        match self {
            Self::Managed(p) => p.target(),
            Self::Http(p) => p.target(),
        }
    }
    fn ready(&self) -> bool {
        match self {
            Self::Managed(p) => p.ready(),
            Self::Http(p) => p.ready(),
        }
    }
    fn has_fallback(&self) -> bool {
        match self {
            Self::Managed(p) => p.has_fallback(),
            Self::Http(p) => p.has_fallback(),
        }
    }
    fn rotate(&self) {
        match self {
            Self::Managed(p) => p.rotate(),
            Self::Http(p) => p.rotate(),
        }
    }
    fn endpoint(&self) -> Option<String> {
        match self {
            Self::Managed(p) => p.endpoint(),
            Self::Http(p) => p.endpoint(),
        }
    }
}

fn spawn_loop<P: Provider + Send + 'static>(
    db: Store,
    mut worker: Worker<P>,
    targets: Option<[String; 2]>,
) -> crate::Result<()> {
    std::thread::Builder::new()
        .name("cloud".into())
        .spawn(move || {
            let c = system();
            let mut monitor = Monitor::default();
            loop {
                let enabled = db.cloud_control().ok().is_some_and(|(enabled, _)| {
                    enabled
                        && targets.as_ref().is_none_or(|t| {
                            t.iter().all(|url| {
                                !db.contains_secret(url).unwrap_or(true)
                                    && !jarvis_storage::looks_secret(url)
                            })
                        })
                });
                if enabled && worker.ready() {
                    match &targets {
                        Some([a, b]) => {
                            monitor.poll(&Https, [a, b]);
                        }
                        None => {
                            let ok = worker.endpoint().is_some_and(|url| reachable_url(&url));
                            monitor.set_online(ok);
                        }
                    }
                    if worker.tick(&db, &c, &monitor).is_err() {
                        eprintln!("Cloud queue unavailable")
                    }
                } else {
                    monitor = Monitor::default()
                }
                let _ = notify(&db, &c);
                let _ = deliver_results(&db, c.unix_seconds().unwrap_or(0));
                c.sleep_ms(30000);
            }
        })
        .map_err(|_| DOWN)?;
    Ok(())
}

type ConfiguredWorker = (Worker<Backend>, Option<[String; 2]>);
fn configured() -> crate::Result<Option<ConfiguredWorker>> {
    configured_for("conversation")
}
fn configured_for(role: &str) -> crate::Result<Option<ConfiguredWorker>> {
    let role = match role {
        "simple" | "conversation" | "reasoning" | "tools" | "coding" => role,
        _ => "conversation",
    };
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
    let probes = match (optional("PROBE_A"), optional("PROBE_B")) {
        (Some(a), Some(b)) if a != b && a.starts_with("https://") && b.starts_with("https://") => {
            Some([a, b])
        }
        _ => None,
    };
    let env_policy = env::var("JARVIS_CLOUD_POLICY").ok();
    let legacy_requested = optional("PROFILE").is_some()
        || optional("URL").is_some()
        || optional("KEY").is_some()
        || matches!(env_policy.as_deref(), Some("always" | "ask"));
    // Managed providers are authoritative when configured, and an idle managed
    // loop stays alive so a provider added through the dashboard later works
    // without restarting the gateway. The legacy env profile remains supported
    // when no managed provider exists.
    let managed_exists = std::path::Path::new("gateway.db").exists();
    let managed_ready =
        managed_exists && configured_all("gateway.db", role).is_ok_and(|c| !c.is_empty());
    let managed_state = managed_exists && Connection::open("gateway.db").is_ok();
    if managed_ready || (!legacy_requested && managed_state) {
        let managed_policy = match env_policy.as_deref() {
            Some("never") => Policy::Never,
            Some("ask") => Policy::Ask,
            _ => Policy::Always,
        };
        let worker = Worker::new(
            Backend::Managed(Managed::new("gateway.db".into(), role.into())),
            Config {
                provider: "managed".into(),
                policy: managed_policy,
                private,
                daily_tokens: 50000,
                daily_micros: 2_000_000,
                max_call_micros: 250_000,
                timeout_ms: 20_000,
            },
        );
        return Ok(Some((worker, probes)));
    }
    let policy = match env_policy.as_deref() {
        Some("always") => Policy::Always,
        Some("ask") => Policy::Ask,
        _ => return Ok(None),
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
    let role_model = optional(&format!(
        "MODEL_{}",
        role.to_ascii_uppercase().replace('-', "_")
    ))
    .filter(|s| s.len() <= 256 && !s.chars().any(char::is_control));
    let http = Http {
        api,
        url,
        model: role_model.unwrap_or(get("MODEL")?),
        key: Secret::new(get("KEY")?),
    };
    if targets[0] == targets[1]
        || targets
            .iter()
            .any(|url| !url.starts_with("https://") || jarvis_storage::looks_secret(url))
        || !valid_endpoint(&http.url)
    {
        return Err(BAD);
    }
    let worker = Worker::new(
        Backend::Http(http),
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
    Ok(Some((worker, Some(targets))))
}

pub(crate) fn start() -> crate::Result<()> {
    let db = store(Store::open("jarvis.db"))?;
    store(db.recover_cloud(now()?))?;
    let Some((worker, targets)) = configured()? else {
        return Ok(());
    };
    spawn_loop(db, worker, targets)
}

fn routing_mode() -> String {
    Connection::open("gateway.db")
        .ok()
        .and_then(|c| {
            c.query_row("select mode from routing where id=1", [], |r| {
                r.get::<_, String>(0)
            })
            .ok()
        })
        .unwrap_or_else(|| "automatic".into())
}

/// Why cloud is or is not ready for one request. Nothing is sent here.
pub(crate) fn preflight(db: &Store) -> super::CloudReason {
    use super::CloudReason as R;
    #[cfg(test)]
    if let Some(decision) = TEST_CLOUD.with(|c| c.borrow().clone()) {
        return match decision {
            TestCloudDecision::Answer(_) | TestCloudDecision::Failed => R::Ready,
            TestCloudDecision::Unavailable(r) | TestCloudDecision::Retryable(r) => r,
        };
    }
    let policy = env::var("JARVIS_CLOUD_POLICY").ok();
    if policy.as_deref() == Some("never") {
        return R::PolicyNever;
    }
    let Ok(Some((worker, _))) = configured() else {
        return R::NotConfigured;
    };
    if !worker.ready() {
        return R::NotConfigured;
    }
    match db.cloud_control() {
        Ok((false, _)) => return R::Disabled,
        Ok(_) => {}
        Err(_) => return R::ProviderError,
    }
    if routing_mode() == "offline_only" {
        return R::OfflineOnly;
    }
    let now = system().unix_seconds().unwrap_or(0);
    if let Ok(Some(health)) = db.provider_health() {
        if health.state == "quota" && health.retry_at.is_none_or(|until| until > now) {
            return R::Quota;
        }
        if health.state == "budget" {
            return R::Budget;
        }
    }
    if worker.config.policy == Policy::Ask {
        return R::ApprovalRequired;
    }
    let env_probes = ["JARVIS_CLOUD_PROBE_A", "JARVIS_CLOUD_PROBE_B"]
        .iter()
        .filter_map(|k| env::var(k).ok())
        .filter(|u| {
            u.starts_with("https://") && u.len() <= 4096 && !jarvis_storage::looks_secret(u)
        })
        .collect::<Vec<_>>();
    if env_probes.len() == 2 && !env_probes.iter().any(|u| Https.check(u)) {
        return R::Offline;
    }
    if let Some(endpoint) = worker.endpoint() {
        if endpoint.starts_with("https://")
            && (!reachable_url(&endpoint) || jarvis_storage::looks_secret(&endpoint))
        {
            return R::Unreachable;
        }
    }
    R::Ready
}

/// Answer one chat message synchronously with the configured provider. This
/// reuses the worker's redaction, secret checks, cloud switch, policy and
/// budget controls. It never queues or retries ambiguous work itself.
#[allow(dead_code)]
pub(crate) fn answer(db: &Store, text: &str) -> DirectAnswer {
    answer_with_context(db, text, None)
}
pub(crate) fn answer_with_context(db: &Store, text: &str, context: Option<&str>) -> DirectAnswer {
    answer_with_context_role(db, text, context, "conversation")
}
pub(crate) fn answer_with_context_role(
    db: &Store,
    text: &str,
    context: Option<&str>,
    role: &str,
) -> DirectAnswer {
    use super::CloudReason as R;
    if text.trim().is_empty()
        || text.len() > 4096
        || text.to_ascii_lowercase().contains("[private]")
        || db.contains_secret(text).unwrap_or(true)
        || jarvis_storage::looks_secret(text)
    {
        return DirectAnswer::Unavailable(R::ProviderError);
    }
    #[cfg(test)]
    if let Some(decision) = TEST_CLOUD.with(|c| c.borrow().clone()) {
        TEST_CLOUD_CALLS.with(|c| c.set(c.get() + 1));
        return match decision {
            TestCloudDecision::Answer(s) => DirectAnswer::Answered(s),
            TestCloudDecision::Failed => DirectAnswer::Failed,
            TestCloudDecision::Unavailable(r) => DirectAnswer::Unavailable(r),
            TestCloudDecision::Retryable(r) => DirectAnswer::Retryable(r),
        };
    }
    let reason = preflight(db);
    if reason != R::Ready {
        return DirectAnswer::Unavailable(reason);
    }
    let Ok(Some((mut worker, _))) = configured_for(role) else {
        return DirectAnswer::Unavailable(R::NotConfigured);
    };
    if !worker.ready() {
        return DirectAnswer::Unavailable(R::NotConfigured);
    }
    let mut prompt = text.to_string();
    if let Some(ctx) = context.filter(|c| !c.trim().is_empty()) {
        let candidate = format!("Recent safe user turns:\n{ctx}\nQuestion: {text}");
        if candidate.len() <= 3500
            && !db.contains_secret(&candidate).unwrap_or(true)
            && !jarvis_storage::looks_secret(&candidate)
        {
            prompt = candidate;
        }
    }
    match worker.respond(db, &system(), &prompt) {
        Ok(s) => DirectAnswer::Answered(s),
        Err(Failure::Paused) => DirectAnswer::Unavailable(match reason {
            R::Ready => R::Disabled,
            other => other,
        }),
        Err(Failure::Rate) => DirectAnswer::Retryable(R::Quota),
        Err(Failure::Budget) => DirectAnswer::Retryable(R::Budget),
        Err(Failure::Unknown) => DirectAnswer::Failed,
        Err(Failure::Invalid) => DirectAnswer::Failed,
    }
}

/// Incremental streaming answer for conversational chat. Uses the same
/// preflight, authorization, redaction, quota and secret checks as
/// `answer_with_context_role`. Returns `(outcome, first_token_ms, streamed)`.
pub(crate) fn answer_with_context_stream(
    db: &Store,
    text: &str,
    context: Option<&str>,
    role: &str,
    cancelled: &dyn Fn() -> bool,
    emit: &mut dyn FnMut(&str) -> bool,
) -> (DirectAnswer, Option<u64>, bool) {
    use super::CloudReason as R;
    if text.trim().is_empty()
        || text.len() > 4096
        || text.to_ascii_lowercase().contains("[private]")
        || db.contains_secret(text).unwrap_or(true)
        || jarvis_storage::looks_secret(text)
    {
        return (DirectAnswer::Unavailable(R::ProviderError), None, false);
    }
    let reason = preflight(db);
    if reason != R::Ready {
        return (DirectAnswer::Unavailable(reason), None, false);
    }
    let Ok(Some((mut worker, _))) = configured_for(role) else {
        return (DirectAnswer::Unavailable(R::NotConfigured), None, false);
    };
    if !worker.ready() {
        return (DirectAnswer::Unavailable(R::NotConfigured), None, false);
    }
    let mut prompt = text.to_string();
    if let Some(ctx) = context.filter(|c| !c.trim().is_empty()) {
        let candidate = format!("Recent safe user turns:\n{ctx}\nQuestion: {text}");
        if candidate.len() <= 3500
            && !db.contains_secret(&candidate).unwrap_or(true)
            && !jarvis_storage::looks_secret(&candidate)
        {
            prompt = candidate;
        }
    }
    let mut streamed = false;
    let result = worker.respond_stream(db, &system(), &prompt, cancelled, &mut |chunk| {
        let ok = emit(chunk);
        if ok {
            streamed = true;
        }
        ok
    });
    match result {
        Ok((s, first)) => (DirectAnswer::Answered(s), first, streamed),
        Err(Failure::Paused) => (
            DirectAnswer::Unavailable(match reason {
                R::Ready => R::Disabled,
                other => other,
            }),
            None,
            streamed,
        ),
        Err(Failure::Rate) => (DirectAnswer::Retryable(R::Quota), None, streamed),
        Err(Failure::Budget) => (DirectAnswer::Retryable(R::Budget), None, streamed),
        Err(Failure::Unknown) => (DirectAnswer::Failed, None, streamed),
        Err(Failure::Invalid) => (DirectAnswer::Failed, None, streamed),
    }
}

/// Deliver completed cloud results once. Telegram results go to the paired
/// owner outbox in gateway.db; dashboard reads the jobs table directly; button
/// results stay unclaimed until the next button press. Android notification
/// uses the existing notification outbox.
fn deliver_results(db: &Store, now: i64) -> jarvis_storage::Result<()> {
    let Ok(jobs) = db.undelivered_results(16) else {
        return Ok(());
    };
    for (id, body, channel) in jobs {
        if body.is_empty() || db.contains_secret(&body)? || jarvis_storage::looks_secret(&body) {
            db.mark_job_delivered(id, now)?;
            continue;
        }
        match channel.as_deref() {
            Some("telegram") => {
                let Ok(state) = Connection::open("gateway.db") else {
                    continue;
                };
                let owner: Option<i64> = state
                    .query_row("select owner from bot", [], |r| r.get(0))
                    .unwrap_or(None);
                if owner.is_none() {
                    continue;
                }
                let text: String = body.chars().take(1024).collect();
                let inserted = state.execute(
                    "insert into outbox(body,due,temporary) select ?,?,0 where (select count(*) from outbox)<256",
                    rusqlite::params![text, now],
                );
                if inserted.is_ok_and(|n| n == 1) {
                    db.mark_job_delivered(id, now)?;
                }
            }
            Some("button") => {}
            _ => {
                db.mark_job_delivered(id, now)?;
            }
        }
    }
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
        if !db.contains_secret(&message)?
            && !jarvis_storage::looks_secret(&message)
            && sink.replace(&key, &message)
        {
            db.cloud_notified(&key)?
        }
    }
    Ok(())
}
#[cfg(test)]
mod live_tests {
    use super::*;
    use std::cell::RefCell;
    use std::io::{BufRead, BufReader, Read, Write};
    use std::net::TcpListener;
    use std::sync::mpsc;

    struct Time(RefCell<u128>);
    impl Time {
        fn new() -> Self {
            Self(RefCell::new(0))
        }
    }
    impl Clock for Time {
        fn unix_seconds(&self) -> Option<i64> {
            Some(1000)
        }
        fn elapsed_ms(&self) -> u128 {
            *self.0.borrow()
        }
        fn sleep_ms(&self, n: u64) {
            *self.0.borrow_mut() += u128::from(n);
        }
    }
    struct Probe;
    impl Reachability for Probe {
        fn check(&self, _: &str) -> bool {
            true
        }
    }
    fn online() -> Monitor {
        let mut m = Monitor::default();
        let urls = ["https://a", "https://b"];
        m.poll(&Probe, urls);
        assert!(matches!(m.poll(&Probe, urls), Some(Event::Online)));
        m
    }
    struct Captured {
        auth: String,
        body: String,
    }
    fn server(
        responses: Vec<u16>,
    ) -> (
        String,
        mpsc::Receiver<Captured>,
        std::thread::JoinHandle<()>,
    ) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!(
            "http://127.0.0.1:{}/v1/chat/completions",
            listener.local_addr().unwrap().port()
        );
        let (tx, rx) = mpsc::channel();
        let handle = std::thread::spawn(move || {
            for status in responses {
                let (mut stream, _) = listener.accept().unwrap();
                stream
                    .set_read_timeout(Some(Duration::from_secs(3)))
                    .unwrap();
                let mut reader = BufReader::new(&stream);
                let mut size = 0;
                let mut auth = String::new();
                for line in reader.by_ref().lines() {
                    let line = line.unwrap();
                    if line.is_empty() {
                        break;
                    }
                    let low = line.to_ascii_lowercase();
                    if let Some(n) = low.strip_prefix("content-length: ") {
                        size = n.parse().unwrap();
                    }
                    if let Some(v) = low.strip_prefix("authorization: ") {
                        auth = v.trim().to_string();
                    }
                }
                let mut bytes = vec![0; size];
                reader.read_exact(&mut bytes).unwrap();
                let body = String::from_utf8(bytes).unwrap();
                tx.send(Captured {
                    auth,
                    body: body.clone(),
                })
                .unwrap();
                if status == 0 {
                    continue;
                }
                let data = if status == 200 {
                    json!({"choices":[{"message":{"content":"ok"}}]}).to_string()
                } else {
                    "{}".to_string()
                };
                write!(
                    stream,
                    "HTTP/1.1 {status} Response\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{data}",
                    data.len()
                )
                .unwrap();
            }
        });
        (url, rx, handle)
    }
    fn temp_db(tag: &str) -> (String, Connection) {
        let mut nonce = [0u8; 8];
        getrandom::fill(&mut nonce).unwrap();
        let path = env::temp_dir()
            .join(format!(
                "jarvis-live-{tag}-{}-{}",
                std::process::id(),
                u64::from_le_bytes(nonce)
            ))
            .to_string_lossy()
            .into_owned();
        let _ = std::fs::remove_file(&path);
        let conn = Connection::open(&path).unwrap();
        conn.execute_batch(include_str!("../state.sql")).unwrap();
        (path, conn)
    }
    fn add_provider(
        conn: &Connection,
        name: &str,
        url: &str,
        model: &str,
        key: &str,
        cost: &str,
        enabled: bool,
    ) {
        providers::upsert_provider(
            conn,
            &json!({
                "name": name,
                "kind": "custom",
                "endpoint": url,
                "model": model,
                "api": "openai",
                "cost": cost,
                "api_key": key,
                "enabled": enabled,
                "daily_tokens": 100000,
                "daily_micros": 1000000,
                "max_call_micros": 100000,
                "timeout_ms": 2000
            }),
            1,
        )
        .unwrap();
    }
    fn worker(path: &str) -> Worker<Managed> {
        Worker::new(
            Managed::new(path.to_string(), "conversation".into()),
            Config {
                provider: "managed".into(),
                policy: Policy::Always,
                private: vec![],
                // Intentionally tiny defaults: each target's own limits must
                // be used instead of these process defaults.
                daily_tokens: 1,
                daily_micros: 1,
                max_call_micros: 1,
                timeout_ms: 1,
            },
        )
    }
    fn state(db: &Store, id: i64) -> String {
        let prefix = format!("{id} ");
        db.listing(jarvis_storage::Listing::Jobs)
            .unwrap()
            .into_iter()
            .find(|s| s.starts_with(&prefix))
            .and_then(|s| s.rsplit(' ').next().map(String::from))
            .unwrap()
    }

    #[test]
    fn key_model_and_routing_changes_apply_without_restart() {
        let (path, conn) = temp_db("replace");
        let (url, rx, handle) = server(vec![200, 200]);
        add_provider(&conn, "primary", &url, "model-one", "key-one", "free", true);
        providers::set_routing(&conn, &json!({"mode":"cloud_preferred"})).unwrap();
        let db = Store::open(":memory:").unwrap();
        db.set_cloud(true).unwrap();
        db.queue_question("first question", 1).unwrap();
        let mut w = worker(&path);
        assert!(w.tick(&db, &Time::new(), &online()).unwrap().is_some());
        assert_eq!(db.cloud_result(1).unwrap().as_deref(), Some("ok"));
        let first = rx.recv().unwrap();
        assert!(first.auth.contains("key-one"), "{}", first.auth);
        assert!(first.body.contains("model-one"), "{}", first.body);

        // Replace key and model through the same live database.
        add_provider(&conn, "primary", &url, "model-two", "key-two", "free", true);
        db.queue_question("second question", 2).unwrap();
        assert!(w.tick(&db, &Time::new(), &online()).unwrap().is_some());
        assert_eq!(db.cloud_result(2).unwrap().as_deref(), Some("ok"));
        let second = rx.recv().unwrap();
        assert!(second.auth.contains("key-two"), "{}", second.auth);
        assert!(second.body.contains("model-two"), "{}", second.body);
        assert!(!second.auth.contains("key-one"));
        handle.join().unwrap();
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn offline_only_pauses_queued_work_and_resumes_after_reauthorization() {
        let (path, conn) = temp_db("offline");
        let (url, rx, handle) = server(vec![200]);
        add_provider(&conn, "primary", &url, "model", "key", "free", true);
        providers::set_routing(&conn, &json!({"mode":"cloud_preferred"})).unwrap();
        let db = Store::open(":memory:").unwrap();
        db.set_cloud(true).unwrap();
        db.queue_question("queued question", 1).unwrap();
        let mut w = worker(&path);

        // Offline-only blocks the outbound call without a restart. The job
        // keeps its ID and stays queued, not failed.
        providers::set_routing(&conn, &json!({"mode":"offline_only"})).unwrap();
        assert!(!w.ready());
        w.tick(&db, &Time::new(), &online()).unwrap();
        assert_eq!(state(&db, 1), "queued");
        assert!(rx.try_recv().is_err());

        // Disabling the provider also leaves queued work waiting.
        providers::set_routing(&conn, &json!({"mode":"cloud_preferred"})).unwrap();
        add_provider(&conn, "primary", &url, "model", "key", "free", false);
        assert!(!w.ready());
        w.tick(&db, &Time::new(), &online()).unwrap();
        assert_eq!(state(&db, 1), "queued");
        assert!(rx.try_recv().is_err());

        // Re-enable and authorize: the same queued job runs.
        add_provider(&conn, "primary", &url, "model", "key", "free", true);
        assert!(w.ready());
        assert!(w.tick(&db, &Time::new(), &online()).unwrap().is_some());
        assert_eq!(state(&db, 1), "done");
        assert_eq!(db.cloud_result(1).unwrap().as_deref(), Some("ok"));
        handle.join().unwrap();
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn removed_provider_does_not_use_cached_credentials() {
        let (path, conn) = temp_db("remove");
        let (url, rx, handle) = server(vec![200]);
        add_provider(&conn, "primary", &url, "model", "old-key", "free", true);
        providers::set_routing(&conn, &json!({"mode":"cloud_preferred"})).unwrap();
        let db = Store::open(":memory:").unwrap();
        db.set_cloud(true).unwrap();
        db.queue_question("work", 1).unwrap();
        let mut w = worker(&path);
        assert!(w.ready());
        assert!(providers::remove_provider(&conn, "primary").unwrap());
        assert!(!w.ready());
        w.tick(&db, &Time::new(), &online()).unwrap();
        assert_eq!(state(&db, 1), "queued");
        assert!(rx.try_recv().is_err());
        add_provider(&conn, "primary", &url, "model", "new-key", "free", true);
        assert!(w.tick(&db, &Time::new(), &online()).unwrap().is_some());
        let captured = rx.recv().unwrap();
        assert!(captured.auth.contains("new-key"));
        assert!(!captured.auth.contains("old-key"));
        handle.join().unwrap();
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn automatic_never_falls_back_to_an_explicit_paid_provider() {
        let (path, conn) = temp_db("auto-paid");
        let (url_free, rx_free, handle_free) = server(vec![400]);
        let (url_paid, rx_paid, handle_paid) = server(vec![200]);
        add_provider(
            &conn,
            "free-one",
            &url_free,
            "free-model",
            "key-free",
            "free",
            true,
        );
        add_provider(
            &conn,
            "paid-one",
            &url_paid,
            "paid-model",
            "key-paid",
            "paid",
            true,
        );
        providers::set_routing(&conn, &json!({"mode":"automatic"})).unwrap();
        let db = Store::open(":memory:").unwrap();
        db.set_cloud(true).unwrap();
        db.queue_question("work", 1).unwrap();
        let mut w = worker(&path);
        w.tick(&db, &Time::new(), &online()).unwrap();
        assert!(rx_free.try_recv().is_ok());
        // The free provider was tried and failed. The explicitly paid provider
        // is unauthorized for automatic mode and must not be called.
        assert!(rx_paid.try_recv().is_err());
        handle_free.join().unwrap();
        drop(handle_paid);
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn automatic_and_free_only_never_call_an_unauthorized_provider() {
        for mode in ["automatic", "cost_optimized"] {
            let (path, conn) = temp_db(&format!("unauthorized-{mode}"));
            let (url_paid, rx_paid, handle_paid) = server(vec![200]);
            add_provider(
                &conn,
                "paid-one",
                &url_paid,
                "paid-model",
                "key-paid",
                "paid",
                true,
            );
            providers::set_routing(&conn, &json!({"mode":mode})).unwrap();
            let db = Store::open(":memory:").unwrap();
            db.set_cloud(true).unwrap();
            db.queue_question("work", 1).unwrap();
            let mut w = worker(&path);
            w.tick(&db, &Time::new(), &online()).unwrap();
            // The paid provider is the only available provider but is not
            // authorized for this mode; it must not be called as a fallback.
            assert!(rx_paid.try_recv().is_err(), "{mode} called a paid provider");
            assert_eq!(state(&db, 1), "queued", "{mode}");
            drop(handle_paid);
            let _ = std::fs::remove_file(path);
        }
        // free_only never authorizes a public paid or unknown-cost provider,
        // even when it has a stored key and is enabled. (Loopback endpoints are
        // treated as local by design, so this uses a public endpoint.)
        let (path, conn) = temp_db("unauthorized-free-only");
        providers::upsert_provider(
            &conn,
            &json!({"name":"paid-public","kind":"openai","model":"paid-model","cost":"paid","api_key":"key-paid","enabled":true}),
            1,
        )
        .unwrap();
        providers::upsert_provider(
            &conn,
            &json!({"name":"unknown-public","kind":"groq","model":"unknown-model","cost":"unknown","api_key":"key-unknown","enabled":true}),
            1,
        )
        .unwrap();
        providers::set_routing(&conn, &json!({"mode":"free_only"})).unwrap();
        assert!(providers::cloud_providers(&conn, "conversation")
            .unwrap()
            .is_empty());
        let db = Store::open(":memory:").unwrap();
        db.set_cloud(true).unwrap();
        db.queue_question("work", 1).unwrap();
        let mut w = worker(&path);
        w.tick(&db, &Time::new(), &online()).unwrap();
        assert_eq!(state(&db, 1), "queued");
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn manual_mode_never_uses_another_provider() {
        let (path, conn) = temp_db("manual");
        let (url_a, rx_a, handle_a) = server(vec![400]);
        let (url_b, rx_b, handle_b) = server(vec![200]);
        add_provider(&conn, "chosen", &url_a, "model-a", "key-a", "free", true);
        add_provider(&conn, "other", &url_b, "model-b", "key-b", "free", true);
        providers::set_routing(
            &conn,
            &json!({"mode":"manual","roles":{"conversation":"chosen"}}),
        )
        .unwrap();
        let db = Store::open(":memory:").unwrap();
        db.set_cloud(true).unwrap();
        db.queue_question("work", 1).unwrap();
        let mut w = worker(&path);
        w.tick(&db, &Time::new(), &online()).unwrap();
        assert!(rx_a.try_recv().is_ok());
        assert!(rx_b.try_recv().is_err());
        handle_a.join().unwrap();
        drop(handle_b);
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn automatic_fallback_uses_its_own_model_key_and_limits() {
        let (path, conn) = temp_db("fallback");
        let (url_a, rx_a, handle_a) = server(vec![400]);
        let (url_b, rx_b, handle_b) = server(vec![200]);
        add_provider(
            &conn,
            "free-one",
            &url_a,
            "primary-model",
            "key-one",
            "free",
            true,
        );
        add_provider(
            &conn,
            "paid-two",
            &url_b,
            "fallback-model",
            "key-two",
            "paid",
            true,
        );
        providers::set_routing(&conn, &json!({"mode":"cloud_preferred"})).unwrap();
        let db = Store::open(":memory:").unwrap();
        db.set_cloud(true).unwrap();
        db.queue_question("work", 1).unwrap();
        let mut w = worker(&path);
        assert!(w.tick(&db, &Time::new(), &online()).unwrap().is_some());
        assert_eq!(state(&db, 1), "done");
        let first = rx_a.recv().unwrap();
        assert!(first.auth.contains("key-one"));
        assert!(first.body.contains("primary-model"));
        let second = rx_b.recv().unwrap();
        assert!(second.auth.contains("key-two"));
        assert!(second.body.contains("fallback-model"));
        handle_a.join().unwrap();
        handle_b.join().unwrap();
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn exhausted_primary_budget_rotates_to_fallback_limits() {
        let (path, conn) = temp_db("budget");
        let (url_a, rx_a, handle_a) = server(vec![]);
        let (url_b, rx_b, handle_b) = server(vec![200]);
        providers::upsert_provider(
            &conn,
            &json!({
                "name": "tiny", "kind": "custom", "endpoint": url_a,
                "model": "model-a", "api": "openai", "cost": "free",
                "api_key": "key-a", "enabled": true,
                "daily_tokens": 1, "daily_micros": 1000000,
                "max_call_micros": 100000, "timeout_ms": 2000
            }),
            1,
        )
        .unwrap();
        add_provider(&conn, "fallback", &url_b, "model-b", "key-b", "paid", true);
        providers::set_routing(&conn, &json!({"mode":"cloud_preferred"})).unwrap();
        let db = Store::open(":memory:").unwrap();
        db.set_cloud(true).unwrap();
        db.queue_question("work", 1).unwrap();
        let mut w = worker(&path);
        assert!(w.tick(&db, &Time::new(), &online()).unwrap().is_some());
        assert_eq!(state(&db, 1), "done");
        assert!(rx_a.try_recv().is_err());
        let second = rx_b.recv().unwrap();
        assert!(second.body.contains("model-b"));
        handle_a.join().unwrap();
        handle_b.join().unwrap();
        let _ = std::fs::remove_file(path);
    }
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
