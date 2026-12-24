//! Unified device registry for the owner dashboard.
//!
//! X Core (Device A) telemetry is read from the local gateway. X Cortex
//! (Device B) telemetry comes only from the paired mutual-TLS peer and is
//! cached on Device A so an offline peer keeps its last-known authorized
//! values with an explicit timestamp and `stale: true`. Missing values are
//! always null; nothing is simulated.

use super::*;

fn meta_get(state: &Connection, key: &str) -> Option<String> {
    let value: Option<String> = state
        .query_row("select v from device_meta where k=?", [key], |r| r.get(0))
        .optional()
        .ok()
        .flatten();
    value
}

fn meta_set(state: &Connection, key: &str, value: &str) -> Result<()> {
    if key.len() > 64 || value.len() > 32768 || value.chars().any(char::is_control) {
        return Err(LARGE);
    }
    sql(state.execute(
        "insert into device_meta(k,v) values(?,?) on conflict(k) do update set v=excluded.v",
        params![key, value],
    ))?;
    Ok(())
}

fn alias(state: &Connection, kind: &str, default: &str) -> String {
    meta_get(state, &format!("name:{kind}")).unwrap_or_else(|| default.to_string())
}

fn cortex_health(bridge: &crate::cortex::CortexBridge) -> (Option<Value>, Option<String>) {
    if !bridge.enabled() {
        return (None, None);
    }
    if bridge.circuit_open() {
        return (None, Some("circuit open".into()));
    }
    match bridge.call("cluster.health", json!({})) {
        Ok(v) => (Some(v), None),
        Err(e) => (None, Some(e)),
    }
}

fn cortex_view(
    name: String,
    bridge: &crate::cortex::CortexBridge,
    health: Option<&Value>,
    error: Option<&str>,
    cached: Option<&Value>,
) -> Value {
    let status = bridge.status();
    let live = health.is_some();
    let use_health = health.or(cached);
    let resources = use_health.map(|h| &h["resources"]);
    let available_kb = resources.and_then(|r| r["available_kb"].as_u64());
    let reserved_mb = resources.and_then(|r| r["reserve_mb"].as_u64());
    let headroom_kb = resources.and_then(|r| r["headroom_kb"].as_u64());
    let battery = resources
        .and_then(|r| r["battery"].as_i64())
        .filter(|v| (0..=100).contains(v));
    let temp = resources.and_then(|r| r["temp_deci_c"].as_i64());
    let sync = use_health.map(|h| &h["sync"]);
    let graph = use_health.map(|h| &h["graph"]);
    let agents = use_health
        .and_then(|h| h["agents"].as_array())
        .map(|a| a.len())
        .filter(|_| live);
    let workflows = use_health
        .and_then(|h| h["workflows"].as_u64())
        .filter(|_| live);
    let last_ok_s = if live {
        use_health.and_then(|h| h["now"].as_i64())
    } else {
        status["last_ok_ms"].as_u64().map(|ms| (ms / 1000) as i64)
    };
    json!({
        "id": "x-cortex",
        "name": name,
        "role": "secondary",
        "runtime": "cortexd",
        "runtime_version": use_health.and_then(|h| h["protocol"].as_u64()).map(|p| format!("protocol {p}")),
        "connection_status": if !status["configured"].as_bool().unwrap_or(false) {
            "not_configured"
        } else if live { "live" } else { "offline" },
        "stale": !live && use_health.is_some(),
        "fetched_at": use_health.and_then(|h| h["now"].as_i64()),
        "last_heartbeat": last_ok_s,
        "cpu_usage_percent": Value::Null,
        "ram_used_mb": Value::Null,
        "ram_available_mb": available_kb.map(|kb| (kb + 512) / 1024),
        "ram_total_mb": Value::Null,
        "headroom_mb": headroom_kb.map(|kb| kb / 1024),
        "reserve_mb": reserved_mb,
        "process_rss_mb": Value::Null,
        "process_peak_rss_mb": Value::Null,
        "storage_free_mb": Value::Null,
        "storage_total_mb": Value::Null,
        "battery_percent": battery,
        "charging": resources.and_then(|r| r["charging"].as_bool()),
        "battery_temperature_c": temp.map(|t| (t as f64 / 10.0 * 10.0).round() / 10.0),
        "cpu_temperature_c": temp.map(|t| (t as f64 / 10.0 * 10.0).round() / 10.0),
        "uptime_s": Value::Null,
        "network_latency_ms": status["last_latency_ms"].as_u64(),
        "active_processes": Value::Null,
        "active_jobs": use_health.and_then(|h| h["resources"]["heavy_active"].as_u64()),
        "active_tasks": agents,
        "workload": if resources.and_then(|r| r["heavy_active"].as_u64()).unwrap_or(0) > 0 {
            "busy"
        } else if live { "idle" } else { "offline" },
        "resource_profile": resources.and_then(|r| r["profile"].as_str()),
        "configured_profile": resources.and_then(|r| r["configured_profile"].as_str()),
        "service_health": {
            "cortexd": if live { "ok" } else { "unavailable" },
            "peer": if live { "ok" } else { status["last_error"].as_str().unwrap_or("unavailable") },
        },
        "sync": {
            "connected": status["connected"],
            "last_op": status["last_op"],
            "last_ok_ms": status["last_ok_ms"],
            "last_error": status["last_error"],
            "cursor": sync.and_then(|s| s["cursor"].as_i64()),
            "last_at": sync.and_then(|s| s["last_at"].as_i64()),
            "rebuilt_at": sync.and_then(|s| s["rebuilt_at"].as_i64()),
        },
        "graph": graph.cloned().unwrap_or(Value::Null),
        "agents": agents,
        "workflows": workflows,
        "peer_error": error,
        "address": status["address"],
        "endpoint": status["address"],
        "capabilities": {
            "streaming": true,
            "local_inference_required": false,
            "cloud_credentials_on_device": false,
        }
    })
}

impl Gateway {
    fn active_counts(&self) -> (usize, usize) {
        let tasks = store(self.db.tasks(200))
            .map(|list| {
                list.into_iter()
                    .filter(|t| {
                        matches!(t.status.as_str(), "queued" | "running" | "waiting_approval")
                    })
                    .count()
            })
            .unwrap_or(0);
        let jobs = store(self.db.cloud_queue(200))
            .map(|list| {
                list.into_iter()
                    .filter(|j| matches!(j.state.as_str(), "queued" | "running"))
                    .count()
            })
            .unwrap_or(0);
        (tasks, jobs)
    }

    fn sync_cursor(&self) -> Result<Value> {
        let row: Option<(i64, i64)> = sql(self
            .state
            .query_row(
                "select cursor,updated_at from cortex_client where id=1",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional())?;
        Ok(match row {
            Some((cursor, updated_at)) => json!({"cursor": cursor, "updated_at": updated_at}),
            None => json!({"cursor": null, "updated_at": null}),
        })
    }

    pub(crate) fn devices_json(&mut self, ts: i64, local: bool) -> Result<Value> {
        let paused = meta_get(&self.state, "workloads_paused").as_deref() == Some("1");
        let sample = telemetry::sample(&self.platform, &self.db, &self.state, ts, local);
        let dev = &sample["device"];
        let (active_tasks, active_jobs) = self.active_counts();
        let core = json!({
            "id": "x-core",
            "name": alias(&self.state, "core", "X Core"),
            "role": "primary",
            "runtime": "jarvisd",
            "runtime_version": env!("CARGO_PKG_VERSION"),
            "connection_status": "live",
            "stale": false,
            "fetched_at": ts,
            "last_heartbeat": ts,
            "cpu_usage_percent": dev["cpu"]["usage_percent"],
            "cpu_cores": dev["cpu"]["cores"],
            "ram_used_mb": dev["memory"]["total_mb"].as_u64().zip(dev["memory"]["available_mb"].as_u64()).map(|(total, free)| total.saturating_sub(free)),
            "ram_available_mb": dev["memory"]["available_mb"],
            "ram_total_mb": dev["memory"]["total_mb"],
            "process_rss_mb": dev["process"]["rss_mb"],
            "process_peak_rss_mb": dev["process"]["peak_rss_mb"],
            "storage_free_mb": dev["storage"]["free_mb"],
            "storage_total_mb": dev["storage"]["total_mb"],
            "battery_percent": dev["battery"]["percent"],
            "charging": dev["battery"]["charging"],
            "battery_status": dev["battery"]["status"],
            "battery_temperature_c": dev["battery"]["temperature_c"],
            "cpu_temperature_c": dev["temperature_c"],
            "thermal_zones": dev["thermal_zones"],
            "uptime_s": dev["uptime_s"],
            "network_latency_ms": Value::Null,
            "active_processes": Value::Null,
            "active_jobs": active_jobs,
            "active_tasks": active_tasks,
            "workload": if paused { "paused" } else { "active" },
            "resource_profile": "primary",
            "service_health": {
                "gateway": "ok",
                "telegram": sample["service_reachability"]["telegram"],
                "cloud": sample["service_reachability"]["cloud"],
            },
            "sync": {
                "gateway_sync": self.sync_cursor()?,
                "cortex": self.cortex.status(),
            },
            "provider_usage": sample["api"],
            "capabilities": {
                "streaming": true,
                "cloud_credentials_on_device": true,
                "local_inference_required": false,
            },
            "telemetry": {
                "memory": dev["memory"],
                "process": dev["process"],
                "cpu": dev["cpu"],
                "battery": dev["battery"],
            }
        });
        let (health, error) = cortex_health(&self.cortex);
        if let Some(h) = &health {
            if let Ok(text) = serde_json::to_string(h) {
                if text.len() <= 16000 {
                    let _ = meta_set(&self.state, "cache:cortex_health", &text);
                }
            }
        }
        let cached: Option<Value> = meta_get(&self.state, "cache:cortex_health")
            .and_then(|s| serde_json::from_str(&s).ok());
        let cortex = cortex_view(
            alias(&self.state, "cortex", "X Cortex"),
            &self.cortex,
            health.as_ref(),
            error.as_deref(),
            cached.as_ref(),
        );
        let nodes: Vec<Value> = store(self.db.listing(Listing::Nodes))
            .unwrap_or_default()
            .into_iter()
            .take(64)
            .map(|n| json!({"id": n, "name": n, "role": "compute", "trusted": true, "connection_status": "unknown"}))
            .collect();
        Ok(json!({
            "ts": ts,
            "devices": [core, cortex],
            "nodes": nodes,
            "actions": {
                "rename": true,
                "refresh": true,
                "diagnostics": true,
                "pause_workloads": true,
                "resume_workloads": true,
                "restart_service": false,
                "resource_profile": false,
                "sync": true,
                "rebuild_graph": true,
                "logs": true,
                "reconnect": true,
                "remove_device": false,
            }
        }))
    }

    pub(crate) fn devices_action(&mut self, v: &Value, ts: i64, local: bool) -> Result<Value> {
        let action = field(v, "action")?;
        let target = v["target"].as_str().unwrap_or("core");
        if !matches!(target, "core" | "cortex") {
            return Err(BAD);
        }
        match action {
            "refresh" => self.devices_json(ts, local),
            "rename" => {
                let name = field(v, "name")?;
                if name.len() > 64 || name.trim().is_empty() {
                    return Err(BAD);
                }
                meta_set(&self.state, &format!("name:{target}"), name.trim())?;
                Ok(json!({
                    "ok": true, "action": "rename", "target": target,
                    "name": name.trim(), "scope": "gateway_registry"
                }))
            }
            "diagnostics" => {
                let telemetry = telemetry::sample(&self.platform, &self.db, &self.state, ts, local);
                let probes = jarvis_android::doctor(&self.platform);
                let (health, error) = cortex_health(&self.cortex);
                Ok(json!({
                    "ok": true, "action": "diagnostics",
                    "core": {
                        "telemetry": telemetry,
                        "probes": probes,
                        "local": local,
                    },
                    "cortex": {
                        "health": health,
                        "error": error,
                        "status": self.cortex.status(),
                    },
                    "providers": providers::list_providers(&self.state)?,
                }))
            }
            "pause_workloads" => {
                meta_set(&self.state, "workloads_paused", "1")?;
                if self.db.set_cloud(false).is_err() {
                    return Err(DOWN);
                }
                brief::set_paused(&self.state, true)?;
                let mut proactive = Value::Null;
                if self.cortex.enabled() && !self.cortex.circuit_open() {
                    if let Ok(status) = self.cortex.call("proactive.status", json!({})) {
                        let was = status["settings"]["enabled"].as_bool().unwrap_or(false);
                        meta_set(
                            &self.state,
                            "proactive_was_enabled",
                            if was { "1" } else { "0" },
                        )?;
                        if was {
                            proactive = self
                                .cortex
                                .call("proactive.configure", json!({"enabled": false}))
                                .unwrap_or(Value::Null);
                        }
                    }
                }
                Ok(json!({
                    "ok": true, "action": "pause_workloads",
                    "changed": ["brief paused", "cloud queue paused", "proactive paused when live"],
                    "proactive": proactive,
                }))
            }
            "resume_workloads" => {
                meta_set(&self.state, "workloads_paused", "0")?;
                if self.db.set_cloud(true).is_err() {
                    return Err(DOWN);
                }
                brief::set_paused(&self.state, false)?;
                let mut proactive = Value::Null;
                if meta_get(&self.state, "proactive_was_enabled").as_deref() == Some("1")
                    && self.cortex.enabled()
                    && !self.cortex.circuit_open()
                {
                    proactive = self
                        .cortex
                        .call("proactive.configure", json!({"enabled": true}))
                        .unwrap_or(Value::Null);
                }
                Ok(json!({
                    "ok": true, "action": "resume_workloads",
                    "changed": ["brief resumed", "cloud queue enabled", "proactive restored when previously enabled"],
                    "proactive": proactive,
                }))
            }
            "sync" => {
                if !self.cortex.enabled() {
                    return Ok(
                        json!({"ok": false, "action": "sync", "supported": false, "error": "cortex not configured"}),
                    );
                }
                match self.cortex.push_sync(&self.db, &self.state) {
                    Ok(r) => Ok(json!({"ok": true, "action": "sync", "result": r})),
                    Err(e) => Ok(json!({"ok": false, "action": "sync", "error": e})),
                }
            }
            "rebuild_graph" => {
                if !self.cortex.enabled() {
                    return Ok(
                        json!({"ok": false, "action": "rebuild_graph", "supported": false, "error": "cortex not configured"}),
                    );
                }
                if v["confirm"] != true {
                    return Err(DENY);
                }
                let reset = self.cortex.call("graph.rebuild", json!({}));
                match reset {
                    Err(e) => Ok(json!({"ok": false, "action": "rebuild_graph", "error": e})),
                    Ok(reset) => {
                        sql(self.state.execute(
                            "insert into cortex_client(id,cursor,updated_at) values(1,0,?) on conflict(id) do update set cursor=0,updated_at=excluded.updated_at",
                            [ts],
                        ))?;
                        match self.cortex.push_sync(&self.db, &self.state) {
                            Ok(push) => Ok(
                                json!({"ok": true, "action": "rebuild_graph", "reset": reset, "push": push}),
                            ),
                            Err(e) => Ok(
                                json!({"ok": false, "action": "rebuild_graph", "reset": reset, "error": e}),
                            ),
                        }
                    }
                }
            }
            "reconnect" => {
                self.cortex.reset_circuit();
                let (health, error) = cortex_health(&self.cortex);
                if let Some(h) = &health {
                    if let Ok(text) = serde_json::to_string(h) {
                        if text.len() <= 16000 {
                            let _ = meta_set(&self.state, "cache:cortex_health", &text);
                        }
                    }
                }
                Ok(json!({
                    "ok": health.is_some(), "action": "reconnect",
                    "health": health, "error": error, "status": self.cortex.status(),
                }))
            }
            "logs" => {
                let Some(path) = std::env::var("JARVIS_LOG_FILE")
                    .ok()
                    .filter(|p| p.starts_with('/') && p.len() <= 512)
                else {
                    return Ok(json!({
                        "ok": true, "action": "logs", "available": false,
                        "lines": [], "reason": "JARVIS_LOG_FILE is not configured"
                    }));
                };
                let bytes = std::fs::read(&path).unwrap_or_default();
                let tail = if bytes.len() > 65536 {
                    &bytes[bytes.len() - 65536..]
                } else {
                    &bytes[..]
                };
                let text = String::from_utf8_lossy(tail);
                let lines: Vec<String> = text
                    .lines()
                    .filter(|l| {
                        !l.chars().any(char::is_control)
                            && !self.db.contains_secret(l).unwrap_or(true)
                            && !jarvis_storage::looks_secret(l)
                    })
                    .map(|l| l.chars().take(400).collect())
                    .rev()
                    .take(100)
                    .collect::<Vec<_>>()
                    .into_iter()
                    .rev()
                    .collect();
                Ok(json!({
                    "ok": true, "action": "logs", "available": true,
                    "lines": lines, "sanitized": true,
                    "note": "Secret-like lines are removed; raw logs never leave the device."
                }))
            }
            "restart_service" => {
                let service = v["service"].as_str().unwrap_or("gateway");
                Ok(json!({
                    "ok": false, "action": "restart_service", "supported": false,
                    "service": service,
                    "error": "The gateway cannot restart itself or the paired daemon over the network. Use the on-device service script."
                }))
            }
            "resource_profile" => Ok(json!({
                "ok": false, "action": "resource_profile", "supported": false,
                "error": "Resource profiles are set by CORTEX_RESERVE_MB / governor settings on the device and require a daemon restart."
            })),
            "remove_device" => {
                if v["confirm"] != true {
                    return Err(DENY);
                }
                Ok(json!({
                    "ok": false, "action": "remove_device", "supported": false,
                    "error": "Trust removal requires deleting peer.der on both devices. This network endpoint does not delete identity files."
                }))
            }
            _ => Err(BAD),
        }
    }
}
