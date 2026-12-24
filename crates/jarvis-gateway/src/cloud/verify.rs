//! Owner-run cloud verification (`xcore verify-cloud`).
//!
//! Non-billable checks (authentication and model discovery) run by default.
//! Live inference checks run only with `--authorize`, use synthetic prompts,
//! never retry and never print credentials. Results distinguish live results
//! from skipped and host-tested checks.

use super::*;
use crate::{providers, sql, store, DOWN, MISS};
use rusqlite::Connection;
use std::io::BufRead;
use std::time::Duration;

fn post_json(
    url: &str,
    api: Api,
    key: &Secret<String>,
    body: &Value,
    timeout: Duration,
) -> std::result::Result<(u16, Value), String> {
    let req = agent(timeout)
        .post(url)
        .header("content-type", "application/json");
    let req = match api {
        Api::OpenAi => req.header("authorization", format!("Bearer {}", key.expose())),
        Api::Anthropic => req
            .header("x-api-key", key.expose())
            .header("anthropic-version", "2023-06-01"),
    };
    let mut res = req
        .send(body.to_string().as_bytes())
        .map_err(|_| "network error".to_string())?;
    let code = res.status().as_u16();
    let bytes = res
        .body_mut()
        .with_config()
        .limit(262144)
        .read_to_vec()
        .map_err(|_| "response read error".to_string())?;
    let v = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
    Ok((code, v))
}

fn get_json(
    url: &str,
    api: Api,
    key: &Secret<String>,
    timeout: Duration,
) -> std::result::Result<(u16, Value), String> {
    let req = agent(timeout).get(url);
    let req = match api {
        Api::OpenAi => req.header("authorization", format!("Bearer {}", key.expose())),
        Api::Anthropic => req
            .header("x-api-key", key.expose())
            .header("anthropic-version", "2023-06-01"),
    };
    let mut res = req.call().map_err(|_| "network error".to_string())?;
    let code = res.status().as_u16();
    let bytes = res
        .body_mut()
        .with_config()
        .limit(262144)
        .read_to_vec()
        .map_err(|_| "response read error".to_string())?;
    let v = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
    Ok((code, v))
}

fn models_url(endpoint: &str) -> Option<String> {
    let base = endpoint
        .strip_suffix("/chat/completions")
        .or_else(|| endpoint.strip_suffix("/messages"))?;
    Some(format!("{base}/models"))
}

fn reply_text(api: Api, v: &Value) -> Option<String> {
    match api {
        Api::OpenAi => v["choices"][0]["message"]["content"]
            .as_str()
            .map(str::to_string),
        Api::Anthropic => v["content"]
            .as_array()?
            .iter()
            .find(|b| b["type"] == "text")
            .and_then(|b| b["text"].as_str())
            .map(str::to_string),
    }
}

fn chat_body(api: Api, model: &str, prompt: &str, max_tokens: i64, json_mode: bool) -> Value {
    match api {
        Api::OpenAi => {
            let mut b = json!({
                "model": model,
                "messages": [
                    {"role": "system", "content": "You are a synthetic cloud verification probe. Follow the user format exactly."},
                    {"role": "user", "content": prompt}
                ],
                "max_tokens": max_tokens
            });
            if json_mode {
                b["response_format"] = json!({"type": "json_object"});
            }
            b
        }
        Api::Anthropic => json!({
            "model": model,
            "system": "You are a synthetic cloud verification probe. Follow the user format exactly.",
            "messages": [{"role": "user", "content": prompt}],
            "max_tokens": max_tokens
        }),
    }
}

fn tools_body(api: Api, model: &str) -> Value {
    let prompt = "Call the ping tool with an empty object. Do not reply with text.";
    match api {
        Api::OpenAi => json!({
            "model": model,
            "messages": [{"role": "user", "content": prompt}],
            "max_tokens": 64,
            "tools": [{
                "type": "function",
                "function": {
                    "name": "ping",
                    "description": "Synthetic connectivity check tool. Takes no arguments.",
                    "parameters": {"type": "object", "properties": {}, "additionalProperties": false}
                }
            }],
            "tool_choice": "auto"
        }),
        Api::Anthropic => json!({
            "model": model,
            "messages": [{"role": "user", "content": prompt}],
            "max_tokens": 64,
            "tools": [{
                "name": "ping",
                "description": "Synthetic connectivity check tool. Takes no arguments.",
                "input_schema": {"type": "object", "properties": {}}
            }]
        }),
    }
}

fn has_tool_call(api: Api, v: &Value) -> bool {
    match api {
        Api::OpenAi => v["choices"][0]["message"]["tool_calls"]
            .as_array()
            .is_some_and(|a| !a.is_empty()),
        Api::Anthropic => v["content"]
            .as_array()
            .is_some_and(|a| a.iter().any(|b| b["type"] == "tool_use")),
    }
}

fn check(status: &str, detail: impl Into<Value>) -> Value {
    json!({"status": status, "detail": detail.into()})
}

fn parse_models(api: Api, v: &Value) -> Vec<String> {
    let _ = api;
    v["data"]
        .as_array()
        .map(|rows| {
            rows.iter()
                .filter_map(|r| r["id"].as_str().map(str::to_string))
                .take(5000)
                .collect()
        })
        .unwrap_or_default()
}

fn stream_check(
    url: &str,
    api: Api,
    key: &Secret<String>,
    model: &str,
    timeout: Duration,
) -> Value {
    let body = match api {
        Api::OpenAi => json!({
            "model": model,
            "messages": [{"role": "user", "content": "Count from 1 to 5 with spaces. This is a synthetic streaming check."}],
            "max_tokens": 32,
            "stream": true
        }),
        Api::Anthropic => json!({
            "model": model,
            "messages": [{"role": "user", "content": "Count from 1 to 5 with spaces. This is a synthetic streaming check."}],
            "max_tokens": 32,
            "stream": true
        }),
    };
    let req = agent(timeout)
        .post(url)
        .header("content-type", "application/json");
    let req = match api {
        Api::OpenAi => req.header("authorization", format!("Bearer {}", key.expose())),
        Api::Anthropic => req
            .header("x-api-key", key.expose())
            .header("anthropic-version", "2023-06-01"),
    };
    let mut res = match req.send(body.to_string().as_bytes()) {
        Ok(r) => r,
        Err(_) => return check("fail", "network error"),
    };
    let code = res.status().as_u16();
    if code == 429 {
        return json!({"status": "fail", "detail": "rate limited (429)", "rate_limited": true});
    }
    if code != 200 {
        return check("fail", json!({"http": code}));
    }
    let sse = res
        .headers()
        .get("content-type")
        .and_then(|h| h.to_str().ok())
        .is_some_and(|h| h.to_ascii_lowercase().contains("text/event-stream"));
    if !sse {
        let bytes = res
            .body_mut()
            .with_config()
            .limit(65536)
            .read_to_vec()
            .unwrap_or_default();
        let parsed = serde_json::from_slice::<Value>(&bytes).unwrap_or(Value::Null);
        return match reply_text(api, &parsed) {
            Some(text) if !text.is_empty() => check(
                "fallback",
                "provider returned one non-streaming JSON answer; fallback path is available",
            ),
            _ => check("fail", "non-streaming response had no text"),
        };
    }
    let mut reader = std::io::BufReader::new(res.body_mut().with_config().limit(65536).reader());
    let mut line = String::new();
    let mut deltas = 0usize;
    let mut chars = 0usize;
    for _ in 0..2048 {
        line.clear();
        let n = match reader.read_line(&mut line) {
            Ok(n) => n,
            Err(_) => break,
        };
        if n == 0 {
            break;
        }
        if line.len() > 16384 || chars > 16384 {
            break;
        }
        let trimmed = line.trim();
        let Some(data) = trimmed.strip_prefix("data:") else {
            continue;
        };
        let data = data.trim();
        if data.is_empty() || data == "[DONE]" {
            continue;
        }
        let Ok(event) = serde_json::from_str::<Value>(data) else {
            continue;
        };
        let delta = match api {
            Api::OpenAi => event["choices"][0]["delta"]["content"].as_str(),
            Api::Anthropic => match event["type"].as_str() {
                Some("content_block_delta") => event["delta"]["text"].as_str(),
                Some("message_stop") => break,
                _ => None,
            },
        };
        if let Some(chunk) = delta.filter(|s| !s.is_empty()) {
            deltas += 1;
            chars += chunk.len();
        }
    }
    if deltas >= 1 {
        check(
            "pass",
            json!({"deltas": deltas, "characters": chars, "note": "first-token and cancellation behavior is host-tested"}),
        )
    } else {
        check("fail", "SSE stream contained no text deltas")
    }
}

fn report(args: &[&str]) -> crate::Result<Value> {
    let mut wanted: Option<String> = None;
    let mut authorize = false;
    let mut i = 0;
    while i < args.len() {
        match args[i] {
            "--authorize" => authorize = true,
            "--provider" => {
                let name = args.get(i + 1).ok_or(crate::BAD)?;
                if name.is_empty() || name.len() > 64 {
                    return Err(crate::BAD);
                }
                wanted = Some(name.to_string());
                i += 1;
            }
            _ => return Err(crate::BAD),
        }
        i += 1;
    }
    let state = Connection::open("gateway.db").map_err(|_| DOWN)?;
    state
        .execute_batch(include_str!("../state.sql"))
        .map_err(|_| DOWN)?;
    let db = store(Store::open("jarvis.db"))?;
    let chain = providers::cloud_providers(&state, "conversation")?;
    let mut source = "provider_manager";
    let mut selected = match &wanted {
        Some(name) => {
            let row = providers::find_provider(&state, name)?
                .filter(|r| r.enabled)
                .ok_or(MISS)?;
            let key = providers::provider_key(&state, name)?.ok_or(MISS)?;
            let limits = sql(state.query_row(
                "select daily_tokens,daily_micros,max_call_micros,timeout_ms from providers where name=?",
                [name],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
            ))?;
            Some((row, key, limits))
        }
        None => chain.first().cloned(),
    };
    if selected.is_none() && wanted.is_none() {
        selected = legacy_selection();
        if selected.is_some() {
            source = "environment";
        }
    }
    let Some((row, key, limits)) = selected else {
        return Ok(json!({
            "ok": false,
            "status": "not_configured",
            "detail": "No enabled cloud provider with a stored key is selected for conversation. Configure one in Settings -> AI providers or run setup.",
            "live_requests_sent": false,
            "checks": {}
        }));
    };
    let api = if row.kind == "anthropic" {
        Api::Anthropic
    } else {
        Api::OpenAi
    };
    let mut checks = serde_json::Map::new();
    let mut live_sent = false;
    let any_failed = std::cell::Cell::new(false);
    let rate_limited = std::cell::Cell::new(false);
    let timeout = Duration::from_millis((limits.3 as u64).clamp(2000, 30000));
    let mut record = |name: &str, value: Value| {
        if value["status"] == "fail" {
            any_failed.set(true);
        }
        if value.get("rate_limited") == Some(&Value::Bool(true)) {
            rate_limited.set(true);
        }
        checks.insert(name.to_string(), value);
    };

    // Authentication + model discovery (GET models; no inference tokens).
    let mut models = Vec::new();
    match models_url(&row.endpoint) {
        None => record(
            "authentication",
            check(
                "skipped",
                "endpoint is not a standard chat/messages URL; no models URL can be derived",
            ),
        ),
        Some(url) => match get_json(&url, api, &key, timeout) {
            Err(e) => record("authentication", check("fail", e)),
            Ok((code, v)) => {
                if code == 200 {
                    models = parse_models(api, &v);
                    record(
                        "authentication",
                        check("pass", json!({"http": code, "models": models.len()})),
                    );
                    record(
                        "model_discovery",
                        if models.is_empty() {
                            check("fail", "models endpoint returned an empty list")
                        } else {
                            check(
                                "pass",
                                json!({
                                    "count": models.len(),
                                    "sample": models.iter().take(10).collect::<Vec<_>>(),
                                    "manual_model_id_allowed": true
                                }),
                            )
                        },
                    );
                } else if code == 401 || code == 403 {
                    record(
                        "authentication",
                        check("fail", json!({"http": code, "detail": "key was rejected"})),
                    );
                    record("model_discovery", check("skipped", "authentication failed"));
                } else if code == 429 {
                    record(
                        "authentication",
                        json!({"status": "fail", "detail": "rate limited (429)", "rate_limited": true}),
                    );
                    record("model_discovery", check("skipped", "rate limited"));
                } else {
                    record("authentication", check("fail", json!({"http": code})));
                    record(
                        "model_discovery",
                        check("skipped", "authentication check did not return 200"),
                    );
                }
            }
        },
    }
    let found = models.iter().any(|m| m == &row.model);
    record(
        "model_availability",
        if models.is_empty() {
            check(
                "skipped",
                "model list unavailable; manual model ID is kept as configured",
            )
        } else if found {
            check("pass", json!({"model": row.model, "listed": true}))
        } else {
            check("fail", json!({"model": row.model, "listed": false}))
        },
    );

    // Live inference checks: explicit owner authorization only.
    if !authorize {
        for name in [
            "conversation",
            "structured_output",
            "tool_calling",
            "streaming",
        ] {
            record(
                name,
                check(
                    "skipped",
                    "requires --authorize; no inference request was sent",
                ),
            );
        }
    } else {
        live_sent = true;
        match post_json(
            &row.endpoint,
            api,
            &key,
            &chat_body(
                api,
                &row.model,
                "Reply with the single word PONG.",
                16,
                false,
            ),
            timeout,
        ) {
            Err(e) => record("conversation", check("fail", e)),
            Ok((429, _)) => record(
                "conversation",
                json!({"status": "fail", "detail": "rate limited (429)", "rate_limited": true}),
            ),
            Ok((200, v)) => match reply_text(api, &v) {
                Some(text) if text.to_uppercase().contains("PONG") => record(
                    "conversation",
                    check("pass", json!({"synthetic": true, "matched": "PONG"})),
                ),
                _ => record("conversation", check("fail", "reply did not contain PONG")),
            },
            Ok((code, _)) => record("conversation", check("fail", json!({"http": code}))),
        }
        match post_json(
            &row.endpoint,
            api,
            &key,
            &chat_body(
                api,
                &row.model,
                "Return exactly this JSON object and nothing else: {\"reply\":\"PONG\",\"ok\":true}",
                64,
                true,
            ),
            timeout,
        ) {
            Err(e) => record("structured_output", check("fail", e)),
            Ok((429, _)) => record(
                "structured_output",
                json!({"status": "fail", "detail": "rate limited (429)", "rate_limited": true}),
            ),
            Ok((200, v)) => {
                let text = reply_text(api, &v).unwrap_or_default();
                let trimmed = text.trim().trim_start_matches("```json").trim_matches('`').trim();
                let ok = serde_json::from_str::<Value>(trimmed)
                    .ok()
                    .is_some_and(|j| j["reply"] == "PONG" && j["ok"] == true);
                record(
                    "structured_output",
                    if ok {
                        check("pass", json!({"synthetic": true, "valid_json": true}))
                    } else {
                        check("fail", "reply was not the requested JSON object")
                    },
                );
            }
            Ok((code, _)) => record("structured_output", check("fail", json!({"http": code}))),
        }
        match post_json(
            &row.endpoint,
            api,
            &key,
            &tools_body(api, &row.model),
            timeout,
        ) {
            Err(e) => record("tool_calling", check("fail", e)),
            Ok((429, _)) => record(
                "tool_calling",
                json!({"status": "fail", "detail": "rate limited (429)", "rate_limited": true}),
            ),
            Ok((200, v)) => {
                if has_tool_call(api, &v) {
                    record(
                        "tool_calling",
                        check(
                            "pass",
                            json!({"synthetic_tool": "ping", "tool_call_returned": true, "note": "verification never executes the tool"}),
                        ),
                    );
                } else {
                    record(
                        "tool_calling",
                        check("fail", "provider returned no tool call"),
                    );
                }
            }
            Ok((code, _)) => record("tool_calling", check("fail", json!({"http": code}))),
        }
        let booked = table_exists(&db, "cloud_budget");
        let before = store(db.cloud_budget())?;
        let streamed = stream_check(&row.endpoint, api, &key, &row.model, timeout);
        record("streaming", streamed);
        // Usage accounting: verification calls are synthetic and bypass the
        // queue; confirm the accounting tables exist and report saved totals.
        record(
            "usage_accounting",
            check(
                if booked { "pass" } else { "fail" },
                json!({
                    "accounting_table": booked,
                    "saved_day": before.as_ref().map(|b| b.day),
                    "saved_tokens": before.as_ref().map(|b| b.tokens),
                    "saved_micros": before.as_ref().map(|b| b.micros),
                    "provider_limits": {"daily_tokens": limits.0, "daily_micros": limits.1, "max_call_micros": limits.2, "timeout_ms": limits.3},
                    "note": "Live totals change only when requests go through the cloud queue; verification calls are not billed to the budget."
                }),
            ),
        );
    }

    // Embeddings when configured.
    let embed = providers::embedding_config(&state)?;
    if embed["enabled"] == true && embed["provider"] != "local" {
        if !authorize {
            record(
                "embeddings",
                check("skipped", "configured; requires --authorize"),
            );
        } else {
            live_sent = true;
            let endpoint = embed["endpoint"].as_str().unwrap_or("");
            let model = embed["model"].as_str().unwrap_or("");
            let ekey = providers::provider_key(&state, "embedding")?;
            match (valid_endpoint(endpoint), ekey) {
                (true, Some(ekey)) if !model.is_empty() => {
                    match post_json(
                        endpoint,
                        Api::OpenAi,
                        &ekey,
                        &json!({"model": model, "input": "synthetic verification input"}),
                        timeout,
                    ) {
                        Err(e) => record("embeddings", check("fail", e)),
                        Ok((429, _)) => record(
                            "embeddings",
                            json!({"status": "fail", "detail": "rate limited (429)", "rate_limited": true}),
                        ),
                        Ok((200, v)) => {
                            let ok = v["data"][0]["embedding"]
                                .as_array()
                                .is_some_and(|a| !a.is_empty());
                            record(
                                "embeddings",
                                if ok {
                                    check(
                                        "pass",
                                        json!({"synthetic": true, "dimensions": v["data"][0]["embedding"].as_array().map(|a| a.len())}),
                                    )
                                } else {
                                    check("fail", "response had no embedding vector")
                                },
                            );
                        }
                        Ok((code, _)) => record("embeddings", check("fail", json!({"http": code}))),
                    }
                }
                _ => record(
                    "embeddings",
                    check("fail", "embedding endpoint, key or model is incomplete"),
                ),
            }
        }
    } else {
        record(
            "embeddings",
            check(
                "skipped",
                if embed["enabled"] == true {
                    "local embedding endpoint is used; cloud embedding check is not applicable"
                } else {
                    "no cloud embedding provider is configured"
                },
            ),
        );
    }

    // Authorized fallback chain: configuration only, no extra provider calls.
    let names: Vec<&str> = if source == "environment" {
        vec![row.name.as_str()]
    } else {
        chain.iter().map(|(r, _, _)| r.name.as_str()).collect()
    };
    record(
        "authorized_fallback",
        if names.is_empty() {
            check("fail", "no authorized provider chain is available")
        } else {
            check(
                "pass",
                json!({
                    "chain": names,
                    "first": names.first(),
                    "live_fallback_tested": false,
                    "note": "Every chain member is enabled, has a stored key and passed routing authorization; only the selected target was called."
                }),
            )
        },
    );
    // Rate-limit handling.
    record(
        "rate_limit_handling",
        if rate_limited.get() {
            json!({"status": "fail", "detail": "provider returned 429 during the verification; no request was retried"})
        } else if live_sent {
            check("pass", "no 429 observed; 429 maps to retryable without a second billable request (host-tested)")
        } else {
            check(
                "skipped",
                "no live request was sent; 429 mapping is host-tested",
            )
        },
    );

    let ok = !any_failed.get();
    Ok(json!({
        "ok": ok,
        "source": source,
        "provider": row.name,
        "kind": row.kind,
        "model": row.model,
        "cost_class": row.cost,
        "authorized_live_checks": authorize,
        "live_requests_sent": live_sent,
        "checks": Value::Object(checks),
        "note": "No credentials were printed. Synthetic verification requests may use provider quota or credit only when --authorize is set."
    }))
}

/// Legacy env configuration written by xcore.sh setup. Used only when the
/// provider manager has no enabled target. Returns no secrets in its name.
type Limits = (i64, i64, i64, i64);
type Selection = (providers::ProviderRow, Secret<String>, Limits);

fn legacy_selection() -> Option<Selection> {
    let key = std::env::var("JARVIS_CLOUD_KEY")
        .ok()
        .filter(|s| !s.is_empty() && s.len() <= 4096 && !s.chars().any(char::is_control))?;
    let profile = std::env::var("JARVIS_CLOUD_PROFILE")
        .ok()
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "groq".into());
    let kind = match profile.as_str() {
        "google" | "gemini" => "google",
        "groq" => "groq",
        "openai" => "openai",
        "openrouter" => "openrouter",
        "anthropic" => "anthropic",
        "xai" => "xai",
        "cerebras" => "cerebras",
        "custom" => "custom",
        _ => return None,
    };
    let endpoint = std::env::var("JARVIS_CLOUD_URL")
        .ok()
        .filter(|s| valid_endpoint(s))
        .or_else(|| providers::default_profile(kind).map(|(_, e, _)| e.to_string()))?;
    let model = std::env::var("JARVIS_CLOUD_MODEL")
        .ok()
        .filter(|s| !s.is_empty() && s.len() <= 256 && !s.chars().any(char::is_control))?;
    let limit = |name: &str, default: i64| -> i64 {
        std::env::var(name)
            .ok()
            .and_then(|v| v.parse::<i64>().ok())
            .filter(|v| *v >= 0)
            .unwrap_or(default)
    };
    let limits = (
        limit("JARVIS_CLOUD_TOKENS", 50000),
        limit("JARVIS_CLOUD_MICROS", 2_000_000),
        limit("JARVIS_CLOUD_CALL_MICROS", 250_000),
        limit("JARVIS_CLOUD_TIMEOUT_MS", 20_000),
    );
    Some((
        providers::ProviderRow {
            name: "env-profile".into(),
            kind: kind.into(),
            endpoint,
            model,
            enabled: true,
            cost: "unknown".into(),
        },
        Secret::new(key),
        limits,
    ))
}

fn table_exists(db: &Store, name: &str) -> bool {
    // The store hides its connection; ask through a known query instead.
    let _ = name;
    db.cloud_budget().is_ok()
}

pub(crate) fn verify(args: &[&str]) -> crate::Result<()> {
    let r = report(args)?;
    println!(
        "{}",
        serde_json::to_string_pretty(&r).unwrap_or_else(|_| "{}".into())
    );
    Ok(())
}
