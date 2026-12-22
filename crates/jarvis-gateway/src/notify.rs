//! Durable delivery for proactive and workflow notifications.
//!
//! Cortex evaluates policy (opt-in categories, quiet hours, snooze, per-day
//! cap, duplicate window) and returns accepted suggestions. The gateway records
//! each suggestion once in `notifications` keyed by its dedupe key, queues one
//! Telegram message to the paired owner when one exists, and exposes the inbox
//! to the Android client and dashboard through `/v1/notifications`. Delivery
//! never creates approvals and never carries vault values.

use super::*;

fn clean(s: &str, max: usize) -> String {
    s.chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect::<String>()
        .trim()
        .chars()
        .take(max)
        .collect()
}

/// FNV-1a 64-bit key for notifications that arrive without a dedupe key
/// (for example a workflow `notify` step).
pub(crate) fn stable_key(category: &str, text: &str) -> String {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in category
        .bytes()
        .chain(core::iter::once(b':'))
        .chain(text.bytes())
    {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    format!("{category}:{h:016x}")
}

/// Record accepted suggestions and queue Telegram delivery for new rows.
/// Returns the rows that were newly inserted.
pub(crate) fn ingest(
    store: &Store,
    state: &Connection,
    suggestions: &Value,
    now: i64,
) -> Vec<Value> {
    let mut out = Vec::new();
    let Some(items) = suggestions.as_array() else {
        return out;
    };
    let owner: Option<i64> = state
        .query_row("select owner from bot where id=1", [], |r| r.get(0))
        .optional()
        .unwrap_or(None);
    for item in items {
        let text = clean(item["text"].as_str().unwrap_or(""), 1000);
        if text.is_empty() {
            continue;
        }
        // Vault values never enter the inbox or Telegram outbox.
        if store.contains_secret(&text).unwrap_or(true) || jarvis_storage::looks_secret(&text) {
            continue;
        }
        let raw_category =
            clean(item["category"].as_str().unwrap_or("general"), 32).to_ascii_lowercase();
        let category = if raw_category.is_empty() {
            "general".to_string()
        } else {
            raw_category
        };
        let raw_key = clean(item["dedupe_key"].as_str().unwrap_or(""), 200);
        let key = if raw_key.is_empty() {
            stable_key(&category, &text)
        } else {
            raw_key
        };
        let evidence = item["evidence"].to_string();
        let evidence = if evidence.len() > 2000 {
            "[]"
        } else {
            &evidence
        };
        let inferred = item["inferred"].as_bool().unwrap_or(false);
        let inserted = state
            .execute(
                "insert or ignore into notifications(dedupe_key,category,text,evidence,inferred,created_at) values(?,?,?,?,?,?)",
                params![key, category, text, evidence, if inferred { 1 } else { 0 }, now],
            )
            .unwrap_or(0);
        if inserted == 0 {
            continue;
        }
        let id: i64 = state
            .query_row(
                "select id from notifications where dedupe_key=?",
                [&key],
                |r| r.get(0),
            )
            .unwrap_or(0);
        let mut telegram = false;
        if owner.is_some() {
            let body = format!("[{category}] {text}");
            let queued = state
                .execute(
                    "insert into outbox(body,message,due,temporary) select ?,null,?,0 where (select count(*) from outbox)<256",
                    params![body, now],
                )
                .unwrap_or(0);
            if queued > 0 {
                let _ = state.execute("update notifications set telegram=1 where id=?", [id]);
                telegram = true;
            }
        }
        out.push(json!({
            "id": id,
            "dedupe_key": key,
            "category": category,
            "telegram": telegram,
        }));
    }
    out
}

pub(crate) fn list(state: &Connection, payload: &Value) -> Result<Value> {
    let pending_only = payload["pending"].as_bool() == Some(true);
    let filter = if pending_only {
        "where acknowledged_at is null"
    } else {
        ""
    };
    let q = format!(
        "select id,dedupe_key,category,text,evidence,inferred,created_at,telegram,acknowledged_at from notifications {filter} order by id desc limit 50"
    );
    let mut stmt = sql(state.prepare(&q))?;
    let rows = sql(stmt.query_map([], |r| {
        Ok(json!({
            "id": r.get::<_, i64>(0)?,
            "dedupe_key": r.get::<_, String>(1)?,
            "category": r.get::<_, String>(2)?,
            "text": r.get::<_, String>(3)?,
            "evidence": serde_json::from_str::<Value>(&r.get::<_, String>(4)?).unwrap_or(Value::Null),
            "inferred": r.get::<_, i64>(5)? != 0,
            "created_at": r.get::<_, i64>(6)?,
            "telegram": r.get::<_, i64>(7)? != 0,
            "acknowledged_at": r.get::<_, Option<i64>>(8)?,
        }))
    }))?;
    let rows = rows
        .collect::<rusqlite::Result<Vec<_>>>()
        .map_err(|_| DOWN)?;
    Ok(json!({"notifications": rows}))
}

pub(crate) fn ack(state: &Connection, payload: &Value, ts: i64) -> Result<Value> {
    let n = if payload["all"].as_bool() == Some(true) {
        sql(state.execute(
            "update notifications set acknowledged_at=? where acknowledged_at is null",
            [ts],
        ))?
    } else {
        let id = payload["id"]
            .as_i64()
            .filter(|id| (1..i64::MAX).contains(id))
            .ok_or(BAD)?;
        sql(state.execute(
            "update notifications set acknowledged_at=? where id=? and acknowledged_at is null",
            params![ts, id],
        ))?
    };
    Ok(json!({"acknowledged": n}))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn state() -> Connection {
        let state = Connection::open_in_memory().unwrap();
        state.execute_batch(include_str!("state.sql")).unwrap();
        state
    }

    #[test]
    fn notifications_are_durable_deduped_safe_and_acknowledged() {
        let store = Store::open(":memory:").unwrap();
        let state = state();
        let suggestions = json!([
            {"category":"deadline","dedupe_key":"deadline:1:2","text":"Commitment due soon.","inferred":false,"evidence":["relationship:1"]},
            {"category":"deadline","dedupe_key":"deadline:1:2","text":"Commitment due soon.","inferred":false,"evidence":["relationship:1"]},
            {"category":"deadline","dedupe_key":"deadline:9:9","text":"my key is sk-abcdef1234567890abcdef","inferred":false}
        ]);
        // Without a paired owner the inbox still records the new row, and
        // Telegram is not touched.
        let first = ingest(&store, &state, &suggestions, 100);
        assert_eq!(first.len(), 1, "{first:?}");
        assert_eq!(first[0]["telegram"], false);
        let outbox: i64 = state
            .query_row("select count(*) from outbox", [], |r| r.get(0))
            .unwrap();
        assert_eq!(outbox, 0);
        // Replay is idempotent.
        assert!(ingest(&store, &state, &suggestions, 120).is_empty());
        // Pair an owner: the next new notification is queued exactly once.
        state
            .execute("update bot set owner=42 where id=1", [])
            .unwrap();
        let next = json!([{"category":"postponed","text":"\"Report\" was postponed 2 times.","inferred":false,"evidence":[]}]);
        let second = ingest(&store, &state, &next, 200);
        assert_eq!(second.len(), 1, "{second:?}");
        assert_eq!(second[0]["telegram"], true);
        assert!(ingest(&store, &state, &next, 260).is_empty());
        let outbox: Vec<String> = state
            .prepare("select body from outbox order by id")
            .unwrap()
            .query_map([], |r| r.get(0))
            .unwrap()
            .collect::<rusqlite::Result<_>>()
            .unwrap();
        assert_eq!(outbox.len(), 1, "{outbox:?}");
        assert!(outbox[0].starts_with("[postponed]"));
        let listed = list(&state, &json!({"pending": true})).unwrap();
        let rows = listed["notifications"].as_array().unwrap();
        assert_eq!(rows.len(), 2);
        assert!(listed.to_string().find("sk-abcdef").is_none());
        let id = second[0]["id"].as_i64().unwrap();
        let ackn = ack(&state, &json!({"id": id}), 300).unwrap();
        assert_eq!(ackn["acknowledged"], 1);
        assert_eq!(
            list(&state, &json!({"pending": true})).unwrap()["notifications"]
                .as_array()
                .unwrap()
                .len(),
            1
        );
        assert_eq!(
            ack(&state, &json!({"all": true}), 301).unwrap()["acknowledged"],
            1
        );
        // Unknown ids and malformed payloads are refused.
        assert!(ack(&state, &json!({}), 302).is_err());
    }
}
