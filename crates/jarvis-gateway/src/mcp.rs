pub(crate) mod client;
pub(crate) mod oauth;
use super::*;
const TOOLS: &[(&str, &str, &[&str])] = &[
    ("memory_search", "/v1/memory/search", &["q"]),
    ("memory_add", "/v1/memory/add", &["text"]),
    ("fact_get", "/v1/facts/{subject}/{key}", &["subject", "key"]),
    (
        "fact_set",
        "/v1/facts/{subject}/{key}",
        &["subject", "key", "value"],
    ),
    ("vault_labels", "/v1/vault/labels", &[]),
    ("vault_get", "/v1/vault/get", &["label", "pin", "confirm"]),
    ("reminder_add", "/v1/reminders", &["text", "when"]),
    ("reminder_list", "/v1/reminders", &[]),
    ("schedule_add", "/v1/schedules", &["text", "when"]),
    ("ask", "/v1/chat", &["text"]),
    ("status", "/v1/status", &[]),
    ("emergency_lookup", "/v1/emergency", &["q"]),
];
pub(super) fn error(id: Value, code: i32) -> Value {
    json!({"jsonrpc":"2.0","id":id,"error":{"code":code,"message":match code{-32700=>"Parse error",-32600=>"Invalid Request",-32601=>"Method not found",_=>"Invalid params"}}})
}
/// Summary of configured external MCP servers. Never returns tokens or URLs
/// with credentials; missing config reports an empty list.
pub(super) fn integrations() -> Result<Value> {
    let Ok(raw) = system().read("mcp.json") else {
        return Ok(json!({"items":[]}));
    };
    let v: Value = serde_json::from_slice(&raw).map_err(|_| BAD)?;
    let Some(map) = v.as_object() else {
        return Err(BAD);
    };
    let mut items = vec![];
    for (name, cfg) in map.iter().take(50) {
        if name.len() > 100 {
            continue;
        }
        let tools = cfg["tools"].as_object().map_or(0, |t| t.len());
        items.push(json!({
            "name":name,
            "enabled":cfg["enabled"]==true,
            "cloud":cfg["cloud"]==true,
            "transport":if cfg.get("url").is_some() {"https"} else {"stdio"},
            "tools":tools
        }));
    }
    Ok(json!({"items":items}))
}

impl Gateway {
    pub(super) fn mcp(&mut self, data: &[u8], scopes: &str, local: bool, ts: i64) -> Result<Value> {
        let Ok(req) = serde_json::from_slice::<Value>(data) else {
            return Ok(error(Value::Null, -32700));
        };
        let id = req["id"].clone();
        if req["jsonrpc"] != "2.0"
            || !req["method"].is_string()
            || req.get("id").is_some() && !(id.is_string() || id.is_i64() || id.is_u64())
        {
            return Ok(error(Value::Null, -32600));
        }
        if id.is_null() {
            return Ok(Value::Null);
        }
        let p = &req["params"];
        let bad = || Ok(error(id.clone(), -32602));
        if req.get("params").is_some() && !p.is_object() {
            return bad();
        }
        let result = match req["method"].as_str() {
            Some("initialize") => {
                let Some(version) = p["protocolVersion"].as_str() else {
                    return bad();
                };
                let version = match version {
                    "2024-11-05" | "2025-03-26" | "2025-06-18" => version,
                    _ => "2025-11-25",
                };
                json!({"protocolVersion":version,"serverInfo":{"name":"jarvis","version":env!("CARGO_PKG_VERSION")},"capabilities":{"tools":{},"resources":{}}})
            }
            Some("resources/list") => {
                json!({"resources":[{"name":"Recent memories","uri":"jarvis://memory/recent","mimeType":"application/json"}]})
            }
            Some("resources/read") => {
                if p["uri"] != "jarvis://memory/recent"
                    || !scopes.split(',').any(|s| s == "memory:read")
                {
                    return bad();
                }
                let rows = store(self.db.recent_memory())?;
                for row in &rows {
                    if store(self.db.contains_secret(row))? || jarvis_storage::looks_secret(row) {
                        return Err(DENY);
                    }
                }
                json!({"contents":[{"uri":p["uri"],"mimeType":"application/json","text":json!({"untrusted":rows}).to_string()}]})
            }
            Some("ping") => json!({}),
            Some("tools/list") => {
                let start = match p.get("cursor") {
                    None => 0,
                    Some(c) if c == "6" => 6,
                    _ => return bad(),
                };
                let tools=TOOLS[start..start+6].iter().map(|(name,_,fields)|{
let mut props=json!({});
for f in *fields{props[f]=if *f=="confirm"{json!({"type":"boolean","const":true})}else{json!({"type":"string","minLength":1})}}
json!({"name":name,"inputSchema":{"type":"object","properties":props,"required":fields,"additionalProperties":false}})
}).collect::<Vec<_>>();
                let mut page = json!({"tools":tools});
                if start == 0 {
                    page["nextCursor"] = json!("6")
                }
                page
            }
            Some("tools/call") => {
                let Some(&(name, path, fields)) = TOOLS.iter().find(|t| p["name"] == t.0) else {
                    return bad();
                };
                let args = p.get("arguments").cloned().unwrap_or_else(|| json!({}));
                if args.as_object().map(|a| a.len()) != Some(fields.len())
                    || fields.iter().any(|f| {
                        if *f == "confirm" {
                            args[f] != true
                        } else {
                            field(&args, f).is_err()
                        }
                    })
                {
                    return bad();
                }
                let method = if name == "fact_set" {
                    "PUT"
                } else if matches!(
                    name,
                    "ask" | "schedule_add" | "memory_add" | "reminder_add" | "vault_get"
                ) {
                    "POST"
                } else {
                    "GET"
                };
                let scope = ROUTES
                    .iter()
                    .find(|r| r.0 == method && r.1 == path)
                    .map(|r| r.2)
                    .or_else(|| (name == "emergency_lookup").then_some("memory:read"))
                    .ok_or(DENY)?;
                sql(self.state.execute(
                    "insert into mcp_audit(ts,tool,code) values(?,?,0)",
                    params![ts, name],
                ))?;
                let audit_id = self.state.last_insert_rowid();
                let outcome = (|| {
                    if !scopes.split(',').any(|s| s == scope) || name == "vault_get" && !local {
                        return Err(DENY);
                    }
                    let check = |s: &str| {
                        if store(self.db.contains_secret(s))? || jarvis_storage::looks_secret(s) {
                            Err(DENY)
                        } else {
                            Ok(())
                        }
                    };
                    match name {
                        "ask" => {
                            let text = field(&args, "text")?;
                            check(text)?;
                            Self::allow_chat(text, false, scopes)?;
                            Ok(json!({"reply":self.talk(text,Channel::Api)?}))
                        }
                        "emergency_lookup" => {
                            let q = field(&args, "q")?;
                            check(q)?;
                            let config = Config {
                                now: ts,
                                channel: Channel::Api,
                                force_emergency: true,
                                ..Default::default()
                            };
                            let embedder = providers::GatewayEmbedder {
                                runtime: self.runtime.clone(),
                            };
                            if let Answer::Pack(body) =
                                store(self.db.retrieve(q, &config, &embedder))?
                            {
                                check(&body)?;
                                Ok(json!({"text":body}))
                            } else {
                                Err(MISS)
                            }
                        }
                        _ => {
                            let uri = if matches!(name, "fact_set" | "fact_get") {
                                let subject = field(&args, "subject")?;
                                let key = field(&args, "key")?;
                                if ![subject, key].iter().all(|x| {
                                    x.bytes()
                                        .all(|b| b.is_ascii_alphanumeric() || b"-_".contains(&b))
                                }) {
                                    return Err(BAD);
                                }
                                format!("/v1/facts/{subject}/{key}")
                            } else if name == "memory_search" {
                                use std::fmt::Write;
                                let mut uri = format!("{path}?q=");
                                for b in field(&args, "q")?.bytes() {
                                    write!(uri, "%{b:02X}").map_err(|_| BAD)?
                                }
                                uri
                            } else {
                                path.into()
                            };
                            let (parts, _) = axum::http::Request::builder()
                                .method(method)
                                .uri(uri)
                                .body(())
                                .map_err(|_| BAD)?
                                .into_parts();
                            self.dispatch(
                                &parts,
                                &serde_json::to_vec(&args).map_err(|_| BAD)?,
                                true,
                            )
                        }
                    }
                })();
                let outcome = outcome.and_then(|v| {
                    if name != "vault_get" {
                        client::safe(&self.db, &v)?
                    }
                    Ok(v)
                });
                sql(self.state.execute(
                    "update mcp_audit set code=? where id=?",
                    params![outcome.as_ref().err().map_or(200, |e| e.as_u16()), audit_id],
                ))?;
                let failed = outcome.is_err();
                let text = Secret::new(match outcome {
                    Ok(v) => v.to_string(),
                    Err(MISS) => "I don't have that".into(),
                    Err(_) => "Tool unavailable or denied".into(),
                });
                json!({"isError":failed,"content":[{"type":"text","text":text.expose()}]})
            }
            _ => return Ok(error(id, -32601)),
        };
        Ok(json!({"jsonrpc":"2.0","id":id,"result":result}))
    }
}
