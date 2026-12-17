use super::*;

const DEFAULT_CALLS: &[(&str, &str)] = &[
    ("calendar", "list_events"),
    ("github", "list_notifications"),
];

pub(crate) fn paused(state: &Connection) -> Result<bool> {
    let value: i64 = sql(state.query_row(
        "select paused from brief_control where id=1",
        [],
        |r| r.get(0),
    ))?;
    Ok(value != 0)
}

pub(crate) fn set_paused(state: &Connection, value: bool) -> Result<()> {
    sql(state.execute(
        "update brief_control set paused=? where id=1",
        [i64::from(value)],
    ))?;
    Ok(())
}

/// Add the schedule columns to a pre-upgrade brief_control table.
pub(crate) fn migrate(state: &Connection) -> Result<()> {
    let mut stmt = sql(state.prepare("pragma table_info(brief_control)"))?;
    let rows = sql(stmt.query_map([], |r| r.get::<_, String>(1)))?;
    let mut names = vec![];
    for row in rows {
        names.push(sql(row)?);
    }
    for (name, ddl) in [
        ("enabled", "integer not null default 0"),
        ("hour", "integer not null default 8"),
        ("minute", "integer not null default 0"),
        ("timezone", "text not null default ''"),
        ("quiet_start", "integer not null default 1320"),
        ("quiet_end", "integer not null default 420"),
        ("last_run", "text not null default ''"),
        ("last_status", "text not null default ''"),
    ] {
        if !names.iter().any(|n| n == name) {
            sql(state.execute(
                &format!("alter table brief_control add column {name} {ddl}"),
                [],
            ))?;
        }
    }
    Ok(())
}

pub(crate) fn schedule(state: &Connection) -> Result<Value> {
    let (enabled, hour, minute, timezone, quiet_start, quiet_end, last_run, last_status): (
        bool,
        i64,
        i64,
        String,
        i64,
        i64,
        String,
        String,
    ) = sql(state.query_row(
        "select enabled,hour,minute,timezone,quiet_start,quiet_end,last_run,last_status from brief_control where id=1",
        [],
        |r| {
            Ok((
                r.get(0)?,
                r.get(1)?,
                r.get(2)?,
                r.get(3)?,
                r.get(4)?,
                r.get(5)?,
                r.get(6)?,
                r.get(7)?,
            ))
        },
    ))?;
    Ok(json!({
        "enabled":enabled,"hour":hour,"minute":minute,"timezone":timezone,
        "quiet_start":quiet_start,"quiet_end":quiet_end,
        "last_run":last_run,"last_status":last_status
    }))
}

/// Update the opt-in schedule. Time zone is an IANA name or empty for UTC.
pub(crate) fn set_schedule(state: &Connection, v: &Value) -> Result<Value> {
    let enabled = v["enabled"] == true;
    let hour = v["hour"].as_i64().unwrap_or(8);
    let minute = v["minute"].as_i64().unwrap_or(0);
    let timezone = v["timezone"]
        .as_str()
        .map(str::trim)
        .unwrap_or("")
        .to_string();
    let quiet_start = v["quiet_start"].as_i64().unwrap_or(1320);
    let quiet_end = v["quiet_end"].as_i64().unwrap_or(420);
    if !(0..=23).contains(&hour)
        || !(0..=59).contains(&minute)
        || !(0..=1439).contains(&quiet_start)
        || !(0..=1439).contains(&quiet_end)
        || timezone.len() > 64
        || (!timezone.is_empty() && jiff::tz::TimeZone::get(&timezone).is_err())
    {
        return Err(BAD);
    }
    sql(state.execute(
        "update brief_control set enabled=?,hour=?,minute=?,timezone=?,quiet_start=?,quiet_end=? where id=1",
        params![enabled, hour, minute, timezone, quiet_start, quiet_end],
    ))?;
    schedule(state)
}

/// Decide whether a scheduled brief is due now. It runs at or after the chosen
/// local time on a day with no completed or queued run. Quiet hours skip the
/// run, and a gateway that starts after the scheduled time catches up once.
pub(crate) fn due(state: &Connection, ts: i64) -> Result<Option<String>> {
    if paused(state)? {
        return Ok(None);
    }
    let (enabled, hour, minute, timezone, quiet_start, quiet_end, last_run): (
        bool,
        i64,
        i64,
        String,
        i64,
        i64,
        String,
    ) = sql(state.query_row(
        "select enabled,hour,minute,timezone,quiet_start,quiet_end,last_run from brief_control where id=1",
        [],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?)),
    ))?;
    if !enabled {
        return Ok(None);
    }
    let tz = if timezone.is_empty() {
        jiff::tz::TimeZone::UTC
    } else {
        jiff::tz::TimeZone::get(&timezone).map_err(|_| BAD)?
    };
    let now = jiff::Timestamp::from_second(ts)
        .map_err(|_| BAD)?
        .to_zoned(tz);
    let date = now.date().to_string();
    if last_run == date {
        return Ok(None);
    }
    let total = i64::from(now.hour()) * 60 + i64::from(now.minute());
    let quiet = if quiet_start > quiet_end {
        total >= quiet_start || total < quiet_end
    } else {
        total >= quiet_start && total < quiet_end
    };
    if quiet || total < hour * 60 + minute {
        return Ok(None);
    }
    Ok(Some(date))
}

pub(crate) fn mark_run(state: &Connection, date: &str, status: &str) -> Result<()> {
    sql(state.execute(
        "update brief_control set last_run=?,last_status=? where id=1",
        params![date, status],
    ))?;
    Ok(())
}

fn safe_name(v: &Value, key: &str) -> Result<String> {
    let s = field(v, key)?;
    if s.len() > 100
        || !s
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"@._-".contains(&b))
    {
        return Err(BAD);
    }
    Ok(s.into())
}

/// Parse and bound the approved read calls. With no payload the brief uses the
/// two default read tools: calendar list_events and github list_notifications.
pub(crate) fn calls(payload: Option<&str>) -> Result<Vec<Value>> {
    let Some(payload) = payload else {
        return Ok(DEFAULT_CALLS
            .iter()
            .map(|(server, tool)| json!({"server":server,"tool":tool,"arguments":{}}))
            .collect());
    };
    if payload.len() > 2048 {
        return Err(LARGE);
    }
    let v: Value = serde_json::from_str(payload).map_err(|_| BAD)?;
    let Some(items) = v.get("calls") else {
        return Ok(DEFAULT_CALLS
            .iter()
            .map(|(server, tool)| json!({"server":server,"tool":tool,"arguments":{}}))
            .collect());
    };
    let items = items.as_array().ok_or(BAD)?;
    if items.is_empty() || items.len() > 4 {
        return Err(BAD);
    }
    let mut out = vec![];
    for item in items {
        let server = safe_name(item, "server")?;
        let tool = safe_name(item, "tool")?;
        let args = item.get("arguments").cloned().unwrap_or_else(|| json!({}));
        if !args.is_object() || args.to_string().len() > 512 {
            return Err(BAD);
        }
        out.push(json!({"server":server,"tool":tool,"arguments":args}));
    }
    Ok(out)
}

/// Validate the optional calls and period fields and return the task payload.
pub(crate) fn payload_from(v: &Value) -> Result<Option<String>> {
    let period = v.get("period").and_then(|p| p.as_str());
    if let Some(p) = period {
        if !matches!(p, "morning" | "evening" | "weekly") {
            return Err(BAD);
        }
    }
    let Some(items) = v.get("calls") else {
        return if let Some(p) = period {
            Ok(Some(json!({"period":p}).to_string()))
        } else {
            Ok(None)
        };
    };
    if !items.is_array() {
        return Err(BAD);
    }
    let body = json!({"calls":items,"period":period}).to_string();
    let _ = calls(Some(&body))?;
    Ok(Some(body))
}

fn brief_text(v: &Value) -> Option<&str> {
    v["untrusted"]
        .as_array()?
        .iter()
        .find_map(|c| c["text"].as_str())
        .filter(|s| {
            s.len() <= 8192
                && !s
                    .chars()
                    .any(|c| c.is_control() && !matches!(c, '\n' | '\r' | '\t'))
        })
}

fn remember(state: &Connection, key: &str, ts: i64) -> Result<bool> {
    let changed = sql(state.execute(
        "insert or ignore into brief_seen(key,seen_at) values(?,?)",
        params![key, ts],
    ))?;
    let _ = sql(state.execute(
        "delete from brief_seen where rowid in (select rowid from brief_seen order by seen_at desc limit -1 offset 512)",
        [],
    ));
    Ok(changed == 1)
}

/// Run one morning brief task. Each source line is deduplicated by a hash of
/// the server, tool and line text. Tool text is data only. A failed source is
/// skipped; the task fails only when no approved source answered.
pub(crate) fn run(
    db: &mut Store,
    state: &Connection,
    task: &jarvis_storage::Task,
    ts: i64,
    call: &mut dyn FnMut(&Value, &Store, &Connection) -> Result<Value>,
) -> Result<()> {
    if !db.task_approved_exact(task) {
        store(db.task_update(
            task.id,
            "failed",
            None,
            Some("approval arguments changed"),
            ts,
        ))?;
        return Ok(());
    }
    if task.status == "unknown"
        && !store(db.task_update(task.id, "queued", None, Some("resume after restart"), ts))?
    {
        return Err(CONFLICT);
    }
    if task.status != "running"
        && !store(db.task_update(task.id, "running", None, Some("collecting brief"), ts))?
    {
        return Err(CONFLICT);
    }
    let period = task
        .payload
        .as_deref()
        .and_then(|p| serde_json::from_str::<Value>(p).ok())
        .and_then(|v| v["period"].as_str().map(String::from))
        .unwrap_or_else(|| "morning".into());
    let label = match period.as_str() {
        "evening" => "Evening summary",
        "weekly" => "Weekly review",
        _ => "Morning brief",
    };
    let requests = calls(task.payload.as_deref())?;
    let mut changed = vec![];
    let mut answered = 0usize;
    let mut failed_sources = 0usize;
    // Proactive system lines: failed tasks, approvals, conflicts and pending
    // reminders, derived from verified local records (not model output).
    for task in db.tasks(20).unwrap_or_default() {
        let (kind, line) = match task.status.as_str() {
            "failed" => ("failed", format!("[system] Failed task: {}", task.title)),
            "waiting_approval" => (
                "approval",
                format!("[system] Waiting approval: {}", task.title),
            ),
            _ => continue,
        };
        if !store(db.contains_secret(&line))? && !jarvis_storage::looks_secret(&line) {
            let key = format!(
                "system:{kind}:{}",
                faster_hex::hex_string(&Sha256::digest(task.title.as_bytes()))
            );
            if remember(state, &key, ts)? {
                changed.push(line);
            }
        }
    }
    for conflict in db.open_conflicts(None, None).unwrap_or_default() {
        let line = format!(
            "[system] Conflict: {} {}: {} vs {}",
            conflict.subject,
            conflict.key,
            conflict.old_value.as_deref().unwrap_or("unset"),
            conflict.new_value.as_deref().unwrap_or("unset")
        );
        if !store(db.contains_secret(&line))? && !jarvis_storage::looks_secret(&line) {
            let key = format!(
                "system:conflict:{}",
                faster_hex::hex_string(&Sha256::digest(line.as_bytes()))
            );
            if remember(state, &key, ts)? {
                changed.push(line);
            }
        }
    }
    for reminder in db.listing(Listing::Reminders).unwrap_or_default() {
        let line = format!("[system] Pending reminder: {reminder}");
        if !store(db.contains_secret(&line))? && !jarvis_storage::looks_secret(&line) {
            let key = format!(
                "system:reminder:{}",
                faster_hex::hex_string(&Sha256::digest(reminder.as_bytes()))
            );
            if remember(state, &key, ts)? {
                changed.push(line);
            }
        }
    }
    for request in requests {
        let server = request["server"].as_str().unwrap_or("source");
        match call(&request, db, state) {
            Ok(v) => {
                answered += 1;
                let text = brief_text(&v).unwrap_or_default();
                for line in text
                    .lines()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .take(10)
                {
                    let line: String = line.chars().take(200).collect();
                    if store(db.contains_secret(&line))? || jarvis_storage::looks_secret(&line) {
                        return Err(DENY);
                    }
                    let key = format!(
                        "{}:{}:{}",
                        server,
                        request["tool"].as_str().unwrap_or_default(),
                        faster_hex::hex_string(&Sha256::digest(line.as_bytes()))
                    );
                    if remember(state, &key, ts)? {
                        changed.push(format!("[{server}] {line}"));
                    }
                }
            }
            Err(_) => failed_sources += 1,
        }
    }
    if answered == 0 {
        store(db.task_update(
            task.id,
            "failed",
            None,
            Some("check approved read tools"),
            ts,
        ))?;
        return Ok(());
    }
    let result = if changed.is_empty() {
        format!("{label}: no new changes.")
    } else {
        let suffix = if failed_sources > 0 {
            format!(" ({failed_sources} source unavailable)")
        } else {
            String::new()
        };
        let body: String = changed.join("; ").chars().take(900).collect();
        format!("{label}: {body}{suffix}")
    };
    if store(db.contains_secret(&result))? || jarvis_storage::looks_secret(&result) {
        return Err(DENY);
    }
    if !store(db.task_update(task.id, "done", Some(&result), None, ts))? {
        return Err(CONFLICT);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn brief_opt_in_dedupes_and_pauses() {
        let mut db = Store::open(":memory:").unwrap();
        let state = Connection::open_in_memory().unwrap();
        state.execute_batch(include_str!("state.sql")).unwrap();
        assert!(paused(&state).unwrap());
        let ts = 100;
        let payload = r#"{"calls":[{"server":"calendar","tool":"list_events","arguments":{}}]}"#;
        let id = db
            .task_create_payload("brief", "morning brief", "api", Some(payload), ts)
            .unwrap();
        let task = db.task(id).unwrap().unwrap();
        let mut fake = |req: &Value, _: &Store, _: &Connection| -> Result<Value> {
            assert_eq!(req["server"], "calendar");
            assert_eq!(req["tool"], "list_events");
            Ok(json!({"untrusted":[{"type":"text","text":"Standup at 10\nReview at 11"}]}))
        };
        run(&mut db, &state, &task, ts, &mut fake).unwrap();
        let done = db.task(id).unwrap().unwrap();
        assert_eq!(done.status, "done");
        assert!(done.result.unwrap().contains("Standup at 10"));
        // A second brief reports no changes for the same lines.
        let id = db
            .task_create_payload("brief", "morning brief", "api", Some(payload), ts + 1)
            .unwrap();
        let task = db.task(id).unwrap().unwrap();
        run(&mut db, &state, &task, ts + 1, &mut fake).unwrap();
        assert_eq!(
            db.task(id).unwrap().unwrap().result.as_deref(),
            Some("Morning brief: no new changes.")
        );
        // A changed line is reported once.
        let mut changing = |_: &Value, _: &Store, _: &Connection| -> Result<Value> {
            Ok(json!({"untrusted":[{"type":"text","text":"New issue 7"}]}))
        };
        let id = db
            .task_create_payload("brief", "morning brief", "api", Some(payload), ts + 2)
            .unwrap();
        let task = db.task(id).unwrap().unwrap();
        run(&mut db, &state, &task, ts + 2, &mut changing).unwrap();
        assert_eq!(
            db.task(id).unwrap().unwrap().result.as_deref(),
            Some("Morning brief: [calendar] New issue 7")
        );
        let id = db
            .task_create_payload("brief", "morning brief", "api", Some(payload), ts + 3)
            .unwrap();
        let task = db.task(id).unwrap().unwrap();
        run(&mut db, &state, &task, ts + 3, &mut changing).unwrap();
        assert_eq!(
            db.task(id).unwrap().unwrap().result.as_deref(),
            Some("Morning brief: no new changes.")
        );
        set_paused(&state, false).unwrap();
        assert!(!paused(&state).unwrap());
    }

    #[test]
    fn brief_fails_when_no_source_answers() {
        let mut db = Store::open(":memory:").unwrap();
        let state = Connection::open_in_memory().unwrap();
        state.execute_batch(include_str!("state.sql")).unwrap();
        let id = db.task_create("brief", "morning brief", "api", 1).unwrap();
        let task = db.task(id).unwrap().unwrap();
        let mut denied = |_: &Value, _: &Store, _: &Connection| -> Result<Value> { Err(DENY) };
        run(&mut db, &state, &task, 1, &mut denied).unwrap();
        let t = db.task(id).unwrap().unwrap();
        assert_eq!(t.status, "failed");
        assert_eq!(t.next_action.as_deref(), Some("check approved read tools"));
    }

    #[test]
    fn brief_evening_and_conflict_lines() {
        let mut db = Store::open(":memory:").unwrap();
        let state = Connection::open_in_memory().unwrap();
        state.execute_batch(include_str!("state.sql")).unwrap();
        db.fact("user", "drink", "tea", 1, 0.9).unwrap();
        db.fact("user", "drink", "coffee", 2, 0.9).unwrap();
        let payload = r#"{"period":"evening"}"#;
        let id = db
            .task_create_payload("brief", "evening summary", "api", Some(payload), 3)
            .unwrap();
        let task = db.task(id).unwrap().unwrap();
        let mut fake = |_: &Value, _: &Store, _: &Connection| -> Result<Value> {
            Ok(json!({"untrusted":[{"type":"text","text":"Wrap up"}]}))
        };
        run(&mut db, &state, &task, 3, &mut fake).unwrap();
        let done = db.task(id).unwrap().unwrap();
        let result = done.result.unwrap();
        assert!(result.starts_with("Evening summary:"));
        assert!(result.contains("Conflict: user drink"));
        assert!(result.contains("Wrap up"));
    }
}

#[cfg(test)]
mod schedule_tests {
    use super::*;

    fn ts(text: &str) -> i64 {
        text.parse::<jiff::Timestamp>().unwrap().as_second()
    }

    #[test]
    fn schedule_runs_once_after_time_skips_quiet_hours_and_catches_up() {
        let state = Connection::open_in_memory().unwrap();
        state.execute_batch(include_str!("state.sql")).unwrap();
        migrate(&state).unwrap();
        set_paused(&state, false).unwrap();
        let s = set_schedule(
            &state,
            &json!({"enabled":true,"hour":7,"minute":30,"timezone":"UTC","quiet_start":1320,"quiet_end":420}),
        )
        .unwrap();
        assert_eq!(s["enabled"], true);
        // Before the chosen time: not due.
        assert_eq!(due(&state, ts("2026-12-15T07:29:00Z")).unwrap(), None);
        // At the chosen time: due once.
        assert_eq!(
            due(&state, ts("2026-12-15T07:30:00Z")).unwrap().as_deref(),
            Some("2026-12-15")
        );
        mark_run(&state, "2026-12-15", "queued").unwrap();
        assert_eq!(due(&state, ts("2026-12-15T09:00:00Z")).unwrap(), None);
        // Quiet hours on the next day block the run.
        assert_eq!(due(&state, ts("2026-12-15T23:00:00Z")).unwrap(), None);
        assert_eq!(due(&state, ts("2026-12-16T06:59:00Z")).unwrap(), None);
        // After quiet hours the next day is due. A late start catches up once.
        assert_eq!(
            due(&state, ts("2026-12-16T10:15:00Z")).unwrap().as_deref(),
            Some("2026-12-16")
        );
        // Pause and disable both stop the schedule.
        set_paused(&state, true).unwrap();
        assert_eq!(due(&state, ts("2026-12-16T10:15:00Z")).unwrap(), None);
        set_paused(&state, false).unwrap();
        set_schedule(&state, &json!({"enabled":false})).unwrap();
        assert_eq!(due(&state, ts("2026-12-17T10:15:00Z")).unwrap(), None);
        // Invalid zone or time is refused.
        assert!(set_schedule(&state, &json!({"enabled":true,"timezone":"Not/AZone"})).is_err());
        assert!(set_schedule(&state, &json!({"enabled":true,"hour":25})).is_err());
    }
}
