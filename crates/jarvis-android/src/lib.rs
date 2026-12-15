//! Closed vocabulary for local Android actions. Never forward shell output.
use jarvis_core::Proc;
use jarvis_storage::scheduler::Delivery;
use std::collections::BTreeMap;
#[cfg(test)]
mod tests;

mod table;
use table::{Risk, TABLE};
/// Reserved for a future separately authorized telephony implementation.
pub trait Telephony {
    fn available(&self) -> bool;
}

const INVALID: &str = "Invalid or expired device request.";
const FAILED: &str = "Unavailable. Check Android permissions or use Settings.";
const OK: &str = "Command accepted.";
const CONFIRM: &str =
    "Repeat with jarvis device confirm followed by the same action within 30 seconds.";

#[derive(Clone, Copy, PartialEq)]
enum Action {
    Entry(usize),
    Alarm(u8, u8),
    Timer(u32),
    Percent(u8),
    Brightness(u8),
    Volume(u8),
    Wifi(bool),
    Torch(bool),
    Key(&'static str),
    Open(&'static str),
    Notify,
    Undo,
}
fn parse(s: &str) -> Option<Action> {
    use Action::*;
    if let Some(i) = TABLE.iter().position(|e| e.0 == s) {
        return Some(Entry(i));
    }
    let number = |v: &str| v.parse::<u8>().ok().filter(|n| n.to_string() == v);
    Some(match s {
        _ if s.starts_with("alarm ") => {
            let t = &s[6..];
            let (h, m) = t.split_once(':')?;
            if h.len() != 2
                || m.len() != 2
                || !h.bytes().chain(m.bytes()).all(|b| b.is_ascii_digit())
            {
                return None;
            }
            Alarm(
                h.parse().ok().filter(|v| *v < 24)?,
                m.parse().ok().filter(|v| *v < 60)?,
            )
        }
        _ if s.starts_with("timer ") => Timer(
            s[6..]
                .parse::<u32>()
                .ok()
                .filter(|n| (1..=86400).contains(n) && n.to_string() == s[6..])?,
        ),
        _ if s.ends_with('%') => {
            Percent(number(s.strip_prefix("volume ")?.strip_suffix('%')?).filter(|v| *v <= 100)?)
        }
        "wifi on" | "wifi off" => Wifi(s.ends_with("on")),
        "torch on" | "torch off" => Torch(s.ends_with("on")),
        "key home" => Key("3"),
        "key back" => Key("4"),
        "open settings" => Open("android.settings.SETTINGS"),
        "open wifi" => Open("android.settings.WIFI_SETTINGS"),
        "notify" => Notify,
        "undo" => Undo,
        _ if s.starts_with("brightness ") => Brightness(number(&s[11..])?),
        _ => Volume(number(s.strip_prefix("volume ")?)?),
    })
}
pub fn valid_action(s: &str) -> bool {
    parse(s).is_some()
}

fn call(p: &impl Proc, args: &[&str]) -> Option<String> {
    let out = p.android(args).ok()?;
    let lower = out.to_ascii_lowercase();
    (![
        "error",
        "exception",
        "denied",
        "unknown command",
        "not found",
        "failed",
        "unsupported",
        "not allowed",
        "usage:",
    ]
    .iter()
    .any(|m| lower.contains(m)))
    .then_some(out)
}
const BRIGHT: &[&str] = &["settings", "get", "system", "screen_brightness"];
const VOLUME: &[&str] = &["cmd", "media_session", "volume", "--stream", "3", "--get"];
fn volume(p: &impl Proc) -> Option<(u8, u8)> {
    let out = call(p, VOLUME)?;
    let (_, range) = out.split_once("volume is ")?;
    let (n, max) = range.split_once(" in range [0..")?;
    let n = n.parse().ok()?;
    let max = max.split_once(']')?.0.parse().ok()?;
    (n <= max).then_some((n, max))
}
fn brightness(p: &impl Proc) -> Option<u8> {
    call(p, BRIGHT)?.trim().parse().ok()
}
pub fn doctor(p: &impl Proc) -> BTreeMap<&'static str, bool> {
    let mut caps = BTreeMap::from([
        ("brightness", brightness(p).is_some()),
        ("volume", volume(p).is_some()),
    ]);
    for (name, args, needle) in [
        ("wifi", &["cmd", "wifi", "help"][..], "set-wifi-enabled"),
        (
            "torch",
            &["cmd", "camera", "help"],
            "set-torch-mode 0 on|off",
        ),
        ("bluetooth", &["svc", "help", "bluetooth"], "bluetooth"),
        ("dnd", &["cmd", "notification", "help"], "set_dnd"),
        ("vibrate", &["cmd", "vibrator", "help"], "vibrate"),
        (
            "airplane",
            &["cmd", "connectivity", "help"],
            "airplane-mode",
        ),
        (
            "hotspot on",
            &["cmd", "connectivity", "help"],
            "tether start wifi",
        ),
        ("hotspot off", &["cmd", "wifi", "help"], "stop-softap"),
        ("screenshot", &["screencap", "-h"], "screencap"),
        ("notification", &["cmd", "notification", "help"], "post "),
        ("intent", &["am", "help"], "start "),
        ("key", &["input", "--help"], "keyevent"),
    ] {
        caps.insert(name, p.android(args).is_ok_and(|s| s.contains(needle)));
    }
    for (name, r, args) in TABLE {
        if *r == Risk::Read {
            caps.insert(name, table::state(p, name, args).is_some());
        }
    }
    for (name, base) in [
        ("media", "key"),
        ("screen", "key"),
        ("alarm", "intent"),
        ("timer", "intent"),
        ("open", "intent"),
    ] {
        caps.insert(name, caps[base]);
    }
    caps
}

#[derive(Default)]
pub struct Control {
    pending: Option<(Action, u128)>,
    undo: Option<Action>,
}
fn risk(a: Action) -> Risk {
    match a {
        Action::Entry(i) => TABLE[i].1,
        Action::Notify | Action::Open(_) | Action::Undo => Risk::Routine,
        _ => Risk::Confirm,
    }
}
impl Control {
    pub fn request(
        &mut self,
        p: &impl Proc,
        input: &str,
        now: u128,
        local: bool,
    ) -> Option<String> {
        if !local {
            return None;
        }
        let lower = input.trim().to_ascii_lowercase();
        let volume;
        let s = match lower.as_str() {
            "turn on the flashlight" => "torch on",
            "turn off the flashlight" => "torch off",
            "open settings" => "open settings",
            s if s.starts_with("set volume to ") => {
                volume = format!("volume {}", &s[14..]);
                &volume
            }
            s => s.strip_prefix("device ")?,
        };
        if let Some(Action::Entry(i)) = parse(s) {
            let (name, r, args) = TABLE[i];
            if r == Risk::Read {
                self.pending = None;
                return Some(table::state(p, name, args).unwrap_or_else(|| FAILED.into()));
            }
        }
        let result = self.run(p, s, now);
        if result == CONFIRM {
            return Some(format!(
                "Confirm within 30 seconds with jarvis device confirm {s}"
            ));
        }
        Some(result.into())
    }

    fn run(&mut self, p: &impl Proc, s: &str, now_ms: u128) -> &'static str {
        if let Some(input) = s.strip_prefix("dry-run ") {
            return match parse(input).map(risk) {
                None => INVALID,
                Some(Risk::Read) => "Read only",
                Some(Risk::Routine) => "Routine action",
                Some(Risk::Confirm) => "Confirmation required",
            };
        }
        let pending = self.pending.take();
        let confirmed = s.strip_prefix("confirm ");
        let Some(action) = parse(confirmed.unwrap_or(s)) else {
            return INVALID;
        };
        if confirmed.is_some() {
            if !pending.is_some_and(|(a, t)| {
                a == action && now_ms.checked_sub(t).is_some_and(|age| age <= 30000)
            }) {
                return INVALID;
            }
        } else if risk(action) == Risk::Confirm {
            self.pending = Some((action, now_ms));
            return CONFIRM;
        }
        let restoring = action == Action::Undo;
        let Some(target) = (if restoring { self.undo } else { Some(action) }) else {
            return INVALID;
        };
        let Some(previous) = execute(p, target) else {
            return FAILED;
        };
        self.undo = if restoring { None } else { previous };
        OK
    }
}
fn execute(p: &impl Proc, a: Action) -> Option<Option<Action>> {
    use Action::*;
    let mut undo = None;
    match a {
        Entry(i) => {
            let (_, r, args) = TABLE[i];
            if r == Risk::Read {
                return None;
            }
            call(p, args)?;
        }
        Timer(n) => {
            call(
                p,
                &[
                    "am",
                    "start",
                    "-a",
                    "android.intent.action.SET_TIMER",
                    "--ei",
                    "android.intent.extra.alarm.LENGTH",
                    &n.to_string(),
                ],
            )?;
        }
        Alarm(h, m) => {
            call(
                p,
                &[
                    "am",
                    "start",
                    "-a",
                    "android.intent.action.SET_ALARM",
                    "--ei",
                    "android.intent.extra.alarm.HOUR",
                    &h.to_string(),
                    "--ei",
                    "android.intent.extra.alarm.MINUTES",
                    &m.to_string(),
                ],
            )?;
        }
        Brightness(n) => {
            undo = Some(Brightness(brightness(p)?));
            call(
                p,
                &[
                    "settings",
                    "put",
                    "system",
                    "screen_brightness",
                    &n.to_string(),
                ],
            )?;
        }
        Volume(n) | Percent(n) => {
            let (old, max) = volume(p)?;
            let n = if matches!(a, Percent(_)) {
                ((n as u16 * max as u16 + 50) / 100) as u8
            } else {
                n
            };
            if n > max {
                return None;
            }
            undo = Some(Volume(old));
            call(
                p,
                &[
                    "cmd",
                    "media_session",
                    "volume",
                    "--stream",
                    "3",
                    "--set",
                    &n.to_string(),
                ],
            )?;
        }
        Wifi(on) => {
            call(
                p,
                &[
                    "cmd",
                    "wifi",
                    "set-wifi-enabled",
                    if on { "enabled" } else { "disabled" },
                ],
            )?;
        }
        Torch(on) => {
            let help = p.android(&["cmd", "camera", "help"]).ok()?;
            if !help.contains("set-torch-mode 0 on|off") {
                return None;
            }
            call(
                p,
                &[
                    "cmd",
                    "camera",
                    "set-torch-mode",
                    "0",
                    if on { "on" } else { "off" },
                ],
            )?;
        }
        Key(code) => {
            call(p, &["input", "keyevent", code])?;
        }
        Open(intent) => {
            call(p, &["am", "start", "-a", intent])?;
        }
        Notify => {
            call(
                p,
                &["cmd", "notification", "post", "jarvis", "Jarvis is ready"],
            )?;
        }
        Undo => return None,
    }
    Some(undo)
}
pub struct Notifications<'a, P>(pub &'a P);
impl<P: Proc> Delivery for Notifications<'_, P> {
    fn online(&self) -> bool {
        false
    }
    fn send(&mut self, key: &str, channel: &str, _body: &str) -> bool {
        if channel != "notification" || key.len() > 96 {
            return false;
        }
        let mut fields = key.split(':');
        if !matches!(fields.next(), Some("reminder" | "schedule"))
            || !(0..2).all(|_| fields.next().is_some_and(|n| n.parse::<i64>().is_ok()))
            || fields.next() != Some(channel)
            || fields.next().is_some()
        {
            return false;
        }
        call(
            self.0,
            &["cmd", "notification", "post", key, "Reminder due"],
        )
        .is_some()
    }
}
