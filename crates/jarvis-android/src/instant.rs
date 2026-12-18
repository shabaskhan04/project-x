//! Instant local commands handled by deterministic rules. Each command maps
//! to a closed root shell line with fixed words and validated numbers. No user
//! text is passed to the shell.
use jarvis_core::Proc;

const FAILED: &str = "Unavailable on this device.";
const NO_APP: &str = "I don't have that app.";
const VOLUME_GET: &str = "cmd media_session volume --stream 3 --get";
const BRIGHT_GET: &str = "settings get system screen_brightness";
const PACKAGES: &str = "cmd package list packages";
const ERROR_MARKERS: [&str; 9] = [
    "error",
    "exception",
    "denied",
    "unknown command",
    "not found",
    "failed",
    "unsupported",
    "not allowed",
    "usage:",
];

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Volume {
    Set(u8),
    Up,
    Down,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Brightness {
    SetRaw(u8),
    SetPercent(u8),
    Up,
    Down,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum OpenApp {
    Settings,
    Wifi,
    Named(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Instant {
    Volume(Volume),
    Brightness(Brightness),
    Torch(bool),
    /// Android key event code for a fixed media or navigation key.
    Media(&'static str),
    /// Timer length in seconds, already bounded to 1..=86400.
    Timer(u32),
    Open(OpenApp),
}

fn digits(value: &str, max_len: usize) -> Option<u32> {
    if value.is_empty()
        || value.len() > max_len
        || !value.bytes().all(|b| b.is_ascii_digit())
        || value.len() > 1 && value.starts_with('0')
    {
        return None;
    }
    value.parse().ok()
}

fn volume_percent(value: &str) -> Option<u8> {
    let value = value.trim();
    let value = value.strip_suffix('%').unwrap_or(value).trim();
    let n = digits(value, 3)?;
    (n <= 100).then_some(n as u8)
}

fn brightness(value: &str) -> Option<Brightness> {
    let value = value.trim();
    match value.strip_suffix('%') {
        Some(raw) => {
            let n = digits(raw.trim(), 3)?;
            (n <= 100).then_some(Brightness::SetPercent(n as u8))
        }
        None => {
            let n = digits(value, 3)?;
            (n <= 255).then_some(Brightness::SetRaw(n as u8))
        }
    }
}

fn duration(value: &str) -> Option<u32> {
    let (number, unit) = value.trim().split_once(' ')?;
    let n = digits(number, 5)?;
    if n == 0 {
        return None;
    }
    let mult: u32 = match unit.trim() {
        "second" | "seconds" | "sec" | "secs" => 1,
        "minute" | "minutes" | "min" | "mins" => 60,
        "hour" | "hours" | "hr" | "hrs" => 3600,
        _ => return None,
    };
    let secs = n.checked_mul(mult)?;
    (1..=86400).contains(&secs).then_some(secs)
}

fn app_name(rest: &str) -> Option<String> {
    let rest = rest.trim();
    let name = rest.strip_prefix("the ").unwrap_or(rest).trim();
    let name = name.strip_prefix("app ").unwrap_or(name).trim();
    (!name.is_empty()
        && name.len() <= 40
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b" ._-".contains(&b)))
    .then(|| name.to_string())
}

impl Instant {
    /// Parse a complete instant command. Anything else returns None so the
    /// normal brain and model path handles it.
    pub fn parse(input: &str) -> Option<Self> {
        let lower = input
            .trim()
            .trim_end_matches(['.', '?'])
            .trim()
            .to_ascii_lowercase();
        match lower.as_str() {
            "torch on" | "flashlight on" | "turn on the flashlight" | "turn on flashlight" => {
                return Some(Self::Torch(true))
            }
            "torch off" | "flashlight off" | "turn off the flashlight" | "turn off flashlight" => {
                return Some(Self::Torch(false))
            }
            "media play" | "play" | "play music" | "resume music" => {
                return Some(Self::Media("126"))
            }
            "media pause" | "pause" | "pause music" => return Some(Self::Media("127")),
            "media next" | "next song" | "next track" | "skip song" => {
                return Some(Self::Media("87"))
            }
            "media previous" | "previous song" | "previous track" => {
                return Some(Self::Media("88"))
            }
            _ => {}
        }
        if let Some(rest) = lower
            .strip_prefix("set volume to ")
            .or_else(|| lower.strip_prefix("set volume "))
            .or_else(|| lower.strip_prefix("volume "))
        {
            let rest = rest.trim();
            return match rest {
                "up" | "increase" => Some(Self::Volume(Volume::Up)),
                "down" | "decrease" => Some(Self::Volume(Volume::Down)),
                _ => volume_percent(rest).map(|n| Self::Volume(Volume::Set(n))),
            };
        }
        if let Some(rest) = lower
            .strip_prefix("set brightness to ")
            .or_else(|| lower.strip_prefix("set brightness "))
            .or_else(|| lower.strip_prefix("brightness "))
        {
            let rest = rest.trim();
            return match rest {
                "up" | "increase" => Some(Self::Brightness(Brightness::Up)),
                "down" | "decrease" => Some(Self::Brightness(Brightness::Down)),
                _ => brightness(rest).map(Self::Brightness),
            };
        }
        for prefix in [
            "set a timer for ",
            "set timer for ",
            "start a timer for ",
            "start timer for ",
            "set timer ",
            "start timer ",
            "timer for ",
        ] {
            if let Some(rest) = lower.strip_prefix(prefix) {
                return duration(rest).map(Self::Timer);
            }
        }
        if let Some(rest) = lower
            .strip_prefix("open ")
            .or_else(|| lower.strip_prefix("launch "))
        {
            let rest = rest.trim();
            if rest == "settings" {
                return Some(Self::Open(OpenApp::Settings));
            }
            if rest == "wifi" || rest == "wi-fi" {
                return Some(Self::Open(OpenApp::Wifi));
            }
            return app_name(rest).map(|name| Self::Open(OpenApp::Named(name)));
        }
        None
    }

    /// Run the command through the root helper and return a short fixed reply.
    pub fn run(self, p: &impl Proc) -> String {
        match self {
            Self::Volume(Volume::Set(pct)) => {
                let Some((_, max)) = volume(p) else {
                    return FAILED.into();
                };
                let target = ((pct as u16 * max as u16 + 50) / 100) as u8;
                if set_volume(p, target).is_none() {
                    return FAILED.into();
                }
                format!("Volume set to {pct}%.")
            }
            Self::Volume(op @ (Volume::Up | Volume::Down)) => {
                let up = op == Volume::Up;
                let Some((current, max)) = volume(p) else {
                    return FAILED.into();
                };
                let step = (max / 10).max(1);
                let target = if up {
                    current.saturating_add(step).min(max)
                } else {
                    current.saturating_sub(step)
                };
                if set_volume(p, target).is_none() {
                    return FAILED.into();
                }
                if up {
                    "Volume up.".into()
                } else {
                    "Volume down.".into()
                }
            }
            Self::Brightness(Brightness::SetPercent(pct)) => {
                let target = ((pct as u16 * 255 + 50) / 100) as u8;
                if set_brightness(p, target).is_none() {
                    return FAILED.into();
                }
                format!("Brightness set to {pct}%.")
            }
            Self::Brightness(Brightness::SetRaw(n)) => {
                if set_brightness(p, n).is_none() {
                    return FAILED.into();
                }
                format!("Brightness set to {n}.")
            }
            Self::Brightness(op @ (Brightness::Up | Brightness::Down)) => {
                let up = op == Brightness::Up;
                let Some(current) =
                    root_ok(p, BRIGHT_GET).and_then(|out| out.trim().parse::<u8>().ok())
                else {
                    return FAILED.into();
                };
                let target = if up {
                    current.saturating_add(25)
                } else {
                    current.saturating_sub(25)
                };
                if set_brightness(p, target).is_none() {
                    return FAILED.into();
                }
                if up {
                    "Brightness up.".into()
                } else {
                    "Brightness down.".into()
                }
            }
            Self::Torch(on) => {
                let state = if on { "on" } else { "off" };
                if root_ok(p, &format!("cmd camera set-torch-mode 0 {state}")).is_none() {
                    return FAILED.into();
                }
                if on {
                    "Flashlight on.".into()
                } else {
                    "Flashlight off.".into()
                }
            }
            Self::Media(code) => {
                if root_ok(p, &format!("input keyevent {code}")).is_none() {
                    return FAILED.into();
                }
                match code {
                    "126" => "Playing.".into(),
                    "127" => "Paused.".into(),
                    "87" => "Next track.".into(),
                    _ => "Previous track.".into(),
                }
            }
            Self::Timer(secs) => {
                let command = format!(
                    "am start -a android.intent.action.SET_TIMER --ei android.intent.extra.alarm.LENGTH {secs}"
                );
                if root_ok(p, &command).is_none() {
                    return FAILED.into();
                }
                duration_reply(secs)
            }
            Self::Open(OpenApp::Settings) => {
                if root_ok(p, "am start -a android.settings.SETTINGS").is_none() {
                    return FAILED.into();
                }
                "Opening settings.".into()
            }
            Self::Open(OpenApp::Wifi) => {
                if root_ok(p, "am start -a android.settings.WIFI_SETTINGS").is_none() {
                    return FAILED.into();
                }
                "Opening Wi-Fi settings.".into()
            }
            Self::Open(OpenApp::Named(name)) => {
                let Some(list) = root_ok(p, PACKAGES) else {
                    return FAILED.into();
                };
                let packages: Vec<&str> = list
                    .lines()
                    .filter_map(|line| line.trim().strip_prefix("package:"))
                    .filter(|name| {
                        !name.is_empty()
                            && name.len() <= 128
                            && name
                                .bytes()
                                .all(|b| b.is_ascii_alphanumeric() || b"._".contains(&b))
                    })
                    .collect();
                let token = name.replace(' ', "").to_ascii_lowercase();
                let exact: Vec<&str> = packages
                    .iter()
                    .copied()
                    .filter(|pkg| {
                        let label = pkg.rsplit('.').next().unwrap_or(pkg);
                        *pkg == token || label == token
                    })
                    .collect();
                let partial: Vec<&str> = packages
                    .iter()
                    .copied()
                    .filter(|pkg| {
                        let label = pkg.rsplit('.').next().unwrap_or(pkg);
                        label.contains(&token)
                    })
                    .collect();
                let package = match (exact.as_slice(), partial.as_slice()) {
                    ([one], _) => *one,
                    ([], [one]) => *one,
                    _ => return NO_APP.into(),
                };
                let command = format!("monkey -p {package} -c android.intent.category.LAUNCHER 1");
                if root_ok(p, &command).is_none() {
                    return FAILED.into();
                }
                format!("Opening {name}.")
            }
        }
    }
}

fn duration_reply(secs: u32) -> String {
    if secs.is_multiple_of(3600) {
        let n = secs / 3600;
        format!(
            "Timer set for {n} {}.",
            if n == 1 { "hour" } else { "hours" }
        )
    } else if secs.is_multiple_of(60) {
        let n = secs / 60;
        format!(
            "Timer set for {n} {}.",
            if n == 1 { "minute" } else { "minutes" }
        )
    } else {
        format!(
            "Timer set for {secs} {}.",
            if secs == 1 { "second" } else { "seconds" }
        )
    }
}

fn root_ok(p: &impl Proc, command: &str) -> Option<String> {
    let out = p.root(command).ok()?;
    let lower = out.to_ascii_lowercase();
    (!ERROR_MARKERS.iter().any(|m| lower.contains(m))).then_some(out)
}

fn volume(p: &impl Proc) -> Option<(u8, u8)> {
    let out = root_ok(p, VOLUME_GET)?;
    parse_volume(&out)
}

fn parse_volume(out: &str) -> Option<(u8, u8)> {
    let (_, range) = out.split_once("volume is ")?;
    let (n, max) = range.split_once(" in range [0..")?;
    let n = n.parse().ok()?;
    let max = max.split_once(']')?.0.parse().ok()?;
    (max > 0 && n <= max).then_some((n, max))
}

fn set_volume(p: &impl Proc, n: u8) -> Option<String> {
    root_ok(p, &format!("cmd media_session volume --stream 3 --set {n}"))
}

fn set_brightness(p: &impl Proc, n: u8) -> Option<String> {
    root_ok(p, &format!("settings put system screen_brightness {n}"))
}
