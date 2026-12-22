use jarvis_core::Fs;
use serde::{Deserialize, Serialize};
use std::sync::{Arc, Mutex};

/// Engineering resource profiles. Every budget is configurable; profiles only
/// change defaults. Android thermal protections are never disabled.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Profile {
    LowMemory,
    Balanced,
    Charging,
    Performance,
    Emergency,
}
impl Profile {
    pub fn parse(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "low_memory" | "low-memory" => Some(Self::LowMemory),
            "balanced" => Some(Self::Balanced),
            "charging" => Some(Self::Charging),
            "performance" => Some(Self::Performance),
            "emergency" => Some(Self::Emergency),
            _ => None,
        }
    }
    pub fn as_str(self) -> &'static str {
        match self {
            Self::LowMemory => "LOW_MEMORY",
            Self::Balanced => "BALANCED",
            Self::Charging => "CHARGING",
            Self::Performance => "PERFORMANCE",
            Self::Emergency => "EMERGENCY",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Budgets {
    /// Safety reserve kept free at all times. 350 MiB initial target.
    pub reserve_mb: u64,
    pub heavy_concurrency: usize,
    pub graph_depth: usize,
    pub agent_steps: u32,
    pub delegation_depth: u32,
    pub batch: usize,
    pub max_graph_nodes: usize,
}
impl Default for Budgets {
    fn default() -> Self {
        Self {
            reserve_mb: 350,
            heavy_concurrency: 1,
            graph_depth: 2,
            agent_steps: 6,
            delegation_depth: 2,
            batch: 32,
            max_graph_nodes: 200,
        }
    }
}
impl Budgets {
    pub fn validate(&self) -> Result<(), String> {
        if self.heavy_concurrency == 0 || self.heavy_concurrency > 2 {
            return Err("heavy_concurrency must be 1 or 2".into());
        }
        if self.graph_depth == 0 || self.graph_depth > 4 {
            return Err("graph_depth must be 1..=4".into());
        }
        if self.agent_steps == 0 || self.agent_steps > 24 {
            return Err("agent_steps must be 1..=24".into());
        }
        if self.delegation_depth > 4 {
            return Err("delegation_depth must be 0..=4".into());
        }
        if self.batch == 0 || self.batch > 500 {
            return Err("batch must be 1..=500".into());
        }
        if self.reserve_mb > 4096 {
            return Err("reserve_mb too large".into());
        }
        Ok(())
    }
}

fn kb_field(text: &str, key: &str) -> Option<u64> {
    let mut fields = text
        .lines()
        .find_map(|line| line.strip_prefix(key))?
        .split_whitespace();
    let value = fields.next()?.parse().ok()?;
    (fields.next() == Some("kB")).then_some(value)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ResourceState {
    pub available_kb: Option<u64>,
    pub battery: Option<u32>,
    pub charging: bool,
    pub temp_deci_c: Option<u32>,
    pub reserve_mb: u64,
    pub configured: Profile,
    pub effective: Profile,
}
impl ResourceState {
    pub fn evaluate(fs: &impl Fs, configured: Profile, reserve_mb: u64) -> Self {
        let mem =
            String::from_utf8(fs.read("/proc/meminfo").unwrap_or_default()).unwrap_or_default();
        let available_kb = kb_field(&mem, "MemAvailable:");
        let battery = String::from_utf8(
            fs.read("/sys/class/power_supply/battery/capacity")
                .unwrap_or_default(),
        )
        .ok()
        .and_then(|s| s.trim().parse().ok());
        let status = String::from_utf8(
            fs.read("/sys/class/power_supply/battery/status")
                .unwrap_or_default(),
        )
        .unwrap_or_default();
        let charging = matches!(status.trim(), "Charging" | "Full");
        let temp_deci_c = String::from_utf8(
            fs.read("/sys/class/power_supply/battery/temp")
                .unwrap_or_default(),
        )
        .ok()
        .and_then(|s| s.trim().parse().ok());
        let headroom_mb = available_kb.map(|k| k / 1024);
        let effective = if headroom_mb.is_some_and(|h| h <= reserve_mb / 2)
            || temp_deci_c.is_some_and(|t| t >= 450)
            || battery.is_some_and(|b| b <= 5 && !charging)
        {
            Profile::Emergency
        } else if headroom_mb.is_some_and(|h| h <= reserve_mb)
            || temp_deci_c.is_some_and(|t| t > 400)
            || battery.is_some_and(|b| b < 15 && !charging)
        {
            Profile::LowMemory
        } else {
            configured
        };
        Self {
            available_kb,
            battery,
            charging,
            temp_deci_c,
            reserve_mb,
            configured,
            effective,
        }
    }
    pub fn headroom_kb(&self) -> u64 {
        self.available_kb
            .unwrap_or(0)
            .saturating_sub(self.reserve_mb.saturating_mul(1024))
    }
    pub fn thermal_ok(&self) -> bool {
        self.temp_deci_c.is_none_or(|t| t <= 400)
    }
    /// Only one heavy workload admits at a time by default; a second only when
    /// the profile is PERFORMANCE or CHARGING and memory headroom permits.
    pub fn heavy_slots(&self) -> usize {
        match self.effective {
            Profile::Emergency | Profile::LowMemory | Profile::Balanced => 1,
            Profile::Charging | Profile::Performance => 2,
        }
    }
    pub fn allow_heavy(&self, need_mb: u64) -> bool {
        !matches!(self.effective, Profile::Emergency | Profile::LowMemory)
            && self.thermal_ok()
            && self.headroom_kb() / 1024 >= need_mb
    }
    pub fn allow_background(&self) -> bool {
        matches!(
            self.effective,
            Profile::Balanced | Profile::Charging | Profile::Performance
        ) && self.thermal_ok()
            && self.headroom_kb() > 0
    }
}

/// Cross-thread heavy-work permit. Held only for the duration of one heavy
/// task (agent execution, graph rebuild, embedding batch).
#[derive(Default)]
pub struct HeavyGate {
    active: Arc<Mutex<usize>>,
}
impl HeavyGate {
    pub fn try_acquire(&self, slots: usize) -> Option<HeavyGuard> {
        let slots = slots.max(1);
        let mut active = self.active.lock().ok()?;
        if *active >= slots {
            return None;
        }
        *active += 1;
        Some(HeavyGuard {
            gate: Arc::clone(&self.active),
        })
    }
    pub fn active(&self) -> usize {
        self.active.lock().map(|g| *g).unwrap_or(0)
    }
}
pub struct HeavyGuard {
    gate: Arc<Mutex<usize>>,
}
impl Drop for HeavyGuard {
    fn drop(&mut self) {
        if let Ok(mut active) = self.gate.lock() {
            *active = active.saturating_sub(1);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use jarvis_core::System;
    struct Fake(std::collections::BTreeMap<String, Vec<u8>>);
    impl Fs for Fake {
        fn read(&self, path: &str) -> Result<Vec<u8>, jarvis_core::Error> {
            self.0
                .get(path)
                .cloned()
                .ok_or(jarvis_core::Error::Unavailable)
        }
    }
    fn fake(mem_mb: u64, battery: u32, status: &str, temp: u32) -> Fake {
        let mut m = std::collections::BTreeMap::new();
        m.insert(
            "/proc/meminfo".into(),
            format!("MemTotal: 2000000 kB\nMemAvailable: {} kB\n", mem_mb * 1024).into_bytes(),
        );
        m.insert(
            "/sys/class/power_supply/battery/capacity".into(),
            battery.to_string().into_bytes(),
        );
        m.insert(
            "/sys/class/power_supply/battery/status".into(),
            status.as_bytes().to_vec(),
        );
        m.insert(
            "/sys/class/power_supply/battery/temp".into(),
            temp.to_string().into_bytes(),
        );
        Fake(m)
    }
    #[test]
    fn profiles_reserve_and_pressure() {
        let b = Budgets::default();
        assert_eq!(b.reserve_mb, 350);
        assert!(b.validate().is_ok());
        // 1200 MiB available, discharging at 80%: balanced, 850 MiB headroom.
        let fs = fake(1200, 80, "Discharging", 300);
        let s = ResourceState::evaluate(&fs, Profile::Balanced, 350);
        assert_eq!(s.effective, Profile::Balanced);
        assert_eq!(s.headroom_kb() / 1024, 850);
        assert!(s.allow_heavy(600));
        assert!(s.allow_background());
        // Below reserve: LOW_MEMORY, heavy refused, background stopped.
        let fs = fake(300, 80, "Discharging", 300);
        let s = ResourceState::evaluate(&fs, Profile::Balanced, 350);
        assert_eq!(s.effective, Profile::LowMemory);
        assert!(!s.allow_heavy(10));
        assert!(!s.allow_background());
        // Thermal pressure: defer heavy.
        let fs = fake(1200, 80, "Discharging", 420);
        let s = ResourceState::evaluate(&fs, Profile::Charging, 350);
        assert_eq!(s.effective, Profile::LowMemory);
        assert!(!s.thermal_ok());
        assert!(!s.allow_heavy(10));
        // Emergency conditions.
        let fs = fake(100, 4, "Discharging", 300);
        let s = ResourceState::evaluate(&fs, Profile::Performance, 350);
        assert_eq!(s.effective, Profile::Emergency);
        assert_eq!(s.heavy_slots(), 1);
        // Unknown files never invent device facts.
        let s = ResourceState::evaluate(&System::new(Default::default()), Profile::Balanced, 350);
        // On a host without battery files, charging is false and temperature is
        // unknown, so thermal checks stay permissive and memory comes from procfs.
        assert!(s.temp_deci_c.is_none());
        // Heavy gate allows one workload by default and two in PERFORMANCE.
        let gate = HeavyGate::default();
        let a = gate.try_acquire(1).unwrap();
        assert!(gate.try_acquire(1).is_none());
        drop(a);
        let a = gate.try_acquire(2).unwrap();
        let b2 = gate.try_acquire(2).unwrap();
        assert_eq!(gate.active(), 2);
        assert!(gate.try_acquire(2).is_none());
        drop(a);
        drop(b2);
        assert_eq!(gate.active(), 0);
    }
}
