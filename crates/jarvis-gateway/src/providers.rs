//! Bring-your-own-key provider configuration, capability-aware routing and
//! optional local llama.cpp inference. No API key is ever returned by a route,
//! logged or stored in a model prompt.

use super::*;
use jarvis_brain::{Completion, Model, Prompt};
use jarvis_storage::retrieval::Embedder;
use rusqlite::{params, Connection, OptionalExtension};
use std::collections::BTreeMap;
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

pub const KINDS: &[&str] = &[
    "groq",
    "openai",
    "openrouter",
    "google",
    "gemini",
    "anthropic",
    "xai",
    "cerebras",
    "local",
    "custom",
];
pub const MODES: &[&str] = &[
    "automatic",
    "cloud_preferred",
    "local_preferred",
    "offline_only",
    "manual",
    "cost_optimized",
    "quality_optimized",
    "free_only",
];
pub const ROLES: &[&str] = &[
    "simple",
    "conversation",
    "reasoning",
    "tools",
    "coding",
    "embeddings",
    "stt",
    "tts",
];

/// Built-in API format, HTTPS endpoint and default cost class per provider
/// kind. Every cloud kind defaults to `unknown`: an API key or a known provider
/// name never proves a free entitlement. The owner must explicitly set
/// `cost: "free"` after checking the account, or `free_only` mode skips it.
pub fn default_profile(kind: &str) -> Option<(&'static str, &'static str, &'static str)> {
    Some(match kind {
        "groq" => (
            "openai",
            "https://api.groq.com/openai/v1/chat/completions",
            "unknown",
        ),
        "openai" => (
            "openai",
            "https://api.openai.com/v1/chat/completions",
            "unknown",
        ),
        "openrouter" => (
            "openai",
            "https://openrouter.ai/api/v1/chat/completions",
            "unknown",
        ),
        "google" | "gemini" => (
            "openai",
            "https://generativelanguage.googleapis.com/v1beta/openai/chat/completions",
            "unknown",
        ),
        "anthropic" => (
            "anthropic",
            "https://api.anthropic.com/v1/messages",
            "unknown",
        ),
        "xai" => ("openai", "https://api.x.ai/v1/chat/completions", "unknown"),
        "cerebras" => (
            "openai",
            "https://api.cerebras.ai/v1/chat/completions",
            "unknown",
        ),
        "local" => (
            "openai",
            "http://127.0.0.1:8080/v1/chat/completions",
            "local",
        ),
        _ => return None,
    })
}

pub fn capabilities(kind: &str) -> Value {
    json!({
        "structured_outputs": true,
        "json_mode": kind != "local",
        "tool_calling": kind != "local",
        // Conversational answers stream incrementally over server-sent events
        // through POST /v1/chat/stream. Agent and tool jobs stay non-streaming
        // so complete structured actions validate before execution.
        "streaming": true,
        "provider_streaming": true,
        "embeddings": kind != "anthropic",
        "audio": false,
        "context_tokens": if kind == "local" { 2048 } else { 8192 }
    })
}

fn safe_name(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 64
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"_.-".contains(&b))
}

fn loopback_http(url: &str) -> bool {
    let rest = match url
        .strip_prefix("http://127.0.0.1:")
        .or_else(|| url.strip_prefix("http://[::1]:"))
    {
        Some(r) => r,
        None => return false,
    };
    let (port, path) = rest.split_once('/').unwrap_or((rest, ""));
    !port.is_empty()
        && port.len() <= 5
        && port.bytes().all(|b| b.is_ascii_digit())
        && !path.contains('@')
        && !path.chars().any(char::is_control)
}

fn valid_endpoint(kind: &str, url: &str) -> bool {
    if url.is_empty() || url.len() > 1024 || url.contains('@') || url.chars().any(char::is_control)
    {
        return false;
    }
    if url.starts_with("https://") {
        return true;
    }
    matches!(kind, "local" | "custom") && loopback_http(url)
}

fn safe_text(s: &str, max: usize) -> bool {
    !s.trim().is_empty() && s.len() <= max && !s.chars().any(char::is_control)
}

/// Model IDs are bounded and limited to characters used by provider model
/// names (`provider/model`, tags with `:` or `@`). Whitespace and control
/// characters are rejected so an override can never be split into extra CLI
/// arguments or saved as a multi-line value.
fn safe_model(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 256
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"_.-/:@".contains(&b))
}

/// A role assignment is a provider name, an installed model name, or
/// `provider:model` / `local:model`.
fn safe_role_value(v: &str) -> bool {
    if safe_name(v) {
        return true;
    }
    match v.split_once(':') {
        Some((provider, model)) => safe_name(provider) && safe_model(model),
        None => false,
    }
}

#[derive(Clone, Debug)]
pub struct ProviderRow {
    pub name: String,
    pub kind: String,
    pub endpoint: String,
    pub model: String,
    pub enabled: bool,
    pub cost: String,
}

pub fn list_providers(conn: &Connection) -> Result<Vec<Value>> {
    let has_key = |name: &str| -> Result<bool> {
        Ok(sql(conn
            .query_row(
                "select exists(select 1 from provider_keys where name=? and length(key)>0)",
                [name],
                |r| r.get::<_, bool>(0),
            )
            .optional())?
        .unwrap_or(false))
    };
    let mut stmt = conn
        .prepare("select name,kind,endpoint,model,api,enabled,cost,daily_tokens,daily_micros,max_call_micros,timeout_ms from providers order by id limit 64")
        .map_err(|_| BAD)?;
    let rows = stmt
        .query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, String>(4)?,
                r.get::<_, bool>(5)?,
                r.get::<_, String>(6)?,
                r.get::<_, i64>(7)?,
                r.get::<_, i64>(8)?,
                r.get::<_, i64>(9)?,
                r.get::<_, i64>(10)?,
            ))
        })
        .map_err(|_| BAD)?
        .collect::<rusqlite::Result<Vec<_>>>()
        .map_err(|_| BAD)?;
    let mut items = vec![];
    for (name, kind, endpoint, model, api, enabled, cost, tokens, micros, call, timeout) in rows {
        let has = has_key(&name)?;
        items.push(json!({
            "name": name, "kind": kind, "endpoint": endpoint, "model": model,
            "api": api, "enabled": enabled, "cost": cost,
            "has_key": has, "key_source": if has { "local" } else { "none" },
            "limits": {"daily_tokens": tokens, "daily_micros": micros, "max_call_micros": call, "timeout_ms": timeout},
            "capabilities": capabilities(&kind)
        }));
    }
    Ok(items)
}

pub fn upsert_provider(conn: &Connection, v: &Value, ts: i64) -> Result<Value> {
    let name = v["name"].as_str().filter(|s| safe_name(s)).ok_or(BAD)?;
    let kind = v["kind"]
        .as_str()
        .filter(|s| KINDS.contains(s))
        .ok_or(BAD)?;
    let profile = default_profile(kind);
    let endpoint = match v["endpoint"].as_str() {
        Some(s) if !s.trim().is_empty() => s.to_string(),
        Some(_) => return Err(BAD),
        None => profile.map(|p| p.1.to_string()).ok_or(BAD)?,
    };
    if !valid_endpoint(kind, &endpoint) {
        return Err(BAD);
    }
    let model = v["model"]
        .as_str()
        .filter(|s| safe_text(s, 256))
        .ok_or(BAD)?;
    let api = match v["api"].as_str() {
        Some("openai") => "openai",
        Some("anthropic") => "anthropic",
        Some(_) => return Err(BAD),
        None => profile.map_or(
            if kind == "anthropic" {
                "anthropic"
            } else {
                "openai"
            },
            |p| p.0,
        ),
    };
    if api == "anthropic" && !matches!(kind, "anthropic" | "custom") {
        return Err(BAD);
    }
    let cost = match v["cost"].as_str() {
        Some(c @ ("local" | "free" | "paid" | "unknown")) => c,
        Some(_) => return Err(BAD),
        None => profile.map_or("unknown", |p| p.2),
    };
    let enabled = v["enabled"] == true;
    let limit = |key: &str, default: i64, max: i64| -> Result<i64> {
        match v.get(key) {
            None => Ok(default),
            // 0 leaves the limit optional (no limit); usage accounting still runs.
            Some(x) => x.as_i64().filter(|n| (0..=max).contains(n)).ok_or(BAD),
        }
    };
    let daily_tokens = limit("daily_tokens", 50000, 1_000_000_000)?;
    let daily_micros = limit("daily_micros", 2_000_000, 100_000_000)?;
    let max_call_micros = limit("max_call_micros", 250_000, 100_000_000)?;
    let timeout_ms = limit("timeout_ms", 20000, 120_000)?;
    if let Some(key) = v.get("api_key").filter(|k| !k.is_null()) {
        let key = key
            .as_str()
            .filter(|k| !k.is_empty() && k.len() <= 4096 && !k.chars().any(char::is_control))
            .ok_or(BAD)?;
        let sealed = crate::secrets::seal(key.as_bytes())?;
        sql(conn.execute(
            "insert into provider_keys(name,key) values(?,?) on conflict(name) do update set key=excluded.key",
            params![name, sealed],
        ))?;
    }
    sql(conn.execute(
        "insert into providers(name,kind,endpoint,model,api,enabled,cost,daily_tokens,daily_micros,max_call_micros,timeout_ms,created_at,updated_at) values(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?12)
         on conflict(name) do update set kind=?2,endpoint=?3,model=?4,api=?5,enabled=?6,cost=?7,daily_tokens=?8,daily_micros=?9,max_call_micros=?10,timeout_ms=?11,updated_at=?12",
        params![name, kind, endpoint, model, api, enabled, cost, daily_tokens, daily_micros, max_call_micros, timeout_ms, ts],
    ))?;
    let id: i64 = sql(
        conn.query_row("select id from providers where name=?", [name], |r| {
            r.get(0)
        }),
    )?;
    let has = provider_key(conn, name)?.is_some();
    Ok(
        json!({"id":id,"name":name,"kind":kind,"endpoint":endpoint,"model":model,"api":api,"enabled":enabled,"cost":cost,"has_key":has}),
    )
}

pub fn remove_provider(conn: &Connection, name: &str) -> Result<bool> {
    if !safe_name(name) {
        return Err(BAD);
    }
    let changed = sql(conn.execute("delete from providers where name=?", [name]))?;
    sql(conn.execute("delete from provider_keys where name=?", [name]))?;
    Ok(changed == 1)
}

pub fn provider_key(conn: &Connection, name: &str) -> Result<Option<Secret<String>>> {
    let raw: Option<Vec<u8>> = sql(conn
        .query_row("select key from provider_keys where name=?", [name], |r| {
            r.get(0)
        })
        .optional())?;
    match raw {
        Some(bytes) if !bytes.is_empty() && bytes.len() <= 8192 => {
            let opened = crate::secrets::open(&bytes)?;
            if opened.len() > 4096 {
                return Err(BAD);
            }
            let text = std::str::from_utf8(&opened).map_err(|_| BAD)?;
            Ok(Some(Secret::new(text.to_string())))
        }
        _ => Ok(None),
    }
}

pub fn find_provider(conn: &Connection, name: &str) -> Result<Option<ProviderRow>> {
    if !safe_name(name) {
        return Err(BAD);
    }
    let row = sql(conn
        .query_row(
            "select name,kind,endpoint,model,enabled,cost from providers where name=?",
            [name],
            |r| {
                Ok(ProviderRow {
                    name: r.get(0)?,
                    kind: r.get(1)?,
                    endpoint: r.get(2)?,
                    model: r.get(3)?,
                    enabled: r.get(4)?,
                    cost: r.get(5)?,
                })
            },
        )
        .optional())?;
    Ok(row)
}

pub fn provider_rows(conn: &Connection) -> Result<Vec<ProviderRow>> {
    let mut stmt = sql(conn.prepare(
        "select name,kind,endpoint,model,enabled,cost from providers where enabled=1 order by id limit 64",
    ))?;
    let rows = sql(stmt.query_map([], |r| {
        Ok(ProviderRow {
            name: r.get(0)?,
            kind: r.get(1)?,
            endpoint: r.get(2)?,
            model: r.get(3)?,
            enabled: r.get(4)?,
            cost: r.get(5)?,
        })
    }))?
    .collect::<rusqlite::Result<Vec<_>>>()
    .map_err(|_| BAD)?;
    Ok(rows)
}

pub fn load_routing(conn: &Connection) -> Result<(String, BTreeMap<String, String>)> {
    let (mode, roles_json): (String, String) = sql(conn.query_row(
        "select mode,roles from routing where id=1",
        [],
        |r| Ok((r.get(0)?, r.get(1)?)),
    ))?;
    if !MODES.contains(&mode.as_str()) {
        return Err(BAD);
    }
    let parsed: BTreeMap<String, String> = serde_json::from_str(&roles_json).map_err(|_| BAD)?;
    if parsed.len() > 16
        || parsed
            .iter()
            .any(|(k, v)| !ROLES.contains(&k.as_str()) || !safe_role_value(v))
    {
        return Err(BAD);
    }
    Ok((mode, parsed))
}

pub fn set_routing(conn: &Connection, v: &Value) -> Result<Value> {
    let mode = v["mode"]
        .as_str()
        .filter(|m| MODES.contains(m))
        .ok_or(BAD)?;
    let roles: BTreeMap<String, String> = match v.get("roles") {
        None => BTreeMap::new(),
        Some(x) => serde_json::from_value(x.clone()).map_err(|_| BAD)?,
    };
    if roles.len() > 16
        || roles
            .iter()
            .any(|(k, val)| !ROLES.contains(&k.as_str()) || !safe_role_value(val))
    {
        return Err(BAD);
    }
    let text = serde_json::to_string(&roles).map_err(|_| BAD)?;
    sql(conn.execute(
        "update routing set mode=?,roles=? where id=1",
        params![mode, text],
    ))?;
    Ok(json!({"mode":mode,"roles":roles}))
}

#[derive(Clone, Debug, PartialEq)]
pub struct Target {
    pub provider: String,
    pub model: String,
    pub local: bool,
    pub endpoint: String,
}

fn rank_cost(cost: &str) -> u8 {
    match cost {
        "local" => 0,
        "free" => 1,
        "unknown" => 2,
        "paid" => 3,
        _ => 2,
    }
}

fn rank_quality(p: &ProviderRow) -> u8 {
    match p.kind.as_str() {
        "openai" | "anthropic" | "google" => 3,
        "openrouter" | "xai" => 2,
        "groq" | "cerebras" => 1,
        _ => 0,
    }
}

fn local_target(name: &str) -> Target {
    Target {
        provider: "local".into(),
        model: name.to_string(),
        local: true,
        endpoint: String::new(),
    }
}

fn as_target(p: &ProviderRow) -> Target {
    Target {
        provider: p.name.clone(),
        model: p.model.clone(),
        local: false,
        endpoint: p.endpoint.clone(),
    }
}

/// Resolve one role assignment. The value may name a provider, an installed
/// local model, `provider:model` for a role-specific model, or `local:model`.
fn role_target(picked: &str, local: Option<&Target>, cloud: &[&ProviderRow]) -> Option<Target> {
    if let Some(l) = local {
        if l.model == picked || picked == "local" {
            return Some(l.clone());
        }
    }
    if let Some(p) = cloud.iter().find(|p| p.name == picked) {
        return Some(as_target(p));
    }
    let (provider, model) = picked.split_once(':')?;
    if !safe_model(model) {
        return None;
    }
    if provider == "local" {
        return local.filter(|l| l.model == model).cloned();
    }
    cloud.iter().find(|p| p.name == provider).map(|p| Target {
        provider: p.name.clone(),
        model: model.to_string(),
        local: false,
        endpoint: p.endpoint.clone(),
    })
}

/// Ordered eligible targets. The first target is the primary; the rest are
/// fallbacks for connectivity failure, rate limits and quota exhaustion. The
/// function never enables a provider and never returns a cloud target for
/// sensitive data or offline operation. `manual` returns only the explicit
/// role target, so the owner's exact choice is never silently replaced.
pub fn choose_chain(
    mode: &str,
    role: &str,
    roles: &BTreeMap<String, String>,
    providers: &[ProviderRow],
    local_models: &[String],
    online: bool,
    sensitive: bool,
) -> Vec<Target> {
    if !MODES.contains(&mode) || matches!(role, "embeddings" | "stt" | "tts") {
        return vec![];
    }
    let local = local_models.first().map(|n| local_target(n));
    let free_only = mode == "free_only";
    // `automatic` and `cost_optimized` never route to an explicitly paid
    // provider; the owner must choose cloud_preferred, quality_optimized or
    // manual to allow paid fallback. `free_only` also skips `unknown` because
    // an unverified account may be metered.
    let no_paid = matches!(mode, "automatic" | "cost_optimized");
    let mut cloud: Vec<&ProviderRow> = providers
        .iter()
        .filter(|p| {
            p.enabled
                && !sensitive
                && (online || loopback_http(&p.endpoint))
                && (!free_only || p.cost == "free" || loopback_http(&p.endpoint))
                && (!no_paid || p.cost != "paid")
        })
        .collect();
    cloud.sort_by_key(|p| (rank_cost(&p.cost), p.name.clone()));
    let mut chain: Vec<Target> = Vec::new();
    let mut push = |t: Option<Target>| {
        if let Some(t) = t {
            if !chain
                .iter()
                .any(|x| x.provider == t.provider && x.model == t.model)
            {
                chain.push(t);
            }
        }
    };
    if let Some(picked) = roles.get(role) {
        if mode == "offline_only" {
            // Offline operation never uses a cloud role assignment.
            if let Some(l) = &local {
                if l.model == *picked || picked == "local" {
                    push(Some(l.clone()));
                }
            }
        } else {
            push(role_target(picked, local.as_ref(), &cloud));
        }
    }
    if mode == "manual" {
        return chain;
    }
    let local_first = || local.clone();
    let cloud_first = || cloud.first().map(|p| as_target(p));
    match mode {
        "offline_only" => push(local_first()),
        "local_preferred" => {
            push(local_first());
            for p in &cloud {
                push(Some(as_target(p)));
            }
        }
        "cloud_preferred" => {
            for p in &cloud {
                push(Some(as_target(p)));
            }
            push(local_first());
        }
        "cost_optimized" | "automatic" | "free_only" => {
            // Cloud-first: ordered cloud targets (free, then unknown) come
            // before any explicitly enabled local model. With no authorized
            // provider the chain is empty unless the owner configured a local
            // model, so the gateway stays in deterministic offline mode.
            for p in &cloud {
                push(Some(as_target(p)));
            }
            push(local_first());
        }
        "quality_optimized" => {
            let mut ranked = cloud.clone();
            ranked.sort_by_key(|p| {
                (
                    std::cmp::Reverse(rank_quality(p)),
                    rank_cost(&p.cost),
                    p.name.clone(),
                )
            });
            for p in &ranked {
                push(Some(as_target(p)));
            }
            push(local_first());
        }
        _ => {
            push(cloud_first());
        }
    }
    chain
}

/// Primary target for compatibility with the earlier single-target callers.
pub fn choose_target(
    mode: &str,
    role: &str,
    roles: &BTreeMap<String, String>,
    providers: &[ProviderRow],
    local_models: &[String],
    online: bool,
    sensitive: bool,
) -> Option<Target> {
    choose_chain(
        mode,
        role,
        roles,
        providers,
        local_models,
        online,
        sensitive,
    )
    .into_iter()
    .next()
}

/// Resolve the full ordered chain for one role. Used by the dashboard, the CLI
/// and the cloud worker so every channel sees the same routing decision.
pub fn resolve(conn: &Connection, role: &str, online: bool, sensitive: bool) -> Result<Value> {
    if !ROLES.contains(&role) {
        return Err(BAD);
    }
    let (mode, roles) = load_routing(conn)?;
    let providers = provider_rows(conn)?;
    let locals = local_names(conn)?;
    let chain = choose_chain(&mode, role, &roles, &providers, &locals, online, sensitive);
    let items: Vec<Value> = chain
        .iter()
        .map(|t| {
            json!({"provider":t.provider,"model":t.model,"local":t.local,
                   "endpoint":if t.local { Value::Null } else { json!(t.endpoint) }})
        })
        .collect();
    Ok(json!({"role":role,"mode":mode,"online":online,"sensitive":sensitive,"chain":items}))
}

fn default_embed_endpoint(provider: &str) -> Result<&'static str> {
    match provider {
        "local" => Ok("http://127.0.0.1:8081/v1/embeddings"),
        "openai" => Ok("https://api.openai.com/v1/embeddings"),
        "custom" => Ok(""),
        _ => Err(BAD),
    }
}

pub fn embedding_config(conn: &Connection) -> Result<Value> {
    let (provider, endpoint, model, dimensions, enabled): (String, String, String, i64, bool) =
        sql(conn.query_row(
            "select provider,endpoint,model,dimensions,enabled from embedding_config where id=1",
            [],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
        ))?;
    let has_key = provider_key(conn, "embedding")?.is_some();
    Ok(json!({
        "enabled": enabled, "provider": provider, "endpoint": endpoint,
        "model": model, "dimensions": dimensions, "has_key": has_key
    }))
}

pub fn set_embedding(
    conn: &Connection,
    v: &Value,
    reload: &dyn Fn() -> Result<()>,
) -> Result<Value> {
    let provider = match v["provider"].as_str() {
        Some(p @ ("disabled" | "local" | "openai" | "custom")) => p,
        Some(_) => return Err(BAD),
        None => "disabled",
    };
    let enabled = v["enabled"] == true && provider != "disabled";
    let endpoint = match v["endpoint"].as_str() {
        Some(s) if !s.trim().is_empty() => s.to_string(),
        Some(_) if enabled => return Err(BAD),
        _ => default_embed_endpoint(provider)?.to_string(),
    };
    if enabled {
        if provider == "custom" && endpoint.is_empty() {
            return Err(BAD);
        }
        if !valid_endpoint(provider, &endpoint) {
            return Err(BAD);
        }
    } else if !endpoint.is_empty() && !valid_endpoint(provider, &endpoint) {
        return Err(BAD);
    }
    let model = v["model"].as_str().unwrap_or("").to_string();
    if enabled && !safe_text(&model, 256) {
        return Err(BAD);
    }
    let dimensions = match v.get("dimensions") {
        None => 0,
        Some(x) => x.as_i64().filter(|d| (0..=4096).contains(d)).ok_or(BAD)?,
    };
    if let Some(key) = v.get("api_key").filter(|k| !k.is_null()) {
        let key = key
            .as_str()
            .filter(|k| !k.is_empty() && k.len() <= 4096 && !k.chars().any(char::is_control))
            .ok_or(BAD)?;
        let sealed = crate::secrets::seal(key.as_bytes())?;
        sql(conn.execute(
            "insert into provider_keys(name,key) values('embedding',?) on conflict(name) do update set key=excluded.key",
            params![sealed],
        ))?;
    }
    sql(conn.execute(
        "update embedding_config set provider=?,endpoint=?,model=?,dimensions=?,enabled=? where id=1",
        params![provider, endpoint, model, dimensions, enabled],
    ))?;
    reload()?;
    embedding_config(conn)
}

pub fn list_local_models(conn: &Connection) -> Result<Vec<Value>> {
    let mut stmt = sql(conn.prepare("select name,path,sha256,endpoint,context,threads,startup_ms,generation_ms,idle_seconds,required_mb,command,args,enabled,verified_at from local_models order by name limit 16"))?;
    let rows = sql(stmt.query_map([], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, Option<String>>(2)?,
            r.get::<_, String>(3)?,
            r.get::<_, i64>(4)?,
            r.get::<_, i64>(5)?,
            r.get::<_, i64>(6)?,
            r.get::<_, i64>(7)?,
            r.get::<_, i64>(8)?,
            r.get::<_, i64>(9)?,
            r.get::<_, Option<String>>(10)?,
            r.get::<_, String>(11)?,
            r.get::<_, bool>(12)?,
            r.get::<_, Option<i64>>(13)?,
        ))
    }))?
    .collect::<rusqlite::Result<Vec<_>>>()
    .map_err(|_| BAD)?;
    Ok(rows
        .into_iter()
        .map(
            |(
                name,
                path,
                sha,
                endpoint,
                context,
                threads,
                startup,
                generation,
                idle,
                required,
                command,
                args,
                enabled,
                verified,
            )| {
                json!({
                    "name":name,"path":path,"sha256":sha,"endpoint":endpoint,"context":context,
                    "threads":threads,"startup_ms":startup,"generation_ms":generation,
                    "idle_seconds":idle,"required_mb":required,"command":command,
                    "args":serde_json::from_str::<Value>(&args).unwrap_or_else(|_| json!([])),
                    "enabled":enabled,"verified_at":verified
                })
            },
        )
        .collect())
}

/// Compute the SHA-256 of a model file with a bounded streaming read.
fn file_sha256(path: &str) -> Result<String> {
    use std::io::Read;
    let meta = std::fs::symlink_metadata(path).map_err(|_| BAD)?;
    if !meta.is_file() || meta.len() == 0 || meta.len() > 8 * 1024 * 1024 * 1024 {
        return Err(BAD);
    }
    let mut file = std::fs::File::open(path).map_err(|_| BAD)?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 65536];
    loop {
        let n = file.read(&mut buf).map_err(|_| BAD)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(faster_hex::hex_string(&hasher.finalize()))
}

pub fn upsert_local_model(conn: &Connection, v: &Value, ts: i64) -> Result<Value> {
    let name = v["name"].as_str().filter(|s| safe_name(s)).ok_or(BAD)?;
    let path = v["path"]
        .as_str()
        .filter(|s| s.starts_with('/') && s.len() <= 512 && !s.chars().any(char::is_control))
        .ok_or(BAD)?;
    if !path.ends_with(".gguf") {
        return Err(BAD);
    }
    let computed = file_sha256(path)?;
    if let Some(expected) = v["sha256"].as_str() {
        if expected.len() != 64 || !expected.eq_ignore_ascii_case(&computed) {
            return Err(BAD);
        }
    }
    let endpoint = match v["endpoint"].as_str() {
        Some(s) if valid_endpoint("local", s) => s.to_string(),
        Some(_) => return Err(BAD),
        None => "http://127.0.0.1:8080/v1/chat/completions".into(),
    };
    let num = |key: &str, default: i64, lo: i64, hi: i64| -> Result<i64> {
        match v.get(key) {
            None => Ok(default),
            Some(x) => x.as_i64().filter(|n| (lo..=hi).contains(n)).ok_or(BAD),
        }
    };
    let context = num("context", 2048, 256, 32768)?;
    let threads = num("threads", 2, 1, 8)?;
    let startup_ms = num("startup_ms", 15000, 1000, 120000)?;
    let generation_ms = num("generation_ms", 30000, 1000, 300000)?;
    let idle_seconds = num("idle_seconds", 60, 0, 3600)?;
    let required_mb = num("required_mb", 0, 0, 4096)?;
    let command = match v["command"].as_str() {
        Some(c) if c.starts_with('/') && c.len() <= 512 && !c.chars().any(char::is_control) => {
            let meta = std::fs::symlink_metadata(c).map_err(|_| BAD)?;
            if !meta.is_file() {
                return Err(BAD);
            }
            Some(c.to_string())
        }
        Some(_) => return Err(BAD),
        None => None,
    };
    let args: Vec<String> = match v.get("args") {
        None => vec![],
        Some(x) => serde_json::from_value(x.clone()).map_err(|_| BAD)?,
    };
    if args.len() > 16
        || args
            .iter()
            .any(|a| a.is_empty() || a.len() > 256 || a.chars().any(char::is_control))
    {
        return Err(BAD);
    }
    let enabled = v["enabled"] == true;
    if enabled {
        sql(conn.execute("update local_models set enabled=0", []))?;
    }
    let args_json = serde_json::to_string(&args).map_err(|_| BAD)?;
    sql(conn.execute(
        "insert into local_models(name,path,sha256,endpoint,context,threads,startup_ms,generation_ms,idle_seconds,required_mb,command,args,enabled,verified_at)
         values(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14)
         on conflict(name) do update set path=?2,sha256=?3,endpoint=?4,context=?5,threads=?6,startup_ms=?7,generation_ms=?8,idle_seconds=?9,required_mb=?10,command=?11,args=?12,enabled=?13,verified_at=?14",
        params![name, path, computed, endpoint, context, threads, startup_ms, generation_ms, idle_seconds, required_mb, command, args_json, enabled, ts],
    ))?;
    Ok(json!({"name":name,"path":path,"sha256":computed,"enabled":enabled}))
}

pub fn remove_local_model(conn: &Connection, name: &str) -> Result<bool> {
    if !safe_name(name) {
        return Err(BAD);
    }
    let changed = sql(conn.execute("delete from local_models where name=?", [name]))?;
    Ok(changed == 1)
}

pub fn set_local_enabled(conn: &Connection, name: &str, enabled: bool) -> Result<bool> {
    if !safe_name(name) {
        return Err(BAD);
    }
    let exists = sql(conn
        .query_row(
            "select exists(select 1 from local_models where name=?)",
            [name],
            |r| r.get::<_, bool>(0),
        )
        .optional())?
    .unwrap_or(false);
    if !exists {
        return Ok(false);
    }
    if enabled {
        sql(conn.execute("update local_models set enabled=0", []))?;
    }
    sql(conn.execute(
        "update local_models set enabled=? where name=?",
        params![enabled, name],
    ))?;
    Ok(true)
}

/// Connectivity check. A successful key check does not prove a free account.
pub fn probe_provider(kind: &str, endpoint: &str, key: Option<&Secret<String>>) -> Value {
    if !valid_endpoint(kind, endpoint) {
        return json!({"ok":false,"status":"invalid endpoint"});
    }
    let models_url = match endpoint
        .strip_suffix("/chat/completions")
        .or_else(|| endpoint.strip_suffix("/messages"))
    {
        Some(base) => format!("{base}/models"),
        None => endpoint.to_string(),
    };
    let mut req = crate::cloud::agent(Duration::from_secs(5)).get(&models_url);
    if let Some(k) = key {
        req = if kind == "anthropic" {
            req.header("x-api-key", k.expose())
                .header("anthropic-version", "2023-06-01")
        } else {
            req.header("authorization", format!("Bearer {}", k.expose()))
        };
    }
    match req.call() {
        Ok(res) => {
            let code = res.status().as_u16();
            json!({"ok": code == 200, "status": code})
        }
        Err(_) => json!({"ok": false, "status": "unreachable"}),
    }
}

// ---------------------------------------------------------------------------
// Runtime shared with the brain and retrieval.

#[derive(Clone, Debug)]
pub struct LocalCfg {
    pub name: String,
    pub endpoint: String,
    pub context: i64,
    pub threads: i64,
    pub startup_ms: u64,
    pub generation_ms: u64,
    pub idle_seconds: u64,
    pub required_mb: u64,
    pub command: Option<String>,
    pub args: Vec<String>,
}

#[derive(Clone, Debug)]
pub struct EmbedCfg {
    pub provider: String,
    pub endpoint: String,
    pub model: String,
    pub dimensions: i64,
    pub key: Option<Secret<String>>,
}

#[derive(Clone, Debug)]
struct Inner {
    local: Option<LocalCfg>,
    embed: Option<EmbedCfg>,
    embed_model: &'static str,
    routing_mode: String,
    roles: BTreeMap<String, String>,
}

impl Default for Inner {
    fn default() -> Self {
        Self {
            local: None,
            embed: None,
            embed_model: "offline",
            routing_mode: "automatic".into(),
            roles: BTreeMap::new(),
        }
    }
}

#[derive(Clone, Default)]
pub struct Runtime(Arc<Mutex<Inner>>);

impl Runtime {
    /// Reload provider-independent runtime settings from gateway.db.
    pub fn reload(&self, state: &Connection) -> Result<()> {
        let (routing_mode, roles) = load_routing(state)?;
        let local_row = sql(state
            .query_row(
                "select name,endpoint,context,threads,startup_ms,generation_ms,idle_seconds,required_mb,command,args from local_models where enabled=1 limit 1",
                [],
                |r| {
                    Ok((
                        r.get::<_, String>(0)?,
                        r.get::<_, String>(1)?,
                        r.get::<_, i64>(2)?,
                        r.get::<_, i64>(3)?,
                        r.get::<_, i64>(4)?,
                        r.get::<_, i64>(5)?,
                        r.get::<_, i64>(6)?,
                        r.get::<_, i64>(7)?,
                        r.get::<_, Option<String>>(8)?,
                        r.get::<_, String>(9)?,
                    ))
                },
            )
            .optional())?;
        let local = local_row.map(
            |(
                name,
                endpoint,
                context,
                threads,
                startup,
                generation,
                idle,
                required,
                command,
                args,
            )| LocalCfg {
                name,
                endpoint,
                context,
                threads,
                startup_ms: startup.max(0) as u64,
                generation_ms: generation.max(0) as u64,
                idle_seconds: idle.max(0) as u64,
                required_mb: required.max(0) as u64,
                command,
                args: serde_json::from_str(&args).unwrap_or_default(),
            },
        );
        let embed_row = sql(state
            .query_row(
                "select provider,endpoint,model,dimensions,enabled from embedding_config where id=1",
                [],
                |r| {
                    Ok((
                        r.get::<_, String>(0)?,
                        r.get::<_, String>(1)?,
                        r.get::<_, String>(2)?,
                        r.get::<_, i64>(3)?,
                        r.get::<_, bool>(4)?,
                    ))
                },
            )
            .optional())?;
        let (embed, embed_name) = match embed_row {
            Some((provider, endpoint, model, dimensions, true))
                if provider != "disabled" && !model.is_empty() =>
            {
                let key = provider_key(state, "embedding")?;
                (
                    Some(EmbedCfg {
                        provider: provider.clone(),
                        endpoint,
                        model: model.clone(),
                        dimensions,
                        key,
                    }),
                    format!("{provider}:{model}"),
                )
            }
            _ => (None, "offline".to_string()),
        };
        let mut inner = self.0.lock().map_err(|_| DOWN)?;
        inner.local = local;
        inner.embed = embed;
        inner.routing_mode = routing_mode;
        inner.roles = roles;
        if inner.embed_model != embed_name {
            // Bounded owner-driven reloads only; the model name is at most 320 bytes.
            inner.embed_model = Box::leak(embed_name.into_boxed_str());
        }
        Ok(())
    }
    pub fn local(&self) -> Option<LocalCfg> {
        self.0.lock().ok().and_then(|i| i.local.clone())
    }
    pub fn embed(&self) -> Option<EmbedCfg> {
        self.0.lock().ok().and_then(|i| i.embed.clone())
    }
    /// True when the owner selected offline-only AI mode. Fail closed if the
    /// runtime lock is unavailable.
    pub fn offline_only(&self) -> bool {
        self.0
            .lock()
            .map(|i| i.routing_mode == "offline_only")
            .unwrap_or(true)
    }
}

fn loopback_endpoint(url: &str) -> bool {
    url.starts_with("http://127.0.0.1:") || url.starts_with("http://[::1]:")
}

fn mem_available_kb() -> Option<u64> {
    let text = std::fs::read_to_string("/proc/meminfo").ok()?;
    text.lines()
        .find_map(|l| l.strip_prefix("MemAvailable:"))?
        .split_whitespace()
        .next()?
        .parse()
        .ok()
}

struct ChildState {
    name: String,
    child: Child,
    last_used: Instant,
}

static LOCAL_CHILD: Mutex<Option<ChildState>> = Mutex::new(None);

fn stop_child(name: Option<&str>) {
    if let Ok(mut slot) = LOCAL_CHILD.lock() {
        let matches = slot
            .as_ref()
            .is_some_and(|c| name.is_none_or(|n| n == c.name));
        if matches {
            if let Some(mut c) = slot.take() {
                let _ = c.child.kill();
                let _ = c.child.wait();
            }
        }
    }
}

fn health_url(endpoint: &str) -> Option<String> {
    let base = endpoint
        .strip_suffix("/v1/chat/completions")
        .or_else(|| endpoint.strip_suffix("/v1/completions"))?;
    Some(format!("{base}/health"))
}

fn ensure_local(cfg: &LocalCfg) -> bool {
    if cfg.required_mb > 0 {
        match mem_available_kb() {
            Some(kb) if kb >= cfg.required_mb.saturating_mul(1024) + 150 * 1024 => {}
            _ => {
                stop_child(None);
                return false;
            }
        }
    }
    let now = Instant::now();
    {
        let Ok(mut slot) = LOCAL_CHILD.lock() else {
            return false;
        };
        let mut replace = false;
        if let Some(c) = slot.as_mut() {
            let exited = c.child.try_wait().map(|s| s.is_some()).unwrap_or(true);
            let idle = cfg.idle_seconds > 0
                && now.duration_since(c.last_used).as_secs() > cfg.idle_seconds;
            if c.name != cfg.name || exited || idle {
                replace = true;
            } else {
                c.last_used = now;
                return true;
            }
        }
        if replace {
            if let Some(mut old) = slot.take() {
                let _ = old.child.kill();
                let _ = old.child.wait();
            }
        }
    }
    let Some(command) = &cfg.command else {
        // An external supervisor (jarvisd) owns the process.
        return true;
    };
    let threads = cfg.threads.clamp(1, 8).to_string();
    let mut cmd = Command::new(command);
    cmd.args(&cfg.args);
    if command
        .rsplit('/')
        .next()
        .is_some_and(|n| n.contains("llama"))
        && !cfg.args.iter().any(|a| a == "-t" || a == "--threads")
    {
        cmd.args(["-t", &threads]);
    }
    let Some(mut child) = cmd
        .env_clear()
        .env("PATH", "/usr/bin:/bin")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .ok()
    else {
        return false;
    };
    let started = Instant::now();
    let deadline = Duration::from_millis(cfg.startup_ms.max(1000));
    let healthy = loop {
        if let Ok(Some(_)) = child.try_wait() {
            break false;
        }
        if let Some(url) = health_url(&cfg.endpoint) {
            if crate::cloud::agent(Duration::from_secs(1))
                .get(&url)
                .call()
                .is_ok_and(|r| r.status().is_success())
            {
                break true;
            }
        } else {
            break true;
        }
        if started.elapsed() >= deadline {
            break false;
        }
        std::thread::sleep(Duration::from_millis(200));
    };
    if !healthy {
        let _ = child.kill();
        let _ = child.wait();
        return false;
    }
    if let Ok(mut slot) = LOCAL_CHILD.lock() {
        if let Some(mut old) = slot.take() {
            let _ = old.child.kill();
            let _ = old.child.wait();
        }
        *slot = Some(ChildState {
            name: cfg.name.clone(),
            child,
            last_used: Instant::now(),
        });
    }
    true
}

/// Optional local llama.cpp-compatible model behind the existing brain model
/// interface. Any missing, disabled or failing model returns None so the
/// deterministic rules and offline fallback keep working.
#[derive(Clone, Default)]
pub struct LocalModel {
    pub runtime: Runtime,
}

impl Model for LocalModel {
    fn complete(&mut self, prompt: &Prompt) -> Option<Completion> {
        let cfg = self.runtime.local()?;
        if !valid_endpoint("local", &cfg.endpoint) {
            return None;
        }
        // Offline-only AI mode refuses an external inference endpoint even if
        // it is registered as a "local" model.
        if self.runtime.offline_only() && !loopback_endpoint(&cfg.endpoint) {
            return None;
        }
        // One shared heavy slot with speech recognition and embeddings. A
        // failed memory check never starts a process.
        let Some(_heavy) = jarvis_core::heavy::acquire(cfg.required_mb) else {
            stop_child(None);
            return None;
        };
        if !ensure_local(&cfg) {
            return None;
        }
        let grammar = prompt.grammar();
        let max_tokens = match prompt.task() {
            jarvis_brain::Task::Router => 128,
            jarvis_brain::Task::Extractor => 128,
            jarvis_brain::Task::Reader | jarvis_brain::Task::Cloud => 300,
            _ => 256,
        };
        let mut body = json!({
            "model": cfg.name,
            "messages": [
                {"role":"system","content":prompt.system()},
                {"role":"user","content":prompt.data()}
            ],
            "temperature": 0,
            "max_tokens": max_tokens,
            "stream": false,
            "n_ctx": cfg.context
        });
        if let Some(g) = grammar {
            body["grammar"] = json!(g);
        }
        let mut res = crate::cloud::agent(Duration::from_millis(cfg.generation_ms.max(1000)))
            .post(&cfg.endpoint)
            .header("content-type", "application/json")
            .send(body.to_string().as_bytes())
            .ok()?;
        if res.status().as_u16() != 200 {
            return None;
        }
        let bytes = res
            .body_mut()
            .with_config()
            .limit(65536)
            .read_to_vec()
            .ok()?;
        let v: Value = serde_json::from_slice(&bytes).ok()?;
        let text = v["choices"][0]["message"]["content"].as_str()?.to_string();
        if text.len() > 2048 {
            return None;
        }
        Some(Completion {
            text,
            log_probs: vec![-0.1],
        })
    }
}

/// Raw completion through the configured local model for owner-authorized peer
/// inference. Returns None when no local model is ready or the call fails;
/// callers then report an honest provider error.
pub fn local_complete(runtime: &Runtime, prompt: &str) -> Option<String> {
    let cfg = runtime.local()?;
    if cfg.endpoint.is_empty() || !valid_endpoint("local", &cfg.endpoint) {
        return None;
    }
    if runtime.offline_only() && !loopback_endpoint(&cfg.endpoint) {
        return None;
    }
    let _heavy = jarvis_core::heavy::acquire(cfg.required_mb)?;
    if !ensure_local(&cfg) {
        return None;
    }
    let body = json!({
        "model": cfg.name,
        "messages": [{"role":"user","content": prompt}],
        "temperature": 0,
        "max_tokens": 512,
        "stream": false,
        "n_ctx": cfg.context
    });
    let mut res = crate::cloud::agent(Duration::from_millis(cfg.generation_ms.max(1000)))
        .post(&cfg.endpoint)
        .header("content-type", "application/json")
        .send(body.to_string().as_bytes())
        .ok()?;
    if res.status().as_u16() != 200 {
        return None;
    }
    let bytes = res
        .body_mut()
        .with_config()
        .limit(65536)
        .read_to_vec()
        .ok()?;
    let v: Value = serde_json::from_slice(&bytes).ok()?;
    let text = v["choices"][0]["message"]["content"].as_str()?.to_string();
    if text.trim().is_empty() || text.len() > 8192 {
        return None;
    }
    Some(text)
}

fn quantize(v: &[f64]) -> jarvis_storage::Result<Vec<u8>> {
    let length = v.iter().map(|x| x * x).sum::<f64>().sqrt();
    if !length.is_finite() || length == 0. || v.len() > 4096 {
        return Err(jarvis_storage::Error::Invalid);
    }
    Ok(v.iter()
        .map(|x| (127. * (x / length)).round() as i8 as u8)
        .collect())
}

/// Optional embedding backend behind the existing storage embedder interface.
/// With no configured backend it returns Unavailable and retrieval falls back
/// to full-text and trigram search.
#[derive(Clone, Default)]
pub struct GatewayEmbedder {
    pub runtime: Runtime,
}

impl Embedder for GatewayEmbedder {
    fn model(&self) -> &str {
        self.runtime
            .0
            .lock()
            .map(|i| i.embed_model)
            .unwrap_or("offline")
    }
    fn embed(&self, text: &str) -> jarvis_storage::Result<Vec<u8>> {
        let cfg = self
            .runtime
            .embed()
            .ok_or(jarvis_storage::Error::Unavailable)?;
        // Offline-only AI mode prevents external embedding requests. A
        // loopback embedding server is still local and remains eligible.
        if self.runtime.offline_only() && !loopback_endpoint(&cfg.endpoint) {
            return Err(jarvis_storage::Error::Unavailable);
        }
        // Serialize with local model inference and speech recognition.
        let _heavy = jarvis_core::heavy::acquire(0).ok_or(jarvis_storage::Error::Unavailable)?;
        if text.len() > 65536 || !valid_endpoint(&cfg.provider, &cfg.endpoint) {
            return Err(jarvis_storage::Error::Invalid);
        }
        let body = json!({"model": cfg.model, "input": text}).to_string();
        let mut req = crate::cloud::agent(Duration::from_secs(10))
            .post(&cfg.endpoint)
            .header("content-type", "application/json");
        if let Some(key) = &cfg.key {
            req = req.header("authorization", format!("Bearer {}", key.expose()));
        }
        let mut res = req
            .send(body.as_bytes())
            .map_err(|_| jarvis_storage::Error::Unavailable)?;
        if res.status().as_u16() != 200 {
            return Err(jarvis_storage::Error::Unavailable);
        }
        let bytes = res
            .body_mut()
            .with_config()
            .limit(256 * 1024)
            .read_to_vec()
            .map_err(|_| jarvis_storage::Error::Unavailable)?;
        let v: Value =
            serde_json::from_slice(&bytes).map_err(|_| jarvis_storage::Error::Invalid)?;
        let vector: Vec<f64> = v["data"][0]["embedding"]
            .as_array()
            .ok_or(jarvis_storage::Error::Invalid)?
            .iter()
            .map(|x| x.as_f64().ok_or(jarvis_storage::Error::Invalid))
            .collect::<jarvis_storage::Result<Vec<_>>>()?;
        if cfg.dimensions > 0 && vector.len() as i64 != cfg.dimensions {
            return Err(jarvis_storage::Error::Invalid);
        }
        quantize(&vector)
    }
}

/// Load one enabled provider for the cloud worker when the owner configured it
/// through the provider manager. Returns None if no usable provider exists.
pub type CloudSelection = (ProviderRow, Secret<String>, (i64, i64, i64, i64));

pub fn cloud_providers(conn: &Connection, role: &str) -> Result<Vec<CloudSelection>> {
    let (mode, roles) = load_routing(conn)?;
    if mode == "offline_only" {
        return Ok(vec![]);
    }
    let providers = provider_rows(conn)?;
    let locals = local_names(conn)?;
    let chain = choose_chain(&mode, role, &roles, &providers, &locals, true, false);
    let mut out = Vec::new();
    for target in chain {
        if target.local {
            continue;
        }
        let Some(provider) = providers.iter().find(|p| p.name == target.provider) else {
            continue;
        };
        let mut provider = provider.clone();
        // A role-specific `provider:model` override must reach the request,
        // including for fallback targets.
        provider.model = target.model.clone();
        let Some(key) = provider_key(conn, &provider.name)? else {
            continue;
        };
        let limits: (i64, i64, i64, i64) = sql(conn.query_row(
            "select daily_tokens,daily_micros,max_call_micros,timeout_ms from providers where name=?",
            [&provider.name],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        ))?;
        out.push((provider, key, limits));
    }
    Ok(out)
}

fn local_names(conn: &Connection) -> Result<Vec<String>> {
    let mut stmt = sql(conn.prepare("select name from local_models where enabled=1 limit 1"))?;
    let names = sql(stmt.query_map([], |r| r.get::<_, String>(0)))?
        .collect::<rusqlite::Result<Vec<_>>>()
        .map_err(|_| BAD)?;
    Ok(names)
}

/// Local model health test used by the CLI and dashboard.
pub fn test_local_model(conn: &Connection, name: &str) -> Result<Value> {
    if !safe_name(name) {
        return Err(BAD);
    }
    let (endpoint, path, expected): (String, String, Option<String>) = sql(conn
        .query_row(
            "select endpoint,path,sha256 from local_models where name=?",
            [name],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .optional())?
    .ok_or(MISS)?;
    let file_ok = file_sha256(&path).is_ok_and(|h| expected.as_deref() == Some(h.as_str()));
    let url = health_url(&endpoint).unwrap_or_else(|| endpoint.clone());
    let endpoint_ok = valid_endpoint("local", &endpoint)
        && crate::cloud::agent(Duration::from_secs(3))
            .get(&url)
            .call()
            .is_ok_and(|r| r.status().is_success());
    Ok(json!({
        "name": name, "file_valid": file_ok, "endpoint": endpoint,
        "endpoint_ready": endpoint_ok, "ok": file_ok && endpoint_ok
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(name: &str, kind: &str, cost: &str) -> ProviderRow {
        ProviderRow {
            name: name.into(),
            kind: kind.into(),
            endpoint: "https://example.invalid/v1/chat/completions".into(),
            model: format!("{name}-model"),
            enabled: true,
            cost: cost.into(),
        }
    }

    #[test]
    fn routing_respects_mode_offline_and_sensitivity() {
        let roles = BTreeMap::new();
        let cloud = vec![row("paid", "openai", "paid"), row("free", "groq", "free")];
        let local = vec!["qwen".to_string()];
        // offline_only never returns a cloud target
        assert_eq!(
            choose_target(
                "offline_only",
                "conversation",
                &roles,
                &cloud,
                &local,
                true,
                false
            )
            .unwrap()
            .provider,
            "local"
        );
        assert!(choose_target(
            "offline_only",
            "conversation",
            &roles,
            &cloud,
            &[],
            true,
            false
        )
        .is_none());
        // offline network falls back to local only
        assert!(
            choose_target(
                "cloud_preferred",
                "conversation",
                &roles,
                &cloud,
                &local,
                false,
                false
            )
            .unwrap()
            .local
        );
        // sensitive data never goes to cloud
        assert!(choose_target(
            "cloud_preferred",
            "conversation",
            &roles,
            &cloud,
            &[],
            true,
            true
        )
        .is_none());
        // cost optimized picks free cloud before paid when no local model
        assert_eq!(
            choose_target(
                "cost_optimized",
                "conversation",
                &roles,
                &cloud,
                &[],
                true,
                false
            )
            .unwrap()
            .provider,
            "free"
        );
        // quality optimized picks the high-quality provider
        assert_eq!(
            choose_target(
                "quality_optimized",
                "reasoning",
                &roles,
                &cloud,
                &[],
                true,
                false
            )
            .unwrap()
            .provider,
            "paid"
        );
        // manual with explicit role selects only that target
        let mut manual = BTreeMap::new();
        manual.insert("coding".to_string(), "free".to_string());
        assert_eq!(
            choose_target("manual", "coding", &manual, &cloud, &local, true, false)
                .unwrap()
                .provider,
            "free"
        );
        manual.insert("coding".to_string(), "missing".to_string());
        assert!(choose_target("manual", "coding", &manual, &cloud, &local, true, false).is_none());
        // disabled providers are never chosen
        let mut disabled = cloud.clone();
        disabled[0].enabled = false;
        disabled[1].enabled = false;
        assert!(choose_target(
            "automatic",
            "conversation",
            &roles,
            &disabled,
            &[],
            true,
            false
        )
        .is_none());
    }

    #[test]
    fn routing_chain_orders_fallbacks_and_role_models() {
        let roles = BTreeMap::new();
        let cloud = vec![row("paid", "openai", "paid"), row("free", "groq", "free")];
        let local = vec!["qwen".to_string()];
        // Cloud-first automatic: free cloud, then local; explicit paid is
        // never selected without a paid-allowing mode.
        let chain = choose_chain(
            "automatic",
            "conversation",
            &roles,
            &cloud,
            &local,
            true,
            false,
        );
        assert_eq!(
            chain
                .iter()
                .map(|t| t.provider.as_str())
                .collect::<Vec<_>>(),
            vec!["free", "local"]
        );
        // Unknown-cost providers are ordered before paid in explicit cloud
        // modes, and free_only excludes both unknown and paid providers.
        let mixed = vec![
            row("paid", "openai", "paid"),
            row("unknown", "openai", "unknown"),
            row("free", "groq", "free"),
        ];
        let chain = choose_chain(
            "cloud_preferred",
            "conversation",
            &roles,
            &mixed,
            &[],
            true,
            false,
        );
        assert_eq!(
            chain
                .iter()
                .map(|t| t.provider.as_str())
                .collect::<Vec<_>>(),
            vec!["free", "unknown", "paid"]
        );
        let chain = choose_chain(
            "free_only",
            "conversation",
            &roles,
            &mixed,
            &local,
            true,
            false,
        );
        assert_eq!(
            chain
                .iter()
                .map(|t| t.provider.as_str())
                .collect::<Vec<_>>(),
            vec!["free", "local"]
        );
        // Cloud preferred puts every cloud target before local.
        let chain = choose_chain(
            "cloud_preferred",
            "conversation",
            &roles,
            &cloud,
            &local,
            true,
            false,
        );
        assert_eq!(chain[0].provider, "free");
        assert_eq!(chain[2].provider, "local");
        // Quality optimized ranks the stronger provider first.
        let chain = choose_chain(
            "quality_optimized",
            "reasoning",
            &roles,
            &cloud,
            &local,
            true,
            false,
        );
        assert_eq!(chain[0].provider, "paid");
        // Offline only never includes cloud, even with a role assignment.
        let mut assigned = BTreeMap::new();
        assigned.insert("conversation".into(), "paid".into());
        let chain = choose_chain(
            "offline_only",
            "conversation",
            &assigned,
            &cloud,
            &local,
            true,
            false,
        );
        assert_eq!(chain.len(), 1);
        assert!(chain[0].local);
        // Sensitive data never leaves the device.
        assert!(choose_chain(
            "cloud_preferred",
            "conversation",
            &roles,
            &cloud,
            &[],
            true,
            true
        )
        .is_empty());
        // A role can select a specific model on a provider.
        let mut model_role = BTreeMap::new();
        model_role.insert("coding".into(), "free:qwen-coder".into());
        let chain = choose_chain("manual", "coding", &model_role, &cloud, &local, true, false);
        assert_eq!(chain.len(), 1);
        assert_eq!(chain[0].provider, "free");
        assert_eq!(chain[0].model, "qwen-coder");
        // Manual never silently falls back to another provider.
        let mut missing = BTreeMap::new();
        missing.insert("coding".into(), "missing".into());
        assert!(choose_chain("manual", "coding", &missing, &cloud, &local, true, false).is_empty());
    }

    #[test]
    fn provider_crud_never_returns_key() {
        let state = Connection::open_in_memory().unwrap();
        state.execute_batch(include_str!("state.sql")).unwrap();
        let created = upsert_provider(
            &state,
            &json!({"name":"groq","kind":"groq","model":"llama","api_key":"JARVIS_CANARY_SECRET_7f3a91","enabled":true}),
            1,
        )
        .unwrap();
        assert_eq!(created["cost"], "unknown");
        assert!(!created.to_string().contains("CANARY"));
        let gemini = upsert_provider(
            &state,
            &json!({"name":"gemini","kind":"gemini","model":"gemini-model","api_key":"key"}),
            1,
        )
        .unwrap();
        assert_eq!(
            gemini["endpoint"],
            "https://generativelanguage.googleapis.com/v1beta/openai/chat/completions"
        );
        assert_eq!(gemini["cost"], "unknown");
        let listed = json!(list_providers(&state).unwrap());
        assert!(!listed.to_string().contains("CANARY"));
        assert!(listed[0]["has_key"] == true);
        assert!(provider_key(&state, "groq").unwrap().is_some());
        assert!(upsert_provider(
            &state,
            &json!({"name":"bad","kind":"unknown","model":"x"}),
            1
        )
        .is_err());
        assert!(upsert_provider(
            &state,
            &json!({"name":"x","kind":"custom","endpoint":"http://example.com/v1","model":"m"}),
            1
        )
        .is_err());
        assert!(remove_provider(&state, "groq").unwrap());
        assert!(provider_key(&state, "groq").unwrap().is_none());
    }

    #[test]
    fn byok_policy_free_paid_unknown_models_and_persistence() {
        let path = std::env::temp_dir().join(format!(
            "jarvis-byok-policy-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        {
            let state = Connection::open(&path).unwrap();
            state.execute_batch(include_str!("state.sql")).unwrap();
            // Free-only mode is optional: the default is cloud-first automatic.
            assert_eq!(load_routing(&state).unwrap().0, "automatic");
            // Every cloud kind defaults to unknown cost. The owner must
            // classify it after checking the account.
            let unknown = upsert_provider(
                &state,
                &json!({"name":"unknown","kind":"groq","model":"unknown-model","api_key":"key-u","enabled":true}),
                1,
            )
            .unwrap();
            assert_eq!(unknown["cost"], "unknown");
            // Owners can select free providers.
            let free = upsert_provider(
                &state,
                &json!({"name":"free","kind":"groq","model":"free-model","cost":"free","api_key":"key-f","enabled":true}),
                1,
            )
            .unwrap();
            assert_eq!(free["cost"], "free");
            // Owners can select explicitly authorized paid providers, but
            // automatic still never routes to them.
            upsert_provider(
                &state,
                &json!({"name":"paid","kind":"openai","model":"paid-model","cost":"paid","api_key":"key-p","enabled":true}),
                1,
            )
            .unwrap();
            let (mode, roles) = load_routing(&state).unwrap();
            let providers = provider_rows(&state).unwrap();
            let chain = choose_chain(&mode, "conversation", &roles, &providers, &[], true, false);
            assert_eq!(
                chain
                    .iter()
                    .map(|t| t.provider.as_str())
                    .collect::<Vec<_>>(),
                vec!["free", "unknown"]
            );
            // free_only is an explicit choice; it skips unknown and paid.
            let frozen = choose_chain(
                "free_only",
                "conversation",
                &roles,
                &providers,
                &[],
                true,
                false,
            );
            assert_eq!(
                frozen
                    .iter()
                    .map(|t| t.provider.as_str())
                    .collect::<Vec<_>>(),
                vec!["free"]
            );
            // Unknown cost requires owner authorization: a disabled unknown
            // provider is never chosen, not even in automatic mode.
            upsert_provider(
                &state,
                &json!({"name":"unknown","kind":"groq","model":"unknown-model","enabled":false}),
                2,
            )
            .unwrap();
            assert!(provider_rows(&state)
                .unwrap()
                .iter()
                .all(|p| p.name != "unknown"));
            // Model selection persists.
            upsert_provider(
                &state,
                &json!({"name":"free","kind":"groq","model":"free-model-v2","cost":"free","enabled":true}),
                2,
            )
            .unwrap();
        }
        {
            let state = Connection::open(&path).unwrap();
            assert_eq!(
                find_provider(&state, "free").unwrap().unwrap().model,
                "free-model-v2"
            );
            assert_eq!(
                find_provider(&state, "unknown").unwrap().unwrap().cost,
                "unknown"
            );
            // A stored role override names an exact provider and model. The
            // unknown provider is re-enabled only by an explicit owner edit.
            upsert_provider(
                &state,
                &json!({"name":"unknown","kind":"groq","model":"unknown-model","enabled":true}),
                3,
            )
            .unwrap();
            set_routing(
                &state,
                &json!({"mode":"manual","roles":{"conversation":"paid:paid-model","reasoning":"free:free-reasoner","coding":"unknown"}}),
            )
            .unwrap();
        }
        {
            let state = Connection::open(&path).unwrap();
            let (mode, roles) = load_routing(&state).unwrap();
            assert_eq!(mode, "manual");
            assert_eq!(roles.get("reasoning").unwrap(), "free:free-reasoner");
            let sel = cloud_providers(&state, "conversation").unwrap();
            assert_eq!(sel.len(), 1);
            assert_eq!(sel[0].0.name, "paid");
            assert_eq!(sel[0].0.model, "paid-model");
            let sel = cloud_providers(&state, "reasoning").unwrap();
            assert_eq!(sel[0].0.name, "free");
            assert_eq!(sel[0].0.model, "free-reasoner");
            let sel = cloud_providers(&state, "coding").unwrap();
            assert_eq!(sel[0].0.name, "unknown");
            assert_eq!(sel[0].0.model, "unknown-model");
        }
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn invalid_role_overrides_are_rejected() {
        let state = Connection::open_in_memory().unwrap();
        state.execute_batch(include_str!("state.sql")).unwrap();
        // Invalid role values are refused before they are persisted.
        let mut bad_values = vec![
            "".to_string(),
            " ".to_string(),
            "groq:".to_string(),
            ":model".to_string(),
            "groq:bad model".to_string(),
            "groq:bad\nmodel".to_string(),
            "bad provider:model".to_string(),
            "../x:model".to_string(),
            "groq:model;rm".to_string(),
            "groq:model?x=1".to_string(),
            "groq".repeat(20),
        ];
        bad_values.push(format!("groq:{}", "m".repeat(257)));
        for bad in &bad_values {
            assert!(
                set_routing(
                    &state,
                    &json!({"mode":"automatic","roles":{"conversation":bad}}),
                )
                .is_err(),
                "invalid role override was accepted: {bad:?}"
            );
        }
        // Unknown role names, wrong JSON shapes and unknown modes are refused.
        for body in [
            json!({"mode":"automatic","roles":{"unknown_role":"groq"}}),
            json!({"mode":"automatic","roles":{"conversation":123}}),
            json!({"mode":"automatic","roles":["groq"]}),
            json!({"mode":"not_a_mode","roles":{"conversation":"groq"}}),
            json!({"roles":{"conversation":"groq"}}),
        ] {
            assert!(set_routing(&state, &body).is_err(), "accepted {body}");
        }
        // Valid overrides keep working, including provider/model and tags.
        set_routing(
            &state,
            &json!({"mode":"manual","roles":{"conversation":"groq:llama-3.3-70b-versatile","coding":"local:qwen2.5-coder","tools":"openrouter:meta-llama/llama-3.3-70b-instruct:free","reasoning":"groq"}}),
        )
        .unwrap();
        let (mode, roles) = load_routing(&state).unwrap();
        assert_eq!(mode, "manual");
        assert_eq!(
            roles.get("conversation").unwrap(),
            "groq:llama-3.3-70b-versatile"
        );
        assert_eq!(roles.get("coding").unwrap(), "local:qwen2.5-coder");
        assert_eq!(
            roles.get("tools").unwrap(),
            "openrouter:meta-llama/llama-3.3-70b-instruct:free"
        );
        // A tampered database value fails validation on load.
        state
            .execute(
                "update routing set roles=? where id=1",
                [r#"{"conversation":"bad role!"}"#],
            )
            .unwrap();
        assert!(load_routing(&state).is_err());
        state
            .execute(
                "update routing set roles=? where id=1",
                [r#"{"unknown_role":"groq"}"#],
            )
            .unwrap();
        assert!(load_routing(&state).is_err());
    }

    #[test]
    fn unauthorized_provider_fallbacks_are_never_selected() {
        let paid = row("paid", "openai", "paid");
        let free = row("free", "groq", "free");
        let unknown = row("unknown", "openai", "unknown");
        let mut disabled = row("disabled-free", "groq", "free");
        disabled.enabled = false;
        let providers = vec![paid.clone(), free.clone(), unknown.clone(), disabled];
        let mut role_paid = BTreeMap::new();
        role_paid.insert("conversation".to_string(), "paid".to_string());
        role_paid.insert("reasoning".to_string(), "paid:paid-model".to_string());
        // automatic never selects an explicitly paid provider, even when a
        // role override names it; only free and unknown fallbacks remain.
        for role in ["conversation", "reasoning"] {
            let chain = choose_chain("automatic", role, &role_paid, &providers, &[], true, false);
            assert_eq!(
                chain
                    .iter()
                    .map(|t| t.provider.as_str())
                    .collect::<Vec<_>>(),
                vec!["free", "unknown"],
                "{role}"
            );
        }
        // A paid provider is not a fallback when it is the only provider.
        assert!(choose_chain(
            "automatic",
            "conversation",
            &BTreeMap::new(),
            std::slice::from_ref(&paid),
            &[],
            true,
            false
        )
        .is_empty());
        assert!(choose_chain(
            "cost_optimized",
            "conversation",
            &BTreeMap::new(),
            std::slice::from_ref(&paid),
            &[],
            true,
            false
        )
        .is_empty());
        // free_only skips paid and unknown even as fallbacks or role targets.
        let chain = choose_chain(
            "free_only",
            "conversation",
            &role_paid,
            &providers,
            &[],
            true,
            false,
        );
        assert_eq!(
            chain
                .iter()
                .map(|t| t.provider.as_str())
                .collect::<Vec<_>>(),
            vec!["free"]
        );
        assert!(choose_chain(
            "free_only",
            "conversation",
            &BTreeMap::new(),
            std::slice::from_ref(&unknown),
            &[],
            true,
            false
        )
        .is_empty());
        // Disabled providers and missing explicit targets never fall back in
        // manual mode.
        for target in ["disabled-free", "missing", "free"] {
            let mut manual = BTreeMap::new();
            manual.insert("conversation".to_string(), target.to_string());
            let chain = choose_chain(
                "manual",
                "conversation",
                &manual,
                &providers,
                &[],
                true,
                false,
            );
            if target == "free" {
                assert_eq!(chain.len(), 1);
                assert_eq!(chain[0].provider, "free");
            } else {
                assert!(chain.is_empty(), "{target} was selected as fallback");
            }
        }
        // Sensitive requests and offline operation never fall back to cloud.
        assert!(choose_chain(
            "automatic",
            "conversation",
            &role_paid,
            &providers,
            &[],
            true,
            true
        )
        .is_empty());
        assert!(choose_chain(
            "automatic",
            "conversation",
            &BTreeMap::new(),
            &providers,
            &[],
            false,
            false
        )
        .is_empty());
    }

    #[test]
    fn offline_only_blocks_external_embeddings() {
        let rt = Runtime::default();
        {
            let mut inner = rt.0.lock().unwrap();
            inner.routing_mode = "offline_only".into();
            inner.embed = Some(EmbedCfg {
                provider: "openai".into(),
                endpoint: "https://api.openai.com/v1/embeddings".into(),
                model: "embed".into(),
                dimensions: 0,
                key: None,
            });
        }
        assert!(rt.offline_only());
        let embedder = GatewayEmbedder {
            runtime: rt.clone(),
        };
        assert!(matches!(
            embedder.embed("hello"),
            Err(jarvis_storage::Error::Unavailable)
        ));
        // Local loopback embeddings remain eligible in offline-only mode; the
        // guard does not block before attempting the local endpoint.
        {
            let mut inner = rt.0.lock().unwrap();
            inner.embed = Some(EmbedCfg {
                provider: "local".into(),
                endpoint: "http://127.0.0.1:9/v1/embeddings".into(),
                model: "embed".into(),
                dimensions: 0,
                key: None,
            });
        }
        assert!(matches!(
            embedder.embed("hello"),
            Err(jarvis_storage::Error::Unavailable)
        ));
    }

    #[test]
    fn local_model_runtime_uses_compatible_endpoint_through_brain() {
        // Fake llama.cpp-compatible endpoint on loopback.
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let server = std::thread::spawn(move || {
            use std::io::{Read, Write};
            for _ in 0..2 {
                let (mut s, _) = listener.accept().unwrap();
                s.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
                let mut raw = Vec::new();
                let mut buf = [0u8; 4096];
                let mut routed = false;
                loop {
                    let n = s.read(&mut buf).unwrap();
                    if n == 0 {
                        break;
                    }
                    raw.extend_from_slice(&buf[..n]);
                    let text = String::from_utf8_lossy(&raw);
                    if let Some((head, body)) = text.split_once("\r\n\r\n") {
                        let len = head
                            .lines()
                            .find_map(|l| l.strip_prefix("content-length: "))
                            .and_then(|v| v.parse::<usize>().ok())
                            .unwrap_or(0);
                        if body.len() >= len {
                            assert!(body.contains("\"model\":\"qwen\""));
                            routed = body.contains("\"grammar\"");
                            break;
                        }
                    }
                }
                let content = if routed {
                    r#"{"tool":"chat","args":{}}"#
                } else {
                    "local answer"
                };
                let body = json!({"choices":[{"message":{"content":content}}]}).to_string();
                write!(
                    s,
                    "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{}",
                    body.len(),
                    body
                )
                .unwrap();
            }
        });
        let rt = Runtime::default();
        {
            let mut inner = rt.0.lock().unwrap();
            inner.local = Some(LocalCfg {
                name: "qwen".into(),
                endpoint: format!("http://127.0.0.1:{}/v1/chat/completions", addr.port()),
                context: 2048,
                threads: 2,
                startup_ms: 1000,
                generation_ms: 3000,
                idle_seconds: 60,
                required_mb: 0,
                command: None,
                args: vec![],
            });
        }
        let mut brain = jarvis_brain::Brain::new(
            Store::open(":memory:").unwrap(),
            LocalModel { runtime: rt },
            jarvis_core::Fake {
                wall: 1,
                ..Default::default()
            },
            jarvis_storage::retrieval::FakeEmbedder,
            "UTC",
        );
        let reply = brain
            .handle("hello", jarvis_brain::Context::default())
            .unwrap();
        assert!(matches!(reply, jarvis_brain::Reply::Text(t) if t == "local answer"));
        server.join().unwrap();
    }
}
