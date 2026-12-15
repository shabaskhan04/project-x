use super::*;
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Risk {
    Read,
    Routine,
    Confirm,
}
use Risk::*;
pub(super) type Entry = (&'static str, Risk, &'static [&'static str]);
pub(super) const TABLE: &[Entry] = &[
    ("vibrate", Routine, &["cmd", "vibrator", "vibrate", "250"]),
    ("bluetooth on", Confirm, &["svc", "bluetooth", "enable"]),
    ("bluetooth off", Confirm, &["svc", "bluetooth", "disable"]),
    (
        "airplane on",
        Confirm,
        &["cmd", "connectivity", "airplane-mode", "enable"],
    ),
    (
        "airplane off",
        Confirm,
        &["cmd", "connectivity", "airplane-mode", "disable"],
    ),
    (
        "hotspot on",
        Confirm,
        &["cmd", "connectivity", "tether", "start", "wifi"],
    ),
    ("hotspot off", Confirm, &["cmd", "wifi", "stop-softap"]),
    (
        "dnd on",
        Confirm,
        &["cmd", "notification", "set_dnd", "priority"],
    ),
    (
        "dnd off",
        Confirm,
        &["cmd", "notification", "set_dnd", "all"],
    ),
    ("screen on", Confirm, &["input", "keyevent", "224"]),
    ("screen off", Confirm, &["input", "keyevent", "223"]),
    ("media play", Confirm, &["input", "keyevent", "126"]),
    ("media pause", Confirm, &["input", "keyevent", "127"]),
    ("media next", Confirm, &["input", "keyevent", "87"]),
    ("media previous", Confirm, &["input", "keyevent", "88"]),
    ("battery", Read, &["dumpsys", "battery"]),
    ("storage", Read, &["df", "-k", "/data"]),
    ("network", Read, &["ip", "route", "show", "default"]),
    ("apps", Read, &["cmd", "package", "list", "packages"]),
    ("screenshot", Confirm, &["screencap", "-p"]),
];
pub(super) fn state(p: &impl Proc, name: &str, args: &[&str]) -> Option<String> {
    let data = call(p, args)?;
    match name {
        "battery" => {
            let field = |k: &str| {
                data.lines()
                    .find_map(|l| l.trim().strip_prefix(k)?.trim().parse::<u32>().ok())
            };
            let pct = field("level:")?
                .checked_mul(100)?
                .checked_div(field("scale:")?)?;
            (pct <= 100).then(|| format!("Battery {pct}%"))
        }
        "storage" => {
            let kb = data
                .lines()
                .nth(1)?
                .split_whitespace()
                .nth(3)?
                .parse::<u64>()
                .ok()?;
            Some(format!("{kb} KiB available on /data"))
        }
        "network" => Some(
            if data.lines().any(|l| l.starts_with("default ")) {
                "Default route present"
            } else {
                "No default route reported"
            }
            .into(),
        ),
        "apps" => {
            let names: Vec<_> = data
                .lines()
                .filter_map(|l| l.strip_prefix("package:"))
                .filter(|n| {
                    n.bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b"._".contains(&b))
                })
                .collect();
            (!names.is_empty()).then(|| names.join("\n"))
        }
        _ => None,
    }
}
