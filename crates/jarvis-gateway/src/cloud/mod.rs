mod runtime;
pub(crate) use runtime::{
    answer_with_context, answer_with_context_role, answer_with_context_stream, control, preflight,
    service_reachability, start, DirectAnswer,
};
#[cfg(test)]
pub(crate) use runtime::{test_cloud_calls, test_set_cloud, TestCloudDecision};
mod agent;
mod http;
#[cfg(test)]
mod tests;
mod verify;
pub use agent::AgentRunner;
#[cfg(test)]
use agent::Directory;
pub(crate) use http::agent;
pub use http::*;
use jarvis_core::{Clock, Secret};
use jarvis_storage::{looks_secret, Store};
pub use jarvis_voice::{Stt, Tts};
use serde_json::{json, Value};
use std::time::Duration;
pub(crate) use verify::verify;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum CloudReason {
    Ready,
    NotConfigured,
    Disabled,
    PolicyNever,
    OfflineOnly,
    Offline,
    Unreachable,
    Quota,
    Budget,
    ApprovalRequired,
    ProviderError,
}
impl CloudReason {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Ready => "ready",
            Self::NotConfigured => "not_configured",
            Self::Disabled => "disabled",
            Self::PolicyNever => "policy_never",
            Self::OfflineOnly => "offline_only",
            Self::Offline => "offline",
            Self::Unreachable => "unreachable",
            Self::Quota => "quota",
            Self::Budget => "budget",
            Self::ApprovalRequired => "approval_required",
            Self::ProviderError => "provider_error",
        }
    }
}

#[derive(PartialEq, Debug)]
pub enum Event {
    Online,
    Offline,
}
pub trait Reachability {
    fn check(&self, url: &str) -> bool;
}
#[derive(Default)]
pub struct Monitor {
    online: bool,
    pending: bool,
}
impl Monitor {
    pub fn is_online(&self) -> bool {
        self.online
    }
    pub(crate) fn set_online(&mut self, online: bool) {
        self.online = online;
        self.pending = false;
    }
    pub fn poll(&mut self, net: &impl Reachability, urls: [&str; 2]) -> Option<Event> {
        let ok = net.check(urls[0]) | net.check(urls[1]);
        if ok != self.online && self.pending {
            self.pending = false;
            self.online = ok;
            return Some(if ok { Event::Online } else { Event::Offline });
        }
        self.pending = ok != self.online;
        None
    }
}
pub enum Reply {
    Answer(String),
    Tool(String, Value),
}
#[derive(Debug, Clone, Copy)]
pub enum Failure {
    Invalid,
    Rate,
    Unknown,
    Budget,
    /// The owner revoked, disabled or rerouted the provider. The job stays
    /// queued and is not failed or sent.
    Paused,
}
#[derive(Clone, Debug)]
pub struct TargetInfo {
    pub provider: String,
    pub limits: (i64, i64, i64, i64),
}
pub trait Provider {
    fn permitted(&self, db: &Store, prompt: &str) -> bool;
    fn prepare(&self, prompt: &str, tools: bool) -> String;
    fn send(&self, body: &str, timeout: Duration) -> Result<Reply, Failure>;
    /// Current selected provider and its own limits, if supplied dynamically.
    fn target(&self) -> Option<TargetInfo> {
        None
    }
    /// True when at least one authorized target is currently ready.
    fn ready(&self) -> bool {
        true
    }
    /// True when a failed target can move to another configured provider.
    fn has_fallback(&self) -> bool {
        false
    }
    /// Move to the next target after a provider-specific failure or budget.
    fn rotate(&self) {}
    /// Endpoint used only for reachability monitoring of a managed target.
    fn endpoint(&self) -> Option<String> {
        None
    }
    /// Stream a conversational answer. Providers that support server-sent
    /// events override this. Returning `false` from `emit` means the caller
    /// cancelled or disconnected; the request stops and is never repeated.
    fn stream_send(
        &self,
        body: &str,
        timeout: Duration,
        cancelled: &dyn Fn() -> bool,
        emit: &mut dyn FnMut(&str) -> bool,
    ) -> Result<Reply, Failure> {
        if cancelled() {
            return Err(Failure::Unknown);
        }
        let reply = self.send(body, timeout)?;
        if let Reply::Answer(s) = &reply {
            if cancelled() || !emit(s) {
                return Err(Failure::Unknown);
            }
        }
        Ok(reply)
    }
}
#[derive(PartialEq, Default)]
pub enum Policy {
    Always,
    Ask,
    #[default]
    Never,
}
#[derive(Default)]
pub struct Config {
    pub provider: String,
    pub policy: Policy,
    pub private: Vec<String>,
    pub daily_tokens: i64,
    pub daily_micros: i64,
    pub max_call_micros: i64,
    pub timeout_ms: u64,
}

#[derive(Default)]
struct Masks(Vec<Secret<String>>);
impl Masks {
    fn redact(&mut self, s: &str, private: &[String]) -> Result<String, Failure> {
        if s.len() > 8192 || s.contains("[MASK_") || private.len() > 64 {
            return Err(Failure::Invalid);
        }
        let mut out = String::new();
        let mut rest = s;
        while !rest.is_empty() {
            let word = rest.split_whitespace().next().unwrap_or_default();
            let mut n = private
                .iter()
                .filter(|p| rest.starts_with(p.as_str()))
                .map(String::len)
                .max()
                .unwrap_or(0);
            if !rest.starts_with(char::is_whitespace)
                && (word.chars().any(char::is_numeric)
                    || [
                        "sk-", "ghp_", "key=", "token=", "AKIA", "AIza", "Bearer", "bearer",
                    ]
                    .iter()
                    .any(|p| word.contains(p)))
            {
                n = n.max(word.len());
                if word.eq_ignore_ascii_case("bearer") {
                    let tail = rest[word.len()..].trim_start();
                    n = n.max(
                        rest.len() - tail.len()
                            + tail.split_whitespace().next().unwrap_or_default().len(),
                    );
                }
            }
            if n == 0 {
                let ch = rest.chars().next().ok_or(Failure::Invalid)?;
                out.push(ch);
                rest = &rest[ch.len_utf8()..];
                continue;
            }
            if self.0.len() >= 256 {
                return Err(Failure::Invalid);
            }
            out.push_str(&format!("[MASK_{}]", self.0.len()));
            self.0.push(Secret::new(rest[..n].into()));
            rest = &rest[n..];
        }
        if private.iter().any(|p| p.is_empty() || out.contains(p)) {
            return Err(Failure::Invalid);
        }
        Ok(out)
    }
    fn restore(&self, s: &str) -> Result<String, Failure> {
        let mut out = String::new();
        let mut parts = s.split("[MASK_");
        out.push_str(parts.next().unwrap_or_default());
        for part in parts {
            let (idx, tail) = part.split_once(']').ok_or(Failure::Invalid)?;
            let value = self
                .0
                .get(idx.parse::<usize>().map_err(|_| Failure::Invalid)?)
                .ok_or(Failure::Invalid)?;
            if out.len() + value.expose().len() + tail.len() > 16384 {
                return Err(Failure::Invalid);
            }
            out.push_str(value.expose());
            out.push_str(tail)
        }
        Ok(out)
    }
}
pub struct Worker<P> {
    provider: P,
    config: Config,
    failures: u8,
    blocked_until: u128,
}
/// A zero limit means the owner left that limit optional (unlimited).
fn cap_value(value: i64) -> i64 {
    if value <= 0 {
        i64::MAX / 4
    } else {
        value
    }
}
impl<P: Provider> Worker<P> {
    pub fn new(provider: P, config: Config) -> Self {
        Self {
            provider,
            config,
            failures: 0,
            blocked_until: 0,
        }
    }
    /// True when the provider currently has an authorized, enabled target.
    pub fn ready(&self) -> bool {
        self.provider.ready()
    }
    /// Current endpoint for reachability monitoring, if managed dynamically.
    pub fn endpoint(&self) -> Option<String> {
        self.provider.endpoint()
    }
    /// Answer one message synchronously under the same controls as queued
    /// cloud jobs. Ask and Never policies pause instead of sending.
    pub(crate) fn respond(
        &mut self,
        db: &Store,
        c: &impl Clock,
        text: &str,
    ) -> Result<String, Failure> {
        if text.trim().is_empty()
            || text.len() > 4096
            || db.contains_secret(text).unwrap_or(true)
            || looks_secret(text)
            || self.config.policy != Policy::Always
        {
            return Err(Failure::Paused);
        }
        let now = c.unix_seconds().ok_or(Failure::Invalid)?;
        if let Some(health) = db.provider_health().map_err(|_| Failure::Invalid)? {
            if health.state == "quota" {
                if let Some(until) = health.retry_at.filter(|until| *until > now) {
                    let remaining = u128::try_from(until - now)
                        .unwrap_or(0)
                        .saturating_mul(1000);
                    self.blocked_until = self
                        .blocked_until
                        .max(c.elapsed_ms().saturating_add(remaining));
                }
            }
        }
        if self.blocked_until > c.elapsed_ms() {
            return Err(Failure::Paused);
        }
        let provider_name = self
            .provider
            .target()
            .map(|t| t.provider)
            .unwrap_or_else(|| self.config.provider.clone());
        let job = jarvis_storage::CloudJob {
            id: 0,
            agent: false,
            payload: text.to_string(),
        };
        let result = self.execute(db, c, job);
        let now_ms = c.elapsed_ms();
        match result {
            Ok(s) => {
                if !s.is_empty()
                    && s.len() <= 16384
                    && !db.contains_secret(&s).map_err(|_| Failure::Invalid)?
                    && !looks_secret(&s)
                {
                    db.record_provider_health(&provider_name, "ok", "", now, None, false)
                        .map_err(|_| Failure::Invalid)?;
                    Ok(s)
                } else {
                    db.record_provider_health(
                        &provider_name,
                        "error",
                        "invalid provider reply",
                        now,
                        None,
                        false,
                    )
                    .map_err(|_| Failure::Invalid)?;
                    Err(Failure::Invalid)
                }
            }
            Err(Failure::Unknown) => {
                db.record_provider_health(
                    &provider_name,
                    "degraded",
                    "unknown provider result",
                    now,
                    None,
                    false,
                )
                .map_err(|_| Failure::Invalid)?;
                Err(Failure::Unknown)
            }
            Err(Failure::Rate) => {
                let wait: i64 = 300;
                self.blocked_until = now_ms.saturating_add((wait as u128) * 1000);
                db.record_provider_health(
                    &provider_name,
                    "quota",
                    "rate limit or quota reached",
                    now,
                    Some(now.saturating_add(wait)),
                    true,
                )
                .map_err(|_| Failure::Invalid)?;
                Err(Failure::Rate)
            }
            Err(Failure::Budget) => {
                db.record_provider_health(
                    &provider_name,
                    "budget",
                    "daily budget reached",
                    now,
                    None,
                    false,
                )
                .map_err(|_| Failure::Invalid)?;
                Err(Failure::Budget)
            }
            Err(Failure::Paused) => Err(Failure::Paused),
            Err(Failure::Invalid) => {
                db.record_provider_health(
                    &provider_name,
                    "error",
                    "provider rejected the request",
                    now,
                    None,
                    false,
                )
                .map_err(|_| Failure::Invalid)?;
                Err(Failure::Invalid)
            }
        }
    }
    /// Incremental streaming answer under the same authorization, redaction,
    /// budget, quota and health controls as `respond`. Emits only text deltas;
    /// tools are never executed from a stream. Returns the full reply and the
    /// first-token latency in milliseconds when available.
    pub(crate) fn respond_stream(
        &mut self,
        db: &Store,
        c: &impl Clock,
        text: &str,
        cancelled: &dyn Fn() -> bool,
        emit: &mut dyn FnMut(&str) -> bool,
    ) -> Result<(String, Option<u64>), Failure> {
        if text.trim().is_empty()
            || text.len() > 4096
            || db.contains_secret(text).unwrap_or(true)
            || looks_secret(text)
            || self.config.policy != Policy::Always
        {
            return Err(Failure::Paused);
        }
        let now = c.unix_seconds().ok_or(Failure::Invalid)?;
        if let Some(health) = db.provider_health().map_err(|_| Failure::Invalid)? {
            if health.state == "quota" {
                if let Some(until) = health.retry_at.filter(|until| *until > now) {
                    let remaining = u128::try_from(until - now)
                        .unwrap_or(0)
                        .saturating_mul(1000);
                    self.blocked_until = self
                        .blocked_until
                        .max(c.elapsed_ms().saturating_add(remaining));
                }
            }
        }
        if self.blocked_until > c.elapsed_ms() {
            return Err(Failure::Paused);
        }
        let (enabled, _) = db.cloud_control().map_err(|_| Failure::Invalid)?;
        if !enabled {
            return Err(Failure::Paused);
        }
        if !self.provider.ready() {
            return Err(Failure::Paused);
        }
        if !self.provider.permitted(db, text)
            || db.contains_secret(text).unwrap_or(true)
            || looks_secret(text)
        {
            return Err(Failure::Invalid);
        }
        if cancelled() {
            return Err(Failure::Unknown);
        }
        let mut masks = Masks::default();
        let clean = masks.redact(text, &self.config.private)?;
        if db.contains_secret(&clean).unwrap_or(true) || looks_secret(&clean) {
            return Err(Failure::Invalid);
        }
        let provider_name = self
            .provider
            .target()
            .map(|t| t.provider)
            .unwrap_or_else(|| self.config.provider.clone());
        let mut last = Failure::Invalid;
        for attempt in 0..3u8 {
            if !self.provider.ready() {
                return Err(Failure::Paused);
            }
            let body = self.provider.prepare(&clean, false);
            if body.len() > 12288
                || db.contains_secret(&body).unwrap_or(true)
                || looks_secret(&body)
            {
                return Err(Failure::Invalid);
            }
            let tokens = body.len() as i64 + 1024;
            let target = self.provider.target();
            let timeout_ms = target
                .as_ref()
                .map(|t| {
                    if t.limits.3 > 0 {
                        t.limits.3 as u64
                    } else {
                        self.config.timeout_ms
                    }
                })
                .unwrap_or(self.config.timeout_ms);
            let max_call = cap_value(
                target
                    .as_ref()
                    .map(|t| t.limits.2)
                    .unwrap_or(self.config.max_call_micros),
            );
            let daily_tokens = cap_value(
                target
                    .as_ref()
                    .map(|t| t.limits.0)
                    .unwrap_or(self.config.daily_tokens),
            );
            let daily_micros = cap_value(
                target
                    .as_ref()
                    .map(|t| t.limits.1)
                    .unwrap_or(self.config.daily_micros),
            );
            let day = now.div_euclid(86400);
            if !db
                .reserve_cloud(day, tokens, max_call, daily_tokens, daily_micros)
                .map_err(|_| Failure::Invalid)?
            {
                if self.provider.has_fallback() && attempt == 0 {
                    self.provider.rotate();
                    last = Failure::Budget;
                    continue;
                }
                return Err(Failure::Budget);
            }
            let started = c.elapsed_ms();
            let mut first: Option<u64> = None;
            let mut total = 0usize;
            let mut emitted = false;
            let no_masks = clean == text;
            let result = if no_masks {
                let mut sink = |chunk: &str| -> bool {
                    if cancelled() || total.saturating_add(chunk.len()) > 4096 {
                        return false;
                    }
                    if db.contains_secret(chunk).unwrap_or(true) || looks_secret(chunk) {
                        return false;
                    }
                    total += chunk.len();
                    if first.is_none() {
                        first = Some(c.elapsed_ms().saturating_sub(started) as u64);
                    }
                    emitted = true;
                    emit(chunk)
                };
                self.provider.stream_send(
                    &body,
                    Duration::from_millis(timeout_ms.max(1)),
                    cancelled,
                    &mut sink,
                )
            } else {
                match self
                    .provider
                    .send(&body, Duration::from_millis(timeout_ms.max(1)))
                {
                    Ok(Reply::Answer(s)) => match masks.restore(&s) {
                        Ok(restored) if !restored.is_empty() && restored.len() <= 4096 => {
                            first = Some(c.elapsed_ms().saturating_sub(started) as u64);
                            if emit(&restored) {
                                Ok(Reply::Answer(restored))
                            } else {
                                Err(Failure::Unknown)
                            }
                        }
                        _ => Err(Failure::Invalid),
                    },
                    Ok(_) => Err(Failure::Invalid),
                    Err(e) => Err(e),
                }
            };
            match result {
                Ok(Reply::Answer(out)) => {
                    if out.is_empty()
                        || out.len() > 4096
                        || db.contains_secret(&out).map_err(|_| Failure::Invalid)?
                        || looks_secret(&out)
                    {
                        let _ = db.record_provider_health(
                            &provider_name,
                            "error",
                            "invalid provider reply",
                            now,
                            None,
                            false,
                        );
                        return Err(Failure::Invalid);
                    }
                    db.record_provider_health(&provider_name, "ok", "", now, None, false)
                        .map_err(|_| Failure::Invalid)?;
                    return Ok((out, first));
                }
                Ok(Reply::Tool(_, _)) => return Err(Failure::Invalid),
                Err(e) => {
                    let now_ms = c.elapsed_ms();
                    match e {
                        Failure::Rate => {
                            let wait: i64 = 300;
                            self.blocked_until = now_ms.saturating_add((wait as u128) * 1000);
                            let _ = db.record_provider_health(
                                &provider_name,
                                "quota",
                                "rate limit or quota reached",
                                now,
                                Some(now.saturating_add(wait)),
                                true,
                            );
                        }
                        Failure::Budget => {
                            let _ = db.record_provider_health(
                                &provider_name,
                                "budget",
                                "daily budget reached",
                                now,
                                None,
                                false,
                            );
                        }
                        Failure::Unknown => {
                            let _ = db.record_provider_health(
                                &provider_name,
                                "degraded",
                                "unknown provider result",
                                now,
                                None,
                                false,
                            );
                        }
                        Failure::Invalid => {
                            let _ = db.record_provider_health(
                                &provider_name,
                                "error",
                                "provider rejected the request",
                                now,
                                None,
                                false,
                            );
                        }
                        Failure::Paused => return Err(Failure::Paused),
                    }
                    last = e;
                    // A stream that already emitted text, or an uncertain
                    // network result, is never repeated or rotated.
                    if emitted || matches!(e, Failure::Unknown) {
                        return Err(e);
                    }
                    if matches!(e, Failure::Rate | Failure::Invalid | Failure::Budget)
                        && self.provider.has_fallback()
                        && attempt < 2
                    {
                        self.provider.rotate();
                        continue;
                    }
                    return Err(e);
                }
            }
        }
        Err(last)
    }
    pub fn tick(
        &mut self,
        db: &Store,
        c: &impl Clock,
        m: &Monitor,
    ) -> Result<Option<i64>, jarvis_storage::Error> {
        let (enabled, approval) = db.cloud_control()?;
        let now = c.unix_seconds().ok_or(jarvis_storage::Error::Invalid)?;
        let _ = db.expire_cloud_jobs(now);
        // A quota cooldown saved before a restart still applies.
        if let Some(health) = db.provider_health()? {
            if health.state == "quota" {
                if let Some(until) = health.retry_at.filter(|until| *until > now) {
                    let remaining = u128::try_from(until - now)
                        .unwrap_or(0)
                        .saturating_mul(1000);
                    self.blocked_until = self
                        .blocked_until
                        .max(c.elapsed_ms().saturating_add(remaining));
                }
            }
        }
        if !enabled
            || !m.is_online()
            || self.blocked_until > c.elapsed_ms()
            || self.config.policy == Policy::Never
            || self.config.policy == Policy::Ask && approval.is_none()
        {
            return Ok(None);
        }
        let Some(job) = db.claim_cloud(now, approval)? else {
            return Ok(None);
        };
        let id = job.id;
        if db
            .cloud_job_target(id)
            .ok()
            .flatten()
            .is_some_and(|(_, _, cancel)| cancel)
        {
            db.finish_cloud(id, now, "cancelled", "")?;
            return Ok(Some(id));
        }
        let provider_name = self
            .provider
            .target()
            .map(|t| t.provider)
            .unwrap_or_else(|| self.config.provider.clone());
        let result = self.execute(db, c, job);
        if db
            .cloud_job_target(id)
            .ok()
            .flatten()
            .is_some_and(|(_, _, cancel)| cancel)
        {
            db.finish_cloud(id, now, "cancelled", "")?;
            return Ok(Some(id));
        }
        let now_ms = c.elapsed_ms();
        let (state, body) = match result {
            Ok(s) => {
                if !s.is_empty()
                    && s.len() <= 16384
                    && !db.contains_secret(&s)?
                    && !looks_secret(&s)
                {
                    db.record_provider_health(&provider_name, "ok", "", now, None, false)?;
                    ("done", s)
                } else {
                    db.record_provider_health(
                        &provider_name,
                        "error",
                        "invalid provider reply",
                        now,
                        None,
                        false,
                    )?;
                    ("failed", format!("Cloud job {id} failed"))
                }
            }
            Err(Failure::Unknown) => {
                db.record_provider_health(
                    &provider_name,
                    "degraded",
                    "unknown provider result",
                    now,
                    None,
                    false,
                )?;
                (
                    "unknown",
                    format!("Cloud job {id} unknown. Check provider before resubmitting."),
                )
            }
            Err(Failure::Rate) => {
                let wait: i64 = 300;
                self.blocked_until = now_ms.saturating_add((wait as u128) * 1000);
                db.record_provider_health(
                    &provider_name,
                    "quota",
                    "rate limit or quota reached",
                    now,
                    Some(now.saturating_add(wait)),
                    true,
                )?;
                ("queued", String::new())
            }
            Err(Failure::Budget) => {
                db.record_provider_health(
                    &provider_name,
                    "budget",
                    "daily budget reached",
                    now,
                    None,
                    false,
                )?;
                ("queued", String::new())
            }
            Err(Failure::Paused) => ("queued", String::new()),
            Err(_) => {
                db.record_provider_health(
                    &provider_name,
                    "error",
                    "provider rejected the request",
                    now,
                    None,
                    false,
                )?;
                ("failed", format!("Cloud job {id} failed"))
            }
        };
        db.finish_cloud(id, now, state, &body)?;
        Ok(Some(id))
    }
    fn execute(
        &mut self,
        db: &Store,
        c: &impl Clock,
        job: jarvis_storage::CloudJob,
    ) -> Result<String, Failure> {
        if job.payload.is_empty() || job.payload.len() > 4096 {
            return Err(Failure::Invalid);
        }
        if db.contains_secret(&job.payload).unwrap_or(true) || looks_secret(&job.payload) {
            return Err(Failure::Invalid);
        }
        let deadline = c.elapsed_ms().saturating_add(60000);
        let mut left = 32768;
        let mut last = Failure::Rate;
        let mut call = |prompt: &str| {
            if !self.provider.ready() {
                return Err(Failure::Paused);
            }
            if !self.provider.permitted(db, prompt)
                || prompt.to_ascii_lowercase().contains("[private]")
                || db.contains_secret(prompt).unwrap_or(true)
                || looks_secret(prompt)
            {
                return Err(Failure::Invalid);
            }
            let mut masks = Masks::default();
            let clean = masks.redact(prompt, &self.config.private)?;
            if db.contains_secret(&clean).unwrap_or(true) || looks_secret(&clean) {
                return Err(Failure::Invalid);
            }
            for i in 0..3 {
                let (enabled, approval) = db.cloud_control().map_err(|_| Failure::Invalid)?;
                if !enabled || self.config.policy == Policy::Ask && approval != Some(job.id) {
                    return Err(if left == 32768 {
                        Failure::Paused
                    } else {
                        Failure::Invalid
                    });
                }
                if !self.provider.ready() {
                    return Err(Failure::Paused);
                }
                let body = self.provider.prepare(&clean, job.agent);
                if body.len() > 12288
                    || db.contains_secret(&body).unwrap_or(true)
                    || looks_secret(&body)
                    || db.contains_secret(&clean).unwrap_or(true)
                    || looks_secret(&clean)
                {
                    return Err(Failure::Invalid);
                }
                let tokens = body.len() as i64 + 1024;
                let target = self.provider.target();
                let timeout_ms = target
                    .as_ref()
                    .map(|t| {
                        if t.limits.3 > 0 {
                            t.limits.3 as u64
                        } else {
                            self.config.timeout_ms
                        }
                    })
                    .unwrap_or(self.config.timeout_ms);
                let max_call = cap_value(
                    target
                        .as_ref()
                        .map(|t| t.limits.2)
                        .unwrap_or(self.config.max_call_micros),
                );
                let daily_tokens = cap_value(
                    target
                        .as_ref()
                        .map(|t| t.limits.0)
                        .unwrap_or(self.config.daily_tokens),
                );
                let daily_micros = cap_value(
                    target
                        .as_ref()
                        .map(|t| t.limits.1)
                        .unwrap_or(self.config.daily_micros),
                );
                // Revalidate authorization immediately before the outbound
                // request. A revoked key or disabled provider stops here.
                if !self.provider.permitted(db, prompt)
                    || db.contains_secret(prompt).unwrap_or(true)
                    || looks_secret(prompt)
                    || db.contains_secret(&body).unwrap_or(true)
                    || looks_secret(&body)
                {
                    return Err(Failure::Paused);
                }
                let remaining = deadline.saturating_sub(c.elapsed_ms()) as u64;
                let timeout = remaining.min(timeout_ms);
                if timeout == 0 || left < tokens {
                    return Err(Failure::Invalid);
                }
                let day = c.unix_seconds().ok_or(Failure::Invalid)?.div_euclid(86400);
                if !db
                    .reserve_cloud(day, tokens, max_call, daily_tokens, daily_micros)
                    .map_err(|_| Failure::Invalid)?
                {
                    if self.provider.has_fallback() {
                        self.provider.rotate();
                        last = Failure::Budget;
                        let mut jitter = [0];
                        getrandom::fill(&mut jitter).map_err(|_| Failure::Invalid)?;
                        let delay = (100 << i) + u64::from(jitter[0]) % 100;
                        if c.elapsed_ms().saturating_add(delay.into()) >= deadline {
                            return Err(Failure::Budget);
                        }
                        c.sleep_ms(delay);
                        continue;
                    }
                    return Err(if left == 32768 {
                        Failure::Budget
                    } else {
                        Failure::Invalid
                    });
                }
                left -= tokens;
                if !self.provider.ready() {
                    return Err(Failure::Paused);
                }
                match self.provider.send(&body, Duration::from_millis(timeout)) {
                    Ok(r) => {
                        self.failures = 0;
                        if c.elapsed_ms() > deadline {
                            return Err(Failure::Invalid);
                        }
                        return match r {
                            Reply::Answer(s) if s.len() <= 4096 => {
                                Ok(Reply::Answer(masks.restore(&s)?))
                            }
                            Reply::Tool(name, args)
                                if job.agent
                                    && args.to_string().len() <= 3072
                                    && args.as_object().is_some_and(|fields| {
                                        fields.iter().all(|(k, v)| {
                                            !db.contains_secret(k).unwrap_or(true)
                                                && !looks_secret(k)
                                                && v.as_str().is_some_and(|s| {
                                                    !db.contains_secret(s).unwrap_or(true)
                                                        && !looks_secret(s)
                                                })
                                        })
                                    }) =>
                            {
                                Ok(Reply::Tool(name, args))
                            }
                            _ => Err(Failure::Invalid),
                        };
                    }
                    Err(e) => {
                        if matches!(e, Failure::Paused) {
                            return Err(e);
                        }
                        self.failures = self.failures.saturating_add(1);
                        if self.failures >= 3 {
                            self.failures = 0;
                            self.blocked_until = c.elapsed_ms().saturating_add(60000);
                            return Err(e);
                        }
                        let retry = matches!(e, Failure::Rate)
                            || (matches!(e, Failure::Invalid | Failure::Budget)
                                && self.provider.has_fallback());
                        if !retry {
                            return Err(e);
                        }
                        if self.provider.has_fallback()
                            && matches!(e, Failure::Rate | Failure::Invalid | Failure::Budget)
                        {
                            self.provider.rotate();
                        }
                        last = e;
                        let mut jitter = [0];
                        getrandom::fill(&mut jitter).map_err(|_| Failure::Invalid)?;
                        let delay = (100 << i) + u64::from(jitter[0]) % 100;
                        if c.elapsed_ms().saturating_add(delay.into()) >= deadline {
                            return Err(last);
                        }
                        c.sleep_ms(delay);
                    }
                }
            }
            Err(last)
        };
        if job.agent {
            let mut runner = AgentRunner::default();
            // tick admits cloud work only with an online monitor.
            let external = |args: &Value| {
                let mut request = args.clone();
                request["arguments"] =
                    serde_json::from_str(args["arguments"].as_str().ok_or(Failure::Invalid)?)
                        .map_err(|_| Failure::Invalid)?;
                let state = rusqlite::Connection::open_with_flags(
                    "gateway.db",
                    rusqlite::OpenFlags::SQLITE_OPEN_READ_WRITE,
                )
                .map_err(|_| Failure::Invalid)?;
                crate::mcp::client::invoke(db, &state, &request, false, true)
                    .map(|v| v.to_string())
                    .map_err(|_| Failure::Invalid)
            };
            if job.payload.starts_with('{') {
                let spec: Value =
                    serde_json::from_str(&job.payload).map_err(|_| Failure::Invalid)?;
                for item in spec["snapshot"].as_array().ok_or(Failure::Invalid)? {
                    let text = item.as_str().ok_or(Failure::Invalid)?;
                    if db.contains_secret(text).unwrap_or(true) || looks_secret(text) {
                        return Err(Failure::Invalid);
                    }
                    runner.mount(text)?;
                }
                runner.run_with(
                    spec["task"].as_str().ok_or(Failure::Invalid)?,
                    call,
                    external,
                )
            } else {
                runner.run_with(&job.payload, call, external)
            }
        } else if let Reply::Answer(s) = call(&job.payload)? {
            Ok(s)
        } else {
            Err(Failure::Invalid)
        }
    }
}
