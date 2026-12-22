#[cfg(test)]
mod tests;
use super::*;
use jarvis_core::Secret;
use serde::Serialize;
use std::{io, net::SocketAddr};
mod transport;
pub use transport::{
    daemon, daemon_cortex, daemon_cortex_in, remove, CortexHandler, Peer, CORTEX_OPS,
};

#[derive(Serialize, Deserialize)]
struct Health {
    free_kb: u64,
    temp: Option<u32>,
    battery: Option<u32>,
    load: f64,
    models: BTreeMap<Role, u64>,
    eligible: bool,
    tier2_eligible: bool,
}
impl Health {
    fn sample<P: ServiceProc + ModelNet>(m: &mut ServiceManager<P>) -> Self {
        let read = |path| String::from_utf8(m.platform.read(path).ok()?).ok();
        let number = |path| read(path)?.trim().parse().ok();
        let free_kb = m.governor.sample(&m.platform).unwrap_or_default();
        let mut health = Self {
            tier2_eligible: false,
            free_kb,
            temp: number("/sys/class/power_supply/battery/temp"),
            battery: number("/sys/class/power_supply/battery/capacity"),
            load: read("/proc/loadavg")
                .and_then(|s| s.split_whitespace().next()?.parse().ok())
                .unwrap_or(f64::MAX),
            models: m
                .services
                .iter()
                .filter(|(r, s)| {
                    s.spec.offload
                        && (**r != Role::Tier2 || s.spec.benchmark_passed)
                        && s.spec
                            .model_file
                            .as_deref()
                            .is_none_or(|p| m.platform.exists(p))
                })
                .map(|(&r, s)| (r, s.spec.required()))
                .collect(),
            eligible: !m.governor.defer_background,
        };
        health.tier2_eligible = health.admits(Role::Tier2);
        health
    }
    fn admits(&self, r: Role) -> bool {
        self.eligible
            && matches!(self.temp, Some(1..=400))
            && matches!(self.battery, Some(20..=100))
            && self
                .models
                .get(&r)
                .is_some_and(|n| *n > 0 && *n <= ResourceGovernor::default().headroom(self.free_kb))
    }
}
#[derive(Default)]
struct Speed {
    ms: f64,
    rate: f64,
}
impl Speed {
    fn record(&mut self, ms: f64, size: usize) {
        let ms = ms.max(1.);
        let w = if self.ms == 0. { 1. } else { 0.25 };
        self.ms += w * (ms - self.ms);
        self.rate += w * ((size.max(1) as f64 / ms) - self.rate);
    }
    fn estimate(&self, size: usize) -> f64 {
        if self.ms == 0. {
            1000.
        } else {
            (self.ms + size as f64 / self.rate) / 2.
        }
    }
}
#[derive(Default)]
struct Cost {
    local: Speed,
    remote: Speed,
}
impl Cost {
    fn choose(&self, h: &Health, r: Role, size: usize, local_ok: bool) -> bool {
        h.admits(r)
            && (!local_ok
                || r == Role::Tier2
                || self.remote.estimate(size) * (1. + h.load.max(0.) / 10.)
                    < self.local.estimate(size))
    }
}
struct Invite {
    code: Secret<Vec<u8>>,
    until: u128,
}
impl Invite {
    fn new(code: Vec<u8>, now: u128) -> io::Result<Self> {
        if code.len() != 32 {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        Ok(Self {
            code: Secret::new(code),
            until: now + 300000,
        })
    }
    fn accept(&mut self, value: &[u8], now: u128) -> bool {
        if now >= self.until || self.code.expose() != value {
            return false;
        }
        self.until = 0;
        true
    }
}
fn path(r: Role) -> &'static str {
    match r {
        Role::Chat | Role::Tier2 => "/completion",
        Role::Stt => "/transcribe",
        Role::Tts => "/synthesize",
        Role::Embed => "/v1/embeddings",
        Role::Rerank => "/rerank",
    }
}
fn infer(ep: clients::Endpoint<'_>, r: Role, data: &[u8]) -> Result<Vec<u8>, Failure> {
    let mut events = Vec::new();
    let mut collect = |v| events.push(v);
    let stream = matches!(r, Role::Chat | Role::Tier2);
    let out = ep
        .net
        .http(
            ep.spec,
            path(r),
            Some(data),
            if stream { Some(&mut collect) } else { None },
        )
        .map_err(|_| Failure::Unavailable)?;
    if stream {
        serde_json::to_vec(&events).map_err(|_| Failure::Invalid)
    } else {
        Ok(out)
    }
}
#[derive(Deserialize, Clone, Copy, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum Policy {
    Sensitive,
    Public,
    HardOffline,
}
pub struct Cluster {
    peer: Peer,
    costs: BTreeMap<Role, Cost>,
}
impl Cluster {
    pub fn new(peer: Peer) -> Self {
        Self {
            peer,
            costs: BTreeMap::new(),
        }
    }
    pub fn call<P: ServiceProc + ModelNet, T>(
        &mut self,
        m: &mut ServiceManager<P>,
        role: Role,
        policy: Policy,
        size: usize,
        mut call: impl FnMut(clients::Endpoint<'_>) -> Result<T, Failure>,
    ) -> Result<T, Failure> {
        if role == Role::Tier2 {
            return Err(Failure::Invalid);
        }
        let s = m.services.get(&role).ok_or(Failure::Invalid)?;
        let public = s.spec.offload && policy != Policy::Sensitive;
        let r = if policy == Policy::HardOffline && role == Role::Chat {
            Role::Tier2
        } else {
            role
        };
        let cost = self.costs.entry(r).or_default();
        let start = m.platform.elapsed_ms();
        let selected = public
            && self
                .peer
                .health()
                .is_ok_and(|h| cost.choose(&h, r, size, Health::sample(m).admits(role)));

        if selected {
            eprintln!("cluster {r:?} extension");
            let net = Remote(&self.peer, r);
            let result = call(clients::Endpoint {
                net: &net,
                spec: &m.services[&role].spec,
            });
            cost.remote
                .record((m.platform.elapsed_ms() - start) as f64, size);
            if result.is_ok() {
                return result;
            }
        }
        eprintln!("cluster {role:?} local");
        let start = m.platform.elapsed_ms();
        let reply = m.run(role, &mut call);
        cost.local
            .record((m.platform.elapsed_ms() - start) as f64, size);
        reply
    }
}
struct Remote<'a>(&'a Peer, Role);
impl Net for Remote<'_> {
    fn reachable(&self, _: SocketAddr) -> bool {
        false
    }
}
impl ModelNet for Remote<'_> {
    fn http(
        &self,
        _: &Spec,
        url: &str,
        body: Option<&[u8]>,
        event: Option<&mut dyn FnMut(serde_json::Value)>,
    ) -> io::Result<Vec<u8>> {
        if url != path(self.1) {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        let bytes = self
            .0
            .request(self.1, body.ok_or(io::ErrorKind::InvalidInput)?)?;
        if let Some(emit) = event {
            let events: Vec<serde_json::Value> = serde_json::from_slice(&bytes)?;
            if !events.last().is_some_and(|v| v["stop"] == true) {
                return Err(io::ErrorKind::InvalidData.into());
            }
            for v in events {
                emit(v)
            }
            return Ok(vec![]);
        }
        Ok(bytes)
    }
}
