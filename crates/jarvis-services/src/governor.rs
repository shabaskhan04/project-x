use jarvis_core::Fs;
fn read(fs: &impl Fs, path: &str) -> Option<String> {
    String::from_utf8(fs.read(path).ok()?).ok()
}
fn number(fs: &impl Fs, path: &str) -> Option<u64> {
    read(fs, path)?.trim().parse().ok()
}
fn kb(text: &str, key: &str) -> Option<u64> {
    let mut fields = text
        .lines()
        .find_map(|line| line.strip_prefix(key))?
        .split_whitespace();
    let value = fields.next()?.parse().ok()?;
    (fields.next() == Some("kB")).then_some(value)
}
pub struct ResourceGovernor {
    pub reserve_mb: u64,
    previous: Option<(u64, u64)>,
    pub pressure: bool,
    pub defer_background: bool,
    pub swap_free_kb: Option<u64>,
}
impl Default for ResourceGovernor {
    fn default() -> Self {
        Self {
            reserve_mb: 150,
            previous: None,
            pressure: false,
            defer_background: true,
            swap_free_kb: None,
        }
    }
}
impl ResourceGovernor {
    pub fn sample(&mut self, fs: &impl Fs) -> Option<u64> {
        let mem = read(fs, "/proc/meminfo").unwrap_or_default();
        self.swap_free_kb = kb(&mem, "SwapFree:");
        if let Some(vm) = read(fs, "/proc/vmstat") {
            let mut scan = 0u64;
            let mut stalls = 0u64;
            for line in vm.lines() {
                let mut parts = line.split_whitespace();
                let key = parts.next().unwrap_or_default();
                let n = parts
                    .next()
                    .and_then(|n| n.parse().ok())
                    .unwrap_or_default();
                if key.starts_with("pgscan") {
                    scan = scan.saturating_add(n)
                }
                if key.starts_with("allocstall") {
                    stalls = stalls.saturating_add(n)
                }
            }
            if let Some((s, a)) = self.previous.replace((scan, stalls)) {
                self.pressure =
                    stalls > a || (scan > s && self.swap_free_kb.unwrap_or_default() == 0);
            }
        }
        let battery = number(fs, "/sys/class/power_supply/battery/capacity");
        let charging = read(fs, "/sys/class/power_supply/battery/status")
            .is_some_and(|v| v.trim() == "Charging");
        self.defer_background = self.pressure
            || !matches!(
                number(fs, "/sys/class/power_supply/battery/temp"),
                Some(1..=400)
            )
            || !matches!(battery, Some(20..=100)) && !charging;
        kb(&mem, "MemAvailable:")
    }
    pub fn headroom(&self, available: u64) -> u64 {
        available.saturating_sub(self.reserve_mb.saturating_mul(1024))
    }
}
pub fn threads(fs: &impl Fs) -> u32 {
    let capacities: Vec<_> = (0..64)
        .filter_map(|i| number(fs, &format!("/sys/devices/system/cpu/cpu{i}/cpu_capacity")))
        .collect();
    let Some(min) = capacities.iter().min() else {
        return 1;
    };
    (capacities.iter().filter(|v| *v > min).count() + 2).min(capacities.len()) as u32
}
pub(crate) fn rss(fs: &impl Fs, pid: u32) -> u64 {
    read(fs, &format!("/proc/{pid}/status"))
        .and_then(|text| kb(&text, "VmRSS:"))
        .unwrap_or_default()
}

impl ResourceGovernor {
    /// Keep transient voice engines mutually exclusive across daemon workers.
    pub fn voice_turn() -> Option<std::sync::MutexGuard<'static, ()>> {
        static ACTIVE: std::sync::Mutex<()> = std::sync::Mutex::new(());
        ACTIVE.try_lock().ok()
    }
}
