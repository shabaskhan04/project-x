mod brief;
mod cli;
pub mod cloud;
mod context;
mod mcp;
mod telegram;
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
use jarvis_brain::{Brain, Context, Reply};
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
        atomic::{AtomicU64, Ordering},
        Arc, Mutex,
    },
    time::Duration,
};
pub use telegram::poll;
type Shared = Arc<Mutex<Gateway>>;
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
    ("GET", "/v1/nodes", "status"),
    ("GET", "/v1/jobs", "status"),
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
    ("POST", "/v1/admin/backup", "admin"),
    ("POST", "/v1/admin/restore", "admin"),
    ("POST", "/v1/mcp", "mcp"),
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
        if p.ends_with("chat") {
            op["responses"]["200"]["content"]["text/event-stream"] = json!({})
        }
        if p.ends_with("restore") {
            op["requestBody"] = json!({"required":true,"content":{"application/json":{"schema":{"type":"object","required":["archive","confirm"],"properties":{"archive":{"type":"object"},"confirm":{"const":true}}}}}});
        }
        if m != "GET" {
            let fields: &[&str] = match (m, p) {
                ("DELETE", "/v1/reminders" | "/v1/schedules") => &["id"],
                ("POST", "/v1/reminders" | "/v1/schedules") => &["text", "when"],
                (_, "/v1/chat" | "/v1/memory/add" | "/v1/voice/say") => &["text"],
                ("POST", "/v1/tasks") => &["title"],
                ("POST", "/v1/context/packet") => &["query", "provider"],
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
                    shape["properties"][*f] =
                        json!({"type":match *f{"id"=>"integer","confirm"=>"boolean",_=>"string"}})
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

struct Offline;
impl jarvis_brain::Model for Offline {
    fn complete(&mut self, _: &jarvis_brain::Prompt) -> Option<jarvis_brain::Completion> {
        None
    }
}
impl Embedder for Offline {
    fn model(&self) -> &str {
        "offline"
    }
    fn embed(&self, _: &str) -> jarvis_storage::Result<Vec<u8>> {
        Err(jarvis_storage::Error::Unavailable)
    }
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
    duration: i64,
}
fn valid_event_id(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 128
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"_-@.".contains(&b))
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
    if !matches!(action, "create" | "update" | "cancel" | "availability") {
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
    if matches!(action, "create" | "update" | "availability") && when.is_none() {
        return Err(BAD);
    }
    let duration = v["duration"].as_i64().unwrap_or(30);
    if !(15..=480).contains(&duration) {
        return Err(BAD);
    }
    Ok(CalendarSpec {
        server: server.into(),
        action: action.into(),
        event_id,
        when,
        duration,
    })
}
fn calendar_request(id: i64, title: &str, spec: &CalendarSpec, ts: i64) -> Result<(Value, String)> {
    let key = format!("jarvis-task-{id}");
    let start = if let Some(when) = &spec.when {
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
    let req = match spec.action.as_str() {
        "update" => json!({
            "server":spec.server,"tool":"update_event",
            "arguments":{"id":spec.event_id,"title":title,"start":start,"end":end,"idempotency_key":key}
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
            "arguments":{"title":title,"start":start,"end":end,"idempotency_key":key}
        }),
    };
    Ok((req, start))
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
    let (request, start) = calendar_request(task.id, &task.title, &spec, ts)?;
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
pub struct Gateway {
    db: Store,
    state: Connection,
    device: jarvis_android::Control,
    platform: System,
    brain: Brain<Offline, System, Offline>,
    delay: i64,
    executing: std::collections::HashSet<i64>,
}
impl Gateway {
    pub fn open(path: &str, state: &str, delay: i64) -> Result<Shared> {
        if !(1..=60).contains(&delay) || (path == state && path != ":memory:") {
            return Err(BAD);
        }
        let mut db = store(Store::open(path))?;
        // Keep the task table bounded on a 2 GB phone. Finished work older than
        // the keep window, or beyond the row cap, is removed at startup.
        let keep = std::env::var("JARVIS_TASK_KEEP_DAYS")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(30);
        let max = std::env::var("JARVIS_TASK_MAX")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(500);
        let _ = db.task_prune(system().unix_seconds().unwrap_or(0), keep, max);
        let mut brain = Brain::new(
            store(Store::open(path))?,
            Offline,
            system(),
            Offline,
            zone().iana_name().unwrap_or("UTC"),
        );
        let complexity = std::env::var("JARVIS_ROUTE_COMPLEXITY")
            .ok()
            .and_then(|v| v.parse::<usize>().ok())
            .filter(|n| (1..=64).contains(n));
        brain.set_route_complexity(complexity);
        if state != ":memory:" {
            system().private_file(state)?;
        }
        let state = sql(Connection::open(state))?;
        sql(state.execute_batch(include_str!("state.sql")))?;
        let mut gate = Self {
            db,
            state,
            brain,
            device: Default::default(),
            platform: system(),
            delay,
            executing: std::collections::HashSet::new(),
        };
        // A restart can interrupt a task between "running" and its result.
        // Recover those rows, then run ready chat tasks in a bounded batch.
        let ts = system().unix_seconds().unwrap_or(0);
        let _ = gate.db.task_recover(ts);
        let _ = gate.resume_tasks(ts);
        Ok(Arc::new(Mutex::new(gate)))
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
        if sql(self.state.execute("update tokens set hits=case when window=?1 then hits+1 else 1 end,window=?1 where hash=?2 and (window!=?1 or hits<60)",params![minute,hash]))?==0{return Err(LIMIT)}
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
        let (cloud, _) = store(self.db.cloud_control())?;
        let policy_ok = !matches!(std::env::var("JARVIS_CLOUD_POLICY").as_deref(), Ok("never"));
        let ready = cloud && policy_ok;
        self.brain.set_cloud(ready);
        let ctx = Context {
            config: Config {
                channel,
                ..Default::default()
            },
            online: ready,
            synthesis: ready,
            ..Default::default()
        };
        let reply = match store(self.brain.handle(text, ctx))? {
            Reply::Text(s) => s,
            Reply::Vault(_) => return Err(DENY),
        };
        let question = text.trim_end().ends_with('?')
            || matches!(
                text.split_whitespace()
                    .next()
                    .map(str::to_ascii_lowercase)
                    .as_deref(),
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
            );
        if ready && question && reply == "Could you clarify?" && self.brain.routes_complex(text) {
            store(self.db.queue_question(text, now()?))?;
            return Ok("I don't know offline. I've queued it.".into());
        }
        Ok(reply)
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
    fn request_cancel(&mut self, id: i64, ts: i64) -> Result<bool> {
        let Some(task) = store(self.db.task(id))? else {
            return Ok(false);
        };
        if task.status == "running" && !self.executing.contains(&id) {
            return store(self.db.task_cancel(id, ts));
        }
        store(self.db.task_request_cancel(id, ts))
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
                _ => (),
            }
        }
        Ok(processed)
    }
    /// One pipeline for every channel: save the task, run the brain, record the
    /// result or the failure. The task ID is stable across a restart.
    fn task_talk(
        &mut self,
        text: &str,
        channel: Channel,
        name: &str,
        kind: &str,
        ts: i64,
    ) -> Result<(i64, String)> {
        let id = store(self.db.task_create(kind, text, name, ts))?;
        match self.talk(text, channel) {
            Ok(reply) => {
                if !store(self.db.task_update(id, "done", Some(&reply), None, ts))? {
                    return Err(DOWN);
                }
                Ok((id, reply))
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
        let mcp = parts.uri.path() == "/v1/mcp";
        let event = parts
            .headers
            .get("accept")
            .is_some_and(|v| v == "text/event-stream")
            && parts.uri.path() == "/v1/chat";
        let value = tokio::task::spawn_blocking(move || {
            let _slot = slot;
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
        let route = if facts.is_some() {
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
            if store(self.db.contains_secret(s))? {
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
                let (id, reply) = self.task_talk(s, Channel::Api, "api", "chat", ts)?;
                Ok(json!({"id":id,"task":id,"reply":reply}))
            }
            ("POST", "/v1/tasks") => {
                let title = field(&v, "title")?;
                let kind = v["kind"].as_str().unwrap_or("task");
                safe(title)?;
                let (payload, approval) = if kind == "calendar" {
                    let action = v["action"].as_str().unwrap_or("create");
                    if !matches!(action, "create" | "update" | "cancel" | "availability") {
                        return Err(BAD);
                    }
                    let when = v["when"].as_str();
                    if matches!(action, "create" | "update" | "availability")
                        && when.filter(|s| !s.trim().is_empty()).is_none()
                    {
                        return Err(BAD);
                    }
                    let duration = v["duration_minutes"].as_i64().unwrap_or(30);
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
                    let payload = json!({
                        "server":server,"action":action,"event_id":event_id,
                        "when":when,"duration":duration
                    })
                    .to_string();
                    // Calendar writes always wait for the owner; availability is a read.
                    (Some(payload), action != "availability")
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
            ("POST", "/v1/context/packet") => context::packet(
                &self.db,
                field(&v, "query")?,
                field(&v, "provider")?,
                Channel::Api,
                ts,
            ),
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
            ("GET", "/v1/brief") => Ok(json!({"paused":brief::paused(&self.state)?})),
            ("POST", "/v1/brief") => match field(&v, "action")? {
                "pause" => {
                    brief::set_paused(&self.state, true)?;
                    Ok(json!({"paused":true}))
                }
                "resume" => {
                    brief::set_paused(&self.state, false)?;
                    Ok(json!({"paused":false}))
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
                    Some(t) => json!({"task":task_json(&t)}),
                    None => json!({"task":null}),
                })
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
                if store(self.db.worker_complete(name, id, status, result, patch, ts))? {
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
            ("GET", "/v1/status" | "/v1/doctor") => {
                let alert: Option<i64> =
                    sql(self
                        .state
                        .query_row("select alert from bot", [], |r| r.get(0)))?;
                let doctor = local && path == "/v1/doctor";
                let provider_health = store(self.db.provider_health())?.map(|h| {
                    json!({"provider":h.provider,"state":h.state,"reason":h.reason,"updated_at":h.updated_at,"retry_at":h.retry_at,"quota_hits":h.quota_hits})
                });
                Ok(
                    json!({"android_probes":doctor.then(||jarvis_android::doctor(&self.platform)),"service_reachability":doctor.then(cloud::service_reachability),"provider_health":provider_health,"status":"ready","pin_alert":alert,"models":"offline","zone":zone().iana_name().unwrap_or("UTC"),"warning":"Digital recovery phrase copies are high-risk."}),
                )
            }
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
                match store(self.db.retrieve(input, &config, &Offline))? {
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
            ("GET", "/local/models") if local => Ok(json!({"active":[],"inference":"offline"})),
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
