pub mod clients;
pub mod cluster;
mod governor;
mod process;
pub use governor::{threads, ResourceGovernor};
use jarvis_core::{Clock, Fs, Net, Proc, System};
pub use process::ServiceProc;
use serde::Deserialize;
use std::{collections::BTreeMap, process::Child};
#[cfg(test)]
mod tests;

#[derive(Debug, PartialEq, Eq)]
pub enum Failure {
    Invalid,
    Busy,
    Unavailable,
    Interrupted,
}
impl std::fmt::Display for Failure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Invalid => "Invalid service configuration or input.",
            Self::Busy => "Resources are busy. Please try again.",
            Self::Unavailable => "Service unavailable. Please try again.",
            Self::Interrupted => "Response interrupted.",
        })
    }
}
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, serde::Serialize, Debug, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Role {
    Chat,
    Embed,
    Stt,
    Tts,
    Rerank,
    Tier2,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Spec {
    command: String,
    #[serde(default)]
    args: Vec<String>,
    #[serde(default)]
    env: BTreeMap<String, String>,
    port: Option<u16>,
    socket: Option<String>,
    probe: String,
    rss_mb: u32,
    warm_s: u32,
    #[serde(default)]
    priority: u8,
    #[serde(default)]
    oom_score_adj: u16,
    #[serde(default)]
    affinity: u64,
    #[serde(default)]
    pub offload: bool,
    #[serde(default)]
    benchmark_passed: bool,
    model_file: Option<String>,
}
impl Spec {
    fn valid(&self) -> bool {
        self.command.starts_with('/')
            && self.rss_mb > 0
            && self.affinity.leading_zeros() as usize + libc::CPU_SETSIZE as usize >= 64
            && self.oom_score_adj <= 300
            && matches!(
                (self.port, &self.socket),
                (Some(1..), None) | (None, Some(_))
            )
            && self
                .socket
                .as_ref()
                .is_none_or(|p| p.starts_with('/') && p.len() < 108)
            && self.probe.starts_with('/')
            && self.probe.bytes().all(|b| b.is_ascii_graphic())
            && !self
                .args
                .iter()
                .any(|a| a.starts_with("--mlock") || a.starts_with("--no-mmap"))
            && !self.env.keys().any(|key| {
                key.starts_with("LLAMA_ARG_MLOCK") || key.starts_with("LLAMA_ARG_NO_MMAP")
            })
    }
    fn required(&self) -> u64 {
        (u64::from(self.rss_mb) * 1024 * 6).div_ceil(5)
    }
}
pub use clients::ModelNet;
#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub enum State {
    Cold,
    Starting,
    Warm,
    Idle,
    Stopping,
}
pub enum Hint {
    Button,
    VoiceNote,
    Transcript,
    Reply,
}
struct Service {
    spec: Spec,
    state: State,
    child: Option<Child>,
    last: u128,
    expires: u128,
    retry: u128,
    failures: u8,
}
pub struct ServiceManager<P: ServiceProc + ModelNet> {
    pub platform: P,
    pub governor: ResourceGovernor,
    services: BTreeMap<Role, Service>,
    next_poll: u128,
}
impl<P: ServiceProc + ModelNet> ServiceManager<P> {
    pub fn new(platform: P, config: &str) -> Result<Self, Failure> {
        if config.len() > 65536 {
            return Err(Failure::Invalid);
        }
        let specs: BTreeMap<Role, Spec> = toml::from_str(config).map_err(|_| Failure::Invalid)?;
        if specs.values().any(|s| {
            !s.valid()
                || specs
                    .values()
                    .filter(|t| s.port == t.port && s.socket == t.socket)
                    .count()
                    != 1
        }) {
            return Err(Failure::Invalid);
        }
        let services = specs
            .into_iter()
            .map(|(role, spec)| {
                (
                    role,
                    Service {
                        spec,
                        state: State::Cold,
                        child: None,
                        last: 0,
                        expires: 0,
                        retry: 0,
                        failures: 0,
                    },
                )
            })
            .collect();
        Ok(Self {
            platform,
            services,
            governor: ResourceGovernor::default(),
            next_poll: 0,
        })
    }
    pub fn state(&self, r: Role) -> State {
        self.services.get(&r).map_or(State::Cold, |s| s.state)
    }
    fn stop(&mut self, r: Role, failed: bool) {
        let Some(s) = self.services.get_mut(&r) else {
            return;
        };
        s.state = State::Stopping;
        if let Some(child) = s.child.take() {
            self.platform.stop(child)
        }
        s.state = State::Cold;
        if failed {
            s.retry = self.platform.elapsed_ms() + (1000 << s.failures);
            s.failures = (s.failures + 1).min(5);
        } else {
            s.retry = 0;
            s.expires = 0;
            s.failures = 0;
        }
    }
    fn oldest(&self) -> Option<Role> {
        self.services
            .iter()
            .filter(|(_, s)| s.state == State::Idle)
            .min_by_key(|(_, s)| (s.last, s.spec.priority))
            .map(|(&r, _)| r)
    }
    fn admit(&mut self, r: Role) -> Result<(), Failure> {
        let need = self.services[&r].spec.required();
        loop {
            let available = self.governor.sample(&self.platform).ok_or(Failure::Busy)?;
            let pending: u64 = self
                .services
                .values()
                .filter_map(|s| {
                    s.child.as_ref().map(|c| {
                        s.spec
                            .required()
                            .saturating_sub(governor::rss(&self.platform, c.id()))
                    })
                })
                .sum();
            if self.governor.pressure {
                while let Some(victim) = self.oldest() {
                    self.stop(victim, false)
                }
                return Err(Failure::Busy);
            }
            if self.governor.headroom(available) >= need + pending {
                return Ok(());
            }
            let victim = self.oldest().ok_or(Failure::Busy)?;
            self.stop(victim, false);
        }
    }
    fn start(&mut self, r: Role) -> Result<(), Failure> {
        let s = self.services.get(&r).ok_or(Failure::Invalid)?;
        if s.child.is_some() {
            return Ok(());
        }
        if self.platform.elapsed_ms() < s.retry {
            return Err(Failure::Busy);
        }
        self.admit(r)?;
        let s = self.services.get_mut(&r).ok_or(Failure::Invalid)?;
        s.last = self.platform.elapsed_ms();
        s.state = State::Starting;
        match self.platform.launch(&s.spec) {
            Ok(child) => {
                s.child = Some(child);
                self.next_poll = 0;
                Ok(())
            }
            Err(e) => {
                self.stop(r, true);
                Err(e)
            }
        }
    }
    fn ready(&mut self, r: Role) -> Result<bool, Failure> {
        let s = self.services.get_mut(&r).ok_or(Failure::Invalid)?;
        let alive = s
            .child
            .as_mut()
            .is_some_and(|c| matches!(c.try_wait(), Ok(None)));
        if alive && self.platform.healthy(&s.spec) {
            s.state = State::Idle;
            return Ok(true);
        }
        if alive && s.state == State::Starting && self.platform.elapsed_ms() < s.last + 10000 {
            return Ok(false);
        }
        self.stop(r, true);
        Err(Failure::Unavailable)
    }
    pub fn hint(&mut self, hint: Hint) -> Result<(), Failure> {
        let r = match hint {
            Hint::Button | Hint::VoiceNote => Role::Stt,
            Hint::Transcript => Role::Chat,
            Hint::Reply => Role::Tts,
        };
        self.start(r)?;
        let s = self.services.get_mut(&r).ok_or(Failure::Invalid)?;
        s.expires = s.expires.max(self.platform.elapsed_ms() + 5000);
        if s.state == State::Starting {
            self.ready(r)?;
        }
        Ok(())
    }
    fn run<T>(
        &mut self,
        r: Role,
        call: &mut impl FnMut(clients::Endpoint<'_>) -> Result<T, Failure>,
    ) -> Result<T, Failure> {
        self.start(r)?;
        for _ in 0..=100 {
            if self.ready(r)? {
                let s = self.services.get_mut(&r).ok_or(Failure::Invalid)?;
                s.state = State::Warm;
                let result = call(clients::Endpoint {
                    spec: &s.spec,
                    net: &self.platform,
                });
                if matches!(result, Err(Failure::Unavailable | Failure::Interrupted)) {
                    self.stop(r, true);
                } else {
                    s.failures = 0;
                    s.last = self.platform.elapsed_ms();
                    s.state = State::Idle;
                    s.expires = s.last + u128::from(s.spec.warm_s) * 1000;
                    if s.spec.warm_s == 0 || matches!(r, Role::Stt | Role::Tts) {
                        self.stop(r, false)
                    }
                }
                return result;
            }
            self.platform.sleep_ms(100)
        }
        self.stop(r, true);
        Err(Failure::Unavailable)
    }
    /// Run non-urgent model work only when battery and temperature permit.
    pub fn background<T>(
        &mut self,
        r: Role,
        call: impl FnMut(clients::Endpoint<'_>) -> Result<T, Failure>,
    ) -> Result<T, Failure> {
        if self.governor.sample(&self.platform).is_none() || self.governor.defer_background {
            return Err(Failure::Busy);
        }
        self.request(r, call)
    }
    /// Only replay-safe operations. Return Interrupted after publishing any output.
    pub fn request<T>(
        &mut self,
        r: Role,
        mut call: impl FnMut(clients::Endpoint<'_>) -> Result<T, Failure>,
    ) -> Result<T, Failure> {
        match self.run(r, &mut call) {
            Err(Failure::Unavailable) => {
                let delay = self.services[&r]
                    .retry
                    .saturating_sub(self.platform.elapsed_ms());
                self.platform.sleep_ms(delay as u64);
                if let Some(s) = self.services.get_mut(&r) {
                    s.retry = 0;
                }
                self.run(r, &mut call)
            }
            other => other,
        }
    }
    pub fn tick(&mut self) {
        let now = self.platform.elapsed_ms();
        if now < self.next_poll
            && !self
                .services
                .values()
                .any(|s| s.child.is_some() && s.expires <= now)
        {
            return;
        }
        for r in [
            Role::Chat,
            Role::Embed,
            Role::Stt,
            Role::Tts,
            Role::Rerank,
            Role::Tier2,
        ] {
            let Some(s) = self.services.get(&r) else {
                continue;
            };
            if s.expires <= now && s.retry <= now {
                self.stop(r, false);
                continue;
            }
            if s.expires <= now || (s.child.is_none() && self.start(r).is_err()) {
                continue;
            }
            let _ = self.ready(r);
        }
        let available = self.governor.sample(&self.platform);
        if self.governor.pressure || available.is_none_or(|a| self.governor.headroom(a) == 0) {
            while let Some(victim) = self.oldest() {
                self.stop(victim, false)
            }
        }
        self.next_poll = now + self.poll_ms();
    }
    pub fn poll_ms(&self) -> u128 {
        if self
            .services
            .values()
            .any(|s| s.child.is_some() || s.retry != 0)
        {
            1000
        } else {
            10000
        }
    }
}
impl<P: ServiceProc + ModelNet> Drop for ServiceManager<P> {
    fn drop(&mut self) {
        for s in self.services.values_mut() {
            if let Some(c) = s.child.take() {
                self.platform.stop(c)
            }
        }
    }
}
