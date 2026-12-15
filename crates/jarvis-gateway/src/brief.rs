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
        if !store(db.contains_secret(&line))? {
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
        if !store(db.contains_secret(&line))? {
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
        if !store(db.contains_secret(&line))? {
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
                    if store(db.contains_secret(&line))? {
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
    if store(db.contains_secret(&result))? {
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
