//! Device and API telemetry for the owner dashboard.
//!
//! Reads only local kernel files and the gateway's own budget/health rows.
//! Missing files return null, never a guessed value. No vault data is read.
use jarvis_core::{Fs, System};
use jarvis_storage::Store;
use rusqlite::Connection;
use serde_json::{json, Value};
use std::sync::Mutex;

static CPU: Mutex<Option<(u64, u64)>> = Mutex::new(None);

fn read(fs: &System, path: &str) -> Option<String> {
    String::from_utf8(fs.read(path).ok()?).ok()
}

fn number(fs: &System, path: &str) -> Option<u64> {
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

fn mb(kb: u64) -> u64 {
    (kb + 512) / 1024
}

fn round1(value: f64) -> f64 {
    (value * 10.0).round() / 10.0
}

fn battery(fs: &System) -> Value {
    let percent = number(fs, "/sys/class/power_supply/battery/capacity");
    let status = read(fs, "/sys/class/power_supply/battery/status")
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    let charging = status
        .as_deref()
        .is_some_and(|s| s.eq_ignore_ascii_case("charging") || s.eq_ignore_ascii_case("full"));
    let temperature_c =
        number(fs, "/sys/class/power_supply/battery/temp").map(|t| round1(t as f64 / 10.0));
    json!({
        "percent": percent,
        "status": status,
        "charging": charging,
        "temperature_c": temperature_c,
    })
}

fn thermal(fs: &System) -> (Option<f64>, Value) {
    let mut zones = Vec::new();
    let mut cpu = None;
    let mut hottest: Option<f64> = None;
    for i in 0..16 {
        let Some(kind) = read(fs, &format!("/sys/class/thermal/thermal_zone{i}/type")) else {
            continue;
        };
        let Some(raw) = number(fs, &format!("/sys/class/thermal/thermal_zone{i}/temp")) else {
            continue;
        };
        if raw == 0 || raw > 200_000 {
            continue;
        }
        let kind = kind.trim().to_string();
        let temp = round1(raw as f64 / 1000.0);
        let lower = kind.to_ascii_lowercase();
        if cpu.is_none()
            && ["cpu", "soc", "tsens", "cluster", "ap"]
                .iter()
                .any(|needle| lower.contains(needle))
        {
            cpu = Some(temp);
        }
        hottest = Some(hottest.map_or(temp, |v: f64| v.max(temp)));
        if zones.len() < 12 {
            zones.push(json!({"type": kind, "temperature_c": temp}));
        }
    }
    (cpu.or(hottest), Value::Array(zones))
}

fn cpu(fs: &System) -> Value {
    let stat = read(fs, "/proc/stat").unwrap_or_default();
    let mut cores = 0u32;
    let mut usage = None;
    for line in stat.lines() {
        let Some(rest) = line.strip_prefix("cpu") else {
            continue;
        };
        if rest.starts_with(' ') {
            let values: Vec<u64> = rest
                .split_whitespace()
                .filter_map(|v| v.parse().ok())
                .collect();
            if values.len() >= 4 {
                let total: u64 = values.iter().take(8).sum();
                let idle = values[3] + values.get(4).copied().unwrap_or(0);
                if let Ok(mut previous) = CPU.lock() {
                    if let Some((old_total, old_idle)) = *previous {
                        let delta_total = total.saturating_sub(old_total);
                        let delta_idle = idle.saturating_sub(old_idle);
                        if delta_total > 0 {
                            usage = Some(round1(
                                delta_total.saturating_sub(delta_idle) as f64 * 100.0
                                    / delta_total as f64,
                            ));
                        }
                    }
                    *previous = Some((total, idle));
                }
            }
        } else if rest.chars().next().is_some_and(|c| c.is_ascii_digit()) {
            cores += 1;
        }
    }
    let load: Vec<f64> = read(fs, "/proc/loadavg")
        .map(|s| {
            s.split_whitespace()
                .take(3)
                .filter_map(|v| v.parse().ok())
                .collect()
        })
        .unwrap_or_default();
    json!({
        "cores": cores,
        "usage_percent": usage,
        "load_1m": load.first(),
        "load_5m": load.get(1),
        "load_15m": load.get(2),
    })
}

fn memory(fs: &System) -> Value {
    let mem = read(fs, "/proc/meminfo").unwrap_or_default();
    json!({
        "total_mb": kb(&mem, "MemTotal:").map(mb),
        "available_mb": kb(&mem, "MemAvailable:").map(mb),
        "swap_total_mb": kb(&mem, "SwapTotal:").map(mb),
        "swap_free_mb": kb(&mem, "SwapFree:").map(mb),
    })
}

fn storage() -> Value {
    use std::ffi::CString;
    let Ok(path) = CString::new(".") else {
        return Value::Null;
    };
    let mut stat: libc::statvfs = unsafe { std::mem::zeroed() };
    if unsafe { libc::statvfs(path.as_ptr(), &mut stat) } != 0 {
        return Value::Null;
    }
    let block = stat.f_frsize as u64;
    let total_mb = stat.f_blocks as u64 * block / (1024 * 1024);
    let free_mb = stat.f_bavail as u64 * block / (1024 * 1024);
    json!({"free_mb": free_mb, "total_mb": total_mb})
}

fn process(fs: &System) -> Value {
    let status = read(fs, "/proc/self/status").unwrap_or_default();
    let kb_value = |key: &str| -> Option<u64> {
        status
            .lines()
            .find_map(|l| l.strip_prefix(key))?
            .split_whitespace()
            .next()?
            .parse()
            .ok()
    };
    let cmdline = read(fs, "/proc/self/cmdline")
        .map(|s| s.replace('\0', " ").trim().to_string())
        .filter(|s| !s.is_empty());
    json!({
        "rss_mb": kb_value("VmRSS:").map(mb),
        "peak_rss_mb": kb_value("VmHWM:").map(mb),
        "threads": kb_value("Threads:"),
        "command": cmdline,
    })
}

fn uptime(fs: &System) -> Option<u64> {
    read(fs, "/proc/uptime")?
        .split_whitespace()
        .next()?
        .parse::<f64>()
        .ok()
        .map(|v| v as u64)
}

fn api(db: &Store, state: &Connection, ts: i64) -> Value {
    let (enabled, _) = db.cloud_control().unwrap_or((false, None));
    let today = ts.div_euclid(86400);
    let budget = db.cloud_budget().ok().flatten();
    let (tokens_used, micros_used) = budget
        .filter(|b| b.day == today)
        .map_or((0, 0), |b| (b.tokens, b.micros));
    let tokens_cap = std::env::var("JARVIS_CLOUD_TOKENS")
        .ok()
        .and_then(|v| v.parse::<i64>().ok())
        .filter(|v| *v > 0)
        .unwrap_or(50_000);
    let micros_cap = std::env::var("JARVIS_CLOUD_MICROS")
        .ok()
        .and_then(|v| v.parse::<i64>().ok())
        .filter(|v| *v > 0)
        .unwrap_or(2_000_000);
    let health = db.provider_health().ok().flatten().map(|h| {
        json!({
            "provider": h.provider,
            "state": h.state,
            "reason": h.reason,
            "updated_at": h.updated_at,
            "retry_at": h.retry_at,
            "quota_hits": h.quota_hits,
        })
    });
    let routing_mode = crate::providers::load_routing(state)
        .map(|(mode, _)| mode)
        .unwrap_or_else(|_| "automatic".into());
    json!({
        "cloud_enabled": enabled,
        "routing_mode": routing_mode,
        "provider_health": health,
        "budget": {
            "day": today,
            "tokens_used": tokens_used,
            "tokens_cap": tokens_cap,
            "tokens_remaining": (tokens_cap - tokens_used).max(0),
            "micros_used": micros_used,
            "micros_cap": micros_cap,
            "micros_remaining": (micros_cap - micros_used).max(0),
        },
    })
}

pub fn sample(fs: &System, db: &Store, state: &Connection, ts: i64, local: bool) -> Value {
    let (cpu_temp_c, thermal_zones) = thermal(fs);
    json!({
        "device": {
            "battery": battery(fs),
            "temperature_c": cpu_temp_c,
            "thermal_zones": thermal_zones,
            "cpu": cpu(fs),
            "memory": memory(fs),
            "storage": storage(),
            "uptime_s": uptime(fs),
            "process": process(fs),
        },
        "api": api(db, state, ts),
        "service_reachability": local.then(crate::cloud::service_reachability),
        "android_probes": local.then(|| jarvis_android::doctor(fs)),
    })
}
