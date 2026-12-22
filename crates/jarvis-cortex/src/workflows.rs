//! Durable typed workflow engine. Workflows are JSON/TOML data; there is no
//! script evaluation, no Node.js and no external dependency. Every step result
//! and the run cursor are persisted before the next step starts, so a restart
//! resumes safely without repeating completed steps.

use crate::CortexDb;
use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};

pub const MAX_STEPS: usize = 32;
pub const MAX_TRANSITIONS: usize = 128;
pub const STEP_TYPES: &[&str] = &[
    "memory_query",
    "graph_query",
    "agent",
    "condition",
    "filter",
    "wait",
    "approval",
    "notify",
    "transform",
    "mcp_call",
];

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct WorkflowDef {
    pub id: String,
    pub name: String,
    #[serde(default = "one")]
    pub version: u32,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub trigger: Trigger,
    pub steps: Vec<Step>,
}
fn one() -> u32 {
    1
}
#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Trigger {
    #[serde(default = "manual")]
    pub kind: String,
    #[serde(default)]
    pub every_seconds: Option<i64>,
    #[serde(default)]
    pub at_hour_utc: Option<u32>,
    #[serde(default)]
    pub event: Option<String>,
}
fn manual() -> String {
    "manual".into()
}
impl Default for Trigger {
    fn default() -> Self {
        Self {
            kind: manual(),
            every_seconds: None,
            at_hour_utc: None,
            event: None,
        }
    }
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct Step {
    pub id: String,
    #[serde(rename = "type")]
    pub kind: String,
    #[serde(default)]
    pub when: Option<String>,
    #[serde(default)]
    pub on_false: Option<String>,
    #[serde(default)]
    pub on_error: Option<String>,
    #[serde(default)]
    pub retries: u32,
    #[serde(flatten)]
    pub params: BTreeMap<String, Value>,
}

fn valid_id(s: &str, max: usize) -> bool {
    !s.is_empty()
        && s.len() <= max
        && s.bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_' || b == b'-')
}

impl WorkflowDef {
    pub fn parse_toml(text: &str) -> Result<Self, String> {
        let def: Self = toml::from_str(text).map_err(|e| format!("workflow parse: {e}"))?;
        def.validate()?;
        Ok(def)
    }
    pub fn parse_json(text: &str) -> Result<Self, String> {
        let def: Self = serde_json::from_str(text).map_err(|e| format!("workflow parse: {e}"))?;
        def.validate()?;
        Ok(def)
    }
    pub fn validate(&self) -> Result<(), String> {
        if !valid_id(&self.id, 64) {
            return Err("invalid workflow id".into());
        }
        if self.name.trim().is_empty() || self.name.len() > 128 {
            return Err("invalid workflow name".into());
        }
        if self.description.len() > 1024 {
            return Err("description too long".into());
        }
        if self.version == 0 || self.version > 1000 {
            return Err("invalid version".into());
        }
        if !matches!(self.trigger.kind.as_str(), "manual" | "schedule" | "event") {
            return Err("invalid trigger kind".into());
        }
        if self.trigger.kind == "schedule" {
            let every = self
                .trigger
                .every_seconds
                .is_some_and(|s| (60..=2_592_000).contains(&s));
            let hourly = self.trigger.at_hour_utc.is_some_and(|h| h <= 23);
            if every == hourly {
                return Err("schedule needs exactly one of every_seconds or at_hour_utc".into());
            }
        }
        if self.trigger.kind == "event"
            && self
                .trigger
                .event
                .as_deref()
                .is_none_or(|e| !valid_id(e, 64))
        {
            return Err("event trigger needs a valid event name".into());
        }
        if self.steps.is_empty() || self.steps.len() > MAX_STEPS {
            return Err("workflow needs 1..=32 steps".into());
        }
        let mut ids = BTreeSet::new();
        for s in &self.steps {
            if !valid_id(&s.id, 64) || !ids.insert(s.id.clone()) {
                return Err(format!("invalid or duplicate step id: {}", s.id));
            }
            if !STEP_TYPES.contains(&s.kind.as_str()) {
                return Err(format!("unknown step type: {}", s.kind));
            }
            if s.retries > 3 {
                return Err("retries must be 0..=3".into());
            }
            if s.params.len() > 12 {
                return Err("too many step parameters".into());
            }
            for (k, v) in &s.params {
                if k.len() > 64 || v.to_string().len() > 4096 {
                    return Err("step parameter too large".into());
                }
            }
        }
        for s in &self.steps {
            for target in [&s.on_false, &s.on_error].into_iter().flatten() {
                if !ids.contains(target) {
                    return Err(format!("branch target does not exist: {target}"));
                }
            }
            if s.kind == "condition" && s.params.get("expr").and_then(|v| v.as_str()).is_none() {
                return Err(format!("condition step {} needs expr", s.id));
            }
            if s.kind == "agent" && s.params.get("agent").and_then(|v| v.as_str()).is_none() {
                return Err(format!("agent step {} needs agent", s.id));
            }
            if s.kind == "mcp_call"
                && (s.params.get("server").and_then(|v| v.as_str()).is_none()
                    || s.params.get("tool").and_then(|v| v.as_str()).is_none())
            {
                return Err(format!("mcp_call step {} needs server and tool", s.id));
            }
            if s.kind == "wait"
                && !s
                    .params
                    .get("seconds")
                    .and_then(|v| v.as_i64())
                    .is_some_and(|x| (1..=2_592_000).contains(&x))
            {
                return Err(format!("wait step {} needs seconds", s.id));
            }
        }
        Ok(())
    }
}

pub trait WorkflowEnv {
    fn now(&self) -> i64;
    fn memory_query(&mut self, query: &str) -> Result<Value, String>;
    fn graph_query(&mut self, query: &str) -> Result<Value, String>;
    fn run_agent(&mut self, agent: &str, task: &str) -> Result<Value, String>;
    fn mcp_call(&mut self, server: &str, tool: &str, args: &Value) -> Result<Value, String>;
    fn notify(&mut self, text: &str) -> Result<(), String>;
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RunSummary {
    pub id: String,
    pub workflow_id: String,
    pub status: String,
    pub cursor: i64,
    pub approvals: i64,
    pub last_output: Option<Value>,
    pub error: Option<String>,
    pub next_due: Option<i64>,
    pub steps: Vec<Value>,
}

/// Store the example workflows if they are not present yet.
pub fn seed_defaults(db: &CortexDb, now: i64) -> Result<usize, String> {
    let mut added = 0;
    for text in DEFAULT_WORKFLOWS {
        let def = WorkflowDef::parse_toml(text)?;
        let exists: bool = db
            .conn
            .query_row(
                "select exists(select 1 from workflows where id=?)",
                [&def.id],
                |r| r.get(0),
            )
            .map_err(|e| e.to_string())?;
        if !exists {
            db.conn
                .execute(
                    "insert into workflows(id,version,definition,enabled,updated_at) values(?,?,?,1,?)",
                    params![def.id, def.version, text, now],
                )
                .map_err(|e| e.to_string())?;
            added += 1;
        }
    }
    Ok(added)
}

const DEFAULT_WORKFLOWS: &[&str] = &[
    include_str!("../workflows/morning_brief.toml"),
    include_str!("../workflows/evening_review.toml"),
    include_str!("../workflows/weekly_reflection.toml"),
    include_str!("../workflows/upcoming_deadline_check.toml"),
    include_str!("../workflows/project_progress_review.toml"),
    include_str!("../workflows/memory_consolidation.toml"),
    include_str!("../workflows/knowledge_graph_maintenance.toml"),
    include_str!("../workflows/system_health_check.toml"),
    include_str!("../workflows/research_digest.toml"),
];

pub fn list_workflows(db: &CortexDb) -> Result<Vec<Value>, String> {
    let mut stmt = db
        .conn
        .prepare("select id,version,definition,enabled from workflows order by id")
        .map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map([], |r| {
            Ok(json!({
                "id": r.get::<_, String>(0)?,
                "version": r.get::<_, i64>(1)?,
                "definition": r.get::<_, String>(2)?,
                "enabled": r.get::<_, i64>(3)? != 0,
            }))
        })
        .map_err(|e| e.to_string())?
        .collect::<rusqlite::Result<Vec<_>>>()
        .map_err(|e| e.to_string())?;
    Ok(rows)
}

pub fn load_workflow(db: &CortexDb, id: &str) -> Result<WorkflowDef, String> {
    let text: String = db
        .conn
        .query_row(
            "select definition from workflows where id=? and enabled=1",
            [id],
            |r| r.get(0),
        )
        .optional()
        .map_err(|e| e.to_string())?
        .ok_or_else(|| "workflow not found".to_string())?;
    if text.trim_start().starts_with('{') {
        WorkflowDef::parse_json(&text)
    } else {
        WorkflowDef::parse_toml(&text)
    }
}

pub fn save_workflow(db: &CortexDb, def: &WorkflowDef, now: i64) -> Result<(), String> {
    def.validate()?;
    let text = serde_json::to_string(def).map_err(|e| e.to_string())?;
    db.conn
        .execute(
            "insert into workflows(id,version,definition,enabled,updated_at) values(?,?,?,1,?)
             on conflict(id) do update set version=excluded.version,definition=excluded.definition,updated_at=excluded.updated_at",
            params![def.id, def.version, text, now],
        )
        .map_err(|e| e.to_string())?;
    Ok(())
}

fn next_run_id(db: &CortexDb) -> String {
    let seq = db.meta_i64("workflow.seq", 0) + 1;
    let _ = db.set_meta("workflow.seq", &seq.to_string());
    format!("run-{seq}")
}

fn render(template: &str, state: &Value) -> String {
    let input = state["input"].as_str().unwrap_or_default();
    let last = state["last"].clone();
    let last_s = match &last {
        Value::String(s) => s.clone(),
        Value::Null => String::new(),
        other => other.to_string(),
    };
    template
        .replace("{{input}}", input)
        .replace("{{last}}", &last_s)
}

fn eval_condition(expr: &str, state: &Value, db: &CortexDb, run_id: &str) -> bool {
    if let Some(key) = expr.strip_prefix("has:") {
        return state["vars"].get(key).is_some_and(|v| !v.is_null());
    }
    if let Some(key) = expr.strip_prefix("missing:") {
        return state["vars"].get(key).is_none_or(|v| v.is_null());
    }
    if let Some(rest) = expr.strip_prefix("equals:") {
        if let Some((key, expected)) = rest.split_once('=') {
            return state["vars"].get(key).and_then(|v| v.as_str()) == Some(expected);
        }
        return false;
    }
    if let Some(step) = expr
        .strip_prefix("step_ok:")
        .or_else(|| expr.strip_prefix("step_failed:"))
    {
        let want_ok = expr.starts_with("step_ok:");
        let status: Option<String> = db
            .conn
            .query_row(
                "select status from workflow_steps where run_id=? and step_id=? order by step_index desc limit 1",
                params![run_id, step],
                |r| r.get(0),
            )
            .optional()
            .ok()
            .flatten();
        return match status.as_deref() {
            Some("done") => want_ok,
            Some("failed") => !want_ok,
            _ => false,
        };
    }
    false
}

fn load_run(
    db: &CortexDb,
    run_id: &str,
) -> Result<(String, String, Value, usize, i64, String), String> {
    db.conn
        .query_row(
            "select workflow_id,status,state,cursor,approvals,coalesce(error,'') from workflow_runs where id=?",
            [run_id],
            |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    serde_json::from_str::<Value>(&r.get::<_, String>(2)?).unwrap_or_else(|_| json!({})),
                    r.get::<_, i64>(3)? as usize,
                    r.get::<_, i64>(4)?,
                    r.get::<_, String>(5)?,
                ))
            },
        )
        .optional()
        .map_err(|e| e.to_string())?
        .ok_or_else(|| "run not found".to_string())
}

#[allow(clippy::too_many_arguments)]
fn save_run(
    db: &CortexDb,
    run_id: &str,
    status: &str,
    state: &Value,
    cursor: usize,
    next_due: Option<i64>,
    error: Option<&str>,
    now: i64,
) -> Result<(), String> {
    db.conn
        .execute(
            "update workflow_runs set status=?,state=?,cursor=?,next_due=?,error=?,updated_at=? where id=?",
            params![status, state.to_string(), cursor as i64, next_due, error, now, run_id],
        )
        .map_err(|e| e.to_string())?;
    Ok(())
}

fn record_step(
    db: &CortexDb,
    run_id: &str,
    index: usize,
    step_id: &str,
    status: &str,
    output: &Value,
    now: i64,
) -> Result<(), String> {
    db.conn
        .execute(
            "insert into workflow_steps(run_id,step_index,step_id,status,output,finished_at) values(?,?,?,?,?,?)
             on conflict(run_id,step_index) do update set status=excluded.status,output=excluded.output,finished_at=excluded.finished_at",
            params![run_id, index as i64, step_id, status, output.to_string(), now],
        )
        .map_err(|e| e.to_string())?;
    Ok(())
}

fn step_done(db: &CortexDb, run_id: &str, index: usize) -> Option<(String, Value)> {
    db.conn
        .query_row(
            "select status,output from workflow_steps where run_id=? and step_index=?",
            params![run_id, index as i64],
            |r| {
                let status: String = r.get(0)?;
                let out: String = r
                    .get::<_, Option<String>>(1)?
                    .unwrap_or_else(|| "null".into());
                Ok((status, serde_json::from_str(&out).unwrap_or(Value::Null)))
            },
        )
        .optional()
        .ok()
        .flatten()
}

fn summary(db: &CortexDb, run_id: &str) -> Result<RunSummary, String> {
    let (workflow_id, status, state, cursor, approvals, error) = load_run(db, run_id)?;
    let next_due: Option<i64> = db
        .conn
        .query_row(
            "select next_due from workflow_runs where id=?",
            [run_id],
            |r| r.get(0),
        )
        .optional()
        .ok()
        .flatten()
        .flatten();
    let mut stmt = db
        .conn
        .prepare(
            "select step_id,status,output from workflow_steps where run_id=? order by step_index",
        )
        .map_err(|e| e.to_string())?;
    let steps = stmt
        .query_map([run_id], |r| {
            let out: Option<String> = r.get(2)?;
            Ok(json!({
                "step": r.get::<_, String>(0)?,
                "status": r.get::<_, String>(1)?,
                "output": out.and_then(|s| serde_json::from_str::<Value>(&s).ok()),
            }))
        })
        .map_err(|e| e.to_string())?
        .collect::<rusqlite::Result<Vec<_>>>()
        .map_err(|e| e.to_string())?;
    Ok(RunSummary {
        id: run_id.to_string(),
        workflow_id,
        status,
        cursor: cursor as i64,
        approvals,
        last_output: state.get("last").cloned().filter(|v| !v.is_null()),
        error: (!error.is_empty()).then_some(error),
        next_due,
        steps,
    })
}

/// Start a new run for a workflow. Returns the run id.
pub fn start_run(
    db: &CortexDb,
    workflow_id: &str,
    input: &str,
    now: i64,
) -> Result<String, String> {
    // Validate the definition before creating state.
    let _ = load_workflow(db, workflow_id)?;
    let id = next_run_id(db);
    let state = json!({"input": input, "vars": {}, "last": Value::Null});
    db.conn
        .execute(
            "insert into workflow_runs(id,workflow_id,status,input,state,cursor,created_at,updated_at) values(?,?,?,?,?,?,?,?)",
            params![id, workflow_id, "created", input, state.to_string(), 0i64, now, now],
        )
        .map_err(|e| e.to_string())?;
    Ok(id)
}

/// Execute (or resume) a run until it finishes, waits for a delay or waits
/// for owner approval. `decision` provides the owner's answer to an approval
/// checkpoint (`Some(true)` approves, `Some(false)` refuses).
pub fn execute_run(
    db: &CortexDb,
    run_id: &str,
    decision: Option<bool>,
    env: &mut dyn WorkflowEnv,
) -> Result<RunSummary, String> {
    let (workflow_id, mut status, mut state, mut cursor, _approvals, _) = load_run(db, run_id)?;
    let now = env.now();
    if matches!(status.as_str(), "done" | "failed" | "cancelled") {
        return summary(db, run_id);
    }
    let def = load_workflow(db, &workflow_id)?;
    let index_of = |id: &str| def.steps.iter().position(|s| s.id == id);
    if status == "waiting" {
        let due: Option<Option<i64>> = db
            .conn
            .query_row(
                "select next_due from workflow_runs where id=?",
                [run_id],
                |r| r.get(0),
            )
            .optional()
            .map_err(|e| e.to_string())?;
        if due.flatten().is_some_and(|d| d > now) {
            return summary(db, run_id);
        }
    }
    if status == "waiting_approval" {
        match decision {
            None => return summary(db, run_id),
            Some(false) => {
                save_run(
                    db,
                    run_id,
                    "failed",
                    &state,
                    cursor,
                    None,
                    Some("approval refused"),
                    now,
                )?;
                return summary(db, run_id);
            }
            Some(true) => {
                // The approval step at `cursor` is now satisfied.
                if let Some(step) = def.steps.get(cursor) {
                    if step.kind == "approval" {
                        record_step(
                            db,
                            run_id,
                            cursor,
                            &step.id,
                            "done",
                            &json!({"approved": true}),
                            now,
                        )?;
                        state["last"] = json!({"approved": true});
                        cursor += 1;
                    }
                }
                db.conn
                    .execute(
                        "update workflow_runs set approvals=approvals+1 where id=?",
                        [run_id],
                    )
                    .map_err(|e| e.to_string())?;
            }
        }
    }
    status = "running".into();
    save_run(db, run_id, &status, &state, cursor, None, None, now)?;
    let mut transitions = 0usize;
    while cursor < def.steps.len() {
        transitions += 1;
        if transitions > MAX_TRANSITIONS {
            save_run(
                db,
                run_id,
                "failed",
                &state,
                cursor,
                None,
                Some("step transition limit"),
                now,
            )?;
            return summary(db, run_id);
        }
        let step = &def.steps[cursor];
        if let Some((prev_status, prev_out)) = step_done(db, run_id, cursor) {
            if matches!(prev_status.as_str(), "done" | "skipped") {
                state["last"] = prev_out;
                if prev_status == "done" {
                    state["vars"][&step.id] =
                        serde_json::from_str(&state["results"][&step.id].to_string())
                            .unwrap_or(Value::Null);
                }
                cursor += 1;
                save_run(db, run_id, &status, &state, cursor, None, None, env.now())?;
                continue;
            }
        }
        // Conditional branch guard.
        if let Some(cond) = &step.when {
            if !eval_condition(cond, &state, db, run_id) {
                record_step(
                    db,
                    run_id,
                    cursor,
                    &step.id,
                    "skipped",
                    &json!({"when": cond}),
                    env.now(),
                )?;
                match &step.on_false {
                    Some(target) => cursor = index_of(target).ok_or("branch target missing")?,
                    None => cursor += 1,
                }
                save_run(db, run_id, &status, &state, cursor, None, None, env.now())?;
                continue;
            }
        }
        let p = &step.params;
        let str_param = |k: &str| p.get(k).and_then(|v| v.as_str()).map(|s| s.to_string());
        let outcome: Result<Value, String> = match step.kind.as_str() {
            "memory_query" => {
                let q = str_param("query")
                    .map(|q| render(&q, &state))
                    .unwrap_or_else(|| state["input"].as_str().unwrap_or("").to_string());
                if q.trim().is_empty() {
                    Err("empty memory query".into())
                } else {
                    env.memory_query(&q)
                }
            }
            "graph_query" => {
                let q = str_param("query")
                    .map(|q| render(&q, &state))
                    .unwrap_or_else(|| state["input"].as_str().unwrap_or("").to_string());
                if q.trim().is_empty() {
                    Err("empty graph query".into())
                } else {
                    env.graph_query(&q)
                }
            }
            "agent" => {
                let agent = str_param("agent").ok_or("agent step needs agent")?;
                let task = str_param("task")
                    .map(|t| render(&t, &state))
                    .unwrap_or_else(|| state["input"].as_str().unwrap_or("").to_string());
                let attempts = step.retries + 1;
                let mut last = Err("not run".to_string());
                for _ in 0..attempts {
                    last = env.run_agent(&agent, &task);
                    if last.is_ok() {
                        break;
                    }
                }
                last
            }
            "mcp_call" => {
                let server = str_param("server").ok_or("mcp_call needs server")?;
                let tool = str_param("tool").ok_or("mcp_call needs tool")?;
                let args = p.get("args").cloned().unwrap_or_else(|| json!({}));
                env.mcp_call(&server, &tool, &args)
            }
            "transform" => {
                let op = str_param("op").unwrap_or_else(|| "set".into());
                match op.as_str() {
                    "set" => {
                        let key = str_param("key").ok_or("transform set needs key")?;
                        let value = p.get("value").cloned().unwrap_or(Value::Null);
                        state["vars"][&key] = value.clone();
                        Ok(value)
                    }
                    "pick" => {
                        let key = str_param("key").ok_or("transform pick needs key")?;
                        Ok(state["last"].get(&key).cloned().unwrap_or(Value::Null))
                    }
                    "count" => {
                        let n = match &state["last"] {
                            Value::Array(a) => a.len(),
                            Value::Object(o) => o.len(),
                            Value::String(s) => s.lines().count(),
                            _ => 0,
                        };
                        Ok(json!(n))
                    }
                    "join" => {
                        let sep = str_param("sep").unwrap_or_else(|| "\n".into());
                        let text = match &state["last"] {
                            Value::Array(a) => a
                                .iter()
                                .map(|v| {
                                    v.as_str()
                                        .map(|s| s.to_string())
                                        .unwrap_or_else(|| v.to_string())
                                })
                                .collect::<Vec<_>>()
                                .join(&sep),
                            Value::String(s) => s.clone(),
                            other => other.to_string(),
                        };
                        Ok(json!(text))
                    }
                    _ => Err("unknown transform op".into()),
                }
            }
            "filter" => {
                let needle = str_param("contains").unwrap_or_default().to_lowercase();
                let filtered = match &state["last"] {
                    Value::Array(a) => Value::Array(
                        a.iter()
                            .filter(|v| v.to_string().to_lowercase().contains(&needle))
                            .cloned()
                            .collect(),
                    ),
                    Value::String(s) => Value::String(
                        s.lines()
                            .filter(|l| l.to_lowercase().contains(&needle))
                            .collect::<Vec<_>>()
                            .join("\n"),
                    ),
                    other => other.clone(),
                };
                Ok(filtered)
            }
            "condition" => {
                let expr = str_param("expr").ok_or("condition needs expr")?;
                let ok = eval_condition(&expr, &state, db, run_id);
                record_step(
                    db,
                    run_id,
                    cursor,
                    &step.id,
                    "done",
                    &json!({"result": ok}),
                    env.now(),
                )?;
                state["vars"][&step.id] = json!(ok);
                if !ok {
                    match &step.on_false {
                        Some(target) => {
                            state["last"] = json!({"result": false});
                            cursor = index_of(target).ok_or("branch target missing")?;
                            save_run(db, run_id, &status, &state, cursor, None, None, env.now())?;
                            continue;
                        }
                        None => {
                            state["last"] = json!({"result": false});
                            cursor += 1;
                            save_run(db, run_id, &status, &state, cursor, None, None, env.now())?;
                            continue;
                        }
                    }
                }
                Ok(json!({"result": true}))
            }
            "wait" => {
                let secs = p
                    .get("seconds")
                    .and_then(|v| v.as_i64())
                    .unwrap_or(60)
                    .clamp(1, 2_592_000);
                record_step(
                    db,
                    run_id,
                    cursor,
                    &step.id,
                    "done",
                    &json!({"waited_seconds": secs}),
                    env.now(),
                )?;
                state["last"] = json!({"waited_seconds": secs});
                let due = env.now() + secs;
                save_run(
                    db,
                    run_id,
                    "waiting",
                    &state,
                    cursor + 1,
                    Some(due),
                    None,
                    env.now(),
                )?;
                return summary(db, run_id);
            }
            "approval" => {
                save_run(
                    db,
                    run_id,
                    "waiting_approval",
                    &state,
                    cursor,
                    None,
                    None,
                    env.now(),
                )?;
                return summary(db, run_id);
            }
            "notify" => {
                let text = str_param("text")
                    .map(|t| render(&t, &state))
                    .unwrap_or_else(|| state["last"].to_string());
                let text: String = text.chars().take(1024).collect();
                env.notify(&text)?;
                Ok(json!({"notified": true}))
            }
            other => Err(format!("unknown step type {other}")),
        };
        match outcome {
            Ok(output) => {
                record_step(db, run_id, cursor, &step.id, "done", &output, env.now())?;
                state["last"] = output.clone();
                state["vars"][&step.id] = output.clone();
                state["results"][&step.id] = output;
                cursor += 1;
                save_run(db, run_id, &status, &state, cursor, None, None, env.now())?;
            }
            Err(e) => {
                record_step(
                    db,
                    run_id,
                    cursor,
                    &step.id,
                    "failed",
                    &json!({"error": e}),
                    env.now(),
                )?;
                match &step.on_error {
                    Some(target) => {
                        cursor = index_of(target).ok_or("branch target missing")?;
                        save_run(
                            db,
                            run_id,
                            &status,
                            &state,
                            cursor,
                            None,
                            Some(&e),
                            env.now(),
                        )?;
                    }
                    None => {
                        save_run(
                            db,
                            run_id,
                            "failed",
                            &state,
                            cursor,
                            None,
                            Some(&e),
                            env.now(),
                        )?;
                        return summary(db, run_id);
                    }
                }
            }
        }
    }
    save_run(db, run_id, "done", &state, cursor, None, None, env.now())?;
    summary(db, run_id)
}

pub fn start_and_run(
    db: &CortexDb,
    workflow_id: &str,
    input: &str,
    env: &mut dyn WorkflowEnv,
) -> Result<RunSummary, String> {
    let now = env.now();
    let id = start_run(db, workflow_id, input, now)?;
    execute_run(db, &id, None, env)
}

pub fn cancel_run(db: &CortexDb, run_id: &str, now: i64) -> Result<(), String> {
    db.conn
        .execute(
            "update workflow_runs set status='cancelled',updated_at=? where id=? and status not in ('done','failed','cancelled')",
            params![now, run_id],
        )
        .map_err(|e| e.to_string())?;
    Ok(())
}

pub fn list_runs(db: &CortexDb, limit: i64) -> Result<Vec<Value>, String> {
    let mut stmt = db
        .conn
        .prepare("select id,workflow_id,status,cursor,created_at,updated_at,next_due,error from workflow_runs order by created_at desc, id desc limit ?")
        .map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map([limit.clamp(1, 200)], |r| {
            Ok(json!({
                "id": r.get::<_, String>(0)?,
                "workflow_id": r.get::<_, String>(1)?,
                "status": r.get::<_, String>(2)?,
                "cursor": r.get::<_, i64>(3)?,
                "created_at": r.get::<_, i64>(4)?,
                "updated_at": r.get::<_, i64>(5)?,
                "next_due": r.get::<_, Option<i64>>(6)?,
                "error": r.get::<_, Option<String>>(7)?,
            }))
        })
        .map_err(|e| e.to_string())?
        .collect::<rusqlite::Result<Vec<_>>>()
        .map_err(|e| e.to_string())?;
    Ok(rows)
}

/// Recover runs that were `running` when the process stopped, resume runs
/// whose wait expired, and start scheduled workflows that are due.
pub fn tick(db: &CortexDb, env: &mut dyn WorkflowEnv) -> Result<Value, String> {
    let now = env.now();
    // Interrupted runs become paused, then resume from their durable cursor.
    let interrupted: Vec<String> = {
        let mut stmt = db
            .conn
            .prepare("select id from workflow_runs where status='running'")
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map([], |r| r.get::<_, String>(0))
            .map_err(|e| e.to_string())?
            .collect::<rusqlite::Result<Vec<_>>>()
            .map_err(|e| e.to_string())?;
        rows
    };
    let mut recovered = 0usize;
    for id in &interrupted {
        db.conn
            .execute("update workflow_runs set status='paused' where id=?", [id])
            .map_err(|e| e.to_string())?;
        let _ = execute_run(db, id, None, env)?;
        recovered += 1;
    }
    // Waiting runs whose delay elapsed.
    let waiting: Vec<String> = {
        let mut stmt = db
            .conn
            .prepare("select id from workflow_runs where status='waiting' and next_due is not null and next_due<=? order by next_due limit 32")
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map([now], |r| r.get::<_, String>(0))
            .map_err(|e| e.to_string())?
            .collect::<rusqlite::Result<Vec<_>>>()
            .map_err(|e| e.to_string())?;
        rows
    };
    let mut resumed = 0usize;
    for id in waiting {
        let _ = execute_run(db, &id, None, env)?;
        resumed += 1;
    }
    // Scheduled triggers.
    let mut started = 0usize;
    let workflows = list_workflows(db)?;
    for w in workflows {
        if w["enabled"].as_bool() != Some(true) {
            continue;
        }
        let Ok(def) = WorkflowDef::parse_toml(w["definition"].as_str().unwrap_or("")) else {
            continue;
        };
        if def.trigger.kind != "schedule" {
            continue;
        }
        let key = format!("schedule.next.{}", def.id);
        let next = db.meta_i64(&key, -1);
        if next < 0 {
            if let Some(due) = next_schedule(&def.trigger, now, false) {
                db.set_meta(&key, &due.to_string())?;
            }
            continue;
        }
        if now >= next {
            let id = start_run(db, &def.id, "scheduled", now)?;
            let _ = execute_run(db, &id, None, env)?;
            if let Some(due) = next_schedule(&def.trigger, now, true) {
                db.set_meta(&key, &due.to_string())?;
            }
            started += 1;
        }
    }
    Ok(json!({"recovered": recovered, "resumed": resumed, "scheduled_started": started}))
}

fn next_schedule(trigger: &Trigger, now: i64, after_fire: bool) -> Option<i64> {
    if let Some(every) = trigger.every_seconds {
        return Some(now + every);
    }
    let hour = trigger.at_hour_utc? as i64;
    let day = now.div_euclid(86400) * 86400;
    let mut due = day + hour * 3600;
    if after_fire || due <= now {
        due += 86400;
    }
    Some(due)
}

/// Start runs for workflows subscribed to an event.
pub fn trigger_event(
    db: &CortexDb,
    event: &str,
    input: &str,
    env: &mut dyn WorkflowEnv,
) -> Result<Vec<String>, String> {
    let mut runs = vec![];
    for w in list_workflows(db)? {
        if w["enabled"].as_bool() != Some(true) {
            continue;
        }
        let Ok(def) = WorkflowDef::parse_toml(w["definition"].as_str().unwrap_or("")) else {
            continue;
        };
        if def.trigger.kind == "event" && def.trigger.event.as_deref() == Some(event) {
            let id = start_run(db, &def.id, input, env.now())?;
            let _ = execute_run(db, &id, None, env)?;
            runs.push(id);
        }
    }
    Ok(runs)
}
