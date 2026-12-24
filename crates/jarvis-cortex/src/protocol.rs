//! Typed Cortex operation protocol, runtime dispatch and peer client.
//!
//! Envelopes carry a protocol version, a request id and a logical operation
//! name from the fixed allowlist in `jarvis-services`. Requests are idempotent
//! by request id, stale responses are rejected, heavy operations are admitted
//! through the resource governor and no operation executes shell commands or
//! arbitrary code.

use crate::context::{self, allowed_privacy, ContextPacket};
use crate::resources::{Budgets, HeavyGate, Profile, ResourceState};
use crate::workflows::{self, WorkflowEnv};
use crate::{sync, CortexDb, PROTOCOL_VERSION};
use jarvis_core::System;
use jarvis_graph::Graph;
use jarvis_services::cluster::{Peer, CORTEX_OPS};
use jarvis_storage::retrieval::{Answer, Channel, Config, FakeEmbedder};
use jarvis_storage::Store;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::BTreeSet;
use std::sync::Mutex;

pub const MAX_REQUEST_BYTES: usize = 1 << 20;
pub const MAX_RESPONSE_BYTES: usize = 512 * 1024;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Envelope {
    pub protocol: u8,
    pub request_id: String,
    pub op: String,
    #[serde(default)]
    pub payload: Value,
}

/// Application callbacks the Cortex runtime needs from its host. The host
/// owns model providers, approvals and notification delivery; Cortex never
/// selects authorization or executes writes on its own.
pub trait CortexHost {
    fn now(&self) -> i64;
    fn embed(&mut self, _text: &str) -> Result<Vec<u8>, String> {
        Err("no embedding provider configured".into())
    }
    fn run_agent(&mut self, _agent: &str, _task: &str) -> Result<Value, String> {
        Err("no agent model configured".into())
    }
    fn mcp_call(&mut self, _server: &str, _tool: &str, _args: &Value) -> Result<Value, String> {
        Err("mcp tools are not configured".into())
    }
    fn notify(&mut self, _text: &str) -> Result<(), String> {
        Ok(())
    }
}

/// Deterministic host used for health, sync, graph queries and local tests.
pub struct DefaultHost {
    pub now: i64,
}
impl CortexHost for DefaultHost {
    fn now(&self) -> i64 {
        self.now
    }
}

fn fnv(s: &str) -> String {
    let mut h: u64 = 0xcbf29ce484222325;
    for b in s.bytes() {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x100000001b3);
    }
    format!("{h:016x}")
}
fn hex(bytes: &[u8]) -> String {
    let mut s = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        s.push_str(&format!("{b:02x}"));
    }
    s
}
fn valid_request_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 128
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.' | b':'))
}

pub struct CortexRuntime {
    pub db: CortexDb,
    pub graph: Graph,
    pub budgets: Budgets,
    pub gate: HeavyGate,
    cancelled: Mutex<BTreeSet<String>>,
}

struct ErrCode {
    code: &'static str,
    message: String,
}
fn err<T>(code: &'static str, message: impl Into<String>) -> Result<T, ErrCode> {
    Err(ErrCode {
        code,
        message: message.into(),
    })
}

impl CortexRuntime {
    pub fn open(db_path: &str, graph_path: &str) -> Result<Self, String> {
        let db = CortexDb::open(db_path)?;
        let graph = Graph::open(graph_path).map_err(|e| format!("{e:?}"))?;
        let budgets = Budgets::default();
        budgets.validate()?;
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs() as i64)
            .unwrap_or(0);
        workflows::seed_defaults(&db, now)?;
        Ok(Self {
            db,
            graph,
            budgets,
            gate: HeavyGate::default(),
            cancelled: Mutex::new(BTreeSet::new()),
        })
    }

    pub fn is_cancelled(&self, key: &str) -> bool {
        self.cancelled
            .lock()
            .map(|c| c.contains(key))
            .unwrap_or(false)
    }

    fn resource_state(&self) -> ResourceState {
        ResourceState::evaluate(
            &System::new(Default::default()),
            Profile::Balanced,
            self.budgets.reserve_mb,
        )
    }

    /// Handle one framed request and return one framed response. Errors are
    /// returned as protocol responses, never as panics or process exits.
    pub fn dispatch(
        &mut self,
        store: Option<&Store>,
        raw: &[u8],
        host: &mut dyn CortexHost,
    ) -> Vec<u8> {
        let now = host.now();
        let request_id = serde_json::from_slice::<Value>(raw)
            .ok()
            .and_then(|v| v["request_id"].as_str().map(|s| s.to_string()))
            .filter(|s| valid_request_id(s))
            .unwrap_or_else(|| "invalid".into());
        let response = match self.handle(store, raw, host, now) {
            Ok(result) => {
                json!({"protocol": PROTOCOL_VERSION, "request_id": request_id, "ok": true, "result": result})
            }
            Err(ErrCode { code, message }) => json!({
                "protocol": PROTOCOL_VERSION, "request_id": request_id, "ok": false,
                "code": code, "error": message.chars().take(512).collect::<String>()
            }),
        };
        let bytes = serde_json::to_vec(&response).unwrap_or_else(|_| {
            b"{\"protocol\":1,\"request_id\":\"invalid\",\"ok\":false,\"code\":\"internal\",\"error\":\"encoding\"}".to_vec()
        });
        if bytes.len() > MAX_RESPONSE_BYTES {
            return serde_json::to_vec(&json!({
                "protocol": PROTOCOL_VERSION, "request_id": request_id, "ok": false,
                "code": "too_large", "error": "response exceeds bound"
            }))
            .unwrap_or_default();
        }
        bytes
    }

    fn handle(
        &mut self,
        store: Option<&Store>,
        raw: &[u8],
        host: &mut dyn CortexHost,
        now: i64,
    ) -> Result<Value, ErrCode> {
        if raw.is_empty() || raw.len() > MAX_REQUEST_BYTES {
            return err("invalid_request", "request size out of bounds");
        }
        let env: Envelope = serde_json::from_slice(raw).map_err(|_| ErrCode {
            code: "invalid_request",
            message: "malformed envelope".into(),
        })?;
        if !valid_request_id(&env.request_id) {
            return err("invalid_request", "invalid request_id");
        }
        if env.protocol != PROTOCOL_VERSION {
            return err(
                "protocol_mismatch",
                format!("supported protocol versions: [{PROTOCOL_VERSION}]"),
            );
        }
        if !CORTEX_OPS.contains(&env.op.as_str()) {
            return err("invalid_request", "unknown operation");
        }
        let payload_hash = fnv(&serde_json::to_string(&env.payload).unwrap_or_default());
        if let Some(cached) = self.db.replay(&env.request_id, &env.op, &payload_hash, now) {
            return serde_json::from_str(&cached).map_err(|_| ErrCode {
                code: "internal",
                message: "cached response".into(),
            });
        }
        // Cancellation is handled before any heavy admission.
        if env.op == "agent.cancel" {
            let id = env.payload["execution_id"]
                .as_str()
                .or_else(|| env.payload["request_id"].as_str())
                .ok_or(ErrCode {
                    code: "invalid_request",
                    message: "execution_id required".into(),
                })?;
            if id.is_empty() || id.len() > 128 {
                return err("invalid_request", "invalid execution_id");
            }
            if let Ok(mut c) = self.cancelled.lock() {
                c.insert(id.to_string());
                if c.len() > 512 {
                    c.clear();
                }
            }
            let result = json!({"cancelled": id, "request_id": env.request_id});
            self.db
                .record_operation(
                    &env.request_id,
                    &env.op,
                    &payload_hash,
                    &result.to_string(),
                    now,
                )
                .map_err(|e| ErrCode {
                    code: "internal",
                    message: e,
                })?;
            return Ok(result);
        }
        let heavy_need_mb: Option<u64> = match env.op.as_str() {
            "agent.execute" => Some(120),
            "graph.sync" => Some(64),
            "workflow.execute" => Some(64),
            "embedding.generate" => Some(32),
            _ => None,
        };
        let _permit = if let Some(need) = heavy_need_mb {
            let state = self.resource_state();
            if !state.allow_heavy(need) {
                return err("busy", "resource pressure: heavy work deferred");
            }
            match self.gate.try_acquire(state.heavy_slots()) {
                Some(p) => Some(p),
                None => return err("busy", "another heavy task is running"),
            }
        } else {
            None
        };
        let result = self.dispatch_op(&env, store, host, now)?;
        let serialized = result.to_string();
        if serialized.len() > MAX_RESPONSE_BYTES {
            return err("too_large", "result exceeds bound");
        }
        self.db
            .record_operation(&env.request_id, &env.op, &payload_hash, &serialized, now)
            .map_err(|e| ErrCode {
                code: "internal",
                message: e,
            })?;
        Ok(result)
    }

    fn dispatch_op(
        &mut self,
        env: &Envelope,
        store: Option<&Store>,
        host: &mut dyn CortexHost,
        now: i64,
    ) -> Result<Value, ErrCode> {
        let p = &env.payload;
        match env.op.as_str() {
            "cluster.health" => {
                let state = self.resource_state();
                let stats = self.graph.stats().map_err(|e| ErrCode {
                    code: "unavailable",
                    message: format!("graph {e:?}"),
                })?;
                Ok(json!({
                    "status": "ok",
                    "role": "cortex",
                    "protocol": PROTOCOL_VERSION,
                    "now": now,
                    "resources": {
                        "profile": state.effective.as_str(),
                        "configured_profile": state.configured.as_str(),
                        "available_kb": state.available_kb,
                        "headroom_kb": state.headroom_kb(),
                        "reserve_mb": state.reserve_mb,
                        "battery": state.battery,
                        "charging": state.charging,
                        "temp_deci_c": state.temp_deci_c,
                        "heavy_active": self.gate.active(),
                    },
                    "budgets": self.budgets,
                    "graph": stats,
                    "sync": {
                        "cursor": self.db.meta_i64("sync.cursor", 0),
                        "last_at": self.db.meta_i64("sync.last_at", 0),
                        "rebuilt_at": self.db.meta_i64("sync.rebuilt_at", 0),
                    },
                    "agents": jarvis_agents::AgentSet::builtin().ids(),
                    "workflows": workflows::list_workflows(&self.db)
                        .map(|w| w.len())
                        .unwrap_or(0),
                }))
            }
            "cluster.capabilities" => Ok(json!({
                "protocols": [PROTOCOL_VERSION],
                "operations": CORTEX_OPS,
                "agents": jarvis_agents::AgentSet::builtin().summaries(),
                "workflows": workflows::list_workflows(&self.db).unwrap_or_default(),
                "limits": self.budgets,
                "max_request_bytes": MAX_REQUEST_BYTES,
                "max_response_bytes": MAX_RESPONSE_BYTES,
                "privacy": {
                    "vault": "never synchronized, never in prompts",
                    "cloud": "only public/internal graph records unless the owner authorizes more",
                    "default_graph_depth": self.budgets.graph_depth,
                    "max_graph_depth": jarvis_graph::MAX_DEPTH,
                    "heavy_concurrency": self.budgets.heavy_concurrency,
                }
            })),
            "graph.query" => {
                let q = p["query"]
                    .as_str()
                    .map(|s| s.trim().to_string())
                    .filter(|s| !s.is_empty() && s.len() <= 1024)
                    .ok_or(ErrCode {
                        code: "invalid_request",
                        message: "query required".into(),
                    })?;
                let provider = p["provider"].as_str().unwrap_or("local");
                if p.get("hybrid").and_then(|v| v.as_bool()) == Some(true) {
                    let store = store.ok_or(ErrCode {
                        code: "unavailable",
                        message: "canonical store unavailable".into(),
                    })?;
                    if p.get("cloud_authorized").and_then(|v| v.as_bool()) == Some(true)
                        && provider == "local"
                    {
                        return err(
                            "invalid_request",
                            "cloud_authorized only applies to cloud providers",
                        );
                    }
                    let budget = p["budget_chars"].as_u64().unwrap_or(4000) as usize;
                    let cloud_authorized = p["cloud_authorized"].as_bool().unwrap_or(false);
                    return ContextPacket::build_with_policy(
                        store,
                        Some(&self.graph),
                        &q,
                        provider,
                        now,
                        &FakeEmbedder,
                        budget,
                        cloud_authorized,
                    )
                    .map_err(|m| {
                        let code = if m.starts_with("denied") {
                            "denied"
                        } else {
                            "invalid_request"
                        };
                        ErrCode { code, message: m }
                    });
                }
                graph_query(&self.graph, &q, provider, now).map_err(|m| ErrCode {
                    code: "invalid_request",
                    message: m,
                })
            }
            "graph.expand" => {
                let entity_id = p["entity_id"]
                    .as_i64()
                    .filter(|id| *id > 0)
                    .ok_or(ErrCode {
                        code: "invalid_request",
                        message: "entity_id required".into(),
                    })?;
                let depth = p["depth"]
                    .as_u64()
                    .unwrap_or(self.budgets.graph_depth as u64)
                    .clamp(1, jarvis_graph::MAX_DEPTH as u64) as usize;
                let path = self
                    .graph
                    .neighbors(entity_id, depth, now)
                    .map_err(|e| match e {
                        jarvis_graph::Error::Invalid => ErrCode {
                            code: "not_found",
                            message: "entity not found".into(),
                        },
                        other => ErrCode {
                            code: "unavailable",
                            message: format!("graph {other:?}"),
                        },
                    })?;
                let mut edges = vec![];
                for rel in path.edges.iter().take(32) {
                    let evidence = self
                        .graph
                        .evidence_for(rel.id)
                        .map(|ev| ev.into_iter().take(4).map(|e| json!({"source_record_id": e.source_record_id, "source_revision": e.source_revision})).collect::<Vec<_>>())
                        .unwrap_or_default();
                    edges.push(json!({
                        "relationship_id": rel.id,
                        "subject_id": rel.subject_id,
                        "predicate": rel.predicate,
                        "object_id": rel.object_id,
                        "object_value": rel.object_value,
                        "confirmation": rel.confirmation,
                        "confidence": rel.confidence,
                        "valid_from": rel.valid_from,
                        "valid_until": rel.valid_until,
                        "source_record_id": rel.source_record_id,
                        "evidence": evidence,
                    }));
                }
                Ok(json!({
                    "entity_id": entity_id,
                    "depth": depth,
                    "entities": path.entities,
                    "edges": edges,
                }))
            }
            "graph.rebuild" => {
                // Clear derived graph state so the paired primary can replay
                // every canonical change from cursor zero. Canonical data is
                // never stored here and is never touched.
                self.graph.clear().map_err(|e| ErrCode {
                    code: "unavailable",
                    message: format!("graph {e:?}"),
                })?;
                self.db.set_meta("sync.cursor", "0").map_err(|m| ErrCode {
                    code: "unavailable",
                    message: m,
                })?;
                self.db
                    .set_meta("sync.rebuilt_at", &now.to_string())
                    .map_err(|m| ErrCode {
                        code: "unavailable",
                        message: m,
                    })?;
                Ok(json!({"rebuilt": true, "cursor": 0}))
            }
            "graph.sync" => {
                if let Some(records) = p.get("records").and_then(|v| v.as_array()) {
                    let mut parsed = Vec::with_capacity(records.len());
                    for r in records {
                        let (
                            Some(seq),
                            Some(revision),
                            Some(source_table),
                            Some(source_id),
                            Some(row_id),
                            Some(op),
                            Some(ts),
                            Some(kind),
                        ) = (
                            r["seq"].as_i64(),
                            r["revision"].as_i64(),
                            r["source_table"].as_str(),
                            r["source_id"].as_str(),
                            r["row_id"].as_i64(),
                            r["op"].as_str(),
                            r["ts"].as_i64(),
                            r["kind"].as_str(),
                        )
                        else {
                            return err("invalid_request", "invalid canonical record");
                        };
                        parsed.push(jarvis_storage::CanonicalRecord {
                            seq,
                            revision,
                            source_table: source_table.to_string(),
                            source_id: source_id.to_string(),
                            row_id,
                            op: op.to_string(),
                            ts,
                            kind: kind.to_string(),
                            payload: r["payload"].clone(),
                        });
                    }
                    let report = sync::apply_records(
                        &mut self.graph,
                        &self.db,
                        &parsed,
                        p["fingerprint"].as_str(),
                        now,
                    )
                    .map_err(|m| ErrCode {
                        code: "unavailable",
                        message: m,
                    })?;
                    return serde_json::to_value(report).map_err(|e| ErrCode {
                        code: "internal",
                        message: e.to_string(),
                    });
                }
                let store = store.ok_or(ErrCode {
                    code: "unavailable",
                    message: "canonical store unavailable".into(),
                })?;
                let batch = p["batch"]
                    .as_u64()
                    .unwrap_or(self.budgets.batch as u64)
                    .clamp(1, 500) as usize;
                let report = if p["rebuild"].as_bool() == Some(true) {
                    sync::rebuild(store, &mut self.graph, &self.db, now, batch)
                } else {
                    sync::sync_all(store, &mut self.graph, &self.db, now, batch)
                }
                .map_err(|m| ErrCode {
                    code: "unavailable",
                    message: m,
                })?;
                serde_json::to_value(report).map_err(|e| ErrCode {
                    code: "internal",
                    message: e.to_string(),
                })
            }
            "memory.extract" => {
                let mut texts: Vec<String> = vec![];
                if let Some(text) = p["text"].as_str() {
                    if text.len() > 65_536 {
                        return err("invalid_request", "text too large");
                    }
                    texts.push(text.to_string());
                } else if let Some(store) = store {
                    for (_, text) in store.cortex_recent_text(20).map_err(|e| ErrCode {
                        code: "unavailable",
                        message: format!("{e:?}"),
                    })? {
                        texts.push(text);
                    }
                } else {
                    return err("invalid_request", "text or canonical store required");
                }
                let mut proposals = vec![];
                for text in texts {
                    for mut proposal in context::extract_from_text(&text) {
                        proposal.requires_confirmation = true;
                        proposals.push(proposal);
                    }
                    if proposals.len() >= 64 {
                        break;
                    }
                }
                Ok(json!({
                    "method": "deterministic",
                    "persisted": false,
                    "note": "proposals only; trusted application logic controls persistence",
                    "proposals": proposals,
                }))
            }
            "memory.enrich" => {
                let entity_id = p["entity_id"]
                    .as_i64()
                    .filter(|id| *id > 0)
                    .ok_or(ErrCode {
                        code: "invalid_request",
                        message: "entity_id required".into(),
                    })?;
                let entity = self
                    .graph
                    .entity(entity_id)
                    .map_err(|e| ErrCode {
                        code: "unavailable",
                        message: format!("graph {e:?}"),
                    })?
                    .ok_or(ErrCode {
                        code: "not_found",
                        message: "entity not found".into(),
                    })?;
                let path = self
                    .graph
                    .neighbors(entity_id, 1, now)
                    .map_err(|e| ErrCode {
                        code: "unavailable",
                        message: format!("graph {e:?}"),
                    })?;
                let mut suggestions = vec![];
                for rel in path.edges.iter().take(16) {
                    let evidence = self
                        .graph
                        .evidence_for(rel.id)
                        .map(|v| v.len())
                        .unwrap_or(0);
                    suggestions.push(json!({
                        "relationship_id": rel.id,
                        "predicate": rel.predicate,
                        "object_value": rel.object_value,
                        "object_id": rel.object_id,
                        "confirmation": rel.confirmation,
                        "evidence_count": evidence,
                    }));
                }
                if let Some(store) = store {
                    for fact in store.cortex_live_facts(100).map_err(|e| ErrCode {
                        code: "unavailable",
                        message: format!("{e:?}"),
                    })? {
                        if fact.subject.eq_ignore_ascii_case(&entity.name)
                            || fact.subject.eq_ignore_ascii_case("user")
                        {
                            suggestions.push(json!({
                                "fact": format!("{} {}: {}", fact.subject, fact.key, fact.value),
                                "source_chunk": fact.source_chunk,
                                "source_msg": fact.source_msg,
                                "confirmed": true,
                            }));
                        }
                        if suggestions.len() >= 24 {
                            break;
                        }
                    }
                }
                Ok(json!({
                    "entity": entity,
                    "suggestions": suggestions,
                    "persisted": false,
                }))
            }
            "embedding.generate" => {
                let texts = p["texts"]
                    .as_array()
                    .filter(|a| !a.is_empty() && a.len() <= 32)
                    .ok_or(ErrCode {
                        code: "invalid_request",
                        message: "texts must be 1..=32 strings".into(),
                    })?;
                let mut vectors = vec![];
                let mut dims = None;
                for t in texts {
                    let t = t.as_str().ok_or(ErrCode {
                        code: "invalid_request",
                        message: "text must be a string".into(),
                    })?;
                    if t.is_empty() || t.len() > 2048 {
                        return err("invalid_request", "text out of bounds");
                    }
                    if let Some(store) = store {
                        if store.cortex_contains_secret(t).map_err(|e| ErrCode {
                            code: "unavailable",
                            message: format!("{e:?}"),
                        })? {
                            return err("denied", "vault value in embedding input");
                        }
                    }
                    let v = host.embed(t).map_err(|m| ErrCode {
                        code: "unavailable",
                        message: m,
                    })?;
                    if v.is_empty() || v.len() > 4096 {
                        return err("unavailable", "provider returned an invalid vector");
                    }
                    dims = Some(v.len());
                    vectors.push(hex(&v));
                }
                Ok(
                    json!({"count": vectors.len(), "dimensions": dims, "encoding": "hex", "vectors": vectors}),
                )
            }
            "agent.execute" => {
                let agent_id = p["agent_id"]
                    .as_str()
                    .filter(|s| !s.is_empty() && s.len() <= 64)
                    .ok_or(ErrCode {
                        code: "invalid_request",
                        message: "agent_id required".into(),
                    })?;
                let task = p["task"]
                    .as_str()
                    .filter(|s| !s.trim().is_empty() && s.len() <= 8000)
                    .ok_or(ErrCode {
                        code: "invalid_request",
                        message: "task required".into(),
                    })?;
                let agents = jarvis_agents::AgentSet::builtin();
                if agents.get(agent_id).is_none() {
                    return err("not_found", "unknown agent");
                }
                let execution_id = p["execution_id"]
                    .as_str()
                    .filter(|s| valid_request_id(s))
                    .map(|s| s.to_string())
                    .unwrap_or_else(|| {
                        format!("exec-{}", fnv(&format!("{}{}", env.request_id, agent_id)))
                    });
                let started = now;
                let outcome = host.run_agent(agent_id, task);
                let (status, execution, result, error) = match outcome {
                    Ok(v) => {
                        let status = v["status"].as_str().unwrap_or("done").to_string();
                        let error = v["error"].as_str().map(|s| s.to_string());
                        (status, v.clone(), Some(v), error)
                    }
                    Err(m) => (
                        "failed".to_string(),
                        json!({"status": "failed", "error": m}),
                        None,
                        Some(m),
                    ),
                };
                let cancelled =
                    self.is_cancelled(&environment_id(execution_id.as_str(), &p["task_id"]));
                let (status, result, error) = if cancelled {
                    (
                        "cancelled".to_string(),
                        None,
                        Some("cancelled by owner".to_string()),
                    )
                } else {
                    (status, result, error)
                };
                let _ = self.db.conn.execute(
                    "insert or replace into agent_runs(id,agent_id,task_id,status,execution,created_at) values(?,?,?,?,?,?)",
                    rusqlite::params![execution_id, agent_id, p["task_id"].as_str(), status, execution.to_string(), started],
                );
                if let Some(e) = error {
                    if status != "needs_clarification" {
                        return err("agent_failed", e);
                    }
                }
                Ok(json!({
                    "execution_id": execution_id,
                    "agent_id": agent_id,
                    "status": status,
                    "result": result,
                }))
            }
            "agent.status" => {
                let mut out = vec![];
                if let Some(id) = p["execution_id"].as_str() {
                    if let Ok(mut stmt) = self.db.conn.prepare(
                        "select id,agent_id,status,execution,created_at from agent_runs where id=? limit 1",
                    ) {
                        if let Ok(rows) = stmt.query_map([id], |r| {
                            Ok(json!({
                                "execution_id": r.get::<_, String>(0)?,
                                "agent_id": r.get::<_, String>(1)?,
                                "status": r.get::<_, String>(2)?,
                                "execution": serde_json::from_str::<Value>(&r.get::<_, String>(3)?).unwrap_or(Value::Null),
                                "created_at": r.get::<_, i64>(4)?,
                            }))
                        }) {
                            out.extend(rows.flatten());
                        }
                    }
                } else if let Some(task_id) = p["task_id"].as_str() {
                    if let Ok(mut stmt) = self.db.conn.prepare(
                        "select id,agent_id,status,execution,created_at from agent_runs where task_id=? order by created_at desc limit 20",
                    ) {
                        if let Ok(rows) = stmt.query_map([task_id], |r| {
                            Ok(json!({
                                "execution_id": r.get::<_, String>(0)?,
                                "agent_id": r.get::<_, String>(1)?,
                                "status": r.get::<_, String>(2)?,
                                "execution": serde_json::from_str::<Value>(&r.get::<_, String>(3)?).unwrap_or(Value::Null),
                                "created_at": r.get::<_, i64>(4)?,
                            }))
                        }) {
                            out.extend(rows.flatten());
                        }
                    }
                } else {
                    let mut stmt = self
                        .db
                        .conn
                        .prepare("select id,agent_id,status,execution,created_at from agent_runs order by created_at desc limit 20")
                        .map_err(|e| ErrCode { code: "internal", message: e.to_string() })?;
                    let rows = stmt
                        .query_map([], |r| {
                            Ok(json!({
                                "execution_id": r.get::<_, String>(0)?,
                                "agent_id": r.get::<_, String>(1)?,
                                "status": r.get::<_, String>(2)?,
                                "execution": serde_json::from_str::<Value>(&r.get::<_, String>(3)?).unwrap_or(Value::Null),
                                "created_at": r.get::<_, i64>(4)?,
                            }))
                        })
                        .map_err(|e| ErrCode { code: "internal", message: e.to_string() })?;
                    out.extend(rows.flatten());
                }
                Ok(json!({"runs": out}))
            }
            "workflow.save" => {
                let def_text = match &p["definition"] {
                    Value::String(s) => s.clone(),
                    Value::Object(_) => p["definition"].to_string(),
                    _ => {
                        return err(
                            "invalid_request",
                            "definition required (object or JSON string)",
                        )
                    }
                };
                if def_text.len() > 32_768 {
                    return err("too_large", "workflow definition exceeds 32 KiB");
                }
                let def = workflows::WorkflowDef::parse_json(&def_text).map_err(|m| ErrCode {
                    code: "invalid_request",
                    message: m,
                })?;
                workflows::save_workflow(&self.db, &def, now).map_err(|m| ErrCode {
                    code: "invalid_request",
                    message: m,
                })?;
                Ok(json!({"saved": def.id, "version": def.version, "steps": def.steps.len()}))
            }
            "workflow.runs" => {
                let limit = p["limit"].as_i64().unwrap_or(20).clamp(1, 100);
                let runs = workflows::list_runs(&self.db, limit).map_err(|m| ErrCode {
                    code: "internal",
                    message: m,
                })?;
                Ok(json!({"runs": runs}))
            }
            "workflow.tick" => {
                let mut env = RuntimeEnv {
                    host,
                    store,
                    graph: &self.graph,
                    now,
                };
                workflows::tick(&self.db, &mut env).map_err(|m| ErrCode {
                    code: "workflow_failed",
                    message: m,
                })
            }
            "proactive.status" => {
                let settings = crate::proactive::ProactiveSettings::load(&self.db);
                let history = crate::proactive::history(&self.db, 20).unwrap_or_default();
                Ok(json!({
                    "settings": settings,
                    "history": history,
                    "categories": crate::proactive::CATEGORIES,
                }))
            }
            "proactive.configure" => {
                let mut settings = crate::proactive::ProactiveSettings::load(&self.db);
                if let Some(v) = p["enabled"].as_bool() {
                    settings.enabled = v;
                }
                if let Some(cats) = p["categories"].as_object() {
                    for (k, v) in cats {
                        if let Some(on) = v.as_bool() {
                            settings.categories.insert(k.clone(), on);
                        }
                    }
                }
                if let Some(v) = p["quiet_start_utc"].as_u64() {
                    settings.quiet_start_utc = v as u32;
                }
                if let Some(v) = p["quiet_end_utc"].as_u64() {
                    settings.quiet_end_utc = v as u32;
                }
                if let Some(v) = p["max_per_day"].as_u64() {
                    settings.max_per_day = v as u32;
                }
                if let Some(v) = p["duplicate_days"].as_u64() {
                    settings.duplicate_days = v as i64;
                }
                if let Some(v) = p["snooze_until"].as_i64() {
                    settings.snooze_until = v.max(0);
                }
                settings.validate().map_err(|m| ErrCode {
                    code: "invalid_request",
                    message: m,
                })?;
                settings.save(&self.db).map_err(|m| ErrCode {
                    code: "internal",
                    message: m,
                })?;
                if let Some(id) = p["dismiss_id"].as_i64() {
                    crate::proactive::dismiss(&self.db, id, now).map_err(|m| ErrCode {
                        code: "internal",
                        message: m,
                    })?;
                }
                let mut suggestions = vec![];
                if p["tick"].as_bool() == Some(true) {
                    if let Some(store) = store {
                        suggestions = crate::proactive::evaluate(
                            &self.graph,
                            store,
                            &self.db,
                            &settings,
                            now,
                        )
                        .map_err(|m| ErrCode {
                            code: "unavailable",
                            message: m,
                        })?;
                        // Delivery happens in the gateway inbox (see `notify.rs`)
                        // from the returned suggestions; the host sink is only
                        // for workflow `notify` steps.
                    }
                }
                Ok(json!({
                    "settings": settings,
                    "suggestions": suggestions,
                    "history": crate::proactive::history(&self.db, 20).unwrap_or_default(),
                }))
            }
            "workflow.execute" => {
                let store_copy = store;
                let mut env = RuntimeEnv {
                    host,
                    store: store_copy,
                    graph: &self.graph,
                    now,
                };
                if p["dry_run"].as_bool() == Some(true) {
                    let workflow_id = p["workflow_id"]
                        .as_str()
                        .filter(|s| !s.is_empty() && s.len() <= 64)
                        .ok_or(ErrCode {
                            code: "invalid_request",
                            message: "workflow_id required for dry run".into(),
                        })?;
                    let def =
                        workflows::load_workflow(&self.db, workflow_id).map_err(|m| ErrCode {
                            code: "not_found",
                            message: m,
                        })?;
                    let steps: Vec<Value> = def
                        .steps
                        .iter()
                        .enumerate()
                        .map(|(i, s)| {
                            json!({
                                "index": i + 1,
                                "id": s.id,
                                "type": s.kind,
                                "on_error": s.on_error,
                                "approval": s.kind == "approval",
                                "external": s.kind == "mcp_call" || s.kind == "notify",
                            })
                        })
                        .collect();
                    return Ok(json!({
                        "dry_run": true,
                        "workflow_id": def.id,
                        "version": def.version,
                        "valid": true,
                        "trigger": def.trigger.kind,
                        "steps": steps,
                        "note": "validated only; nothing was executed or written",
                    }));
                }
                let summary = if let Some(run_id) = p["run_id"].as_str() {
                    workflows::execute_run(&self.db, run_id, p["approve"].as_bool(), &mut env)
                } else {
                    let workflow_id = p["workflow_id"]
                        .as_str()
                        .filter(|s| !s.is_empty() && s.len() <= 64)
                        .ok_or(ErrCode {
                            code: "invalid_request",
                            message: "workflow_id or run_id required".into(),
                        })?;
                    let input = p["input"].as_str().unwrap_or("");
                    if input.len() > 4000 {
                        return err("invalid_request", "input too large");
                    }
                    workflows::start_and_run(&self.db, workflow_id, input, &mut env)
                }
                .map_err(|m| ErrCode {
                    code: "workflow_failed",
                    message: m,
                })?;
                serde_json::to_value(summary).map_err(|e| ErrCode {
                    code: "internal",
                    message: e.to_string(),
                })
            }
            _ => err("invalid_request", "unknown operation"),
        }
    }
}

fn environment_id(execution_id: &str, task_id: &Value) -> String {
    task_id
        .as_str()
        .filter(|s| !s.is_empty())
        .unwrap_or(execution_id)
        .to_string()
}

/// Graph-only query used by `graph.query` and workflow graph steps.
pub fn graph_query(graph: &Graph, query: &str, provider: &str, now: i64) -> Result<Value, String> {
    let allow = allowed_privacy(provider).ok_or("unknown provider")?;
    let q = query.trim();
    if q.is_empty() || q.len() > 1024 {
        return Err("invalid query".into());
    }
    let lower = q.to_lowercase();
    let entities: Vec<Value> = graph
        .search(q, allow, 10)
        .map_err(|e| format!("graph {e:?}"))?
        .into_iter()
        .map(|e| {
            json!({
                "id": e.id, "stable_id": e.stable_id, "kind": e.kind, "name": e.name,
                "summary": e.summary, "aliases": e.aliases, "privacy": e.privacy,
                "confirmation": e.confirmation,
            })
        })
        .collect();
    let tokens: BTreeSet<String> = lower
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| w.len() >= 3)
        .map(|w| w.to_string())
        .collect();
    let want_projects = lower.contains("project");
    let want_commitments =
        lower.contains("commit") || lower.contains("deadline") || lower.contains("promise");
    let want_conflicts = lower.contains("contradiction") || lower.contains("conflict");
    let want_changes = lower.contains("change");
    let projects: Vec<_> = if want_projects || tokens.is_empty() {
        graph
            .active_projects(now)
            .map_err(|e| format!("graph {e:?}"))?
            .into_iter()
            .filter(|p| allow.contains(&p.privacy.as_str()))
            .map(|p| json!({"id": p.id, "stable_id": p.stable_id, "name": p.name, "confirmed": p.confirmation == "confirmed"}))
            .collect()
    } else {
        vec![]
    };
    let commitments: Vec<_> = if want_commitments {
        graph
            .commitments(None, now)
            .map_err(|e| format!("graph {e:?}"))?
            .into_iter()
            .filter(|r| allow.contains(&r.privacy.as_str()))
            .map(|r| json!({"predicate": r.predicate, "value": r.object_value, "valid_until": r.valid_until, "source_record_id": r.source_record_id}))
            .collect()
    } else {
        vec![]
    };
    let decisions: Vec<_> = graph
        .decisions(false, 50)
        .map_err(|e| format!("graph {e:?}"))?
        .into_iter()
        .filter(|d| allow.contains(&d.privacy.as_str()))
        .filter(|d| {
            let hay = format!(
                "{} {} {}",
                d.topic,
                d.choice,
                d.reason.clone().unwrap_or_default()
            )
            .to_lowercase();
            tokens.is_empty() || tokens.iter().any(|t| hay.contains(t)) || lower.starts_with("why")
        })
        .take(10)
        .map(|d| {
            json!({
                "id": d.id, "topic": d.topic, "choice": d.choice, "reason": d.reason,
                "reason_known": d.reason.is_some(), "decided_at": d.decided_at,
                "source_record_id": d.source_record_id, "confirmation": d.confirmation,
            })
        })
        .collect();
    let conflicts: Vec<_> = if want_conflicts {
        graph
            .open_conflicts(false)
            .map_err(|e| format!("graph {e:?}"))?
            .into_iter()
            .map(|c| json!({"id": c.id, "kind": c.kind, "description": c.description}))
            .collect()
    } else {
        vec![]
    };
    let changes: Vec<_> = if want_changes {
        let day = now.div_euclid(86400) * 86400;
        graph
            .changes_between(day, now)
            .map_err(|e| format!("graph {e:?}"))?
            .into_iter()
            .map(|(seq, table, row_id, op, recorded_at)| {
                json!({"seq": seq, "table": table, "row_id": row_id, "op": op, "recorded_at": recorded_at})
            })
            .collect()
    } else {
        vec![]
    };
    Ok(json!({
        "query": q,
        "provider": provider,
        "entities": entities,
        "active_projects": projects,
        "commitments": commitments,
        "decisions": decisions,
        "unresolved_contradictions": conflicts,
        "changes": changes,
    }))
}

struct RuntimeEnv<'a> {
    host: &'a mut dyn CortexHost,
    store: Option<&'a Store>,
    graph: &'a Graph,
    now: i64,
}

impl WorkflowEnv for RuntimeEnv<'_> {
    fn now(&self) -> i64 {
        self.now
    }
    fn memory_query(&mut self, query: &str) -> Result<Value, String> {
        let store = self.store.ok_or("canonical store unavailable")?;
        if store
            .cortex_contains_secret(query)
            .map_err(|e| format!("{e:?}"))?
        {
            return Err("denied: vault-related query".into());
        }
        let config = Config {
            channel: Channel::Api,
            now: self.now,
            personal_recall: true,
            ..Default::default()
        };
        let answer = store
            .retrieve(query, &config, &FakeEmbedder)
            .map_err(|e| format!("{e:?}"))?;
        match answer {
            Answer::Fact(text) => Ok(json!({"fact": text})),
            Answer::Chunks(hits) => Ok(json!({
                "records": hits.into_iter().map(|h| json!({"id": h.id, "text": h.text, "source": h.source, "ts": h.ts})).collect::<Vec<_>>()
            })),
            Answer::Denied | Answer::Value(_) => Err("denied by retrieval policy".into()),
            _ => Ok(json!({"records": []})),
        }
    }
    fn graph_query(&mut self, query: &str) -> Result<Value, String> {
        graph_query(self.graph, query, "local", self.now)
    }
    fn run_agent(&mut self, agent: &str, task: &str) -> Result<Value, String> {
        if jarvis_agents::AgentSet::builtin().get(agent).is_none() {
            return Err("unknown agent".into());
        }
        self.host.run_agent(agent, task)
    }
    fn mcp_call(&mut self, server: &str, tool: &str, args: &Value) -> Result<Value, String> {
        self.host.mcp_call(server, tool, args)
    }
    fn notify(&mut self, text: &str) -> Result<(), String> {
        self.host.notify(text)
    }
}

/// Client backoff settings for reconnecting to Cortex.
#[derive(Debug, Clone)]
pub struct ClientConfig {
    pub base_backoff_ms: u64,
    pub max_attempts: u32,
    pub max_backoff_ms: u64,
}
impl Default for ClientConfig {
    fn default() -> Self {
        Self {
            base_backoff_ms: 200,
            max_attempts: 3,
            max_backoff_ms: 5000,
        }
    }
}

pub fn new_request_id(seed: u64) -> String {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(0);
    format!("req-{seed:x}-{:x}", nanos ^ seed.rotate_left(17))
}

/// Call Cortex over the authenticated peer channel with bounded exponential
/// backoff and jitter. Responses with a wrong protocol or wrong request id are
/// rejected as stale.
pub fn call_peer(
    peer: &Peer,
    op: &str,
    payload: Value,
    cfg: &ClientConfig,
    seed: u64,
) -> Result<Value, String> {
    call_peer_timeout(
        peer,
        op,
        payload,
        cfg,
        seed,
        std::time::Duration::from_secs(100),
    )
}

/// Same call with an explicit bounded deadline for request-path callers.
pub fn call_peer_timeout(
    peer: &Peer,
    op: &str,
    payload: Value,
    cfg: &ClientConfig,
    seed: u64,
    timeout: std::time::Duration,
) -> Result<Value, String> {
    if !CORTEX_OPS.contains(&op) {
        return Err("operation not allowed".into());
    }
    let request_id = new_request_id(seed);
    let envelope = Envelope {
        protocol: PROTOCOL_VERSION,
        request_id: request_id.clone(),
        op: op.to_string(),
        payload,
    };
    let bytes = serde_json::to_vec(&envelope).map_err(|e| e.to_string())?;
    if bytes.len() > MAX_REQUEST_BYTES {
        return Err("request too large".into());
    }
    let attempts = cfg.max_attempts.max(1);
    let mut last_error = String::from("transport failed");
    for attempt in 0..attempts {
        match peer.cortex_with_timeout(op, &bytes, timeout) {
            Ok(reply) => {
                let response: Value =
                    serde_json::from_slice(&reply).map_err(|_| "invalid response".to_string())?;
                if response["protocol"].as_u64() != Some(u64::from(PROTOCOL_VERSION)) {
                    return Err("protocol mismatch".into());
                }
                if response["request_id"].as_str() != Some(request_id.as_str()) {
                    return Err("stale response rejected".into());
                }
                if response["ok"].as_bool() == Some(true) {
                    return Ok(response["result"].clone());
                }
                return Err(format!(
                    "{}: {}",
                    response["code"].as_str().unwrap_or("error"),
                    response["error"].as_str().unwrap_or("unknown")
                ));
            }
            Err(e) => {
                last_error = format!("transport: {e}");
                if attempt + 1 < attempts {
                    let base = cfg.base_backoff_ms.max(1);
                    let shift = attempt.min(8);
                    let delay = base
                        .saturating_mul(1 << shift)
                        .min(cfg.max_backoff_ms.max(base));
                    let jitter_seed = std::time::SystemTime::now()
                        .duration_since(std::time::UNIX_EPOCH)
                        .map(|d| d.as_nanos() as u64)
                        .unwrap_or(0)
                        ^ seed;
                    let jitter = jitter_seed % (base / 2 + 1);
                    std::thread::sleep(std::time::Duration::from_millis(
                        (delay / 2 + jitter).min(cfg.max_backoff_ms),
                    ));
                }
            }
        }
    }
    Err(last_error)
}
