use super::{Error::Invalid, Result};
use jarvis_core::{Clock, Proc};
use jiff::{civil::Date, tz::TimeZone, Timestamp};

pub fn timezone(config: Option<&str>, proc: &impl Proc) -> TimeZone {
    config
        .and_then(|s| TimeZone::get(s).ok())
        .or_else(|| TimeZone::get(&proc.timezone()?).ok())
        .unwrap_or(TimeZone::UTC)
}

pub struct Plan {
    pub due: i64,
    pub cron: Option<String>,
}

fn local(date: Date, h: i8, m: i8, z: &TimeZone) -> Option<i64> {
    let dt = date.at(h, m, 0, 0);
    let ts = z.to_ambiguous_timestamp(dt).earlier().ok()?;
    (z.to_datetime(ts) == dt).then_some(ts.as_second())
}

fn number(s: &str) -> Result<u8> {
    if !s.bytes().all(|b| b.is_ascii_digit()) {
        return Err(Invalid);
    }
    s.parse().map_err(|_| Invalid)
}

fn field(s: &str, min: u8, max: u8) -> Result<u64> {
    let mut bits = 0;
    for item in s.split(',') {
        let (range, step) = match item.split_once('/') {
            Some((r, n)) => (r, number(n)?),
            None => (item, 1),
        };
        let (a, b) = if range == "*" {
            (min, max)
        } else if let Some((a, b)) = range.split_once('-') {
            (number(a)?, number(b)?)
        } else {
            let a = number(range)?;
            (a, if item.contains('/') { max } else { a })
        };
        if a < min || b > max || a > b || step == 0 {
            return Err(Invalid);
        }
        for i in (a..=b).step_by(step.into()) {
            bits |= 1u64 << i;
        }
    }
    Ok(bits)
}

pub fn next_run(expr: &str, after: i64, z: &TimeZone) -> Result<i64> {
    if expr.len() > 128 {
        return Err(Invalid);
    }
    let fields: Vec<_> = expr.split_ascii_whitespace().collect();
    let [min, hour, dom, month, dow] = fields.as_slice() else {
        return Err(Invalid);
    };
    let minutes = field(min, 0, 59)?;
    let hours = field(hour, 0, 23)?;
    let days = field(dom, 1, 31)?;
    let months = field(month, 1, 12)?;
    let weekdays = field(dow, 0, 7)?;
    let start = z.to_datetime(Timestamp::from_second(after).map_err(|_| Invalid)?);
    let mut date = start.date();
    // Eight years covers leap days across a non-leap century.
    for _ in 0..=366 * 8 {
        let wd = date.weekday().to_sunday_zero_offset();
        let weekday = weekdays & (1 << wd) != 0 || wd == 0 && weekdays & 128 != 0;
        let day = days & (1 << date.day()) != 0;
        let matches = if dom.starts_with('*') || dow.starts_with('*') {
            weekday && day
        } else {
            weekday || day
        };
        if matches && months & (1 << date.month()) != 0 {
            for h in 0..24 {
                if hours & (1 << h) == 0 {
                    continue;
                }
                for m in 0..60 {
                    if minutes & (1 << m) == 0
                        || date == start.date() && (h, m) <= (start.hour(), start.minute())
                    {
                        continue;
                    }
                    if let Some(t) = local(date, h, m, z).filter(|t| *t > after) {
                        return Ok(t);
                    }
                }
            }
        }
        date = date.tomorrow().map_err(|_| Invalid)?;
    }
    Err(Invalid)
}

fn hour(s: &str) -> Result<(i8, i8)> {
    match s {
        "noon" => return Ok((12, 0)),
        "midnight" => return Ok((0, 0)),
        _ => (),
    }
    let suffix = s.ends_with("am") || s.ends_with("pm");
    let raw = if suffix {
        s[..s.len() - 2].trim_end()
    } else {
        s
    };
    let (h, m) = match raw.split_once(':') {
        Some((h, m)) if m.len() == 2 => (h, number(m)?),
        None => (raw, 0),
        _ => return Err(Invalid),
    };
    let mut h = number(h)?;
    if suffix {
        if !(1..=12).contains(&h) {
            return Err(Invalid);
        }
        h = h % 12 + if s.ends_with("pm") { 12 } else { 0 };
    }
    if h > 23 || m > 59 {
        return Err(Invalid);
    }
    Ok((h as i8, m as i8))
}

pub fn parse(input: &str, c: &impl Clock, z: &TimeZone) -> Result<Plan> {
    if input.len() > 128 {
        return Err(Invalid);
    }
    let now = c.unix_seconds().ok_or(Invalid)?;
    let s = input
        .split_ascii_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_ascii_lowercase();
    if let Some(rest) = s.strip_prefix("in ") {
        let (n, u) = rest.split_once(' ').ok_or(Invalid)?;
        let n = n.parse::<i64>().map_err(|_| Invalid)?;
        if n <= 0 {
            return Err(Invalid);
        }
        let scale = match u.strip_suffix('s').unwrap_or(u) {
            "second" => 1,
            "minute" => 60,
            "hour" => 3600,
            "day" => 86400,
            "week" => 604800,
            _ => return Err(Invalid),
        };
        let due = now
            .checked_add(n.checked_mul(scale).ok_or(Invalid)?)
            .ok_or(Invalid)?;
        Timestamp::from_second(due).map_err(|_| Invalid)?;
        return Ok(Plan { due, cron: None });
    }
    let (day, (h, m)) = if let Some((day, t)) = s.split_once(" at ") {
        (day, hour(t)?)
    } else if let Some(t) = s.strip_prefix("at ") {
        ("", hour(t)?)
    } else if let Ok(t) = hour(&s) {
        ("", t)
    } else if !s.is_empty() {
        (s.as_str(), (9, 0))
    } else {
        return Err(Invalid);
    };
    let weekday = |name: &str| {
        [
            "sunday",
            "monday",
            "tuesday",
            "wednesday",
            "thursday",
            "friday",
            "saturday",
        ]
        .iter()
        .position(|&d| d == name)
        .ok_or(Invalid)
    };
    if day.starts_with("every ") || day == "first of the month" || day == "daily" {
        let fields = match day.strip_prefix("every ").unwrap_or(day) {
            "first of the month" => "1 * *".into(),
            "day" | "daily" => "* * *".into(),
            "weekday" | "weekdays" => "* * 1-5".into(),
            d => format!("* * {}", weekday(d)?),
        };
        let cron = format!("{m} {h} {fields}");
        return Ok(Plan {
            due: next_run(&cron, now, z)?,
            cron: Some(cron),
        });
    }
    let mut date = z
        .to_datetime(Timestamp::from_second(now).map_err(|_| Invalid)?)
        .date();
    let mut offset = match day {
        "" | "today" => 0,
        "tomorrow" => 1,
        d => {
            (weekday(d.strip_prefix("next ").unwrap_or(d))? + 7
                - date.weekday().to_sunday_zero_offset() as usize)
                % 7
        }
    };
    if offset == 0 {
        if day.starts_with("next ") {
            offset = 7
        } else if day != "today" && local(date, h, m, z).ok_or(Invalid)? <= now {
            offset = if day.is_empty() { 1 } else { 7 }
        }
    }
    for _ in 0..offset {
        date = date.tomorrow().map_err(|_| Invalid)?;
    }
    Ok(Plan {
        due: local(date, h, m, z).filter(|t| *t > now).ok_or(Invalid)?,
        cron: None,
    })
}
