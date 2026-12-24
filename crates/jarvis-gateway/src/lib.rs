#![recursion_limit = "256"]
mod accounts;
mod agents_local;
mod brief;
mod cli;
pub mod cloud;
mod context;
mod cortex;
mod devices;
pub mod evaluation;
mod google;
mod intents;
mod mcp;
mod notify;
mod peer;
mod providers;
mod secrets;
mod telegram;
mod telemetry;
#[cfg(test)]
mod tests;
mod voice;
mod workflows;
use axum::{
    body::to_bytes,
    extract::{Query, Request, State},
    http::StatusCode as Code,
    response::{sse::Event, IntoResponse, Response, Sse},
    Json, Router,
};
pub use cli::*;
use jarvis_brain::{Brain, Context, Reply, TurnClass};
use jarvis_core::{Clock, Fs, Secret, System};
use jarvis_storage::{
    retrieval::{Answer, Channel, Config, Embedder},
    Listing, Store,
};
use rusqlite::{params, Connection, OptionalExtension};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    sync::{
        atomic::{AtomicBool, AtomicU64, Ordering},
        Arc, Mutex,
    },
    time::Duration,
};
pub use telegram::poll;
/// Handle to the gateway. `lock()` keeps the original single-gateway API for
/// tests and in-memory databases. File-backed deployments use `detached()`:
/// one short-lived session with its own SQLite connections and the shared
/// runtime, Cortex bridge and circuit breaker. No gateway mutex is held while
/// a session waits on SQLite, inference, a tool or a remote peer.
#[derive(Clone)]
pub struct Shared {
    inner: Arc<Mutex<Gateway>>,
    db_path: Arc<str>,
    state_path: Arc<str>,
    delay: i64,
    runtime: providers::Runtime,
    cortex: Arc<cortex::CortexBridge>,
}
impl Shared {
    pub fn lock(&self) -> std::sync::LockResult<std::sync::MutexGuard<'_, Gateway>> {
        self.inner.lock()
    }
    pub fn file_backed(&self) -> bool {
        self.db_path.as_ref() != ":memory:" && self.state_path.as_ref() != ":memory:"
    }
    /// Open an independent session for one request or loop pass.
    pub fn detached(&self) -> Result<Gateway> {
        if !self.file_backed() {
            return Err(DOWN);
        }
        Gateway::attach(
            &self.db_path,
            &self.state_path,
            self.delay,
            self.runtime.clone(),
            self.cortex.clone(),
            false,
        )
    }
    pub fn paths(&self) -> (String, String, i64) {
        (
            self.db_path.to_string(),
            self.state_path.to_string(),
            self.delay,
        )
    }
    /// Session for background loops and channel handlers. File-backed stores
    /// get an independent session; in-memory test stores use the shared lock.
    pub fn session(&self) -> Result<Session<'_>> {
        match self.detached() {
            Ok(gateway) => Ok(Session::Owned(Box::new(gateway))),
            Err(_) => Ok(Session::Locked(self.lock().map_err(|_| DOWN)?)),
        }
    }
}
/// A gateway session borrowed for one channel operation.
pub enum Session<'a> {
    Owned(Box<Gateway>),
    Locked(std::sync::MutexGuard<'a, Gateway>),
}
impl std::ops::Deref for Session<'_> {
    type Target = Gateway;
    fn deref(&self) -> &Gateway {
        match self {
            Session::Owned(g) => g,
            Session::Locked(g) => g,
        }
    }
}
impl std::ops::DerefMut for Session<'_> {
    fn deref_mut(&mut self) -> &mut Gateway {
        match self {
            Session::Owned(g) => g,
            Session::Locked(g) => g,
        }
    }
}
type Result<T> = std::result::Result<T, Code>;
const BAD: Code = Code::BAD_REQUEST;
const DENY: Code = Code::FORBIDDEN;
const DOWN: Code = Code::SERVICE_UNAVAILABLE;
const MISS: Code = Code::NOT_FOUND;
const LIMIT: Code = Code::TOO_MANY_REQUESTS;
const AUTH: Code = Code::UNAUTHORIZED;
const LARGE: Code = Code::PAYLOAD_TOO_LARGE;
const CONFLICT: Code = Code::CONFLICT;
const ROUTES: &[(&str, &str, &str)] = &[
    ("POST", "/v1/chat", "chat"),
    ("POST", "/v1/chat/stream", "chat"),
    ("GET", "/v1/devices", "status"),
    ("POST", "/v1/devices", "admin"),
    ("POST", "/v1/voice/say", "voice"),
    ("POST", "/v1/voice/listen", "voice"),
    ("GET", "/v1/memory/search", "memory:read"),
    ("POST", "/v1/memory/add", "memory:write"),
    ("GET", "/v1/facts/{subject}/{key}", "memory:read"),
    ("PUT", "/v1/facts/{subject}/{key}", "memory:write"),
    ("DELETE", "/v1/facts/{subject}/{key}", "memory:write"),
    ("GET", "/v1/vault/labels", "vault:list"),
    ("POST", "/v1/vault/get", "vault:read"),
    ("PUT", "/v1/vault/item", "vault:write"),
    ("GET", "/v1/reminders", "time"),
    ("POST", "/v1/reminders", "time"),
    ("DELETE", "/v1/reminders", "time"),
    ("GET", "/v1/schedules", "time"),
    ("POST", "/v1/schedules", "time"),
    ("DELETE", "/v1/schedules", "time"),
    ("GET", "/v1/status", "status"),
    ("GET", "/v1/doctor", "status"),
    ("GET", "/v1/telemetry", "status"),
    ("GET", "/v1/nodes", "status"),
    ("GET", "/v1/jobs", "status"),
    ("GET", "/v1/turns", "status"),
    ("GET", "/v1/memory/chunks", "memory:read"),
    ("GET", "/v1/queue", "status"),
    ("POST", "/v1/queue/{id}/cancel", "admin"),
    ("GET", "/v1/voice/status", "status"),
    ("GET", "/v1/tasks", "tasks"),
    ("POST", "/v1/tasks", "tasks"),
    ("POST", "/v1/tasks/prune", "tasks"),
    ("POST", "/v1/tasks/run", "tasks"),
    ("GET", "/v1/tasks/{id}", "tasks"),
    ("GET", "/v1/tasks/{id}/events", "tasks"),
    ("POST", "/v1/tasks/{id}/checkpoint", "tasks"),
    ("POST", "/v1/tasks/{id}/cancel", "tasks"),
    ("POST", "/v1/tasks/{id}/resume", "tasks"),
    ("POST", "/v1/tasks/{id}/approve", "tasks"),
    ("GET", "/v1/workers", "status"),
    ("GET", "/v1/integrations", "status"),
    ("POST", "/v1/workers/register", "worker"),
    ("POST", "/v1/workers/heartbeat", "worker"),
    ("POST", "/v1/workers/lease", "worker"),
    ("POST", "/v1/workers/complete", "worker"),
    ("POST", "/v1/workers/renew", "worker"),
    ("POST", "/v1/workers/progress", "worker"),
    ("POST", "/v1/workers/cancel", "worker"),
    ("POST", "/v1/workers/release", "worker"),
    ("GET", "/v1/patches", "tasks"),
    ("POST", "/v1/patches/decide", "tasks"),
    ("GET", "/v1/decisions", "memory:read"),
    ("POST", "/v1/decisions", "memory:write"),
    ("GET", "/v1/conflicts", "memory:read"),
    ("POST", "/v1/conflicts/resolve", "memory:write"),
    ("POST", "/v1/context/packet", "memory:read"),
    ("GET", "/v1/workflows", "tasks"),
    ("POST", "/v1/workflows", "tasks"),
    ("GET", "/v1/brief", "tasks"),
    ("POST", "/v1/brief", "tasks"),
    ("POST", "/v1/admin/disable", "admin"),
    ("POST", "/v1/admin/sync", "admin"),
    ("GET", "/v1/backup/status", "admin"),
    ("POST", "/v1/admin/backup", "admin"),
    ("POST", "/v1/admin/restore", "admin"),
    ("POST", "/v1/mcp", "mcp"),
    ("GET", "/v1/providers", "admin"),
    ("POST", "/v1/providers", "admin"),
    ("DELETE", "/v1/providers", "admin"),
    ("POST", "/v1/providers/test", "admin"),
    ("POST", "/v1/providers/enable", "admin"),
    ("GET", "/v1/routing", "status"),
    ("POST", "/v1/routing", "admin"),
    ("POST", "/v1/route", "status"),
    ("GET", "/v1/cortex/status", "status"),
    ("POST", "/v1/cortex/graph", "memory:read"),
    ("POST", "/v1/cortex/sync", "admin"),
    ("GET", "/v1/cortex/agents", "status"),
    ("GET", "/v1/cortex/workflows", "tasks"),
    ("POST", "/v1/cortex/workflows/run", "tasks"),
    ("POST", "/v1/cortex/workflows/save", "tasks"),
    ("GET", "/v1/cortex/workflow-runs", "tasks"),
    ("POST", "/v1/cortex/agent/run", "tasks"),
    ("POST", "/v1/cortex/agent/cancel", "tasks"),
    ("GET", "/v1/cortex/runs", "status"),
    ("GET", "/v1/cortex/proactive", "status"),
    ("POST", "/v1/cortex/proactive", "admin"),
    ("GET", "/v1/cortex/peer", "status"),
    ("POST", "/v1/cortex/peer", "admin"),
    ("GET", "/v1/notifications", "status"),
    ("POST", "/v1/notifications/ack", "chat"),
    ("GET", "/v1/embedding", "admin"),
    ("PUT", "/v1/embedding", "admin"),
    ("GET", "/v1/models", "admin"),
    ("POST", "/v1/models", "admin"),
    ("DELETE", "/v1/models", "admin"),
    ("POST", "/v1/models/enable", "admin"),
    ("POST", "/v1/models/test", "admin"),
    ("GET", "/v1/google/accounts", "admin"),
    ("POST", "/v1/google/authorize", "admin"),
    ("POST", "/v1/google/complete", "admin"),
    ("POST", "/v1/google/disconnect", "admin"),
    ("POST", "/v1/google/call", "admin"),
    ("GET", "/v1/settings", "status"),
    ("GET", "/v1/indexing", "admin"),
    ("POST", "/v1/indexing", "admin"),
];
pub fn schema() -> String {
    let mut spec = json!({"openapi":"3.1.0","info":{"title":"Jarvis","version":"1"},"components":{"securitySchemes":{"token":{"type":"http","scheme":"bearer"}}},"security":[{"token":[]}],"paths":{}});
    for &(m, p, s) in ROUTES {
        let mut op = json!({"x-scope":s,"responses":{"200":{"description":"Successful result","content":{"application/json":{}}},"default":{"description":"JSON error and request ID","content":{"application/json":{"schema":{"type":"object","required":["error","id"]}}}}}});
        if p.contains("{subject}") {
            op["parameters"] = json!([{"in":"path","name":"subject","required":true,"schema":{"type":"string"}},{"in":"path","name":"key","required":true,"schema":{"type":"string"}}])
        }
        if p.ends_with("search") {
            op["parameters"] =
                json!([{"in":"query","name":"q","required":true,"schema":{"type":"string"}}])
        }
        if p.ends_with("chat") || p.ends_with("chat/stream") {
            op["responses"]["200"]["content"]["text/event-stream"] = json!({})
        }
        if p.ends_with("restore") {
            op["requestBody"] = json!({"required":true,"content":{"application/json":{"schema":{"type":"object","required":["archive","confirm"],"properties":{"archive":{"type":"object"},"confirm":{"const":true}}}}}});
        }
        if m != "GET" {
            let fields: &[&str] = match (m, p) {
                ("DELETE", "/v1/reminders" | "/v1/schedules") => &["id"],
                ("POST", "/v1/reminders" | "/v1/schedules") => &["text", "when"],
                (_, "/v1/chat" | "/v1/chat/stream" | "/v1/memory/add" | "/v1/voice/say") => {
                    &["text"]
                }
                ("POST", "/v1/tasks") => &["title"],
                ("POST", "/v1/context/packet") => &["query", "provider"],
                ("POST", "/v1/providers") => &["name", "kind", "model"],
                ("DELETE", "/v1/providers" | "/v1/models") => &["name"],
                ("POST", "/v1/providers/test") => &["name"],
                ("POST", "/v1/providers/enable") => &["name", "enabled"],
                ("POST", "/v1/routing") => &["mode"],
                ("POST", "/v1/route") => &["role"],
                ("POST", "/v1/models") => &["name", "path"],
                ("POST", "/v1/models/enable" | "/v1/models/test") => &["name"],
                ("POST", "/v1/google/authorize") => &["client_id", "redirect_uri", "scopes"],
                ("POST", "/v1/google/complete") => &["code", "state", "client_id"],
                ("POST", "/v1/google/disconnect") => &["id"],
                ("POST", "/v1/google/call") => &["action", "account_id"],
                (
                    "POST",
                    "/v1/workers/renew"
                    | "/v1/workers/progress"
                    | "/v1/workers/cancel"
                    | "/v1/workers/release",
                ) => &["name", "task_id"],
                ("POST", "/v1/indexing") => &["action"],
                ("POST", "/v1/brief") => &["action"],
                ("POST", "/v1/tasks/{id}/checkpoint") => &["checkpoint"],
                ("POST", "/v1/patches/decide") => &["id", "action"],
                ("POST", "/v1/workflows") => &["name"],
                (_, "/v1/vault/get") => &["label", "pin", "confirm"],
                (_, "/v1/vault/item") => &["label", "value"],
                ("PUT", _) => &["value"],
                _ => &[],
            };
            if !fields.is_empty() {
                let mut shape = json!({"type":"object","required":fields});
                for f in fields {
                    shape["properties"][*f] = json!({"type":match *f{"id"|"duration_minutes"|"priority"|"max_retries"|"dimensions"=>"integer","confirm"|"enabled"=>"boolean",_=>"string"}})
                }
                if m == "POST" && p == "/v1/tasks" {
                    for (name, kind) in [
                        ("kind", "string"),
                        ("when", "string"),
                        ("server", "string"),
                        ("duration_minutes", "integer"),
                        ("approval", "boolean"),
                        ("priority", "integer"),
                        ("depends_on", "string"),
                        ("max_retries", "integer"),
                    ] {
                        shape["properties"][name] = json!({"type":kind});
                    }
                }
                op["requestBody"] =
                    json!({"required":true,"content":{"application/json":{"schema":shape}}});
            }
        }
        spec["paths"][p][m.to_lowercase()] = op;
    }
    // One line per path keeps diffs readable without expanding the generated contract.
    serde_json::to_string(&spec)
        .unwrap_or_default()
        .replace(",\"/v1/", ",\n\"/v1/")
}

fn now() -> Result<i64> {
    system().unix_seconds().ok_or(DOWN)
}
fn random<const N: usize>() -> Result<[u8; N]> {
    let mut b = [0; N];
    getrandom::fill(&mut b).map_err(|_| DOWN)?;
    Ok(b)
}
fn digest(s: &str) -> Vec<u8> {
    Sha256::digest(s.as_bytes()).to_vec()
}
fn field<'a>(v: &'a Value, k: &str) -> Result<&'a str> {
    v[k].as_str()
        .filter(|s| !s.trim().is_empty() && s.len() <= 1024 && !s.chars().any(char::is_control))
        .ok_or(BAD)
}
fn task_json(t: &jarvis_storage::Task) -> Value {
    json!({
        "id":t.id,"kind":t.kind,"title":t.title,"status":t.status,
        "channel":t.channel,"result":t.result,"next_action":t.next_action,
        "approvals":t.approvals,"created_at":t.created_at,"updated_at":t.updated_at,
        "priority":t.priority,"depends_on":t.depends_on,"retries":t.retries,
        "max_retries":t.max_retries,"next_retry_at":t.next_retry_at,
        "checkpoint":t.checkpoint,"payload":t.payload,"cancel_requested":t.cancel_requested
    })
}
struct CalendarSpec {
    server: String,
    action: String,
    event_id: Option<String>,
    when: Option<String>,
    start: Option<String>,
    duration: i64,
    time_zone: Option<String>,
    date: Option<String>,
    working_start: i64,
    working_end: i64,
}
fn valid_event_id(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 128
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"_-@.".contains(&b))
}
fn safe_zone(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 64
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"_/-".contains(&b))
}
/// Resolve a day expression (today/tomorrow/yesterday or YYYY-MM-DD) to a
/// concrete local date before it is stored as an approved action argument.
fn resolve_date(expr: &str, ts: i64) -> Result<String> {
    let z = zone();
    let now = jiff::Timestamp::from_second(ts).map_err(|_| BAD)?;
    let today = now.to_zoned(z).date();
    let date = match expr.trim().to_ascii_lowercase().as_str() {
        "today" => today,
        "tomorrow" => today.tomorrow().map_err(|_| BAD)?,
        "yesterday" => today.yesterday().map_err(|_| BAD)?,
        other => other.parse::<jiff::civil::Date>().map_err(|_| BAD)?,
    };
    Ok(date.to_string())
}
fn calendar_spec(payload: &str) -> Result<CalendarSpec> {
    if payload.len() > 1024 {
        return Err(BAD);
    }
    let v: Value = serde_json::from_str(payload).map_err(|_| BAD)?;
    let server = v["server"]
        .as_str()
        .filter(|s| {
            !s.is_empty()
                && s.len() <= 100
                && s.bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"@._-".contains(&b))
        })
        .ok_or(BAD)?;
    let action = v["action"].as_str().unwrap_or("create");
    if !matches!(
        action,
        "create" | "update" | "cancel" | "availability" | "find_free"
    ) {
        return Err(BAD);
    }
    let event_id = v["event_id"].as_str().map(String::from);
    if matches!(action, "update" | "cancel") && !event_id.as_deref().is_some_and(valid_event_id) {
        return Err(BAD);
    }
    let when = match v["when"].as_str() {
        Some(s) if !s.trim().is_empty() && s.len() <= 128 && !s.chars().any(char::is_control) => {
            Some(s.to_string())
        }
        _ => None,
    };
    let start = match v["start"].as_str() {
        Some(s) if !s.is_empty() && s.len() <= 64 && s.parse::<jiff::Timestamp>().is_ok() => {
            Some(s.to_string())
        }
        Some(_) => return Err(BAD),
        None => None,
    };
    if matches!(action, "create" | "update" | "availability") && start.is_none() && when.is_none() {
        return Err(BAD);
    }
    let duration = v["duration"].as_i64().unwrap_or(30);
    if !(15..=480).contains(&duration) {
        return Err(BAD);
    }
    let time_zone = match v["time_zone"].as_str() {
        Some(s) if safe_zone(s) => Some(s.to_string()),
        Some(_) => return Err(BAD),
        None => None,
    };
    let date = match v["date"].as_str() {
        Some(s) if s.parse::<jiff::civil::Date>().is_ok() => Some(s.to_string()),
        _ => None,
    };
    let working_start = v["working_start"].as_i64().unwrap_or(9 * 60);
    let working_end = v["working_end"].as_i64().unwrap_or(18 * 60);
    if !(0..1440).contains(&working_start)
        || !(0..1440).contains(&working_end)
        || working_start >= working_end
    {
        return Err(BAD);
    }
    if action == "find_free" && date.is_none() {
        return Err(BAD);
    }
    Ok(CalendarSpec {
        server: server.into(),
        action: action.into(),
        event_id,
        when,
        start,
        duration,
        time_zone,
        date,
        working_start,
        working_end,
    })
}
fn calendar_request(
    id: i64,
    title: &str,
    spec: &CalendarSpec,
    ts: i64,
) -> Result<(Value, String, String, String)> {
    let key = format!("jarvis-task-{id}");
    let start = if let Some(start) = &spec.start {
        let seconds = start
            .parse::<jiff::Timestamp>()
            .map_err(|_| BAD)?
            .as_second();
        if seconds < ts.saturating_sub(60) {
            return Err(BAD);
        }
        start.clone()
    } else if let Some(when) = &spec.when {
        // Legacy payloads only. New tasks always store an absolute start.
        let plan = store(jarvis_storage::time::parse(when, &system(), &zone()))?;
        if plan.cron.is_some() || plan.due < ts {
            return Err(BAD);
        }
        jiff::Timestamp::from_second(plan.due)
            .map_err(|_| BAD)?
            .to_string()
    } else {
        String::new()
    };
    let end = if start.is_empty() {
        String::new()
    } else {
        let seconds = start
            .parse::<jiff::Timestamp>()
            .map_err(|_| BAD)?
            .as_second();
        jiff::Timestamp::from_second(seconds.saturating_add(spec.duration * 60))
            .map_err(|_| BAD)?
            .to_string()
    };
    let tz = spec
        .time_zone
        .clone()
        .unwrap_or_else(|| zone().iana_name().unwrap_or("UTC").to_string());
    let req = match spec.action.as_str() {
        "update" => json!({
            "server":spec.server,"tool":"update_event",
            "arguments":{"id":spec.event_id,"title":title,"start":start,"end":end,"time_zone":tz.clone(),"idempotency_key":key}
        }),
        "cancel" => json!({
            "server":spec.server,"tool":"delete_event",
            "arguments":{"id":spec.event_id,"idempotency_key":key}
        }),
        "availability" => json!({
            "server":spec.server,"tool":"list_events",
            "arguments":{"time_min":start,"time_max":end}
        }),
        _ => json!({
            "server":spec.server,"tool":"create_event",
            "arguments":{"title":title,"start":start,"end":end,"time_zone":tz.clone(),"idempotency_key":key}
        }),
    };
    Ok((req, start, end, tz))
}
fn mcp_text(v: &Value) -> Result<String> {
    v["untrusted"]
        .as_array()
        .ok_or(BAD)?
        .iter()
        .find_map(|c| c["text"].as_str())
        .filter(|s| s.len() <= 8192 && !s.chars().any(char::is_control))
        .map(String::from)
        .ok_or(BAD)
}
/// Calendar work is a write with a possible external effect. A failed or
/// ambiguous write becomes `unknown`, never a silent second event. The owner
/// must check the calendar and explicitly resume the task to retry.
/// Parse busy intervals (flat or Google-style start/end objects) and merge
/// them, then return the first continuous free slot inside the window.
fn find_free_slot(
    text: &str,
    window_start: i64,
    window_end: i64,
    duration: i64,
    z: &jiff::tz::TimeZone,
    exclude_id: Option<&str>,
) -> Result<Option<i64>> {
    let v: Value = serde_json::from_str(text).map_err(|_| DOWN)?;
    let items = match &v {
        Value::Array(a) => a.as_slice(),
        Value::Object(_) => v["items"]
            .as_array()
            .or_else(|| v["events"].as_array())
            .or_else(|| v["results"].as_array())
            .ok_or(DOWN)?,
        _ => return Err(DOWN),
    };
    if items.len() > 1000 {
        return Err(LARGE);
    }
    let parse_time = |node: &Value| -> Option<i64> {
        if let Some(s) = node.as_str() {
            return s.parse::<jiff::Timestamp>().ok().map(|t| t.as_second());
        }
        if let Some(s) = node["dateTime"].as_str() {
            return s.parse::<jiff::Timestamp>().ok().map(|t| t.as_second());
        }
        if let Some(d) = node["date"].as_str() {
            let date = d.parse::<jiff::civil::Date>().ok()?;
            return z
                .to_ambiguous_timestamp(date.at(0, 0, 0, 0))
                .earlier()
                .ok()
                .map(|t| t.as_second());
        }
        None
    };
    let mut busy: Vec<(i64, i64)> = Vec::new();
    for item in items {
        if item["status"].as_str() == Some("cancelled")
            || item["transparency"].as_str() == Some("transparent")
            || exclude_id.is_some_and(|id| item["id"].as_str() == Some(id))
        {
            continue;
        }
        let (Some(s), Some(e)) = (parse_time(&item["start"]), parse_time(&item["end"])) else {
            continue;
        };
        if e <= window_start || s >= window_end || e <= s {
            continue;
        }
        busy.push((s.max(window_start), e.min(window_end)));
    }
    busy.sort_unstable();
    let need = duration.saturating_mul(60);
    let mut cursor = window_start;
    for (s, e) in busy {
        if e <= cursor {
            continue;
        }
        if s > cursor && s - cursor >= need {
            return Ok(Some(cursor));
        }
        cursor = cursor.max(e);
    }
    if window_end - cursor >= need {
        Ok(Some(cursor))
    } else {
        Ok(None)
    }
}
fn clock(mins: i64) -> Result<(i8, i8)> {
    if !(0..1440).contains(&mins) {
        return Err(BAD);
    }
    Ok(((mins / 60) as i8, (mins % 60) as i8))
}
#[allow(clippy::too_many_arguments)]
fn calendar_run(
    db: &mut Store,
    state: &Connection,
    task: &jarvis_storage::Task,
    ts: i64,
    call: &mut dyn FnMut(&Value, &Store, &Connection) -> Result<Value>,
) -> Result<()> {
    let spec = calendar_spec(task.payload.as_deref().ok_or(BAD)?)?;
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
    // Find a free slot inside working hours on a concrete date. The result is
    // a separate, approval-bound create task with an absolute start and end.
    if spec.action == "find_free" {
        if task.status == "queued"
            && !store(db.task_update(task.id, "running", None, Some("calendar read"), ts))?
        {
            return Err(CONFLICT);
        }
        let z = zone();
        let date = spec
            .date
            .as_deref()
            .ok_or(BAD)?
            .parse::<jiff::civil::Date>()
            .map_err(|_| BAD)?;
        let local = |mins: i64| -> Result<i64> {
            let (h, m) = clock(mins)?;
            z.to_ambiguous_timestamp(date.at(h, m, 0, 0))
                .earlier()
                .map(|t| t.as_second())
                .map_err(|_| BAD)
        };
        let w_start = local(spec.working_start)?;
        let w_end = local(spec.working_end)?;
        let request = json!({
            "server":spec.server,"tool":"list_events",
            "arguments":{
                "time_min":jiff::Timestamp::from_second(w_start).map_err(|_| BAD)?.to_string(),
                "time_max":jiff::Timestamp::from_second(w_end).map_err(|_| BAD)?.to_string()
            }
        });
        let fallback = |db: &mut Store| -> Result<()> {
            if !store(db.task_update(task.id, "failed", None, Some("calendar read failed"), ts))? {
                Err(CONFLICT)
            } else {
                Ok(())
            }
        };
        let Ok(value) = call(&request, db, state) else {
            return fallback(db);
        };
        let Ok(text) = mcp_text(&value) else {
            return fallback(db);
        };
        let Ok(slot) = find_free_slot(&text, w_start, w_end, spec.duration, &z, None) else {
            return fallback(db);
        };
        let Some(slot) = slot else {
            let result = format!(
                "No free {}-minute slot on {}",
                spec.duration,
                spec.date.as_deref().unwrap_or("")
            );
            if !store(db.task_update(task.id, "done", Some(&result), None, ts))? {
                return Err(CONFLICT);
            }
            return Ok(());
        };
        let start = jiff::Timestamp::from_second(slot)
            .map_err(|_| BAD)?
            .to_string();
        let end = jiff::Timestamp::from_second(slot.saturating_add(spec.duration * 60))
            .map_err(|_| BAD)?
            .to_string();
        let tz = spec
            .time_zone
            .clone()
            .unwrap_or_else(|| z.iana_name().unwrap_or("UTC").to_string());
        let payload = json!({
            "server":spec.server,"action":"create","start":start,"duration":spec.duration,
            "time_zone":tz,"parent_id":task.id
        })
        .to_string();
        let child = store(db.task_create_payload(
            "calendar",
            &task.title,
            &task.channel,
            Some(&payload),
            ts,
        ))?;
        if !store(db.task_update(child, "waiting_approval", None, Some("owner approval"), ts))? {
            return Err(CONFLICT);
        }
        let result = format!("Free slot found: {start} to {end}. Approval task {child} created.");
        if !store(db.task_update(task.id, "done", Some(&result), None, ts))? {
            return Err(CONFLICT);
        }
        return Ok(());
    }
    let (request, start, end, tz) = calendar_request(task.id, &task.title, &spec, ts)?;
    let note = if spec.action == "availability" {
        "calendar read"
    } else {
        "calendar write"
    };
    if task.status == "queued" && !store(db.task_update(task.id, "running", None, Some(note), ts))?
    {
        return Err(CONFLICT);
    }
    // Availability is a read: return the bounded text and finish.
    if spec.action == "availability" {
        return match call(&request, db, state) {
            Ok(v) => match mcp_text(&v) {
                Ok(text) => {
                    let excerpt: String = text.chars().take(4096).collect();
                    let result = format!("Availability: {excerpt}");
                    if !store(db.task_update(task.id, "done", Some(&result), None, ts))? {
                        Err(CONFLICT)
                    } else {
                        Ok(())
                    }
                }
                Err(e) => calendar_write_error(db, task.id, e, ts),
            },
            Err(e) => calendar_write_error(db, task.id, e, ts),
        };
    }
    // Cancel needs only the delete acknowledgement.
    if spec.action == "cancel" {
        return match call(&request, db, state) {
            Ok(_) => {
                let event_id = spec.event_id.as_deref().unwrap_or("");
                let result = format!("Event {event_id} cancelled");
                if !store(db.task_update(task.id, "done", Some(&result), None, ts))? {
                    Err(CONFLICT)
                } else {
                    Ok(())
                }
            }
            Err(e) => calendar_write_error(db, task.id, e, ts),
        };
    }
    // Recheck availability immediately before create/update. Approval binds
    // the exact arguments; if another event now occupies the slot, do not
    // write. Propose a fresh approval task for an available slot instead.
    if matches!(spec.action.as_str(), "create" | "update") {
        let check = json!({
            "server": spec.server,
            "tool": "list_events",
            "arguments": {"time_min": start.clone(), "time_max": end.clone()}
        });
        let text = match call(&check, db, state) {
            Ok(v) => match mcp_text(&v) {
                Ok(text) => text,
                Err(e) => {
                    calendar_write_error(db, task.id, e, ts)?;
                    return Ok(());
                }
            },
            Err(e) => {
                calendar_write_error(db, task.id, e, ts)?;
                return Ok(());
            }
        };
        let start_sec = start
            .parse::<jiff::Timestamp>()
            .map_err(|_| BAD)?
            .as_second();
        let end_sec = end.parse::<jiff::Timestamp>().map_err(|_| BAD)?.as_second();
        let tz = spec
            .time_zone
            .as_deref()
            .and_then(|z| jiff::tz::TimeZone::get(z).ok())
            .unwrap_or_else(zone);
        let exclude = if spec.action == "update" {
            spec.event_id.as_deref()
        } else {
            None
        };
        let free = match find_free_slot(&text, start_sec, end_sec, spec.duration, &tz, exclude) {
            Ok(free) => free,
            Err(_) => {
                store(db.task_update(
                    task.id,
                    "failed",
                    None,
                    Some("calendar availability check failed"),
                    ts,
                ))?;
                return Ok(());
            }
        };
        if free.is_none() {
            // Look for an alternative inside the same local working day.
            let mut fallback_alt = || -> Result<Option<i64>> {
                let date = jiff::Timestamp::from_second(start_sec)
                    .map_err(|_| BAD)?
                    .to_zoned(tz.clone())
                    .date();
                let local = |h: i8, m: i8| -> Option<i64> {
                    tz.to_ambiguous_timestamp(date.at(h, m, 0, 0))
                        .earlier()
                        .ok()
                        .map(|t| t.as_second())
                };
                let (Some(w_start), Some(w_end)) = (local(9, 0), local(18, 0)) else {
                    return Ok(None);
                };
                let request = json!({
                    "server": spec.server,
                    "tool": "list_events",
                    "arguments": {
                        "time_min": jiff::Timestamp::from_second(w_start).map_err(|_| BAD)?.to_string(),
                        "time_max": jiff::Timestamp::from_second(w_end).map_err(|_| BAD)?.to_string()
                    }
                });
                let Ok(value) = call(&request, db, state) else {
                    return Ok(None);
                };
                let Ok(text) = mcp_text(&value) else {
                    return Ok(None);
                };
                let slot = find_free_slot(&text, w_start, w_end, spec.duration, &tz, exclude)
                    .ok()
                    .flatten();
                Ok(slot.filter(|slot| {
                    *slot != start_sec
                        && !(*slot < end_sec && *slot + spec.duration * 60 > start_sec)
                }))
            };
            let alternative = fallback_alt()?;
            let tz_name = spec
                .time_zone
                .clone()
                .unwrap_or_else(|| tz.iana_name().unwrap_or("UTC").to_string());
            if let Some(slot) = alternative {
                let new_start = jiff::Timestamp::from_second(slot)
                    .map_err(|_| BAD)?
                    .to_string();
                let new_end = jiff::Timestamp::from_second(slot.saturating_add(spec.duration * 60))
                    .map_err(|_| BAD)?
                    .to_string();
                let mut proposal = json!({
                    "server": spec.server,
                    "action": spec.action,
                    "start": new_start,
                    "duration": spec.duration,
                    "time_zone": tz_name,
                    "parent_id": task.id
                });
                if let Some(event_id) = &spec.event_id {
                    proposal["event_id"] = json!(event_id);
                }
                let child = store(db.task_create_payload(
                    "calendar",
                    &task.title,
                    &task.channel,
                    Some(&proposal.to_string()),
                    ts,
                ))?;
                if !store(db.task_update(
                    child,
                    "waiting_approval",
                    None,
                    Some("owner approval"),
                    ts,
                ))? {
                    return Err(CONFLICT);
                }
                let result = format!(
                    "Requested slot {start} is no longer free. Proposed {new_start} to {new_end} as approval task {child}."
                );
                store(db.task_update(
                    task.id,
                    "failed",
                    Some(&result),
                    Some("slot occupied; fresh approval required"),
                    ts,
                ))?;
            } else {
                let result = format!(
                    "Requested slot {start} is no longer free. No alternative slot found; check the calendar."
                );
                store(db.task_update(
                    task.id,
                    "failed",
                    Some(&result),
                    Some("slot occupied; fresh approval required"),
                    ts,
                ))?;
            }
            return Ok(());
        }
    }
    let created = call(&request, db, state);
    let event_id = match created {
        Ok(v) => mcp_text(&v)
            .and_then(|text| serde_json::from_str::<Value>(&text).map_err(|_| BAD))
            .ok()
            .and_then(|v| v["id"].as_str().map(String::from))
            .filter(|id| {
                !id.is_empty()
                    && id.len() <= 128
                    && id
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b"_-@.".contains(&b))
            }),
        Err(e) => {
            if matches!(e, DENY | BAD | MISS | Code::PRECONDITION_REQUIRED) {
                store(db.task_update(task.id, "failed", None, Some("calendar access denied"), ts))?;
            } else {
                store(db.task_update(
                    task.id,
                    "unknown",
                    None,
                    Some("check calendar before resuming"),
                    ts,
                ))?;
            }
            return Ok(());
        }
    };
    let Some(event_id) = event_id else {
        store(db.task_update(
            task.id,
            "unknown",
            None,
            Some("event may exist; check calendar before resuming"),
            ts,
        ))?;
        return Ok(());
    };
    let read = json!({
        "server": spec.server,
        "tool": "get_event",
        "arguments": {"id": event_id}
    });
    let verified = call(&read, db, state).is_ok_and(|v| {
        mcp_text(&v)
            .ok()
            .and_then(|text| serde_json::from_str::<Value>(&text).ok())
            .is_some_and(|got| {
                got["id"].as_str() == Some(event_id.as_str())
                    && got["title"].as_str() == Some(task.title.as_str())
                    && got["start"].as_str() == Some(start.as_str())
                    && got["end"].as_str() == Some(end.as_str())
                    && got
                        .get("time_zone")
                        .or_else(|| got.get("timeZone"))
                        .and_then(|v| v.as_str())
                        .is_none_or(|z| z == tz)
            })
    });
    if verified {
        let verb = if spec.action == "update" {
            "updated"
        } else {
            "created"
        };
        let result = format!("Event {event_id} {verb} and read back for {start}");
        if !store(db.task_update(task.id, "done", Some(&result), None, ts))? {
            return Err(CONFLICT);
        }
    } else {
        store(db.task_update(
            task.id,
            "unknown",
            None,
            Some("event may exist; check calendar before resuming"),
            ts,
        ))?;
    }
    Ok(())
}
fn calendar_write_error(db: &mut Store, id: i64, e: Code, ts: i64) -> Result<()> {
    if matches!(e, DENY | BAD | MISS | Code::PRECONDITION_REQUIRED) {
        store(db.task_update(id, "failed", None, Some("calendar access denied"), ts))?;
    } else {
        store(db.task_update(
            id,
            "unknown",
            None,
            Some("check calendar before resuming"),
            ts,
        ))?;
    }
    Ok(())
}
fn store<T>(r: jarvis_storage::Result<T>) -> Result<T> {
    r.map_err(|e| match e {
        jarvis_storage::Error::Invalid => BAD,
        jarvis_storage::Error::TooLarge => LARGE,
        _ => DOWN,
    })
}
fn sql<T>(r: rusqlite::Result<T>) -> Result<T> {
    r.map_err(|_| DOWN)
}
pub(crate) struct TurnResult {
    pub reply: String,
    pub route: String,
    pub job_id: Option<i64>,
    pub memory_ids: Vec<i64>,
    pub cloud_reason: Option<String>,
    pub context_sent: bool,
}
impl TurnResult {
    fn new(reply: &str, route: &str) -> Self {
        Self {
            reply: reply.into(),
            route: route.into(),
            job_id: None,
            memory_ids: Vec::new(),
            cloud_reason: None,
            context_sent: false,
        }
    }
}
enum ResolveOutcome {
    Resolved(String),
    Clarify(String),
}
fn queue_ttl() -> i64 {
    std::env::var("JARVIS_CLOUD_QUEUE_TTL")
        .ok()
        .and_then(|v| v.parse::<i64>().ok())
        .filter(|n| (60..=365 * 86400).contains(n))
        .unwrap_or(7 * 86400)
}
fn contains_word(lower: &str, word: &str) -> bool {
    lower
        .split(|c: char| !c.is_alphanumeric())
        .any(|w| w == word)
}
fn replace_word(text: &str, target: &str, replacement: &str) -> String {
    text.split_whitespace()
        .map(|w| {
            let core = w.trim_matches(|c: char| !c.is_alphanumeric());
            if core.eq_ignore_ascii_case(target) {
                w.replacen(core, replacement, 1)
            } else {
                w.to_string()
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}
fn replace_phrase_ci(text: &str, phrase: &str, replacement: &str) -> String {
    let lower = text.to_ascii_lowercase();
    let mut out = String::new();
    let mut rest = text;
    let mut rest_lower = lower.as_str();
    while let Some(pos) = rest_lower.find(phrase) {
        out.push_str(&rest[..pos]);
        out.push_str(replacement);
        rest = &rest[pos + phrase.len()..];
        rest_lower = &rest_lower[pos + phrase.len()..];
    }
    out.push_str(rest);
    out
}
fn is_personal_recall(s: &str) -> bool {
    let lower = s.to_ascii_lowercase();
    let padded = format!(" {} ", lower);
    let words: Vec<&str> = lower
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .collect();
    words
        .iter()
        .any(|w| matches!(*w, "i" | "me" | "my" | "we" | "our" | "us"))
        || padded.contains(" that ")
        || padded.contains(" this ")
        || lower.starts_with("remember")
        || lower.contains("last time")
        || words.iter().any(|w| matches!(*w, "her" | "him" | "them"))
        || lower.contains("when did i")
        || lower.contains("where did i")
        || lower.contains("who did i")
}
fn is_question_like(s: &str) -> bool {
    let lower = s.trim().to_ascii_lowercase();
    if lower.ends_with('?') {
        return true;
    }
    matches!(
        lower.split_whitespace().next(),
        Some(
            "what"
                | "how"
                | "why"
                | "when"
                | "where"
                | "who"
                | "which"
                | "can"
                | "could"
                | "explain"
                | "tell"
        )
    )
}
fn build_turn_meta(
    capture: Option<&str>,
    cloud_reason: &Option<String>,
    context_sent: bool,
    cortex: Option<&Value>,
) -> Option<String> {
    let mut obj = capture
        .and_then(|c| serde_json::from_str::<Value>(c).ok())
        .and_then(|v| v.as_object().cloned())
        .unwrap_or_default();
    if let Some(reason) = cloud_reason {
        obj.insert("cloud_reason".into(), json!(reason));
        obj.insert("context_sent".into(), json!(context_sent));
    }
    if let Some(c) = cortex {
        obj.insert("cortex".into(), c.clone());
    }
    if obj.is_empty() {
        None
    } else {
        Some(Value::Object(obj).to_string())
    }
}

pub struct Gateway {
    db: Store,
    state: Connection,
    device: jarvis_android::Control,
    platform: System,
    brain: Brain<providers::LocalModel, System, providers::GatewayEmbedder>,
    runtime: providers::Runtime,
    delay: i64,
    executing: std::collections::HashSet<i64>,
    cortex: Arc<cortex::CortexBridge>,
    db_path: String,
}
impl Gateway {
    /// Build one gateway session. `fresh` marks the primary process start: the
    /// runtime reloads from state, old tasks are pruned and the first
    /// embedding index is created when enabled. Detached request and loop
    /// sessions reuse the shared runtime and only open their own SQLite
    /// connections.
    fn attach(
        path: &str,
        state: &str,
        delay: i64,
        runtime: providers::Runtime,
        cortex_bridge: Arc<cortex::CortexBridge>,
        fresh: bool,
    ) -> Result<Gateway> {
        if !(1..=60).contains(&delay) || (path == state && path != ":memory:") {
            return Err(BAD);
        }
        let mut db = store(Store::open(path))?;
        if fresh {
            // Keep the task table bounded on a 2 GB phone. Finished work older
            // than the keep window, or beyond the row cap, is removed at
            // startup.
            let keep = std::env::var("JARVIS_TASK_KEEP_DAYS")
                .ok()
                .and_then(|v| v.parse().ok())
                .unwrap_or(30);
            let max = std::env::var("JARVIS_TASK_MAX")
                .ok()
                .and_then(|v| v.parse().ok())
                .unwrap_or(500);
            let _ = db.task_prune(system().unix_seconds().unwrap_or(0), keep, max);
        }
        if state != ":memory:" {
            system().private_file(state)?;
        }
        let state = sql(Connection::open(state))?;
        sql(state.execute_batch(include_str!("state.sql")))?;
        brief::migrate(&state)?;
        secrets::migrate(&state)?;
        if fresh {
            runtime.reload(&state)?;
            // First start with an enabled embedding backend: create and
            // activate the matching versioned index so background indexing
            // begins without a manual dashboard step. Existing indexes are
            // left untouched.
            let start_ts = system().unix_seconds().unwrap_or(0);
            if let Ok(cfg) = providers::embedding_config(&state) {
                if cfg["enabled"] == true && db.active_index().ok().flatten().is_none() {
                    if let (Some(provider), Some(model)) =
                        (cfg["provider"].as_str(), cfg["model"].as_str())
                    {
                        if !provider.is_empty()
                            && provider != "disabled"
                            && !model.is_empty()
                            && db.indexes().is_ok_and(|list| {
                                !list
                                    .iter()
                                    .any(|i| i.provider == provider && i.model == model)
                            })
                        {
                            if let Ok(id) = db.index_create(
                                provider,
                                model,
                                "1",
                                cfg["dimensions"].as_i64().unwrap_or(0),
                                start_ts,
                            ) {
                                let _ = db.index_activate(id, start_ts);
                            }
                        }
                    }
                }
            }
        }
        let mut brain = Brain::new(
            store(Store::open(path))?,
            providers::LocalModel {
                runtime: runtime.clone(),
            },
            system(),
            providers::GatewayEmbedder {
                runtime: runtime.clone(),
            },
            zone().iana_name().unwrap_or("UTC"),
        );
        let complexity = std::env::var("JARVIS_ROUTE_COMPLEXITY")
            .ok()
            .and_then(|v| v.parse::<usize>().ok())
            .filter(|n| (1..=64).contains(n));
        brain.set_route_complexity(complexity);
        Ok(Self {
            db,
            state,
            brain,
            runtime,
            device: Default::default(),
            platform: system(),
            delay,
            executing: std::collections::HashSet::new(),
            cortex: cortex_bridge,
            db_path: path.to_string(),
        })
    }
    pub fn open(path: &str, state: &str, delay: i64) -> Result<Shared> {
        if !(1..=60).contains(&delay) || (path == state && path != ":memory:") {
            return Err(BAD);
        }
        let runtime = providers::Runtime::default();
        let bridge = Arc::new(cortex::CortexBridge::from_env());
        let mut gate = Self::attach(path, state, delay, runtime.clone(), bridge.clone(), true)?;
        // Optional owner-gated inference/embedding endpoint for the paired
        // Cortex node. It listens only when JARVIS_CORTEX_LISTEN is set.
        peer::spawn_from_env(path, state, runtime.clone());
        // A restart can interrupt a task between "running" and its result.
        // Recover those rows, then run ready chat tasks in a bounded batch.
        let ts = system().unix_seconds().unwrap_or(0);
        // No runner is alive yet in a fresh process; clear old execution markers
        // before orphaned running rows are recovered to unknown.
        let _ = gate.state.execute_batch("delete from task_exec");
        let _ = gate.db.task_recover(ts);
        let _ = gate.resume_tasks(ts);
        let shared = Shared {
            inner: Arc::new(Mutex::new(gate)),
            db_path: Arc::from(path),
            state_path: Arc::from(state),
            delay,
            runtime,
            cortex: bridge.clone(),
        };
        bridge.spawn_sync(path.to_string(), state.to_string());
        Ok(shared)
    }
    fn issue(&self, scopes: &str) -> Result<Secret<String>> {
        if scopes.len() > 256 || !scopes.split(',').all(|s| ROUTES.iter().any(|r| r.2 == s)) {
            return Err(BAD);
        }
        let token = Secret::new(
            random::<32>()?
                .iter()
                .map(|b| format!("{b:02x}"))
                .collect::<String>(),
        );
        if sql(self.state.execute(
            "insert into tokens(hash,scopes) select ?,? where (select count(*) from tokens)<128",
            params![digest(token.expose()), scopes],
        ))? == 0
        {
            return Err(LIMIT);
        }
        Ok(token)
    }
    fn authorize(&self, token: &str, scope: &str, ts: i64) -> Result<String> {
        let hash = digest(token);
        let scopes: String = sql(self
            .state
            .query_row("select scopes from tokens where hash=?", [&hash], |r| {
                r.get(0)
            })
            .optional())?
        .ok_or(AUTH)?;
        let minute = ts / 60;
        if sql(self.state.execute("update tokens set hits=case when window=?1 then hits+1 else 1 end,window=?1 where hash=?2 and (window!=?1 or hits<120)",params![minute,hash]))?==0{return Err(LIMIT)}
        if !scopes.split(',').any(|s| s == scope) {
            return Err(DENY);
        }
        Ok(scopes)
    }
    fn redeem(&self, label: &str, ts: i64) -> Result<()> {
        let used = sql(self.state.execute(
            "update bot set grant=null where grant=?1 and until>?2 and until<=?3 and locked<=?2",
            params![digest(label), ts, ts + self.delay],
        ))?;
        if used == 1 {
            Ok(())
        } else {
            Err(DENY)
        }
    }
    fn talk(&mut self, text: &str, channel: Channel) -> Result<String> {
        self.talk_confirmed(text, channel, false)
    }
    fn channel_name(channel: &Channel) -> &'static str {
        match channel {
            Channel::Local => "cli",
            Channel::Speech => "voice",
            Channel::Telegram => "telegram",
            Channel::Api => "api",
            Channel::Mcp => "mcp",
        }
    }
    fn talk_confirmed(&mut self, text: &str, channel: Channel, confirmed: bool) -> Result<String> {
        let ts = now()?;
        let name = Self::channel_name(&channel);
        let turn = self.answer_turn(text, channel, name, None, confirmed, ts)?;
        Ok(turn.reply)
    }
    /// Shared turn pipeline for every channel. Deterministic commands and
    /// memory run locally first. General misses can use cloud, and unavailable
    /// cloud work is queued with a job id when eligible. Every turn is recorded.
    #[allow(clippy::too_many_arguments)]
    fn answer_turn(
        &mut self,
        text: &str,
        channel: Channel,
        channel_name: &str,
        reply_to: Option<&str>,
        confirmed: bool,
        ts: i64,
    ) -> Result<TurnResult> {
        self.answer_turn_stream(text, channel, channel_name, reply_to, confirmed, ts, None)
    }
    #[allow(clippy::too_many_arguments)]
    fn answer_turn_stream(
        &mut self,
        text: &str,
        channel: Channel,
        channel_name: &str,
        reply_to: Option<&str>,
        confirmed: bool,
        ts: i64,
        mut stream: Option<&mut dyn FnMut(&str) -> bool>,
    ) -> Result<TurnResult> {
        let started = self.platform.elapsed_ms();
        let raw = text.trim();
        if raw.is_empty() || text.len() > 1024 || text.chars().any(char::is_control) {
            self.record_turn_pair(
                ts,
                channel_name,
                text,
                "Invalid request.",
                "invalid",
                None,
                reply_to,
                &[],
                0,
                None,
                None,
            )?;
            return Ok(TurnResult::new("Invalid request.", "invalid"));
        }
        if store(self.db.contains_secret(raw))? || jarvis_storage::looks_secret(raw) {
            self.record_turn_pair(
                ts,
                channel_name,
                raw,
                "I don't have that.",
                "blocked",
                None,
                reply_to,
                &[],
                0,
                None,
                None,
            )?;
            return Ok(TurnResult::new("I don't have that.", "blocked"));
        }
        // Resolve recent people/place references before retrieval.
        let original_personal = is_personal_recall(raw);
        let resolved = match self.resolve_references(raw)? {
            ResolveOutcome::Clarify(question) => {
                self.record_turn_pair(
                    ts,
                    channel_name,
                    raw,
                    &question,
                    "clarify",
                    None,
                    reply_to,
                    &[],
                    0,
                    None,
                    None,
                )?;
                return Ok(TurnResult::new(&question, "clarify"));
            }
            ResolveOutcome::Resolved(value) => value,
        };
        let personal = original_personal || is_personal_recall(&resolved);
        let question = is_question_like(&resolved);
        let threshold_ok =
            self.brain.route_threshold().is_none() || self.brain.routes_complex(&resolved);
        let preflight = cloud::preflight(&self.db);
        let cloud_ready = preflight == cloud::CloudReason::Ready;
        self.brain.set_cloud(cloud_ready);
        let mut config = Config {
            channel,
            confirmed,
            personal_recall: personal,
            ..Default::default()
        };
        let ctx = Context {
            config: std::mem::take(&mut config),
            online: cloud_ready,
            synthesis: cloud_ready,
            ..Default::default()
        };
        let reply = match store(self.brain.handle(&resolved, ctx))? {
            Reply::Text(s) => s,
            Reply::Vault(_) => return Err(DENY),
        };
        let class = self.brain.last_class();
        let memory_ids = self.brain.last_memory_ids();
        let capture_meta = self.brain.last_meta();
        // Deterministic and memory-hit turns never touch the network. Other
        // requests may ask the optional Cortex peer for graph evidence or an
        // agent result; a miss falls through to the existing local/cloud path.
        let cortex_try = if !matches!(
            class,
            TurnClass::Command | TurnClass::Blocked | TurnClass::MemoryHit
        ) {
            self.cortex_answer(&resolved, ts)
        } else {
            None
        };
        let mut cortex_meta: Option<Value> = None;
        let mut route;
        let mut job_id = None;
        let mut cloud_reason: Option<String> = None;
        let mut context_sent = false;
        let mut final_reply = reply.clone();
        match class {
            TurnClass::Blocked => route = "blocked",
            TurnClass::Command => {
                route = "command";
                if !memory_ids.is_empty() {
                    route = "memory_capture";
                }
            }
            TurnClass::MemoryHit => route = "memory",
            TurnClass::MemoryMiss => {
                if let Some(ans) = cortex_try {
                    route = ans.route;
                    final_reply = ans.reply;
                    cortex_meta = Some(ans.meta);
                } else if personal {
                    route = "memory_miss";
                    final_reply = "I don't have that in memory.".into();
                    if std::env::var("JARVIS_CLOUD_PERSONAL").as_deref() == Ok("queue")
                        && self.cloud_queue_eligible(preflight)
                    {
                        let reason = preflight.as_str();
                        if let Some(id) = store(self.db.queue_cloud_question(
                            &resolved,
                            ts,
                            channel_name,
                            reply_to,
                            queue_ttl(),
                            reason,
                        ))? {
                            job_id = Some(id);
                            route = "cloud_queued";
                            final_reply = format!(
                                    "I don't have that in memory. I saved this as job #{id}. Cloud has no personal context, so the answer may be incomplete."
                                );
                        }
                    }
                    cloud_reason = Some(preflight.as_str().into());
                } else {
                    let (r, reply, id, sent, reason) = match stream.as_mut() {
                        Some(s) => {
                            let mut f = |c: &str| s(c);
                            self.cloud_or_queue(
                                &resolved,
                                ts,
                                channel_name,
                                reply_to,
                                preflight,
                                question,
                                threshold_ok,
                                &mut f,
                                true,
                            )?
                        }
                        None => {
                            let mut f = |_: &str| true;
                            self.cloud_or_queue(
                                &resolved,
                                ts,
                                channel_name,
                                reply_to,
                                preflight,
                                question,
                                threshold_ok,
                                &mut f,
                                false,
                            )?
                        }
                    };
                    route = r;
                    final_reply = reply;
                    job_id = id;
                    context_sent = sent;
                    cloud_reason = Some(reason);
                }
            }
            TurnClass::General => {
                if reply != "Could you clarify?" && reply != "I don't have that." {
                    route = "local_chat";
                } else if let Some(ans) = cortex_try {
                    route = ans.route;
                    final_reply = ans.reply;
                    cortex_meta = Some(ans.meta);
                } else if !personal && question && threshold_ok {
                    let (r, reply, id, sent, reason) = match stream.as_mut() {
                        Some(s) => {
                            let mut f = |c: &str| s(c);
                            self.cloud_or_queue(
                                &resolved,
                                ts,
                                channel_name,
                                reply_to,
                                preflight,
                                question,
                                threshold_ok,
                                &mut f,
                                true,
                            )?
                        }
                        None => {
                            let mut f = |_: &str| true;
                            self.cloud_or_queue(
                                &resolved,
                                ts,
                                channel_name,
                                reply_to,
                                preflight,
                                question,
                                threshold_ok,
                                &mut f,
                                false,
                            )?
                        }
                    };
                    route = r;
                    final_reply = reply;
                    job_id = id;
                    context_sent = sent;
                    cloud_reason = Some(reason);
                } else if personal {
                    route = "memory_miss";
                    final_reply = "I don't have that in memory.".into();
                    cloud_reason = Some(preflight.as_str().into());
                } else {
                    route = "clarify";
                }
            }
        }
        if store(self.db.contains_secret(&final_reply))?
            || jarvis_storage::looks_secret(&final_reply)
        {
            final_reply = "I don't have that.".into();
            route = "blocked";
        }
        let latency =
            i64::try_from(self.platform.elapsed_ms().saturating_sub(started)).unwrap_or(i64::MAX);
        let meta = build_turn_meta(
            capture_meta.as_deref(),
            &cloud_reason,
            context_sent,
            cortex_meta.as_ref(),
        );
        self.record_turn_pair(
            ts,
            channel_name,
            raw,
            &final_reply,
            route,
            job_id,
            reply_to,
            &memory_ids,
            latency,
            None,
            meta.as_deref(),
        )?;
        Ok(TurnResult {
            reply: final_reply,
            route: route.to_string(),
            job_id,
            memory_ids,
            cloud_reason,
            context_sent,
        })
    }
    fn cloud_queue_eligible(&self, reason: cloud::CloudReason) -> bool {
        if matches!(
            reason,
            cloud::CloudReason::NotConfigured
                | cloud::CloudReason::PolicyNever
                | cloud::CloudReason::ProviderError
        ) {
            return false;
        }
        if matches!(
            std::env::var("JARVIS_CLOUD_QUEUE").as_deref(),
            Ok("0" | "off" | "never")
        ) {
            return false;
        }
        !matches!(std::env::var("JARVIS_CLOUD_POLICY").as_deref(), Ok("never"))
    }
    #[allow(clippy::too_many_arguments)]
    fn cloud_or_queue(
        &mut self,
        resolved: &str,
        ts: i64,
        channel_name: &str,
        reply_to: Option<&str>,
        preflight: cloud::CloudReason,
        question: bool,
        threshold_ok: bool,
        stream: &mut dyn FnMut(&str) -> bool,
        streaming: bool,
    ) -> Result<(&'static str, String, Option<i64>, bool, String)> {
        let use_recent = std::env::var("JARVIS_CLOUD_CONTEXT").as_deref() == Ok("recent");
        let context = if use_recent && question {
            self.recent_context(resolved, ts)
        } else {
            None
        };
        if preflight == cloud::CloudReason::Ready {
            let sent = context.is_some();
            let answer = if streaming {
                cloud::answer_with_context_stream(
                    &self.db,
                    resolved,
                    context.as_deref(),
                    "conversation",
                    &|| false,
                    stream,
                )
                .0
            } else {
                cloud::answer_with_context(&self.db, resolved, context.as_deref())
            };
            return Ok(match answer {
                cloud::DirectAnswer::Answered(answer) => {
                    if !answer.is_empty()
                        && answer.len() <= 16384
                        && !store(self.db.contains_secret(&answer))?
                        && !jarvis_storage::looks_secret(&answer)
                    {
                        ("cloud", answer, None, sent, "ready".into())
                    } else {
                        (
                            "cloud_failed",
                            "Cloud request failed or has an unknown result. I did not queue a duplicate."
                                .into(),
                            None,
                            sent,
                            "provider_error".into(),
                        )
                    }
                }
                cloud::DirectAnswer::Failed => (
                    "cloud_failed",
                    "Cloud request failed or has an unknown result. I did not queue a duplicate."
                        .into(),
                    None,
                    sent,
                    "provider_error".into(),
                ),
                cloud::DirectAnswer::Unavailable(reason)
                | cloud::DirectAnswer::Retryable(reason) => {
                    self.queue_reply(resolved, ts, channel_name, reply_to, reason)
                }
            });
        }
        // Not ready. A question-like request may queue when cloud is configured.
        if threshold_ok && question && self.cloud_queue_eligible(preflight) {
            return Ok(self.queue_reply(resolved, ts, channel_name, reply_to, preflight));
        }
        let message = match preflight {
            cloud::CloudReason::NotConfigured => "Cloud is not configured.",
            cloud::CloudReason::PolicyNever => "Cloud is disabled by policy.",
            cloud::CloudReason::Disabled => "Cloud is off.",
            _ => "Cloud is unavailable right now.",
        };
        Ok((
            "cloud_unavailable",
            message.to_string(),
            None,
            false,
            preflight.as_str().into(),
        ))
    }
    fn queue_reply(
        &self,
        resolved: &str,
        ts: i64,
        channel_name: &str,
        reply_to: Option<&str>,
        reason: cloud::CloudReason,
    ) -> (&'static str, String, Option<i64>, bool, String) {
        match store(self.db.queue_cloud_question(
            resolved,
            ts,
            channel_name,
            reply_to,
            queue_ttl(),
            reason.as_str(),
        )) {
            Ok(Some(id)) => (
                "cloud_queued",
                format!(
                    "Cloud is unavailable right now. I saved this as job #{id} and will answer when it is available."
                ),
                Some(id),
                false,
                reason.as_str().into(),
            ),
            Ok(None) => (
                "cloud_queue_full",
                "Cloud is unavailable right now and the queue is full.".into(),
                None,
                false,
                reason.as_str().into(),
            ),
            Err(_) => (
                "cloud_unavailable",
                "Cloud is unavailable right now.".into(),
                None,
                false,
                reason.as_str().into(),
            ),
        }
    }
    fn recent_context(&self, current: &str, ts: i64) -> Option<String> {
        let rows = self.db.turns(24).ok()?;
        let mut safe = Vec::new();
        for turn in rows {
            let route = turn.route.as_deref().unwrap_or_default();
            let capture_meta = turn.meta_json.as_deref().is_some_and(|raw| {
                !serde_json::from_str::<Value>(raw).is_ok_and(|v| {
                    ["people", "place", "tags", "chunk_id"]
                        .iter()
                        .all(|k| v.get(*k).is_none())
                })
            });
            if turn.role != "user"
                || turn.redacted
                || turn.text == "[redacted]"
                || turn.text == current
                || turn.ts >= ts
                || turn.text.len() > 300
                || route.starts_with("memory")
                || matches!(route, "command" | "blocked" | "invalid" | "intent")
                || capture_meta
                || store(self.db.contains_secret(&turn.text)).unwrap_or(true)
                || jarvis_storage::looks_secret(&turn.text)
            {
                continue;
            }
            let text = turn
                .text
                .split_whitespace()
                .filter(|w| !w.contains('@') && w.chars().filter(|c| c.is_numeric()).count() < 4)
                .collect::<Vec<_>>()
                .join(" ");
            if !text.is_empty() {
                safe.push(text);
            }
            if safe.len() == 3 {
                break;
            }
        }
        if safe.is_empty() {
            None
        } else {
            safe.reverse();
            Some(safe.join(" / "))
        }
    }
    fn resolve_references(&self, text: &str) -> Result<ResolveOutcome> {
        let mut people: Vec<String> = Vec::new();
        let mut places: Vec<String> = Vec::new();
        let mut restaurant_places: Vec<String> = Vec::new();
        if let Ok(rows) = self.db.turns(24) {
            for turn in rows {
                let Some(raw) = turn.meta_json else { continue };
                let Ok(v) = serde_json::from_str::<Value>(&raw) else {
                    continue;
                };
                let push = |list: &mut Vec<String>, s: Option<&str>| {
                    if let Some(s) = s {
                        for word in s.split_whitespace() {
                            let w = word.trim().to_ascii_lowercase();
                            if !w.is_empty() && !list.contains(&w) {
                                list.push(w);
                            }
                        }
                    }
                };
                push(&mut people, v["people"].as_str());
                push(&mut places, v["place"].as_str());
                let tags = v["tags"].as_str().unwrap_or_default().to_ascii_lowercase();
                if (tags.contains("restaurant") || tags.contains("meal"))
                    && v["place"].as_str().is_some()
                {
                    push(&mut restaurant_places, v["place"].as_str());
                }
            }
        }
        let lower = text.to_ascii_lowercase();
        let mut out = text.to_string();
        let pronouns = [("her", "her"), ("him", "him"), ("them", "them")];
        for (word, _) in pronouns {
            if contains_word(&lower, word) {
                if people.len() > 1 {
                    return Ok(ResolveOutcome::Clarify(format!(
                        "Which person do you mean: {}?",
                        people.join(" or ")
                    )));
                }
                if let Some(person) = people.first() {
                    out = replace_word(&out, word, person);
                }
                break;
            }
        }
        let lower = out.to_ascii_lowercase();
        for phrase in [
            "that restaurant",
            "this restaurant",
            "that place",
            "this place",
            "that cafe",
            "this cafe",
        ] {
            if lower.contains(phrase) {
                let restaurant = phrase.contains("restaurant") || phrase.contains("cafe");
                let candidates = if restaurant {
                    &restaurant_places
                } else {
                    &places
                };
                if candidates.len() > 1 {
                    return Ok(ResolveOutcome::Clarify(format!(
                        "Which place do you mean: {}?",
                        candidates.join(" or ")
                    )));
                }
                if let Some(place) = candidates.first() {
                    out = replace_phrase_ci(&out, phrase, place);
                }
                return Ok(ResolveOutcome::Resolved(out));
            }
        }
        Ok(ResolveOutcome::Resolved(out))
    }
    #[allow(clippy::too_many_arguments)]
    fn record_turn_pair(
        &self,
        ts: i64,
        channel: &str,
        user_text: &str,
        reply: &str,
        route: &str,
        job_id: Option<i64>,
        reply_to: Option<&str>,
        memory_ids: &[i64],
        latency_ms: i64,
        error: Option<&str>,
        meta: Option<&str>,
    ) -> Result<()> {
        let ids = memory_ids
            .iter()
            .map(|i| i.to_string())
            .collect::<Vec<_>>()
            .join(",");
        store(self.db.turn_add(
            ts,
            channel,
            "user",
            user_text,
            Some(route),
            job_id,
            reply_to,
            &ids,
            latency_ms,
            error,
            meta,
        ))?;
        store(self.db.turn_add(
            ts,
            channel,
            "assistant",
            reply,
            Some(route),
            job_id,
            reply_to,
            &ids,
            latency_ms,
            error,
            meta,
        ))?;
        Ok(())
    }
    fn task_channel(&self, channel: &str) -> Channel {
        if channel == "telegram" {
            Channel::Telegram
        } else {
            Channel::Api
        }
    }
    /// Execute one existing task. The caller holds the gateway lock, so a
    /// running row that another thread can see is either an approved task or
    /// work left behind by a dead process (already recovered to `unknown`).
    /// Stop a task through the owner API. A running row that the runner has
    /// not picked up yet is cancelled at once, so pause and resume still work.
    /// A task that is executing gets a cooperative cancel checkpoint.
    fn task_executing(&self, id: i64) -> bool {
        self.executing.contains(&id)
            || self
                .state
                .query_row("select 1 from task_exec where id=?", [id], |_| Ok(()))
                .optional()
                .ok()
                .flatten()
                .is_some()
    }
    fn mark_executing(&self, id: i64, on: bool, ts: i64) {
        if on {
            let _ = self.state.execute(
                "insert or replace into task_exec(id,started) values(?,?)",
                params![id, ts],
            );
        } else {
            let _ = self.state.execute("delete from task_exec where id=?", [id]);
        }
    }
    fn request_cancel(&mut self, id: i64, ts: i64) -> Result<bool> {
        let Some(task) = store(self.db.task(id))? else {
            return Ok(false);
        };
        // A `running` row that a live runner owns (this session or another
        // one) gets a cooperative cancel request, never an immediate
        // transition that could race an external write already in flight. A
        // running row with no live runner (for example just approved) is
        // cancelled at once.
        if task.status == "running" && self.task_executing(id) {
            return store(self.db.task_request_cancel(id, ts));
        }
        store(self.db.task_cancel(id, ts))
    }
    fn run_task(&mut self, id: i64, ts: i64) -> Result<()> {
        let task = store(self.db.task(id))?.ok_or(MISS)?;
        if task.kind != "chat" {
            return Err(CONFLICT);
        }
        if !self.db.task_approved_exact(&task) {
            store(
                self.db
                    .task_update(id, "failed", None, Some("approval arguments changed"), ts),
            )?;
            return Ok(());
        }
        if task.status == "unknown"
            && !store(
                self.db
                    .task_update(id, "queued", None, Some("resume after restart"), ts),
            )?
        {
            return Err(CONFLICT);
        }
        if task.status != "running"
            && !store(
                self.db
                    .task_update(id, "running", None, Some("resuming"), ts),
            )?
        {
            return Err(CONFLICT);
        }
        if store(self.db.task_cancel_requested(id))? {
            store(
                self.db
                    .task_update(id, "cancelled", None, Some("cancelled by owner"), ts),
            )?;
            return Ok(());
        }
        let channel = self.task_channel(&task.channel);
        self.executing.insert(id);
        let reply = self.talk(&task.title, channel);
        self.executing.remove(&id);
        match reply {
            Ok(reply) => {
                if store(self.db.task_cancel_requested(id))? {
                    store(self.db.task_update(
                        id,
                        "cancelled",
                        None,
                        Some("cancelled by owner"),
                        ts,
                    ))?;
                } else if !store(self.db.task_update(id, "done", Some(&reply), None, ts))? {
                    return Err(CONFLICT);
                }
            }
            Err(_) => {
                store(
                    self.db
                        .task_update(id, "failed", None, Some("retry the request"), ts),
                )?;
                if let Some(t) = store(self.db.task(id))? {
                    if t.retries < t.max_retries {
                        store(self.db.task_retry(id, ts, ts + retry_backoff(t.retries)))?;
                    }
                }
            }
        }
        Ok(())
    }
    fn run_calendar(&mut self, task: &jarvis_storage::Task, ts: i64) -> Result<()> {
        calendar_run(
            &mut self.db,
            &self.state,
            task,
            ts,
            &mut |request, db, state| crate::mcp::client::invoke(db, state, request, true, false),
        )
    }
    fn run_workflow(&mut self, task: &jarvis_storage::Task, ts: i64) -> Result<()> {
        let payload: Value =
            serde_json::from_str(task.payload.as_deref().ok_or(BAD)?).map_err(|_| BAD)?;
        let name = payload["name"].as_str().ok_or(BAD)?;
        let request = payload.get("request").cloned().ok_or(BAD)?;
        workflows::run(
            &mut self.db,
            &self.state,
            task,
            name,
            &request,
            ts,
            &mut |request, db, state| crate::mcp::client::invoke(db, state, request, true, false),
        )
    }
    /// One bounded background indexing pass for the active index. A missing
    /// embedder or a model mismatch leaves the index unchanged.
    fn index_tick(&mut self, ts: i64) -> Result<usize> {
        let Some(active) = store(self.db.active_index())? else {
            return Ok(0);
        };
        let embedder = providers::GatewayEmbedder {
            runtime: self.runtime.clone(),
        };
        match self.db.index_step(active.id, &embedder, ts) {
            Ok(n) => Ok(n),
            Err(_) => Ok(0),
        }
    }
    fn run_google(&mut self, task: &jarvis_storage::Task, ts: i64) -> Result<()> {
        let payload: Value =
            serde_json::from_str(task.payload.as_deref().ok_or(BAD)?).map_err(|_| BAD)?;
        let action = payload["action"].as_str().ok_or(BAD)?;
        let args = payload.get("args").cloned().unwrap_or_else(|| json!({}));
        let write = google::is_write(action);
        if write && !self.db.task_approved_exact(task) {
            store(self.db.task_update(
                task.id,
                "failed",
                None,
                Some("approval arguments changed"),
                ts,
            ))?;
            return Ok(());
        }
        if task.status != "running"
            && !store(
                self.db
                    .task_update(task.id, "running", None, Some("google call"), ts),
            )?
        {
            return Err(CONFLICT);
        }
        match google::call(&self.state, &payload, ts) {
            Ok(v) => {
                if write && !google::verified(action, &args, &v["data"]) {
                    store(self.db.task_update(
                        task.id,
                        "unknown",
                        None,
                        Some("check Google before resuming"),
                        ts,
                    ))?;
                    return Ok(());
                }
                let summary: String = v["data"].to_string().chars().take(900).collect();
                let result = format!("Google {action}: {summary}");
                if !store(
                    self.db
                        .task_update(task.id, "done", Some(&result), None, ts),
                )? {
                    return Err(CONFLICT);
                }
            }
            Err(e) => {
                if write && e == CONFLICT {
                    // The pre-write availability check found a conflicting
                    // event; no external write happened.
                    store(self.db.task_update(
                        task.id,
                        "failed",
                        Some("Slot is no longer free. Choose a new time and approve a fresh task."),
                        Some("slot occupied; fresh approval required"),
                        ts,
                    ))?;
                } else if write && !matches!(e, DENY | BAD | MISS | LIMIT) {
                    store(self.db.task_update(
                        task.id,
                        "unknown",
                        None,
                        Some("check Google before resuming"),
                        ts,
                    ))?;
                } else {
                    store(self.db.task_update(
                        task.id,
                        "failed",
                        None,
                        Some("check Google authorization"),
                        ts,
                    ))?;
                }
            }
        }
        Ok(())
    }
    /// Create and run one scheduled brief when the opt-in schedule is due.
    pub(crate) fn brief_tick(&mut self, ts: i64) -> Result<bool> {
        let Some(date) = brief::due(&self.state, ts)? else {
            return Ok(false);
        };
        brief::mark_run(&self.state, &date, "queued")?;
        let payload = json!({"period":"morning"}).to_string();
        let id = store(self.db.task_create_payload(
            "brief",
            "morning brief",
            "schedule",
            Some(&payload),
            ts,
        ))?;
        self.resume_tasks(ts)?;
        let task = store(self.db.task(id))?;
        if let Some(task) = task {
            brief::mark_run(&self.state, &date, &task.status)?;
        }
        Ok(true)
    }
    fn run_brief(&mut self, task: &jarvis_storage::Task, ts: i64) -> Result<()> {
        brief::run(
            &mut self.db,
            &self.state,
            task,
            ts,
            &mut |request, db, state| crate::mcp::client::invoke(db, state, request, false, false),
        )
    }
    /// Bounded resume loop. It runs `chat` tasks, including interrupted ones,
    /// and calendar tasks that the owner approved or explicitly resumed.
    /// Unknown calendar writes are not repeated automatically.
    fn resume_tasks(&mut self, ts: i64) -> Result<usize> {
        let open = store(self.db.task_open_ready(ts, 100))?;
        let mut processed = 0;
        for task in open {
            if processed >= 20 {
                break;
            }
            if store(self.db.task_cancel_requested(task.id))? {
                store(self.db.task_update(
                    task.id,
                    "cancelled",
                    None,
                    Some("cancelled by owner"),
                    ts,
                ))?;
                processed += 1;
                continue;
            }
            // Mark the task as actively owned for the duration of the run so a
            // concurrent cancel from another session is cooperative, not an
            // immediate transition racing an external call.
            self.mark_executing(task.id, true, ts);
            let outcome = (|| -> Result<()> {
                match task.kind.as_str() {
                    "chat" => {
                        self.run_task(task.id, ts)?;
                        processed += 1;
                    }
                    "calendar" if task.status != "unknown" => {
                        self.run_calendar(&task, ts)?;
                        processed += 1;
                    }
                    "brief" if task.status != "unknown" && !brief::paused(&self.state)? => {
                        self.run_brief(&task, ts)?;
                        processed += 1;
                    }
                    "workflow" if task.status != "unknown" => {
                        self.run_workflow(&task, ts)?;
                        processed += 1;
                    }
                    "google" if task.status != "unknown" => {
                        self.run_google(&task, ts)?;
                        processed += 1;
                    }
                    _ => (),
                }
                Ok(())
            })();
            self.mark_executing(task.id, false, ts);
            outcome?;
        }
        Ok(processed)
    }
    /// Streamed chat session: validates the token and text, runs the same turn
    /// pipeline as `/v1/chat`, and emits `chunk`, `done` or `error` events. If
    /// the client disconnects, the sink returns false and the outbound stream
    /// stops without retrying the potentially billable request.
    fn chat_stream(
        &mut self,
        auth: Option<&str>,
        data: &[u8],
        local: bool,
        tx: tokio::sync::mpsc::UnboundedSender<Value>,
    ) -> Result<()> {
        let ts = now()?;
        let v: Value = serde_json::from_slice(data).map_err(|_| BAD)?;
        if !v.is_object() {
            return Err(BAD);
        }
        let s = field(&v, "text")?;
        let scopes = if local {
            String::new()
        } else {
            let token = auth.and_then(|h| h.strip_prefix("Bearer ")).ok_or(AUTH)?;
            self.authorize(token, "chat", ts)?
        };
        Self::allow_chat(s, local, &scopes)?;
        let started = self.platform.elapsed_ms();
        let cancel = std::sync::Arc::new(AtomicBool::new(false));
        let cancel2 = cancel.clone();
        let tx2 = tx.clone();
        let sys = system();
        let mut first_ms: Option<u64> = None;
        let mut sink = |chunk: &str| -> bool {
            if cancel2.load(Ordering::Relaxed) {
                return false;
            }
            if first_ms.is_none() {
                first_ms = Some(sys.elapsed_ms().saturating_sub(started) as u64);
            }
            tx2.send(json!({"type":"chunk","text":chunk})).is_ok()
        };
        let title = if store(self.db.contains_secret(s))? || jarvis_storage::looks_secret(s) {
            "[redacted]"
        } else {
            s
        };
        let id = store(self.db.task_create("chat", title, "api", ts))?;
        match self.answer_turn_stream(s, Channel::Api, "api", None, false, ts, Some(&mut sink)) {
            Ok(turn) => {
                if !store(self.db.task_update(id, "done", Some(&turn.reply), None, ts))? {
                    return Err(DOWN);
                }
                let _ = tx.send(json!({
                    "type": "done",
                    "id": id,
                    "task": id,
                    "reply": turn.reply,
                    "route": turn.route,
                    "job_id": turn.job_id,
                    "memory_ids": turn.memory_ids,
                    "cloud_reason": turn.cloud_reason,
                    "context_sent": turn.context_sent,
                    "first_token_ms": first_ms,
                    "elapsed_ms": self.platform.elapsed_ms().saturating_sub(started),
                }));
                Ok(())
            }
            Err(e) => {
                let _ = self
                    .db
                    .task_update(id, "failed", None, Some("retry the request"), ts);
                Err(e)
            }
        }
    }
    #[allow(clippy::too_many_arguments)]
    fn task_turn_confirmed(
        &mut self,
        text: &str,
        channel: Channel,
        name: &str,
        kind: &str,
        ts: i64,
        confirmed: bool,
        reply_to: Option<&str>,
    ) -> Result<(i64, TurnResult)> {
        if kind == "chat" {
            if let Some(intent) = intents::parse(text, ts)? {
                let (id, reply) = intents::handle(self, intent, text, name, ts)?;
                self.record_turn_pair(
                    ts,
                    name,
                    text,
                    &reply,
                    "intent",
                    None,
                    reply_to,
                    &[],
                    0,
                    None,
                    None,
                )?;
                return Ok((
                    id,
                    TurnResult {
                        reply,
                        route: "intent".into(),
                        job_id: None,
                        memory_ids: Vec::new(),
                        cloud_reason: None,
                        context_sent: false,
                    },
                ));
            }
        }
        let title = if store(self.db.contains_secret(text))? || jarvis_storage::looks_secret(text) {
            "[redacted]"
        } else {
            text
        };
        let id = store(self.db.task_create(kind, title, name, ts))?;
        match self.answer_turn(text, channel, name, reply_to, confirmed, ts) {
            Ok(turn) => {
                if !store(self.db.task_update(id, "done", Some(&turn.reply), None, ts))? {
                    return Err(DOWN);
                }
                Ok((id, turn))
            }
            Err(e) => {
                let _ = self
                    .db
                    .task_update(id, "failed", None, Some("retry the request"), ts);
                Err(e)
            }
        }
    }
}
/// Fail closed: a coding job may only name a repository under an owner-listed
/// path in JARVIS_WORKER_REPOS (comma separated absolute paths).
fn worker_repo_allowed(repo: &str) -> bool {
    if !repo.starts_with('/')
        || repo.contains('\0')
        || repo.split('/').any(|seg| seg == "." || seg == "..")
    {
        return false;
    }
    let Ok(list) = std::env::var("JARVIS_WORKER_REPOS") else {
        return false;
    };
    list.split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .any(|allowed| {
            let allowed = allowed.trim_end_matches('/');
            repo == allowed || repo.starts_with(&format!("{allowed}/"))
        })
}
/// Exponential backoff in seconds: 60, 120, 240, 480, 960, 1920.
fn retry_backoff(retries: i64) -> i64 {
    60 * (1i64 << retries.clamp(0, 5))
}

static SYNC_RUNNING: AtomicBool = AtomicBool::new(false);

fn record_sync(ok: bool, error: Option<&str>, ts: i64) {
    let Ok(state) = Connection::open("gateway.db") else {
        return;
    };
    let _ = state.execute_batch(include_str!("state.sql"));
    let _ = state.execute(
        "update sync_status set last_attempt=?,last_success=case when ? then ? else last_success end,ok=?,error=?,attempts=attempts+1 where id=1",
        params![ts, ok, ts, ok, error],
    );
}

/// Run one encrypted backup sync in a background thread. Only one sync runs at
/// a time; a second request is ignored. The result is recorded as health, never
/// as snapshot content or a credential.
fn start_sync(ts: i64) {
    if SYNC_RUNNING.swap(true, Ordering::SeqCst) {
        return;
    }
    let _ = std::thread::Builder::new()
        .name("sync".into())
        .spawn(move || {
            let result = backup::run(&["sync".into(), "jarvis.db".into()]);
            let error = result.err().map(|e| format!("{e:?}"));
            record_sync(error.is_none(), error.as_deref(), ts);
            SYNC_RUNNING.store(false, Ordering::SeqCst);
        });
}
fn binary_on_path(name: &str) -> bool {
    use std::os::unix::fs::PermissionsExt;
    let Ok(path) = std::env::var("PATH") else {
        return false;
    };
    path.split(':').any(|dir| {
        std::fs::metadata(std::path::Path::new(dir).join(name))
            .is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
    })
}
fn zone() -> jiff::tz::TimeZone {
    jarvis_storage::time::timezone(None, &system())
}
fn system() -> System {
    System::new(Default::default())
}
trait PrivateFs: Fs {
    fn private_file(&self, path: &str) -> Result<()>;
}
impl PrivateFs for System {
    fn private_file(&self, path: &str) -> Result<()> {
        use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
        match std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(path)
        {
            Ok(_) => Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                let m = std::fs::symlink_metadata(path).map_err(|_| DOWN)?;
                if m.is_file() && m.permissions().mode() & 0o077 == 0 {
                    Ok(())
                } else {
                    Err(DENY)
                }
            }
            _ => Err(DOWN),
        }
    }
}
static NEXT: AtomicU64 = AtomicU64::new(1);
fn router(g: Shared, local: bool) -> Router {
    Router::new().fallback(handle).with_state((g, local))
}
/// HTTP application used by the daemon, tests and the dashboard proxy.
/// It has the same owner authentication and routing as the daemon.
pub fn app(g: Shared, local: bool) -> Router {
    router(g, local)
}
async fn handle(State((g, local)): State<(Shared, bool)>, req: Request) -> Response {
    let id = NEXT.fetch_add(1, Ordering::Relaxed);
    let g_audit = g.clone();
    let vault = req.uri().path() == "/v1/vault/get";
    let result = async {
        static SLOTS: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(16);
        let slot = SLOTS.try_acquire().map_err(|_| LIMIT)?;
        let (parts, body) = req.into_parts();
        let data = tokio::time::timeout(Duration::from_secs(5), to_bytes(body, 16384))
            .await
            .map_err(|_| Code::REQUEST_TIMEOUT)?
            .map_err(|_| LARGE)?;
        if parts.method == axum::http::Method::POST && parts.uri.path() == "/v1/chat/stream" {
            let auth = parts
                .headers
                .get("authorization")
                .and_then(|v| v.to_str().ok())
                .map(str::to_string);
            if !local {
                let token = auth.as_deref().and_then(|h| h.strip_prefix("Bearer "));
                let checked = token.map(|t| {
                    g.lock()
                        .map_err(|_| DOWN)
                        .and_then(|gate| gate.authorize(t, "chat", now().unwrap_or(0)))
                });
                match checked {
                    Some(Ok(_)) => {}
                    Some(Err(code)) if code == AUTH => {
                        return Ok((AUTH, Json(json!({"error": "unauthorized"}))).into_response());
                    }
                    Some(Err(_)) => {
                        return Ok(
                            (Code::FORBIDDEN, Json(json!({"error": "forbidden"}))).into_response()
                        );
                    }
                    None => {
                        return Ok((AUTH, Json(json!({"error": "unauthorized"}))).into_response());
                    }
                }
            }
            let (tx, rx) = tokio::sync::mpsc::unbounded_channel::<Value>();
            let err_tx = tx.clone();
            let stream_gate = g.clone();
            tokio::task::spawn_blocking(move || {
                let result = if let Ok(mut session) = stream_gate.detached() {
                    session.chat_stream(auth.as_deref(), &data, local, tx)
                } else if let Ok(mut guard) = stream_gate.lock() {
                    guard.chat_stream(auth.as_deref(), &data, local, tx)
                } else {
                    Err(DOWN)
                };
                if let Err(code) = result {
                    let _ = err_tx.send(json!({
                        "type": "error",
                        "status": code.as_u16(),
                        "error": code.canonical_reason()
                    }));
                }
            });
            let stream = futures_util::stream::unfold(rx, |mut rx| async move {
                let value = rx.recv().await?;
                let kind = value["type"].as_str().unwrap_or("message").to_string();
                let event = Event::default().event(kind).json_data(&value).ok()?;
                Some((Ok::<Event, std::convert::Infallible>(event), rx))
            });
            return Ok(Sse::new(stream).into_response());
        }
        let mcp = parts.uri.path() == "/v1/mcp";
        let event = parts
            .headers
            .get("accept")
            .is_some_and(|v| v == "text/event-stream")
            && parts.uri.path() == "/v1/chat";
        let value = tokio::task::spawn_blocking(move || {
            let _slot = slot;
            // File-backed deployments run each request in its own session
            // with separate SQLite connections, so no gateway lock is held
            // during remote calls, inference, tools, retries or sync. Only
            // in-memory test databases fall back to the single shared mutex.
            if let Ok(mut session) = g.detached() {
                return session.dispatch(&parts, &data, local);
            }
            let mut guard = g.lock().map_err(|_| DOWN)?;
            guard.dispatch(&parts, &data, local)
        })
        .await
        .map_err(|_| DOWN)??;
        if mcp && value.is_null() {
            return Ok(Code::ACCEPTED.into_response());
        }
        if event {
            let event = Event::default()
                .event("reply")
                .json_data(value)
                .map_err(|_| DOWN)?;
            return Ok(Sse::new(futures_util::stream::iter([Ok::<
                _,
                std::convert::Infallible,
            >(event)]))
            .into_response());
        }
        Ok(Json(value).into_response())
    }
    .await;
    let mut response = result.unwrap_or_else(|code: Code| {
        (code, Json(json!({"error":code.canonical_reason(),"id":id}))).into_response()
    });
    if vault {
        let status = response.status().as_u16();
        let audit = tokio::task::spawn_blocking(move || {
            if let Ok(session) = g_audit.detached() {
                return sql(session.state.execute(
                    "insert into audit(ts,code) values(?,?)",
                    params![now()?, status],
                ));
            }
            let guard = g_audit.lock().map_err(|_| DOWN)?;
            sql(guard.state.execute(
                "insert into audit(ts,code) values(?,?)",
                params![now()?, status],
            ))
        })
        .await;
        if !matches!(audit, Ok(Ok(_))) {
            response = (DOWN, Json(json!({"error":"Unavailable","id":id}))).into_response()
        }
    }
    response.headers_mut().insert("x-request-id", id.into());
    response.headers_mut().insert(
        "cache-control",
        axum::http::HeaderValue::from_static("no-store"),
    );
    response
}
impl Gateway {
    /// Cortex dashboard and diagnostic API. Each call is a short bounded peer
    /// request; when Cortex is absent the response carries an explicit
    /// unavailable state instead of failing the dashboard.
    fn cortex_api(&mut self, method: &str, path: &str, v: &Value, ts: i64) -> Result<Value> {
        let bridge = self.cortex.clone();
        let unavailable = |e: String| {
            json!({
                "availability": "unavailable",
                "error": e.chars().take(200).collect::<String>(),
                "cortex": bridge.status(),
            })
        };
        let wrap = |result: std::result::Result<Value, String>| match result {
            Ok(r) => json!({"availability": "live", "data": r, "cortex": bridge.status()}),
            Err(e) => unavailable(e),
        };
        if !bridge.enabled() {
            return Ok(unavailable("cortex not configured".into()));
        }
        match path {
            "/v1/cortex/status" => {
                let status = bridge.status();
                if bridge.circuit_open() {
                    return Ok(json!({"availability":"offline","cortex":status,"health":null}));
                }
                let health = bridge.health_bg();
                let capabilities = bridge.capabilities();
                Ok(json!({
                    "availability": if health.is_ok() { "live" } else { "offline" },
                    "cortex": bridge.status(),
                    "peer_inference": peer::settings_json(&self.state, ts),
                    "health": health.as_ref().ok(),
                    "health_error": health.err(),
                    "capabilities": capabilities.as_ref().ok(),
                    "capabilities_error": capabilities.err(),
                    "routing": {
                        "simple": "local deterministic path",
                        "personal_miss": "local canonical first, then Cortex graph evidence, then existing cloud queue policy",
                        "graph_questions": "Cortex graph.query when healthy, local fallback",
                        "agents": "Cortex agent.execute, then local agent host",
                    }
                }))
            }
            "/v1/cortex/graph" => {
                if let Some(id) = v["entity_id"].as_i64().filter(|id| *id > 0) {
                    let depth = v["depth"].as_u64().unwrap_or(2).clamp(1, 4);
                    return Ok(wrap(
                        bridge.call("graph.expand", json!({"entity_id": id, "depth": depth})),
                    ));
                }
                let query = v["query"].as_str().unwrap_or("").trim();
                if query.is_empty() || query.len() > 1024 {
                    return Err(BAD);
                }
                let provider = match v["provider"].as_str().unwrap_or("local") {
                    p @ ("local" | "openai" | "anthropic" | "groq" | "xai" | "cerebras") => p,
                    _ => return Err(BAD),
                };
                if store(self.db.contains_secret(query))? || jarvis_storage::looks_secret(query) {
                    return Err(DENY);
                }
                let cloud_authorized = v["cloud_authorized"].as_bool().unwrap_or(false);
                Ok(wrap(bridge.call(
                    "graph.query",
                    json!({"query": query, "provider": provider, "cloud_authorized": cloud_authorized}),
                )))
            }
            "/v1/cortex/sync" => Ok(wrap(bridge.push_sync(&self.db, &self.state))),
            "/v1/cortex/agents" => {
                let caps = bridge.capabilities();
                Ok(match caps {
                    Ok(c) => {
                        json!({"availability":"live","agents":c["agents"],"limits":c["limits"],"cortex":bridge.status()})
                    }
                    Err(e) => unavailable(e),
                })
            }
            "/v1/cortex/workflows" => {
                let caps = bridge.capabilities();
                Ok(match caps {
                    Ok(c) => {
                        json!({"availability":"live","workflows":c["workflows"],"cortex":bridge.status()})
                    }
                    Err(e) => unavailable(e),
                })
            }
            "/v1/cortex/workflows/run" => {
                let workflow_id = v["workflow_id"].as_str();
                let run_id = v["run_id"].as_str();
                if workflow_id.is_none() && run_id.is_none() {
                    return Err(BAD);
                }
                Ok(wrap(bridge.call(
                    "workflow.execute",
                    json!({"workflow_id": workflow_id, "run_id": run_id, "input": v["input"], "approve": v["approve"], "dry_run": v["dry_run"]}),
                )))
            }
            "/v1/cortex/workflows/save" => {
                if v.get("definition").is_none() {
                    return Err(BAD);
                }
                Ok(wrap(bridge.call(
                    "workflow.save",
                    json!({"definition": v["definition"]}),
                )))
            }
            "/v1/cortex/workflow-runs" => {
                let limit = v["limit"].as_i64().unwrap_or(20).clamp(1, 100);
                Ok(wrap(bridge.call("workflow.runs", json!({"limit": limit}))))
            }
            "/v1/cortex/agent/run" => {
                let agent = v["agent_id"].as_str().unwrap_or("").trim();
                let task = v["task"].as_str().unwrap_or("").trim();
                if agent.is_empty() || agent.len() > 64 || task.is_empty() || task.len() > 8000 {
                    return Err(BAD);
                }
                if store(self.db.contains_secret(task))? || jarvis_storage::looks_secret(task) {
                    return Err(DENY);
                }
                let execution_id = format!("api-{}-{}", ts, agent);
                let remote = bridge.call(
                    "agent.execute",
                    json!({"agent_id": agent, "task": task, "task_id": execution_id, "execution_id": execution_id}),
                );
                match remote {
                    Ok(r) => Ok(
                        json!({"availability":"live","node":"cortex","data":r,"cortex":bridge.status()}),
                    ),
                    Err(remote_err) => {
                        // Host adapter: Device A executes the agent locally
                        // with its own providers and approvals. External tools
                        // are never auto-approved.
                        match cortex::run_local_agent(&self.db_path, &bridge, agent, task) {
                            Ok(local) => Ok(json!({
                                "availability": "live",
                                "node": "local",
                                "remote_error": remote_err.chars().take(160).collect::<String>(),
                                "data": local,
                                "cortex": bridge.status(),
                            })),
                            Err(e) => Ok(unavailable(format!("cortex: {remote_err}; local: {e}"))),
                        }
                    }
                }
            }
            "/v1/cortex/agent/cancel" => {
                let id = field(v, "execution_id")?;
                Ok(wrap(
                    bridge.call("agent.cancel", json!({"execution_id": id})),
                ))
            }
            "/v1/cortex/runs" => Ok(wrap(bridge.call("agent.status", json!({})))),
            "/v1/cortex/proactive" => {
                if method == "POST" {
                    Ok(wrap(bridge.call("proactive.configure", v.clone())))
                } else {
                    Ok(wrap(bridge.call("proactive.status", json!({}))))
                }
            }
            _ => Err(MISS),
        }
    }
    fn allow_chat(s: &str, local: bool, scopes: &str) -> Result<()> {
        if !local
            && !matches!(s, "help" | "hello" | "hi" | "thanks" | "how are you?")
            && !s.starts_with("calculate ")
            && !["memory:read", "memory:write", "time", "status"]
                .iter()
                .all(|need| scopes.split(',').any(|s| s == *need))
        {
            return Err(DENY);
        }
        if s.trim().to_lowercase().starts_with("vault") {
            return Err(DENY);
        }
        Ok(())
    }
    fn dispatch(
        &mut self,
        parts: &axum::http::request::Parts,
        data: &[u8],
        local: bool,
    ) -> Result<Value> {
        let ts = now()?;
        let method = parts.method.as_str();
        let path = parts.uri.path();
        let queue_cancel = path
            .strip_prefix("/v1/queue/")
            .and_then(|s| s.strip_suffix("/cancel"))
            .and_then(|s| s.parse::<i64>().ok())
            .filter(|id| *id > 0);
        let facts = path
            .strip_prefix("/v1/facts/")
            .and_then(|s| s.split_once('/'))
            .filter(|(s, k)| {
                [s, k].iter().all(|v| {
                    !v.is_empty()
                        && v.len() <= 64
                        && v.bytes()
                            .all(|b| b.is_ascii_alphanumeric() || b"_-".contains(&b))
                })
            });
        let task = path.strip_prefix("/v1/tasks/").and_then(|s| {
            let (id, action) = s.split_once('/').map_or((s, None), |(a, b)| (a, Some(b)));
            id.parse::<i64>()
                .ok()
                .filter(|id| *id > 0)
                .and_then(|id| match action {
                    None => Some((id, None)),
                    Some("cancel" | "resume" | "approve" | "events" | "checkpoint") => {
                        Some((id, action))
                    }
                    Some(_) => None,
                })
        });
        let route = if queue_cancel.is_some() {
            "/v1/queue/{id}/cancel"
        } else if facts.is_some() {
            "/v1/facts/{subject}/{key}"
        } else if task.is_some_and(|(_, action)| action.is_some()) {
            match task {
                Some((_, Some("cancel"))) => "/v1/tasks/{id}/cancel",
                Some((_, Some("resume"))) => "/v1/tasks/{id}/resume",
                Some((_, Some("events"))) => "/v1/tasks/{id}/events",
                Some((_, Some("checkpoint"))) => "/v1/tasks/{id}/checkpoint",
                _ => "/v1/tasks/{id}/approve",
            }
        } else if task.is_some() {
            "/v1/tasks/{id}"
        } else {
            path
        };
        if path == "/v1/mcp" && method != "POST" {
            return Err(Code::METHOD_NOT_ALLOWED);
        }
        let scopes = if local && path != "/v1/mcp" {
            String::new()
        } else {
            let (_, _, scope) = ROUTES
                .iter()
                .find(|r| r.1 == route && r.0 == method)
                .ok_or(MISS)?;
            let token = parts
                .headers
                .get("authorization")
                .and_then(|h| h.to_str().ok())
                .and_then(|h| h.strip_prefix("Bearer "))
                .ok_or(AUTH)?;
            self.authorize(token, scope, ts)?
        };
        if path == "/v1/mcp" {
            if parts.headers.contains_key("origin") {
                return Err(DENY);
            }
            return self.mcp(data, &scopes, local, ts);
        }
        let v: Value = if data.is_empty() {
            json!({})
        } else {
            serde_json::from_slice(data).map_err(|_| BAD)?
        };
        if !v.is_object() {
            return Err(BAD);
        }
        let text = || field(&v, "text");
        let label = || field(&v, "label");
        let safe = |s: &str| {
            if store(self.db.contains_secret(s))? || jarvis_storage::looks_secret(s) {
                Err(DENY)
            } else {
                Ok(())
            }
        };
        let list = |kind| -> Result<Value> {
            let items = store(self.db.listing(kind))?;
            for s in &items {
                safe(s)?
            }
            Ok(json!({"items":items}))
        };
        let done = json!({"ok":true});
        match (method, path) {
            ("POST", "/local/mcp") if local => self.external(&v, v["confirm"] == true),
            ("POST", "/local/token") if local => {
                Ok(json!({"token":self.issue(field(&v,"scope")?)?.expose()}))
            }
            ("POST", "/local/pair") if local => {
                Ok(json!({"code":self.pair(field(&v,"pin")?,ts)?.expose()}))
            }
            ("POST", "/local/export") if local => {
                serde_json::from_slice(&store(self.db.export())?).map_err(|_| DOWN)
            }
            ("POST", "/local/migrate/export") if local => {
                serde_json::from_slice(&store(self.db.migration_export())?).map_err(|_| DOWN)
            }
            ("POST", "/local/migrate/import") if local && v["confirm"] == true => {
                let data = serde_json::to_vec(&v["bundle"]).map_err(|_| BAD)?;
                store(self.db.migration_import(&data))?;
                Ok(done)
            }
            ("POST", "/local/purge") if local && v["confirm"] == true => {
                sql(self.state.execute_batch("begin;delete from tokens;delete from bot;delete from outbox;delete from audit;delete from mcp_audit;insert into bot(id) values(1);commit;"))?;
                store(self.db.purge())?;
                Ok(done)
            }
            ("GET", "/local/selftest") if local => {
                store(self.db.listing(Listing::Facts))?;
                Ok(done)
            }
            ("POST", "/v1/chat") => {
                let s = text()?;
                Self::allow_chat(s, local, &scopes)?;
                if local {
                    safe(s)?;
                    if let Some(request) = s.strip_prefix("mcp ") {
                        return self
                            .external(&serde_json::from_str(request).map_err(|_| BAD)?, false);
                    }
                    if let Some(reply) =
                        self.device
                            .request(&self.platform, s, self.platform.elapsed_ms(), local)
                    {
                        safe(&reply)?;
                        return Ok(json!({"reply":reply}));
                    }
                }
                let (id, turn) =
                    self.task_turn_confirmed(s, Channel::Api, "api", "chat", ts, false, None)?;
                Ok(json!({
                    "id":id,
                    "task":id,
                    "reply":turn.reply,
                    "route":turn.route,
                    "job_id":turn.job_id,
                    "memory_ids":turn.memory_ids,
                    "cloud_reason":turn.cloud_reason,
                    "context_sent":turn.context_sent
                }))
            }
            ("POST", "/v1/tasks") => {
                let title = field(&v, "title")?;
                let kind = v["kind"].as_str().unwrap_or("task");
                safe(title)?;
                let (payload, approval) = if kind == "calendar" {
                    let action = v["action"].as_str().unwrap_or("create");
                    if !matches!(
                        action,
                        "create" | "update" | "cancel" | "availability" | "find_free"
                    ) {
                        return Err(BAD);
                    }
                    let when = v["when"].as_str();
                    let start_input = v["start"]
                        .as_str()
                        .filter(|s| s.parse::<jiff::Timestamp>().is_ok());
                    if matches!(action, "create" | "update" | "availability" | "find_free")
                        && when.filter(|s| !s.trim().is_empty()).is_none()
                        && (action == "find_free" || start_input.is_none())
                    {
                        return Err(BAD);
                    }
                    let duration = v["duration_minutes"]
                        .as_i64()
                        .unwrap_or(if action == "find_free" { 60 } else { 30 });
                    let server = v["server"].as_str().unwrap_or("calendar");
                    let event_id = v["event_id"].as_str();
                    if !(15..=480).contains(&duration)
                        || server.is_empty()
                        || server.len() > 100
                        || !server
                            .bytes()
                            .all(|b| b.is_ascii_alphanumeric() || b"@._-".contains(&b))
                        || (matches!(action, "update" | "cancel")
                            && !event_id.is_some_and(valid_event_id))
                    {
                        return Err(BAD);
                    }
                    let tz = zone();
                    let tz_name = tz.iana_name().unwrap_or("UTC").to_string();
                    let payload = if action == "find_free" {
                        let date = resolve_date(when.ok_or(BAD)?, ts)?;
                        let working_start = v["working_start"].as_i64().unwrap_or(9 * 60);
                        let working_end = v["working_end"].as_i64().unwrap_or(18 * 60);
                        if !(0..1440).contains(&working_start)
                            || !(0..1440).contains(&working_end)
                            || working_start >= working_end
                        {
                            return Err(BAD);
                        }
                        json!({
                            "server":server,"action":"find_free","date":date,
                            "duration":duration,"time_zone":tz_name,
                            "working_start":working_start,"working_end":working_end
                        })
                        .to_string()
                    } else {
                        // Resolve relative date expressions now so the approved
                        // action always contains an absolute start.
                        let start = match v["start"].as_str() {
                            Some(s)
                                if s.parse::<jiff::Timestamp>().is_ok()
                                    && s.parse::<jiff::Timestamp>()
                                        .map(|t| t.as_second())
                                        .unwrap_or(0)
                                        >= ts.saturating_sub(60) =>
                            {
                                s.to_string()
                            }
                            _ => {
                                let plan = store(jarvis_storage::time::parse(
                                    when.ok_or(BAD)?,
                                    &system(),
                                    &tz,
                                ))?;
                                if plan.cron.is_some() || plan.due < ts {
                                    return Err(BAD);
                                }
                                jiff::Timestamp::from_second(plan.due)
                                    .map_err(|_| BAD)?
                                    .to_string()
                            }
                        };
                        json!({
                            "server":server,"action":action,"event_id":event_id,
                            "start":start,"duration":duration,"time_zone":tz_name
                        })
                        .to_string()
                    };
                    // Calendar writes always wait for the owner; reads do not.
                    (
                        Some(payload),
                        !matches!(action, "availability" | "find_free"),
                    )
                } else if kind == "google" {
                    let action = v["action"]
                        .as_str()
                        .filter(|a| google::action_meta(a).is_some())
                        .ok_or(BAD)?;
                    let account_id = v["account_id"].as_i64().filter(|id| *id > 0).ok_or(BAD)?;
                    let args = v.get("args").cloned().unwrap_or_else(|| json!({}));
                    if !args.is_object() || args.to_string().len() > 16384 {
                        return Err(BAD);
                    }
                    safe(&args.to_string())?;
                    let payload =
                        json!({"action":action,"account_id":account_id,"args":args}).to_string();
                    (Some(payload), google::is_write(action))
                } else if kind == "coding" {
                    let job = v.get("job").cloned().ok_or(BAD)?;
                    if !job.is_object() || job.to_string().len() > 4096 {
                        return Err(BAD);
                    }
                    let repo = job["repo"].as_str().ok_or(BAD)?;
                    if !worker_repo_allowed(repo) {
                        return Err(DENY);
                    }
                    let task_text = job["task"].as_str().ok_or(BAD)?;
                    if task_text.trim().is_empty() || task_text.len() > 4000 {
                        return Err(BAD);
                    }
                    safe(&job.to_string())?;
                    (Some(json!({"job":job}).to_string()), true)
                } else if kind == "brief" {
                    (brief::payload_from(&v)?, false)
                } else {
                    (None, v["approval"] == true)
                };
                let priority = v["priority"].as_i64();
                let depends_on = v["depends_on"].as_str();
                let max_retries = v["max_retries"].as_i64();
                let valid_deps = depends_on.is_none_or(|d| {
                    !d.trim().is_empty()
                        && d.len() <= 256
                        && d.split(',')
                            .all(|p| p.trim().parse::<i64>().is_ok_and(|id| id > 0))
                });
                if priority.is_some_and(|p| !(0..=1000).contains(&p))
                    || max_retries.is_some_and(|m| !(0..=10).contains(&m))
                    || !valid_deps
                {
                    return Err(BAD);
                }
                let id =
                    store(
                        self.db
                            .task_create_payload(kind, title, "api", payload.as_deref(), ts),
                    )?;
                if priority.is_some() || depends_on.is_some() || max_retries.is_some() {
                    store(self.db.task_configure(
                        id,
                        priority,
                        depends_on.map(Some),
                        max_retries,
                        ts,
                    ))?;
                }
                if approval
                    && !store(self.db.task_update(
                        id,
                        "waiting_approval",
                        None,
                        Some("owner approval"),
                        ts,
                    ))?
                {
                    return Err(CONFLICT);
                }
                Ok(
                    json!({"id":id,"kind":kind,"status":if approval{"waiting_approval"}else{"queued"}}),
                )
            }
            ("POST", "/v1/tasks/prune") => {
                let keep = v["keep_days"].as_i64().unwrap_or(30);
                let max = v["max_rows"].as_i64().unwrap_or(500);
                let deleted = store(self.db.task_prune(ts, keep, max))?;
                Ok(json!({"deleted":deleted}))
            }
            ("POST", "/v1/tasks/run") => {
                let processed = self.resume_tasks(ts)?;
                Ok(json!({"processed":processed}))
            }
            ("POST", "/v1/context/packet") => {
                let embedder = providers::GatewayEmbedder {
                    runtime: self.runtime.clone(),
                };
                context::packet(
                    &self.db,
                    field(&v, "query")?,
                    field(&v, "provider")?,
                    Channel::Api,
                    ts,
                    &embedder,
                )
            }
            ("GET", "/v1/providers") => {
                let (mode, roles) = providers::load_routing(&self.state)?;
                Ok(json!({
                    "items": providers::list_providers(&self.state)?,
                    "routing": {"mode": mode, "roles": roles},
                    "modes": providers::MODES,
                    "roles": providers::ROLES,
                    "embedding": providers::embedding_config(&self.state)?
                }))
            }
            ("POST", "/v1/providers") => providers::upsert_provider(&self.state, &v, ts),
            ("DELETE", "/v1/providers") => {
                let name = field(&v, "name")?;
                if providers::remove_provider(&self.state, name)? {
                    Ok(done)
                } else {
                    Err(MISS)
                }
            }
            ("POST", "/v1/providers/test") => {
                let name = field(&v, "name")?;
                let row = providers::find_provider(&self.state, name)?.ok_or(MISS)?;
                let key = providers::provider_key(&self.state, name)?;
                Ok(providers::probe_provider(
                    &row.kind,
                    &row.endpoint,
                    key.as_ref(),
                ))
            }
            ("POST", "/v1/providers/enable") => {
                let name = field(&v, "name")?;
                let enabled = v["enabled"] == true;
                if providers::find_provider(&self.state, name)?.is_none() {
                    return Err(MISS);
                }
                sql(self.state.execute(
                    "update providers set enabled=?,updated_at=? where name=?",
                    params![enabled, ts, name],
                ))?;
                self.runtime.reload(&self.state)?;
                Ok(json!({"name":name,"enabled":enabled}))
            }
            ("POST", "/v1/routing") => {
                let r = providers::set_routing(&self.state, &v)?;
                self.runtime.reload(&self.state)?;
                Ok(r)
            }
            ("GET", "/v1/routing") => {
                let (mode, roles) = providers::load_routing(&self.state)?;
                Ok(json!({
                    "mode": mode,
                    "roles": roles,
                    "modes": providers::MODES,
                    "roles_available": providers::ROLES,
                    "resolved": providers::resolve(&self.state, "conversation", true, false)?
                }))
            }
            ("GET", "/v1/cortex/status") => self.cortex_api("GET", path, &v, ts),
            ("POST", "/v1/cortex/graph") => self.cortex_api("POST", path, &v, ts),
            ("POST", "/v1/cortex/sync") => self.cortex_api("POST", path, &v, ts),
            ("GET", "/v1/cortex/agents") => self.cortex_api("GET", path, &v, ts),
            ("GET", "/v1/cortex/workflows") => self.cortex_api("GET", path, &v, ts),
            ("POST", "/v1/cortex/workflows/run") => self.cortex_api("POST", path, &v, ts),
            ("POST", "/v1/cortex/workflows/save") => self.cortex_api("POST", path, &v, ts),
            ("GET", "/v1/cortex/workflow-runs") => self.cortex_api("GET", path, &v, ts),
            ("POST", "/v1/cortex/agent/run") => self.cortex_api("POST", path, &v, ts),
            ("POST", "/v1/cortex/agent/cancel") => self.cortex_api("POST", path, &v, ts),
            ("GET", "/v1/cortex/runs") => self.cortex_api("GET", path, &v, ts),
            ("GET", "/v1/cortex/proactive") => self.cortex_api("GET", path, &v, ts),
            ("POST", "/v1/cortex/proactive") => self.cortex_api("POST", path, &v, ts),
            ("GET", "/v1/cortex/peer") => Ok(peer::settings_json(&self.state, ts)),
            ("POST", "/v1/cortex/peer") => peer::set_settings(&self.state, &v, ts),
            ("GET", "/v1/notifications") => notify::list(&self.state, &v),
            ("POST", "/v1/notifications/ack") => notify::ack(&self.state, &v, ts),
            ("POST", "/v1/route") => {
                let role = field(&v, "role")?;
                let online = v["online"].as_bool().unwrap_or(true);
                let sensitive = v["sensitive"].as_bool().unwrap_or(false);
                providers::resolve(&self.state, role, online, sensitive)
            }
            ("GET", "/v1/embedding") => providers::embedding_config(&self.state),
            ("PUT", "/v1/embedding") => {
                let result = providers::set_embedding(&self.state, &v, &|| {
                    self.runtime.reload(&self.state)
                })?;
                // A backend change never deletes vectors. It marks indexes
                // stale so the owner can rebuild or activate another one.
                let _ = self.db.index_mark_stale(ts);
                Ok(result)
            }
            ("GET", "/v1/models") => {
                let (mode, roles) = providers::load_routing(&self.state)?;
                let local = providers::list_local_models(&self.state)?;
                let active = local
                    .iter()
                    .find(|m| m["enabled"] == true)
                    .and_then(|m| m["name"].as_str())
                    .map(String::from);
                let chosen = providers::choose_target(
                    &mode,
                    "conversation",
                    &roles,
                    &providers::provider_rows(&self.state)?,
                    &active.clone().into_iter().collect::<Vec<_>>(),
                    true,
                    false,
                );
                Ok(json!({
                    "items": local,
                    "active": active,
                    "inference": if active.is_some() { "local" } else { "offline" },
                    "route": chosen.map(|t| json!({"provider":t.provider,"model":t.model,"local":t.local}))
                }))
            }
            ("POST", "/v1/models") => {
                let r = providers::upsert_local_model(&self.state, &v, ts)?;
                self.runtime.reload(&self.state)?;
                Ok(r)
            }
            ("DELETE", "/v1/models") => {
                let name = field(&v, "name")?;
                if providers::remove_local_model(&self.state, name)? {
                    self.runtime.reload(&self.state)?;
                    Ok(done)
                } else {
                    Err(MISS)
                }
            }
            ("POST", "/v1/models/enable") => {
                let name = field(&v, "name")?;
                let enabled = v["enabled"] == true;
                if providers::set_local_enabled(&self.state, name, enabled)? {
                    self.runtime.reload(&self.state)?;
                    Ok(json!({"name":name,"enabled":enabled}))
                } else {
                    Err(MISS)
                }
            }
            ("POST", "/v1/models/test") => {
                let name = field(&v, "name")?;
                providers::test_local_model(&self.state, name)
            }
            ("GET", "/v1/google/accounts") => {
                Ok(json!({"items": accounts::list_accounts(&self.state)?}))
            }
            ("POST", "/v1/google/authorize") => self.google_authorize(&v, ts),
            ("POST", "/v1/google/complete") => self.google_complete(&v, ts),
            ("POST", "/v1/google/disconnect") => {
                let id = v["id"].as_i64().ok_or(BAD)?;
                if accounts::disconnect(&self.state, id, ts)? {
                    Ok(done)
                } else {
                    Err(MISS)
                }
            }
            ("GET", "/v1/devices") => self.devices_json(ts, local),
            ("POST", "/v1/devices") => self.devices_action(&v, ts, local),
            ("GET", "/v1/settings") => {
                let (cloud, _) = store(self.db.cloud_control())?;
                let providers = providers::list_providers(&self.state)?.len();
                let locals = providers::list_local_models(&self.state)?.len();
                let accounts = accounts::list_accounts(&self.state)?.len();
                let embedding = providers::embedding_config(&self.state)?;
                let active = store(self.db.active_index())?;
                Ok(json!({
                    "telegram": std::env::var("JARVIS_BOT_TOKEN").is_ok_and(|v| !v.is_empty()),
                    "voice": std::env::var("JARVIS_VOICE_ENGINE").is_ok_and(|v| !v.is_empty()),
                    "cloud": cloud,
                    "sync": std::env::var("SUPABASE_URL").is_ok_and(|v| !v.is_empty()),
                    "lan": std::env::var("JARVIS_LAN").is_ok_and(|v| !v.is_empty()),
                    "worker_repos": std::env::var("JARVIS_WORKER_REPOS").is_ok_and(|v| !v.is_empty()),
                    "providers": providers,
                    "local_models": locals,
                    "google_accounts": accounts,
                    "embedding": embedding,
                    "active_index": active.map(|i| json!({"id":i.id,"model":i.model,"status":i.status,"indexed":i.indexed,"total":i.total})),
                    "privacy": {"vault_cloud": false, "local_audio_default": true, "credentials_returned": false}
                }))
            }
            ("GET", "/v1/backup/status") => {
                let (last_attempt, last_success, ok, error, attempts): (i64, i64, bool, Option<String>, i64) =
                    sql(self.state.query_row(
                        "select last_attempt,last_success,ok,error,attempts from sync_status where id=1",
                        [],
                        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
                    ))?;
                let pending = jarvis_storage::sync::pending(&self.db).unwrap_or(0);
                Ok(json!({
                    "configured": std::env::var("SUPABASE_URL").is_ok_and(|v| !v.is_empty()),
                    "last_attempt": last_attempt,
                    "last_success": last_success,
                    "ok": ok,
                    "error": error,
                    "attempts": attempts,
                    "pending_ops": pending
                }))
            }
            ("POST", "/v1/admin/sync") => {
                start_sync(ts);
                Ok(json!({"started":true}))
            }
            ("GET", "/v1/indexing") => {
                let items: Vec<Value> = store(self.db.indexes())?
                    .into_iter()
                    .map(|i| {
                        json!({"id":i.id,"provider":i.provider,"model":i.model,
                               "revision":i.revision,"dimensions":i.dimensions,"quant":i.quant,
                               "status":i.status,"total":i.total,"indexed":i.indexed,
                               "last_error":i.last_error,"active":i.active,
                               "created_at":i.created_at,"updated_at":i.updated_at})
                    })
                    .collect();
                let (vectors, bytes) = store(self.db.index_storage())?;
                Ok(json!({"items":items,"storage":{"vectors":vectors,"bytes":bytes}}))
            }
            ("POST", "/v1/indexing") => {
                let action = field(&v, "action")?;
                match action {
                    "create" => {
                        let provider = field(&v, "provider")?;
                        let model = field(&v, "model")?;
                        let revision = v["revision"].as_str().unwrap_or("1");
                        let dimensions = v["dimensions"].as_i64().unwrap_or(0);
                        let id = store(
                            self.db
                                .index_create(provider, model, revision, dimensions, ts),
                        )?;
                        Ok(json!({"id":id}))
                    }
                    "activate" => {
                        let id = v["id"].as_i64().ok_or(BAD)?;
                        if store(self.db.index_activate(id, ts))? {
                            Ok(done)
                        } else {
                            Err(MISS)
                        }
                    }
                    "rebuild" => {
                        let id = v["id"].as_i64().ok_or(BAD)?;
                        if store(self.db.index_rebuild(id, ts))? {
                            Ok(done)
                        } else {
                            Err(MISS)
                        }
                    }
                    "delete" => {
                        let id = v["id"].as_i64().ok_or(BAD)?;
                        if store(self.db.index_delete(id))? {
                            Ok(done)
                        } else {
                            Err(MISS)
                        }
                    }
                    "stale" => {
                        let changed = store(self.db.index_mark_stale(ts))?;
                        Ok(json!({"stale":changed}))
                    }
                    "step" => {
                        let id = match v["id"].as_i64() {
                            Some(id) => id,
                            None => store(self.db.active_index())?.map(|i| i.id).ok_or(MISS)?,
                        };
                        let embedder = providers::GatewayEmbedder {
                            runtime: self.runtime.clone(),
                        };
                        let written = store(self.db.index_step(id, &embedder, ts))?;
                        Ok(json!({"written":written}))
                    }
                    _ => Err(BAD),
                }
            }
            ("POST", "/v1/google/call") => {
                let action = field(&v, "action")?;
                if google::action_meta(action).is_none() {
                    return Err(BAD);
                }
                let account_id = v["account_id"].as_i64().filter(|id| *id > 0).ok_or(BAD)?;
                let args = v.get("args").cloned().unwrap_or_else(|| json!({}));
                if !args.is_object() || args.to_string().len() > 16384 {
                    return Err(BAD);
                }
                safe(&args.to_string())?;
                if google::is_write(action) {
                    let title = v["title"].as_str().unwrap_or(action);
                    safe(title)?;
                    let payload =
                        json!({"action":action,"account_id":account_id,"args":args}).to_string();
                    let id = store(self.db.task_create_payload(
                        "google",
                        title,
                        "api",
                        Some(&payload),
                        ts,
                    ))?;
                    if !store(self.db.task_update(
                        id,
                        "waiting_approval",
                        None,
                        Some("owner approval"),
                        ts,
                    ))? {
                        return Err(CONFLICT);
                    }
                    Ok(json!({"id":id,"status":"waiting_approval"}))
                } else {
                    google::call(
                        &self.state,
                        &json!({"action":action,"account_id":account_id,"args":args}),
                        ts,
                    )
                }
            }
            ("GET", "/v1/decisions") => {
                let rows = store(self.db.decisions(100))?;
                let items: Vec<Value> = rows
                    .iter()
                    .map(|d| {
                        json!({
                            "id":d.id,"subject":d.subject,"key":d.key,
                            "choice":d.choice,"reason":d.reason,"source":d.source,
                            "decided_at":d.decided_at,"confidence":d.confidence
                        })
                    })
                    .collect();
                Ok(json!({"items":items}))
            }
            ("POST", "/v1/decisions") => {
                let subject = v["subject"].as_str().unwrap_or("user");
                let key = field(&v, "key")?;
                let choice = field(&v, "choice")?;
                let reason = field(&v, "reason")?;
                let source = v["source"].as_str();
                safe(subject)?;
                safe(key)?;
                safe(choice)?;
                safe(reason)?;
                if let Some(s) = source {
                    safe(s)?;
                }
                let id = store(
                    self.db
                        .record_decision(subject, key, choice, reason, source, ts, 1.0),
                )?;
                Ok(json!({"id":id,"ok":true}))
            }
            ("GET", "/v1/conflicts") => {
                let rows = store(self.db.open_conflicts(None, None))?;
                let items: Vec<Value> = rows
                    .iter()
                    .map(|c| {
                        json!({
                            "id":c.id,"subject":c.subject,"key":c.key,
                            "old_value":c.old_value,"new_value":c.new_value,
                            "status":c.status,"created_at":c.created_at
                        })
                    })
                    .collect();
                Ok(json!({"items":items}))
            }
            ("POST", "/v1/conflicts/resolve") => {
                let id = v["id"].as_i64().ok_or(BAD)?;
                let choice = field(&v, "choice")?;
                if choice != "old" && choice != "new" {
                    return Err(BAD);
                }
                if store(self.db.resolve_conflict(id, choice, ts))? {
                    Ok(json!({"ok":true}))
                } else {
                    Err(MISS)
                }
            }
            ("GET", "/v1/brief") => Ok(json!({
                "paused":brief::paused(&self.state)?,
                "schedule":brief::schedule(&self.state)?
            })),
            ("POST", "/v1/brief") => match field(&v, "action")? {
                "pause" => {
                    brief::set_paused(&self.state, true)?;
                    Ok(json!({"paused":true,"schedule":brief::schedule(&self.state)?}))
                }
                "resume" => {
                    brief::set_paused(&self.state, false)?;
                    Ok(json!({"paused":false,"schedule":brief::schedule(&self.state)?}))
                }
                "schedule" => {
                    let s = brief::set_schedule(&self.state, &v)?;
                    Ok(json!({"paused":brief::paused(&self.state)?,"schedule":s}))
                }
                "run" => {
                    let payload = brief::payload_from(&v)?;
                    let id = store(self.db.task_create_payload(
                        "brief",
                        "morning brief",
                        "api",
                        payload.as_deref(),
                        ts,
                    ))?;
                    let processed = if brief::paused(&self.state)? {
                        0
                    } else {
                        self.resume_tasks(ts)?
                    };
                    Ok(json!({"id":id,"processed":processed,"paused":brief::paused(&self.state)?}))
                }
                _ => Err(BAD),
            },
            ("GET", "/v1/tasks") => {
                let rows = store(self.db.tasks(20))?;
                let items: Vec<Value> = rows.iter().map(task_json).collect();
                Ok(json!({"items":items}))
            }
            ("GET", "/v1/integrations") => crate::mcp::integrations(),
            ("GET", "/v1/workers") => {
                let rows = store(self.db.workers())?;
                let items: Vec<Value> = rows
                    .into_iter()
                    .map(|w| {
                        json!({"id":w.id,"name":w.name,"status":w.status,"last_seen":w.last_seen,"lease_task":w.lease_task})
                    })
                    .collect();
                Ok(json!({"items":items}))
            }
            ("POST", "/v1/workers/register") => {
                let name = field(&v, "name")?;
                let id = store(self.db.worker_register(name, ts))?;
                Ok(json!({"id":id,"ok":true}))
            }
            ("POST", "/v1/workers/heartbeat") => {
                let name = field(&v, "name")?;
                if !store(self.db.worker_heartbeat(name, ts))? {
                    return Err(MISS);
                }
                Ok(done)
            }
            ("POST", "/v1/workers/lease") => {
                let name = field(&v, "name")?;
                let seconds = v["lease_seconds"].as_i64().unwrap_or(60);
                let task = store(self.db.worker_lease(name, ts, seconds))?;
                Ok(match task {
                    Some(t) => {
                        let info = store(self.db.worker_lease_info(t.id))?.unwrap_or_default();
                        json!({"task":task_json(&t),"attempt_id":info.0,"fence":info.1,"expires_at":info.2})
                    }
                    None => json!({"task":null}),
                })
            }
            ("POST", "/v1/workers/renew") => {
                let name = field(&v, "name")?;
                let id = v["task_id"].as_i64().ok_or(BAD)?;
                let seconds = v["lease_seconds"].as_i64().unwrap_or(60);
                match store(self.db.worker_renew(name, id, seconds, ts))? {
                    Some((attempt, fence, expires)) => {
                        Ok(json!({"attempt_id":attempt,"fence":fence,"expires_at":expires}))
                    }
                    None => Err(CONFLICT),
                }
            }
            ("POST", "/v1/workers/progress") => {
                let name = field(&v, "name")?;
                let id = v["task_id"].as_i64().ok_or(BAD)?;
                let note = field(&v, "note")?;
                if store(self.db.worker_progress(name, id, note, ts))? {
                    Ok(done)
                } else {
                    Err(CONFLICT)
                }
            }
            ("POST", "/v1/workers/cancel") => {
                let name = field(&v, "name")?;
                let id = v["task_id"].as_i64().ok_or(BAD)?;
                Ok(json!({"cancel":store(self.db.worker_cancel_requested(name, id, ts))?}))
            }
            ("POST", "/v1/workers/release") => {
                let name = field(&v, "name")?;
                let id = v["task_id"].as_i64().ok_or(BAD)?;
                if store(self.db.worker_release(name, id, ts))? {
                    Ok(done)
                } else {
                    Err(CONFLICT)
                }
            }
            ("POST", "/v1/workers/complete") => {
                let name = field(&v, "name")?;
                let id = v["task_id"].as_i64().ok_or(BAD)?;
                let status = v["status"].as_str().ok_or(BAD)?;
                if !matches!(status, "done" | "failed") {
                    return Err(BAD);
                }
                let result = v["result"].as_str();
                if let Some(r) = result {
                    safe(r)?;
                }
                let patch = v["patch"].as_str();
                if let Some(p) = patch {
                    safe(p)?;
                }
                let attempt = v["attempt_id"].as_str();
                let fence = v["fence"].as_i64();
                if store(
                    self.db.worker_complete_fenced(
                        name, id, status, result, patch, ts, attempt, fence,
                    ),
                )? {
                    if status == "done" {
                        let note =
                            format!("Task {id} done: {}", result.unwrap_or("worker finished"));
                        self.notify_owner(&note, ts)?;
                    }
                    Ok(done)
                } else {
                    Err(CONFLICT)
                }
            }
            ("GET", "/v1/patches") => {
                let rows = store(self.db.patches(20))?;
                let items: Vec<Value> = rows
                    .into_iter()
                    .map(|p| {
                        json!({"id":p.id,"task_id":p.task_id,"status":p.status,
                               "created_at":p.created_at,"decided_at":p.decided_at,"patch":p.patch})
                    })
                    .collect();
                Ok(json!({"items":items}))
            }
            ("POST", "/v1/patches/decide") => {
                let id = v["id"].as_i64().ok_or(BAD)?;
                let action = v["action"].as_str().ok_or(BAD)?;
                let approve = match action {
                    "approve" => true,
                    "reject" => false,
                    _ => return Err(BAD),
                };
                if store(self.db.patch_decide(id, approve, ts))? {
                    Ok(done)
                } else {
                    Err(CONFLICT)
                }
            }
            (_, _) if task.is_some() => {
                let (id, action) = task.ok_or(BAD)?;
                match (method, action) {
                    ("GET", None) => {
                        let t = store(self.db.task(id))?.ok_or(MISS)?;
                        Ok(task_json(&t))
                    }
                    ("GET", Some("events")) => {
                        if store(self.db.task(id))?.is_none() {
                            return Err(MISS);
                        }
                        let events = store(self.db.task_events(id))?;
                        Ok(json!({"id":id,"events":events}))
                    }
                    ("POST", Some("checkpoint")) => {
                        let value = field(&v, "checkpoint")?;
                        safe(value)?;
                        if store(self.db.task_checkpoint(id, Some(value), ts))? {
                            Ok(done)
                        } else if store(self.db.task(id))?.is_none() {
                            Err(MISS)
                        } else {
                            Err(CONFLICT)
                        }
                    }
                    ("POST", Some("cancel")) => {
                        if store(self.db.task(id))?.is_none() {
                            return Err(MISS);
                        }
                        if self.request_cancel(id, ts)? {
                            Ok(done)
                        } else {
                            Err(CONFLICT)
                        }
                    }
                    ("POST", Some("resume")) => {
                        if store(self.db.task(id))?.is_none() {
                            return Err(MISS);
                        }
                        if store(self.db.task_resume(id, ts))? {
                            Ok(done)
                        } else {
                            Err(CONFLICT)
                        }
                    }
                    ("POST", Some("approve")) => {
                        if store(self.db.task(id))?.is_none() {
                            return Err(MISS);
                        }
                        if store(self.db.task_approve(id, ts))? {
                            Ok(done)
                        } else {
                            Err(CONFLICT)
                        }
                    }
                    _ => Err(MISS),
                }
            }
            ("GET", "/v1/workflows") => Ok(json!({"items":crate::workflows::names()})),
            ("POST", "/v1/workflows") => {
                let name = field(&v, "name")?;
                let args = v.get("arguments").cloned().unwrap_or_else(|| json!({}));
                let (request, write) = crate::workflows::request(name, &args)?;
                let payload = json!({"name":name,"request":request}).to_string();
                if payload.len() > 8192 {
                    return Err(BAD);
                }
                safe(&payload)?;
                if write {
                    let id = store(self.db.task_create_payload(
                        "workflow",
                        name,
                        "api",
                        Some(&payload),
                        ts,
                    ))?;
                    if !store(self.db.task_update(
                        id,
                        "waiting_approval",
                        None,
                        Some("owner approval"),
                        ts,
                    ))? {
                        return Err(CONFLICT);
                    }
                    Ok(
                        json!({"id":id,"kind":"workflow","status":"waiting_approval","workflow":name}),
                    )
                } else {
                    let result =
                        crate::mcp::client::invoke(&self.db, &self.state, &request, false, false)?;
                    Ok(json!({"workflow":name,"result":result}))
                }
            }
            ("GET", "/v1/turns") => {
                let q =
                    Query::<std::collections::HashMap<String, String>>::try_from_uri(&parts.uri)
                        .map_err(|_| BAD)?;
                let limit = q
                    .get("limit")
                    .and_then(|v| v.parse::<i64>().ok())
                    .unwrap_or(50)
                    .clamp(1, 200);
                let items: Vec<Value> = store(self.db.turns(limit))?
                    .into_iter()
                    .map(|t| {
                        json!({
                            "id":t.id,"ts":t.ts,"channel":t.channel,"role":t.role,
                            "text":t.text,"redacted":t.redacted,"route":t.route,
                            "job_id":t.job_id,"reply_to":t.reply_to,"memory_ids":t.memory_ids,
                            "latency_ms":t.latency_ms,"error":t.error,"meta_json":t.meta_json
                        })
                    })
                    .collect();
                Ok(json!({"items":items}))
            }
            ("GET", "/v1/memory/chunks") => {
                let chunks = store(self.db.list_chunks(100))?;
                let mut facts = Vec::new();
                for line in store(self.db.listing(Listing::Facts))?
                    .into_iter()
                    .take(100)
                {
                    if store(self.db.contains_secret(&line))? || jarvis_storage::looks_secret(&line)
                    {
                        continue;
                    }
                    facts.push(json!({"text":line}));
                }
                let active = store(self.db.active_index())?;
                Ok(json!({
                    "chunks": chunks,
                    "facts": facts,
                    "embedding": {
                        "active": active.map(|i| json!({"id":i.id,"model":i.model,"status":i.status,"indexed":i.indexed,"total":i.total})),
                        "indexes": store(self.db.indexes())?.into_iter().map(|i| json!({
                            "id":i.id,"provider":i.provider,"model":i.model,"revision":i.revision,
                            "status":i.status,"total":i.total,"indexed":i.indexed,"active":i.active
                        })).collect::<Vec<_>>()
                    }
                }))
            }
            ("GET", "/v1/queue") => {
                let items: Vec<Value> = store(self.db.cloud_queue(200))?
                    .into_iter()
                    .map(|j| {
                        json!({
                            "id":j.id,"kind":j.kind,"state":j.state,"question":j.payload,
                            "result":j.result,"reason":j.route_reason,"source_channel":j.source_channel,
                            "reply_to":j.reply_to,"expires_at":j.expires_at,
                            "created_at":j.created_at,"updated_at":j.updated_at,
                            "cancel_requested":j.cancel_requested
                        })
                    })
                    .collect();
                Ok(json!({"items":items}))
            }
            ("POST", _) if queue_cancel.is_some() => {
                let id = queue_cancel.ok_or(BAD)?;
                if store(self.db.cloud_job_target(id))?.is_none() {
                    return Err(MISS);
                }
                if store(self.db.cancel_cloud_job(id, ts))? {
                    Ok(json!({"id":id,"cancelled":true}))
                } else {
                    Err(CONFLICT)
                }
            }
            ("GET", "/v1/voice/status") => {
                let has = |k: &str| std::env::var(k).ok().is_some_and(|v| !v.trim().is_empty());
                let mut missing = Vec::new();
                for k in ["JARVIS_INPUT", "WHISPER_MODEL", "JARVIS_MIC"] {
                    if !has(k) {
                        missing.push(k);
                    }
                }
                let mic = std::env::var("JARVIS_MIC").ok();
                let mic_ok = matches!(mic.as_deref(), Some("termux" | "tinycap"));
                if !mic_ok {
                    missing.push("JARVIS_MIC=termux|tinycap");
                }
                let mut bins = Vec::new();
                for bin in ["whisper-cli", "espeak-ng", "ffmpeg"] {
                    if !binary_on_path(bin) {
                        missing.push(match bin {
                            "whisper-cli" => "whisper-cli",
                            _ => bin,
                        });
                    }
                    bins.push((bin, binary_on_path(bin)));
                }
                let last_transcript = store(self.db.turns(1))?
                    .into_iter()
                    .find(|t| t.channel == "voice" || t.channel == "button");
                Ok(json!({
                    "button": {
                        "configured": missing.is_empty(),
                        "missing": missing,
                        "root_required": true,
                        "note": "Physical button capture reads /dev/input via su/getevent."
                    },
                    "telegram_voice": has("JARVIS_BOT_TOKEN") && bins.iter().all(|(b, ok)| !matches!(*b, "whisper-cli" | "ffmpeg") || *ok),
                    "voice_reply": has("JARVIS_VOICE_REPLY") && std::env::var("JARVIS_VOICE_REPLY").as_deref() == Ok("1"),
                    "prerequisites": bins.into_iter().map(|(b,ok)| json!({"name":b,"present":ok})).collect::<Vec<_>>(),
                    "last_transcript": last_transcript.map(|t| json!({"ts":t.ts,"channel":t.channel,"route":t.route,"text":t.text}))
                }))
            }
            ("GET", "/v1/status" | "/v1/doctor") => {
                let alert: Option<i64> =
                    sql(self
                        .state
                        .query_row("select alert from bot", [], |r| r.get(0)))?;
                let doctor = local && path == "/v1/doctor";
                let provider_health = store(self.db.provider_health())?.map(|h| {
                    json!({"provider":h.provider,"state":h.state,"reason":h.reason,"updated_at":h.updated_at,"retry_at":h.retry_at,"quota_hits":h.quota_hits})
                });
                let (mode, _) = providers::load_routing(&self.state)?;
                let models = if self.runtime.local().is_some() {
                    "local"
                } else {
                    "offline"
                };
                Ok(
                    json!({"android_probes":doctor.then(||jarvis_android::doctor(&self.platform)),"service_reachability":doctor.then(cloud::service_reachability),"provider_health":provider_health,"status":"ready","pin_alert":alert,"models":models,"routing_mode":mode,"zone":zone().iana_name().unwrap_or("UTC"),"warning":"Digital recovery phrase copies are high-risk.","cortex":self.cortex.status()}),
                )
            }
            ("GET", "/v1/telemetry") => Ok(telemetry::sample(
                &self.platform,
                &self.db,
                &self.state,
                ts,
                local,
            )),
            ("GET", "/v1/jobs") => list(Listing::Jobs),
            ("GET", "/v1/nodes") => list(Listing::Nodes),
            ("GET", "/v1/vault/labels") => list(Listing::Labels),
            ("PUT", "/v1/vault/item") => {
                let value = Secret::new(field(&v, "value")?.as_bytes().to_vec());
                safe(label()?)?;
                sql(self.state.execute("update bot set grant=null", []))?;
                store(self.db.put_item(label()?, &value, ts))?;
                Ok(done)
            }
            ("POST", "/v1/vault/get") => {
                let label = label()?;
                if !local || v["confirm"] != true {
                    return Err(DENY);
                }
                if v["grant"] == true {
                    self.redeem(label, ts)?;
                } else if !self.verify_pin(field(&v, "pin")?, ts)? {
                    return Err(DENY);
                }
                let value = store(self.db.lookup(label))?.ok_or(MISS)?;
                Ok(json!({"value":std::str::from_utf8(value.expose()).map_err(|_|BAD)?}))
            }
            ("POST", "/v1/memory/add") => {
                safe(text()?)?;
                store(self.db.chunk(text()?, ts))?;
                Ok(done)
            }
            ("GET", "/v1/memory/search") => {
                let Query(q) =
                    Query::<std::collections::HashMap<String, String>>::try_from_uri(&parts.uri)
                        .map_err(|_| BAD)?;
                let input = q
                    .get("q")
                    .filter(|s| !s.is_empty() && s.len() <= 1024)
                    .ok_or(BAD)?;
                safe(input)?;
                let config = Config {
                    now: ts,
                    channel: Channel::Api,
                    ..Default::default()
                };
                let mut hits = vec![];
                let embedder = providers::GatewayEmbedder {
                    runtime: self.runtime.clone(),
                };
                match store(self.db.retrieve(input, &config, &embedder))? {
                    Answer::Chunks(rows) => {
                        for row in rows {
                            safe(&row.text)?;
                            hits.push(json!({"id":row.id,"score":row.score,"source":row.source,"text":row.text}))
                        }
                    }
                    Answer::Fact(s) | Answer::Pack(s) => {
                        safe(&s)?;
                        hits.push(json!({"text":s,"source":"exact","score":1}))
                    }
                    _ => (),
                }
                Ok(json!({"items":hits}))
            }
            (_, _) if facts.is_some() => {
                let (s, k) = facts.ok_or(BAD)?;
                safe(s)?;
                safe(k)?;
                match method {
                    "GET" => {
                        let value = store(self.db.history(s, k))?.pop().ok_or(MISS)?;
                        safe(&value)?;
                        Ok(json!({"value":value}))
                    }
                    "PUT" => {
                        let value = field(&v, "value")?;
                        safe(value)?;
                        store(self.db.fact(s, k, value, ts, 1.))?;
                        Ok(done)
                    }
                    "DELETE" => {
                        store(self.db.forget_fact(s, k))?;
                        Ok(done)
                    }
                    _ => Err(MISS),
                }
            }
            ("GET", "/v1/reminders") => list(Listing::Reminders),
            ("GET", "/v1/schedules") => list(Listing::Schedules),
            ("DELETE", "/v1/reminders" | "/v1/schedules") => {
                if store(
                    self.db
                        .cancel(v["id"].as_i64().ok_or(BAD)?, path.ends_with("schedules")),
                )? {
                    Ok(done)
                } else {
                    Err(MISS)
                }
            }
            ("POST", "/v1/reminders" | "/v1/schedules") => {
                safe(text()?)?;
                let z = zone();
                let plan = store(jarvis_storage::time::parse(
                    field(&v, "when")?,
                    &system(),
                    &z,
                ))?;
                match (plan.cron, path) {
                    (Some(c), "/v1/schedules") => store(self.db.schedule(
                        text()?,
                        &c,
                        z.iana_name().unwrap_or("UTC"),
                        plan.due,
                    ))?,
                    (None, "/v1/reminders") => store(self.db.reminder(text()?, plan.due))?,
                    _ => return Err(BAD),
                }
                Ok(done)
            }
            ("GET", "/local/models") if local => {
                let local_models = providers::list_local_models(&self.state)?;
                let active = local_models
                    .iter()
                    .filter(|m| m["enabled"] == true)
                    .filter_map(|m| m["name"].as_str().map(String::from))
                    .collect::<Vec<_>>();
                Ok(json!({
                    "items": local_models,
                    "active": active,
                    "inference": if self.runtime.local().is_some() { "local" } else { "offline" }
                }))
            }
            ("POST", "/v1/admin/disable") => {
                store(self.db.set_cloud(false))?;
                brief::set_paused(&self.state, true)?;
                let mut cancelled = 0;
                for t in store(self.db.tasks(100))? {
                    if matches!(t.status.as_str(), "queued" | "waiting_approval" | "running")
                        && store(self.db.task_cancel(t.id, ts))?
                    {
                        cancelled += 1;
                    }
                }
                Ok(json!({"ok":true,"cloud":"off","brief":"paused","tasks_cancelled":cancelled}))
            }
            ("POST", "/v1/admin/restore") => {
                if v["confirm"] != true {
                    return Err(DENY);
                }
                let archive = v.get("archive").ok_or(BAD)?;
                store(
                    self.db
                        .import(&serde_json::to_vec(archive).map_err(|_| BAD)?),
                )?;
                Ok(done)
            }
            ("POST", "/v1/admin/backup") => {
                store(self.db.snapshot("backup.db"))?;
                Ok(done)
            }
            _ if ROUTES.iter().any(|r| r.0 == method && r.1 == path) => Err(Code::NOT_IMPLEMENTED),
            _ => Err(MISS),
        }
    }
}
pub mod backup;
