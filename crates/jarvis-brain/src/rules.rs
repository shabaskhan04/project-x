use super::*;
use serde::Deserialize;
pub(crate) enum Command<'a> {
    List(Listing),
    Cancel(bool, &'a str),
    VaultPut(&'a str),
    VaultGet(&'a str),
    Delete(&'a str),
    Forget(&'a str),
    Remember(&'a str),
    Recall(&'a str),
    Emergency(&'a str),
    When(bool, &'a str),
    Timer(&'a str),
    Alarm(&'a str),
    Cloud(bool),
    Calculate(&'a str),
    Time,
    Instant(jarvis_android::Instant),
    Fixed(&'static str),
}
pub(crate) fn rule(input: &str) -> Option<Command<'_>> {
    use Command::*;
    let lower = input.to_ascii_lowercase();
    if let Some(slash) = input.trim().strip_prefix('/') {
        let cmd = slash.trim();
        let lower_cmd = cmd.to_ascii_lowercase();
        if lower_cmd.starts_with("remind ") {
            return Some(When(false, cmd["remind ".len()..].trim()));
        }
        if lower_cmd.starts_with("schedule ") {
            return Some(When(true, cmd["schedule ".len()..].trim()));
        }
        if lower_cmd == "emergency" || lower_cmd.starts_with("emergency ") {
            return Some(Emergency(cmd));
        }
        return match lower_cmd.as_str() {
            "start" | "help" => Some(Fixed("help")),
            "status" => Some(Fixed("status")),
            "tasks" => Some(List(Listing::Tasks)),
            "reminders" => Some(List(Listing::Reminders)),
            "schedules" => Some(List(Listing::Schedules)),
            "nodes" => Some(List(Listing::Nodes)),
            "jobs" => Some(List(Listing::Jobs)),
            "cloud on" => Some(Cloud(true)),
            "cloud off" => Some(Cloud(false)),
            _ => None,
        };
    }
    let s = lower.trim_end_matches('?');
    if matches!(
        s,
        "time" | "what time is it" | "what's the time" | "what is the time" | "current time"
    ) {
        return Some(Time);
    }
    if let Some(cmd) = jarvis_android::Instant::parse(s) {
        return Some(Instant(cmd));
    }
    Some(match s {
        "what do you know" | "what do you know about me" | "what-do-you-know" => {
            List(Listing::Facts)
        }
        "vault list" => List(Listing::Labels),
        "list reminders" => List(Listing::Reminders),
        "list schedules" => List(Listing::Schedules),
        "jobs" => List(Listing::Jobs),
        "tasks" => List(Listing::Tasks),
        "nodes" => List(Listing::Nodes),
        "cloud on" => Cloud(true),
        "cloud off" => Cloud(false),
        "status" => Fixed("status"),
        "help" => Fixed("help"),
        _ => {
            type Parser = for<'a> fn(&'a str) -> Command<'a>;
            let table: &[(&str, Parser)] = &[
                ("vault put ", |s| VaultPut(s)),
                ("vault get ", |s| VaultGet(s)),
                ("vault delete ", |s| Delete(s)),
                ("forget ", |s| Forget(s)),
                ("remember ", |s| Remember(s)),
                ("search ", |s| Recall(s)),
                ("recall ", |s| Recall(s)),
                ("cancel reminder ", |s| Cancel(false, s)),
                ("cancel schedule ", |s| Cancel(true, s)),
                ("remind ", |s| When(false, s)),
                ("schedule ", |s| When(true, s)),
                ("timer ", |s| Timer(s)),
                ("alarm ", |s| Alarm(s)),
                ("emergency ", |s| Emergency(s)),
                ("calculate ", |s| Calculate(s)),
                ("calc ", |s| Calculate(s)),
            ];
            for (prefix, parse) in table {
                if lower.starts_with(prefix) {
                    return Some(parse(input[prefix.len()..].trim()));
                }
            }
            match s.split_whitespace().next()? {
                "device" | "pair" | "pairing" | "admin" => Fixed("unavailable"),
                "cloud" | "vault" | "cancel" | "schedule" | "remind" | "remember" | "forget"
                | "timer" | "alarm" => Fixed("invalid"),
                "emergency" => Emergency(input),
                _ => return None,
            }
        }
    })
}
pub(crate) fn calculate(s: &str) -> Option<i64> {
    let mut words = s.split_whitespace();
    let a: i64 = words.next()?.parse().ok()?;
    let op = words.next()?;
    let b = words.next()?.parse().ok()?;
    if words.next().is_some() {
        return None;
    }
    match op {
        "+" => a.checked_add(b),
        "-" => a.checked_sub(b),
        "*" => a.checked_mul(b),
        "/" if a.checked_rem(b) == Some(0) => a.checked_div(b),
        _ => None,
    }
}
macro_rules! candidate {
    ($($field:ident: $ty:ty,)*) => {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Candidate { $($field: $ty,)* }
        pub(crate) fn candidate_schema() -> serde_json::Value {
            serde_json::json!({$(stringify!($field): stringify!($ty)),*})
        }
    };
}
candidate! {
    subject: String,
    key: String,
    value: String,
    ftype: String,
    event_time: Option<i64>,
}
pub(crate) struct Extractor<'a> {
    pub key: &'static str,
    pub value: &'a str,
    pub event_time: Option<i64>,
    assisted: bool,
}
/// Split a trailing time phrase from a stated value. The event time is a day
/// start in UTC; no match leaves the value unchanged.
fn split_time(text: &str, now: i64) -> (&str, Option<i64>) {
    let day = now.div_euclid(86400) * 86400;
    for (suffix, ts) in [
        (" yesterday", day - 86400),
        (" today", day),
        (" last week", day - 7 * 86400),
        (" next week", day + 7 * 86400),
    ] {
        if text.len() > suffix.len()
            && text.to_ascii_lowercase().ends_with(suffix)
            && text.is_char_boundary(text.len() - suffix.len())
        {
            return (text[..text.len() - suffix.len()].trim(), Some(ts));
        }
    }
    if let Some((head, date)) = text.rsplit_once(" on ") {
        if !head.trim().is_empty()
            && date
                .parse::<jiff::civil::Date>()
                .is_ok_and(|d| d.to_string() == date)
        {
            if let Ok(ts) = format!("{date}T00:00:00Z").parse::<jiff::Timestamp>() {
                return (head.trim(), Some(ts.as_second()));
            }
        }
    }
    (text, None)
}
impl<'a> Extractor<'a> {
    pub fn detect(input: &'a str, now: i64) -> Option<Self> {
        let lower = input.to_ascii_lowercase();
        if lower.contains('?') {
            return None;
        }
        for (prefix, key, assisted) in [
            ("i live in ", "city", false),
            ("my city is ", "city", false),
            ("my birthday is ", "birthday", false),
            ("my name is ", "name", false),
            ("i reside in ", "city", true),
            ("i was born on ", "birthday", true),
            ("i am called ", "name", true),
        ] {
            if lower.starts_with(prefix) {
                let raw = input[prefix.len()..].trim_end_matches('.');
                let (value, event_time) = if assisted {
                    (raw, None)
                } else {
                    split_time(raw, now)
                };
                if value.is_empty() {
                    continue;
                }
                return Some(Self {
                    key,
                    value,
                    event_time,
                    assisted,
                });
            }
        }
        None
    }
    pub fn valid(&self, mut extract: impl FnMut() -> Option<String>, now: i64) -> bool {
        let v = self.value;
        let date = self.key == "birthday";
        if date {
            let Ok(d) = v.parse::<jiff::civil::Date>() else {
                return false;
            };
            if d.to_string() != v
                || !jiff::Timestamp::from_second(now)
                    .is_ok_and(|t| d <= t.to_zoned(jiff::tz::TimeZone::UTC).date())
            {
                return false;
            }
        } else if v.is_empty()
            || v.len() > 80
            || v.split_whitespace().count() > 5
            || !v.chars().any(char::is_alphabetic)
            || !v.chars().all(|c| c.is_alphabetic() || " -'".contains(c))
        {
            return false;
        }
        if !self.assisted {
            return true;
        }
        let Some(candidate) = extract().and_then(|s| serde_json::from_str::<Candidate>(&s).ok())
        else {
            return false;
        };
        candidate.subject == "user"
            && candidate.key == self.key
            && candidate.value == self.value
            && candidate.ftype == if date { "date" } else { "text" }
            && candidate.event_time == self.event_time
            && self.assisted
    }
}
