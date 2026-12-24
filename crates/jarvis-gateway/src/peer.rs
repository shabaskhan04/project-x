//! Owner-authorized inference and embedding endpoint for the paired Cortex
//! node (Device B → Device A).
//!
//! Device A keeps all provider credentials, routing, budgets and privacy
//! policy. This endpoint is served over the existing mutual-TLS peer channel
//! with pinned certificates and accepts only three fixed operations:
//! `inference.request`, `inference.cancel` and `embedding.request`.
//!
//! Both capabilities are off until the owner enables them with
//! `POST /v1/cortex/peer`. Requests carry a correlation id, a hop counter that
//! rejects forwarding loops, a bounded prompt, and a daily token budget. No
//! request is ever forwarded back to Cortex, so a call cannot loop between the
//! two devices.

use super::*;
use jarvis_cortex::protocol::Envelope;
use jarvis_cortex::PROTOCOL_VERSION;
use jarvis_services::cluster::daemon_cortex_in;
use jarvis_storage::retrieval::Embedder;
use std::collections::BTreeSet;
use std::net::SocketAddr;
use std::sync::OnceLock;

static CANCELLED: OnceLock<Mutex<BTreeSet<String>>> = OnceLock::new();

fn cancelled_ids() -> &'static Mutex<BTreeSet<String>> {
    CANCELLED.get_or_init(|| Mutex::new(BTreeSet::new()))
}

fn day_key(ts: i64) -> String {
    format!("{}", ts.div_euclid(86400))
}

struct PeerRow {
    inference: bool,
    embedding: bool,
    max_tokens_per_day: i64,
    day: String,
    used_tokens: i64,
    requests: i64,
}

fn load(state: &Connection) -> std::result::Result<PeerRow, String> {
    sql(state.execute_batch(include_str!("state.sql")))
        .map_err(|_| "state unavailable".to_string())?;
    sql(
        state.query_row(
            "select inference,embedding,max_tokens_per_day,day,used_tokens,requests from cortex_peer where id=1",
            [],
            |r| {
                Ok(PeerRow {
                    inference: r.get::<_, i64>(0)? != 0,
                    embedding: r.get::<_, i64>(1)? != 0,
                    max_tokens_per_day: r.get::<_, i64>(2)?,
                    day: r.get::<_, String>(3)?,
                    used_tokens: r.get::<_, i64>(4)?,
                    requests: r.get::<_, i64>(5)?,
                })
            },
        ),
    )
    .map_err(|_| "state unavailable".to_string())
}

/// Owner view of the peer-inference settings and today's usage.
pub(crate) fn settings_json(state: &Connection, ts: i64) -> Value {
    match load(state) {
        Ok(row) => {
            let today = day_key(ts);
            let used = if row.day == today { row.used_tokens } else { 0 };
            json!({
                "inference_enabled": row.inference,
                "embedding_enabled": row.embedding,
                "max_tokens_per_day": row.max_tokens_per_day,
                "used_tokens_today": used,
                "requests": row.requests,
                "note": "peer requests are off until the owner enables them; provider routing, policies and budgets on Device A always apply",
            })
        }
        Err(e) => json!({"error": e}),
    }
}

/// Owner update of the peer-inference settings. Only the owner (admin scope
/// route or local socket) can call this; there is no per-request bypass.
pub(crate) fn set_settings(state: &Connection, v: &Value, ts: i64) -> Result<Value> {
    let row = load(state).map_err(|_| DOWN)?;
    let inference = v
        .get("inference_enabled")
        .or_else(|| v.get("inference"))
        .and_then(|x| x.as_bool())
        .unwrap_or(row.inference);
    let embedding = v
        .get("embedding_enabled")
        .or_else(|| v.get("embedding"))
        .and_then(|x| x.as_bool())
        .unwrap_or(row.embedding);
    let max = match v.get("max_tokens_per_day") {
        None => row.max_tokens_per_day,
        Some(x) => x
            .as_i64()
            .filter(|n| (1000..=2_000_000).contains(n))
            .ok_or(BAD)?,
    };
    sql(state.execute(
        "update cortex_peer set inference=?,embedding=?,max_tokens_per_day=? where id=1",
        params![inference as i64, embedding as i64, max],
    ))
    .map_err(|_| DOWN)?;
    Ok(settings_json(state, ts))
}

fn hex(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        out.push_str(&format!("{b:02x}"));
    }
    out
}

fn valid_correlation(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 128
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.' | b':'))
}

fn fail(code: &str, message: impl Into<String>) -> String {
    format!("{code}: {}", message.into())
}

fn charge(state: &Connection, ts: i64, tokens: i64) -> std::result::Result<(i64, i64), String> {
    let row = load(state)?;
    let today = day_key(ts);
    let used = if row.day == today { row.used_tokens } else { 0 };
    if used.saturating_add(tokens) > row.max_tokens_per_day {
        return Err(fail(
            "quota",
            format!(
                "daily peer token limit reached ({} used of {})",
                used, row.max_tokens_per_day
            ),
        ));
    }
    let now_used = used.saturating_add(tokens);
    sql(state.execute(
        "update cortex_peer set day=?,used_tokens=?,requests=requests+1 where id=1",
        params![today, now_used],
    ))
    .map_err(|_| "state unavailable".to_string())?;
    Ok((now_used, row.max_tokens_per_day.saturating_sub(now_used)))
}

/// True when the configured routing mode allows a cloud provider for this
/// request. Free-only mode allows only providers marked free or loopback;
/// offline-only mode never allows cloud.
fn cloud_allowed(state: &Connection) -> bool {
    let Ok((mode, _)) = providers::load_routing(state) else {
        return false;
    };
    match mode.as_str() {
        "offline_only" => false,
        "free_only" => providers::provider_rows(state)
            .map(|rows| {
                rows.iter()
                    .any(|p| p.enabled && (p.cost == "free" || p.endpoint.contains("127.0.0.1")))
            })
            .unwrap_or(false),
        _ => true,
    }
}

fn inference(
    db_path: &str,
    state_path: &str,
    runtime: &providers::Runtime,
    env: &Envelope,
    now_ts: i64,
) -> std::result::Result<Value, String> {
    let p = &env.payload;
    let correlation = p["correlation_id"]
        .as_str()
        .filter(|s| valid_correlation(s))
        .unwrap_or(env.request_id.as_str())
        .to_string();
    if !valid_correlation(&correlation) {
        return Err(fail("invalid_request", "correlation_id required"));
    }
    // Loop prevention: a request that already came through a peer hop is
    // refused. Device A never forwards inference back to Cortex.
    if p["hop"].as_u64().unwrap_or(0) > 0 || p["forwarded"].as_bool() == Some(true) {
        return Err(fail("loop_rejected", "inference forwarding loop"));
    }
    let prompt = p["prompt"]
        .as_str()
        .filter(|s| !s.trim().is_empty() && s.len() <= 3500 && !s.contains('\0'))
        .ok_or_else(|| fail("invalid_request", "prompt required (max 3500 bytes)"))?;
    let expect_json = p["expect"].as_str() == Some("json");
    let role = match p["role"].as_str() {
        Some(r)
            if matches!(
                r,
                "simple" | "conversation" | "reasoning" | "tools" | "coding"
            ) =>
        {
            r
        }
        _ => "conversation",
    };
    let max_tokens = p["max_tokens"].as_u64().unwrap_or(512).clamp(1, 2048) as i64;

    let state = sql(Connection::open(state_path)).map_err(|_| "state unavailable".to_string())?;
    let row = load(&state)?;
    if !row.inference {
        return Err(fail(
            "denied",
            "owner has not enabled peer inference on Device A",
        ));
    }
    if cancelled_ids()
        .lock()
        .map(|c| c.contains(&correlation) || c.contains(&env.request_id))
        .unwrap_or(false)
    {
        return Err(fail("cancelled", "request cancelled by owner"));
    }
    let estimate_in = (prompt.len() as i64 / 4).max(1);
    let today = day_key(now_ts);
    let used = if row.day == today { row.used_tokens } else { 0 };
    if used.saturating_add(estimate_in).saturating_add(max_tokens) > row.max_tokens_per_day {
        return Err(fail("quota", "daily peer token limit reached"));
    }
    let store = Store::open(db_path).map_err(|_| "canonical store unavailable".to_string())?;
    if store
        .contains_secret(prompt)
        .map_err(|e| format!("{e:?}"))?
        || jarvis_storage::looks_secret(prompt)
    {
        return Err(fail("denied", "vault-related input"));
    }

    let mut text: Option<String> = None;
    let mut provider = "local";
    if cloud_allowed(&state) {
        if let cloud::DirectAnswer::Answered(answer) =
            cloud::answer_with_context_role(&store, prompt, None, role)
        {
            if !answer.trim().is_empty()
                && answer.len() <= 16384
                && !store.contains_secret(&answer).unwrap_or(true)
                && !jarvis_storage::looks_secret(&answer)
            {
                text = Some(answer);
                provider = "device_a_cloud";
            }
        }
    }
    // Fall back to the local model on Device A (unless offline-only routing
    // forbids a non-loopback endpoint, which local_complete already checks).
    if text.is_none() {
        if let Some(local) = providers::local_complete(runtime, prompt) {
            if !store.contains_secret(&local).unwrap_or(true)
                && !jarvis_storage::looks_secret(&local)
            {
                text = Some(local);
                provider = "device_a_local";
            }
        }
    }
    let Some(mut answer) = text else {
        return Err(fail(
            "provider_unavailable",
            "no authorized provider on Device A completed the request",
        ));
    };
    if cancelled_ids()
        .lock()
        .map(|c| c.contains(&correlation) || c.contains(&env.request_id))
        .unwrap_or(false)
    {
        return Err(fail("cancelled", "request cancelled by owner"));
    }
    if expect_json {
        // Structured output validation: return one valid JSON value or an
        // explicit error. The reply is never silently treated as valid.
        let trimmed = answer.trim();
        let candidate = if trimmed.starts_with('{') || trimmed.starts_with('[') {
            trimmed
        } else if let (Some(a), Some(b)) = (trimmed.find('{'), trimmed.rfind('}')) {
            if a < b {
                &trimmed[a..=b]
            } else {
                trimmed
            }
        } else {
            trimmed
        };
        match serde_json::from_str::<Value>(candidate) {
            Ok(_) => answer = candidate.to_string(),
            Err(_) => return Err(fail("invalid_model_output", "reply was not valid JSON")),
        }
    }
    let out_tokens = (answer.len() as i64 / 4).max(1).min(max_tokens);
    let charged = charge(&state, now_ts, estimate_in + out_tokens)?;
    Ok(json!({
        "text": answer,
        "provider": provider,
        "correlation_id": correlation,
        "usage": {
            "input_tokens_estimate": estimate_in,
            "output_tokens_estimate": out_tokens,
            "tokens_used_today": charged.0,
            "tokens_remaining_today": charged.1,
        },
    }))
}

fn embedding(
    db_path: &str,
    state_path: &str,
    runtime: &providers::Runtime,
    env: &Envelope,
    now_ts: i64,
) -> std::result::Result<Value, String> {
    let p = &env.payload;
    let texts = p["texts"]
        .as_array()
        .filter(|a| !a.is_empty() && a.len() <= 16)
        .ok_or_else(|| fail("invalid_request", "texts must be 1..=16 strings"))?;
    if p["hop"].as_u64().unwrap_or(0) > 0 {
        return Err(fail("loop_rejected", "embedding forwarding loop"));
    }
    let state = sql(Connection::open(state_path)).map_err(|_| "state unavailable".to_string())?;
    let row = load(&state)?;
    if !row.embedding {
        return Err(fail(
            "denied",
            "owner has not enabled peer embeddings on Device A",
        ));
    }
    let store = Store::open(db_path).map_err(|_| "canonical store unavailable".to_string())?;
    let embedder = providers::GatewayEmbedder {
        runtime: runtime.clone(),
    };
    let mut vectors = Vec::new();
    let mut dims: Option<usize> = None;
    let mut est = 0i64;
    for t in texts {
        let t = t
            .as_str()
            .ok_or_else(|| fail("invalid_request", "text must be a string"))?;
        if t.is_empty() || t.len() > 2048 {
            return Err(fail("invalid_request", "text out of bounds"));
        }
        if store.contains_secret(t).map_err(|e| format!("{e:?}"))?
            || jarvis_storage::looks_secret(t)
        {
            return Err(fail("denied", "vault-related input"));
        }
        let v = embedder
            .embed(t)
            .map_err(|_| fail("provider_unavailable", "embedding provider unavailable"))?;
        if v.is_empty() || v.len() > 4096 {
            return Err(fail("provider_unavailable", "invalid embedding vector"));
        }
        dims = Some(v.len());
        vectors.push(hex(&v));
        est += (t.len() as i64 / 4).max(1);
    }
    let charged = charge(&state, now_ts, est)?;
    Ok(json!({
        "count": vectors.len(),
        "dimensions": dims,
        "encoding": "hex",
        "vectors": vectors,
        "usage": {"tokens_used_today": charged.0, "tokens_remaining_today": charged.1},
    }))
}

fn respond(env: &Envelope, result: std::result::Result<Value, String>) -> Vec<u8> {
    let response = match result {
        Ok(r) => json!({
            "protocol": PROTOCOL_VERSION,
            "request_id": env.request_id,
            "ok": true,
            "result": r,
        }),
        Err(e) => {
            let (code, message) = e.split_once(": ").unwrap_or(("error", e.as_str()));
            json!({
                "protocol": PROTOCOL_VERSION,
                "request_id": env.request_id,
                "ok": false,
                "code": code,
                "error": message.chars().take(512).collect::<String>(),
            })
        }
    };
    serde_json::to_vec(&response).unwrap_or_default()
}

/// Handle one framed peer request. Used by the TLS listener and by unit tests.
pub(crate) fn process(
    raw: &[u8],
    db_path: &str,
    state_path: &str,
    runtime: &providers::Runtime,
) -> Vec<u8> {
    let env: Envelope = match serde_json::from_slice(raw) {
        Ok(e) => e,
        Err(_) => {
            let env = Envelope {
                protocol: PROTOCOL_VERSION,
                request_id: "invalid".into(),
                op: String::new(),
                payload: Value::Null,
            };
            return respond(&env, Err(fail("invalid_request", "malformed envelope")));
        }
    };
    if env.protocol != PROTOCOL_VERSION {
        return respond(&env, Err(fail("protocol_mismatch", "protocol version")));
    }
    let now_ts = system().unix_seconds().unwrap_or(0);
    let result = match env.op.as_str() {
        "inference.request" => inference(db_path, state_path, runtime, &env, now_ts),
        "embedding.request" => embedding(db_path, state_path, runtime, &env, now_ts),
        "inference.cancel" => {
            let id = env.payload["correlation_id"]
                .as_str()
                .or_else(|| env.payload["execution_id"].as_str())
                .filter(|s| valid_correlation(s))
                .map(|s| s.to_string());
            match id {
                Some(id) => {
                    if let Ok(mut c) = cancelled_ids().lock() {
                        c.insert(id.clone());
                        if c.len() > 512 {
                            c.clear();
                        }
                    }
                    Ok(json!({"cancelled": id}))
                }
                None => Err(fail("invalid_request", "correlation_id required")),
            }
        }
        _ => Err(fail(
            "invalid_request",
            "operation not allowed on this endpoint",
        )),
    };
    respond(&env, result)
}

/// Start the mutual-TLS peer endpoint when `JARVIS_CORTEX_LISTEN` is set.
/// The owner must still enable each capability; a reachable port alone grants
/// nothing beyond the authenticated health-free allowlist above.
pub(crate) fn spawn_from_env(db_path: &str, state_path: &str, runtime: providers::Runtime) {
    let Ok(addr) = std::env::var("JARVIS_CORTEX_LISTEN")
        .ok()
        .and_then(|v| v.trim().parse::<SocketAddr>().ok())
        .ok_or(())
    else {
        return;
    };
    let dir = std::env::var("JARVIS_CORTEX_DIR").unwrap_or_else(|_| ".".into());
    let dir = if !dir.is_empty() && dir.len() <= 512 && !dir.contains("..") {
        dir
    } else {
        ".".into()
    };
    let db_path = db_path.to_string();
    let state_path = state_path.to_string();
    let _ = std::thread::Builder::new()
        .name("cortex-peer".into())
        .spawn(move || {
            let mut handler = |op: &str, body: &[u8]| -> std::io::Result<Vec<u8>> {
                let env: Envelope = serde_json::from_slice(body)
                    .map_err(|_| std::io::Error::from(std::io::ErrorKind::InvalidData))?;
                if env.op != op {
                    return Err(std::io::ErrorKind::InvalidData.into());
                }
                Ok(process(body, &db_path, &state_path, &runtime))
            };
            if daemon_cortex_in(addr, Some(&dir), &mut handler).is_err() {
                eprintln!("Cortex peer inference endpoint unavailable");
            }
        });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn setup() -> (std::path::PathBuf, String, String, providers::Runtime) {
        let dir = std::env::temp_dir().join(format!(
            "jarvis-peer-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let db = dir.join("jarvis.db");
        let state = dir.join("gateway.db");
        let _ = Store::open(db.to_str().unwrap()).unwrap();
        let conn = Connection::open(&state).unwrap();
        conn.execute_batch(include_str!("state.sql")).unwrap();
        (
            dir,
            db.to_string_lossy().to_string(),
            state.to_string_lossy().to_string(),
            providers::Runtime::default(),
        )
    }

    fn request(op: &str, payload: Value, db: &str, state: &str, rt: &providers::Runtime) -> Value {
        let env = Envelope {
            protocol: PROTOCOL_VERSION,
            request_id: "req-peer-test-1".into(),
            op: op.into(),
            payload,
        };
        let raw = serde_json::to_vec(&env).unwrap();
        let out = process(&raw, db, state, rt);
        serde_json::from_slice(&out).unwrap()
    }

    #[test]
    fn peer_inference_is_owner_gated_and_accounted() {
        let (_dir, db, state, rt) = setup();
        let prompt = json!({"prompt":"Return JSON", "expect":"json", "correlation_id":"corr-1"});
        // Off by default.
        let v = request("inference.request", prompt.clone(), &db, &state, &rt);
        assert_eq!(v["ok"], false);
        assert_eq!(v["code"], "denied", "{v}");

        // Owner enables inference.
        let conn = Connection::open(&state).unwrap();
        assert_eq!(
            set_settings(&conn, &json!({"inference_enabled": true}), 1).unwrap()
                ["inference_enabled"],
            true
        );
        cloud::test_set_cloud(Some(cloud::TestCloudDecision::Answer(
            r#"{"action":"graph.query"}"#.into(),
        )));
        let v = request("inference.request", prompt.clone(), &db, &state, &rt);
        assert_eq!(v["ok"], true, "{v}");
        assert_eq!(v["result"]["text"], r#"{"action":"graph.query"}"#);
        assert_eq!(v["result"]["correlation_id"], "corr-1");
        assert!(v["result"]["usage"]["tokens_used_today"].as_i64().unwrap() > 0);

        // Loop forwarding is rejected.
        let hop = json!({"prompt":"x", "hop": 1});
        let v = request("inference.request", hop, &db, &state, &rt);
        assert_eq!(v["code"], "loop_rejected", "{v}");

        // Structured output validation rejects non-JSON replies.
        cloud::test_set_cloud(Some(cloud::TestCloudDecision::Answer(
            "not json at all".into(),
        )));
        let v = request("inference.request", prompt.clone(), &db, &state, &rt);
        assert_eq!(v["code"], "invalid_model_output", "{v}");

        // Cancellation is honoured before the provider is called.
        let cancel = request(
            "inference.cancel",
            json!({"correlation_id":"corr-cancel"}),
            &db,
            &state,
            &rt,
        );
        assert_eq!(cancel["ok"], true, "{cancel}");
        cloud::test_set_cloud(Some(cloud::TestCloudDecision::Answer(
            r#"{"final":{"ok":true}}"#.into(),
        )));
        let v = request(
            "inference.request",
            json!({"prompt":"x", "correlation_id":"corr-cancel"}),
            &db,
            &state,
            &rt,
        );
        assert_eq!(v["code"], "cancelled", "{v}");

        // Daily token limit is enforced.
        let conn = Connection::open(&state).unwrap();
        set_settings(&conn, &json!({"max_tokens_per_day": 1000}), 2).unwrap();
        let conn = Connection::open(&state).unwrap();
        conn.execute(
            "update cortex_peer set used_tokens=1000,day=?",
            [day_key(now().unwrap())],
        )
        .unwrap();
        let v = request(
            "inference.request",
            json!({"prompt":"this is a long prompt that needs tokens"}),
            &db,
            &state,
            &rt,
        );
        assert_eq!(v["code"], "quota", "{v}");
        cloud::test_set_cloud(None);
    }

    #[test]
    fn peer_inference_refuses_vault_text_and_embedding_is_gated() {
        let (_dir, db, state, rt) = setup();
        let store = Store::open(&db).unwrap();
        store
            .vault(
                "home",
                &[],
                &Secret::new(b"JARVIS_CANARY_SECRET_7f3a91".to_vec()),
                1,
            )
            .unwrap();
        let conn = Connection::open(&state).unwrap();
        set_settings(&conn, &json!({"inference_enabled": true}), 1).unwrap();
        cloud::test_set_cloud(Some(cloud::TestCloudDecision::Answer("ok".into())));
        let v = request(
            "inference.request",
            json!({"prompt":"the code is JARVIS_CANARY_SECRET_7f3a91"}),
            &db,
            &state,
            &rt,
        );
        assert_eq!(v["code"], "denied", "{v}");

        let v = request(
            "embedding.request",
            json!({"texts":["hello"]}),
            &db,
            &state,
            &rt,
        );
        assert_eq!(v["code"], "denied", "{v}");
        let conn = Connection::open(&state).unwrap();
        set_settings(&conn, &json!({"embedding_enabled": true}), 1).unwrap();
        // No embedding provider is configured in this test: honest failure.
        let v = request(
            "embedding.request",
            json!({"texts":["hello"]}),
            &db,
            &state,
            &rt,
        );
        assert_eq!(v["code"], "provider_unavailable", "{v}");
        cloud::test_set_cloud(None);
    }
}
