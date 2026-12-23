//! Two-process integration test: Device A is the gateway, Device B is a
//! separate `cortexd`-equivalent process (this test binary re-executed as a
//! child) with its own databases and paired mutual-TLS identity files.

use axum::body::{to_bytes, Body};
use axum::http::Request;
use jarvis_cortex::protocol::{CortexRuntime, DefaultHost, Envelope};
use jarvis_gateway::{app, Gateway, Shared};
use jarvis_services::cluster::daemon_cortex_in;
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::time::Duration;
use tower::ServiceExt;

fn openssl(args: &[&str]) {
    let out = Command::new("openssl").args(args).output().unwrap();
    assert!(
        out.status.success(),
        "openssl {args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
}

fn identity(dir: &Path) {
    let key = dir.join("key.pem");
    openssl(&[
        "req",
        "-x509",
        "-newkey",
        "ed25519",
        "-nodes",
        "-subj",
        "/CN=jarvis.local",
        "-addext",
        "subjectAltName=DNS:jarvis.local",
        "-addext",
        "basicConstraints=critical,CA:FALSE",
        "-keyout",
        key.to_str().unwrap(),
        "-outform",
        "DER",
        "-out",
        dir.join("node.der").to_str().unwrap(),
    ]);
    openssl(&[
        "pkcs8",
        "-topk8",
        "-nocrypt",
        "-in",
        key.to_str().unwrap(),
        "-outform",
        "DER",
        "-out",
        dir.join("key.der").to_str().unwrap(),
    ]);
}

fn free_port() -> u16 {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    l.local_addr().unwrap().port()
}

struct ChildGuard(Child);
impl Drop for ChildGuard {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn spawn_cortex(
    dir_b: &Path,
    db: &Path,
    graph: &Path,
    main: &Path,
    addr: SocketAddr,
    extra: &[(&str, String)],
) -> ChildGuard {
    let exe = std::env::current_exe().unwrap();
    let mut cmd = Command::new(exe);
    cmd.args(["--exact", "cortex_daemon_child", "--nocapture"])
        .env("CORTEX_E2E_CHILD", "1")
        .env("CORTEX_E2E_DIR", dir_b)
        .env("CORTEX_E2E_DB", db)
        .env("CORTEX_E2E_GRAPH", graph)
        .env("CORTEX_E2E_MAIN", main)
        .env("CORTEX_E2E_RUNTIME_HOST", "1")
        .env("CORTEX_E2E_ADDR", addr.to_string())
        .stdout(Stdio::null());
    for (k, v) in extra {
        cmd.env(k, v);
    }
    let child = cmd.spawn().unwrap();
    let guard = ChildGuard(child);
    for _ in 0..100 {
        if TcpStream::connect_timeout(&addr, Duration::from_millis(100)).is_ok() {
            return guard;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    panic!("cortex child did not listen on {addr}");
}

/// Child mode: run the real Cortex runtime and typed peer channel with its own
/// databases and identity directory. Does nothing in the parent test process.
#[test]
fn cortex_daemon_child() {
    if std::env::var("CORTEX_E2E_CHILD").is_err() {
        return;
    }
    let dir = std::env::var("CORTEX_E2E_DIR").unwrap();
    let db = std::env::var("CORTEX_E2E_DB").unwrap();
    let graph = std::env::var("CORTEX_E2E_GRAPH").unwrap();
    let addr: SocketAddr = std::env::var("CORTEX_E2E_ADDR").unwrap().parse().unwrap();
    let mut rt = CortexRuntime::open(&db, &graph).unwrap();
    let now = || {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs() as i64)
            .unwrap_or(0)
    };
    if std::env::var("CORTEX_E2E_RUNTIME_HOST").is_ok() {
        // Production host path: scoped tools, deterministic pipelines, optional
        // model mode through a local endpoint or owner-approved peer inference.
        let main = std::env::var("CORTEX_E2E_MAIN").unwrap();
        let store = jarvis_storage::Store::open(&main).unwrap();
        let mut host = jarvis_cortex::host::RuntimeHost::from_env(now(), &graph, &db, Some(&main));
        let mut handler = |op: &str, body: &[u8]| -> std::io::Result<Vec<u8>> {
            let env: Envelope =
                serde_json::from_slice(body).map_err(|_| std::io::ErrorKind::InvalidData)?;
            if env.op != op {
                return Err(std::io::ErrorKind::InvalidData.into());
            }
            host.now = now();
            let mut out = rt.dispatch(Some(&store), body, &mut host);
            if op == "workflow.tick" && !host.notifications.is_empty() {
                let notes: Vec<String> = std::mem::take(&mut host.notifications)
                    .into_iter()
                    .take(16)
                    .map(|s| s.chars().take(500).collect())
                    .collect();
                if let Ok(mut v) = serde_json::from_slice::<serde_json::Value>(&out) {
                    if v["ok"] == serde_json::Value::Bool(true) {
                        if let Some(obj) = v.as_object_mut() {
                            obj.insert("notifications".into(), serde_json::json!(notes));
                        }
                        out = serde_json::to_vec(&v).unwrap_or(out);
                    }
                }
            }
            Ok(out)
        };
        daemon_cortex_in(addr, Some(&dir), &mut handler).unwrap();
        return;
    }
    let mut handler = |op: &str, body: &[u8]| -> std::io::Result<Vec<u8>> {
        let env: Envelope =
            serde_json::from_slice(body).map_err(|_| std::io::ErrorKind::InvalidData)?;
        if env.op != op {
            return Err(std::io::ErrorKind::InvalidData.into());
        }
        let mut host = DefaultHost { now: now() };
        Ok(rt.dispatch(None, body, &mut host))
    };
    daemon_cortex_in(addr, Some(&dir), &mut handler).unwrap();
}

/// Simulated loopback providers for transport tests only: an OpenAI-compatible
/// chat endpoint (scripted JSON), an embedding endpoint, and a search endpoint.
/// This is not a model; live model results are reported separately.
fn spawn_fixture() -> SocketAddr {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    std::thread::spawn(move || {
        for mut stream in listener.incoming().flatten() {
            let mut buf = Vec::new();
            let mut tmp = [0u8; 4096];
            let mut header_end = None;
            let mut body_len = 0usize;
            let mut method = String::new();
            let mut path = String::new();
            while let Ok(n) = stream.read(&mut tmp) {
                if n == 0 {
                    break;
                }
                buf.extend_from_slice(&tmp[..n]);
                if header_end.is_none() {
                    if let Some(p) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                        header_end = Some(p);
                        let hs = String::from_utf8_lossy(&buf[..p]).to_string();
                        let mut lines = hs.lines();
                        let first = lines.next().unwrap_or("");
                        let mut it = first.split_whitespace();
                        method = it.next().unwrap_or("").to_string();
                        path = it.next().unwrap_or("").to_string();
                        for l in lines {
                            let l = l.trim();
                            if let Some(v) = l
                                .strip_prefix("Content-Length:")
                                .or_else(|| l.strip_prefix("content-length:"))
                            {
                                body_len = v.trim().parse().unwrap_or(0);
                            }
                        }
                    }
                }
                if let Some(p) = header_end {
                    if buf.len() >= p + 4 + body_len {
                        break;
                    }
                }
            }
            let body = header_end
                .map(|p| String::from_utf8_lossy(&buf[p + 4..]).to_string())
                .unwrap_or_default();
            let (status, resp) = if method == "GET" && path.starts_with("/search") {
                (
                    "200 OK",
                    serde_json::json!({"results":[{"title":"Rust","url":"https://www.rust-lang.org","content":"Rust is a systems language."}]}).to_string(),
                )
            } else if path.starts_with("/v1/embeddings") {
                (
                    "200 OK",
                    serde_json::json!({"data":[{"embedding":[0.1,0.2,0.3,0.4,0.5,0.6,0.7,0.8]}]})
                        .to_string(),
                )
            } else if path.starts_with("/v1/chat/completions") {
                if body.contains("MODEL_FAIL") {
                    (
                        "500 Internal Server Error",
                        serde_json::json!({"error":"fixture failure"}).to_string(),
                    )
                } else if body.contains("UNTRUSTED_TOOL(") {
                    (
                        "200 OK",
                        serde_json::json!({"choices":[{"message":{"content":"{\"final\":{\"ok\":true,\"provider\":\"fixture\"}}"}}]})
                            .to_string(),
                    )
                } else {
                    // The prompt is JSON-escaped in the request body, so the
                    // agent line ends at a literal backslash-n or a newline.
                    let agent = body
                        .split("Agent: ")
                        .nth(1)
                        .and_then(|s| s.split(['\n', '\\']).next())
                        .unwrap_or("")
                        .trim();
                    let action = match agent {
                        "memory" => {
                            serde_json::json!({"action":"memory.propose","args":{"text":"I prefer tea"}})
                        }
                        "planning" => {
                            serde_json::json!({"action":"planning.plan","args":{"objective":"collect data then write report"}})
                        }
                        "knowledge_graph" | "graph" => {
                            serde_json::json!({"action":"graph.query","args":{"query":"projects"}})
                        }
                        "research" => {
                            serde_json::json!({"action":"web.search","args":{"query":"rust"}})
                        }
                        "productivity" => serde_json::json!({"action":"tasks.list","args":{}}),
                        "reflection" => serde_json::json!({"action":"tasks.review","args":{}}),
                        "monitoring" => serde_json::json!({"action":"device.health","args":{}}),
                        "workflow" => serde_json::json!({"action":"workflow.run","args":{}}),
                        _ => serde_json::json!({"final":{"ok":true}}),
                    };
                    (
                        "200 OK",
                        serde_json::json!({"choices":[{"message":{"content":action.to_string()}}]})
                            .to_string(),
                    )
                }
            } else if path.starts_with("/health") {
                ("200 OK", "{\"status\":\"ok\"}".to_string())
            } else {
                ("404 Not Found", "{}".to_string())
            };
            let _ = stream.write_all(
                format!(
                    "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{resp}",
                    resp.len()
                )
                .as_bytes(),
            );
        }
    });
    addr
}

async fn call(
    g: &Shared,
    local: bool,
    method: &str,
    path: &str,
    token: &str,
    body: &str,
) -> (u16, String) {
    let mut req = Request::builder().method(method).uri(path);
    if !token.is_empty() {
        req = req.header("authorization", format!("Bearer {token}"));
    }
    let response = app(g.clone(), local)
        .oneshot(
            req.header("content-type", "application/json")
                .body(Body::from(body.to_owned()))
                .unwrap(),
        )
        .await
        .unwrap();
    let code = response.status().as_u16();
    let bytes = to_bytes(response.into_body(), 1 << 20).await.unwrap();
    (code, String::from_utf8_lossy(&bytes).to_string())
}

async fn api(
    g: &Shared,
    token: &str,
    method: &str,
    path: &str,
    body: serde_json::Value,
) -> (u16, serde_json::Value) {
    let (code, text) = call(g, false, method, path, token, &body.to_string()).await;
    let v = serde_json::from_str(&text).unwrap_or(serde_json::json!({"raw": text}));
    (code, v)
}

#[tokio::test]
async fn gateway_and_separate_cortex_process_end_to_end() {
    let root = std::env::temp_dir().join(format!("cortex-e2e-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let dir_a = root.join("a");
    let dir_b = root.join("b");
    std::fs::create_dir_all(&dir_a).unwrap();
    std::fs::create_dir_all(&dir_b).unwrap();
    identity(&dir_a);
    identity(&dir_b);
    // Mutual pairing: each side pins the other side's exact certificate.
    std::fs::copy(dir_a.join("node.der"), dir_b.join("peer.der")).unwrap();
    std::fs::copy(dir_b.join("node.der"), dir_a.join("peer.der")).unwrap();

    let addr: SocketAddr = format!("127.0.0.1:{}", free_port()).parse().unwrap();
    let peer_addr: SocketAddr = format!("127.0.0.1:{}", free_port()).parse().unwrap();
    let fixture = spawn_fixture();
    let b_db = dir_b.join("cortex.db");
    let b_graph = dir_b.join("graph.db");
    let b_main = dir_b.join("main.db");
    {
        // Seed Device B's own canonical main store for task-driven agents.
        let mut st = jarvis_storage::Store::open(b_main.to_str().unwrap()).unwrap();
        st.task_create("planning", "draft launch checklist", "api", 100)
            .unwrap();
        st.task_create("reflection", "review weekly notes", "api", 110)
            .unwrap();
        let _ = st.reminder("standup at 10", 1000);
    }
    let fixture_model = dir_a.join("fixture.gguf");
    std::fs::write(&fixture_model, b"GGUF-FIXTURE").unwrap();
    let extra = vec![
        ("CORTEX_INFERENCE_PEER", peer_addr.to_string()),
        ("CORTEX_INFERENCE_DIR", dir_b.to_string_lossy().to_string()),
        ("CORTEX_AGENT_MODE", "model".to_string()),
        ("JARVIS_WEB_SEARCH_URL", format!("http://{fixture}/search")),
    ];
    let child = spawn_cortex(&dir_b, &b_db, &b_graph, &b_main, addr, &extra);

    std::env::set_var("JARVIS_CORTEX_ADDR", addr.to_string());
    std::env::set_var("JARVIS_CORTEX_DIR", dir_a.to_str().unwrap());
    std::env::set_var("JARVIS_CORTEX", "on");
    std::env::set_var("JARVIS_CORTEX_SYNC_SECONDS", "3600");
    std::env::set_var("JARVIS_CORTEX_LISTEN", peer_addr.to_string());
    std::env::remove_var("JARVIS_CORTEX_AGENT_CONFIRM");

    let a_db = root.join("jarvis.db");
    let a_state = root.join("gateway.db");
    let g = Gateway::open(a_db.to_str().unwrap(), a_state.to_str().unwrap(), 30).unwrap();
    std::env::remove_var("JARVIS_CORTEX_LISTEN");
    // Owner token through the documented local socket path.
    let (code, tok) = call(
        &g,
        true,
        "POST",
        "/local/token",
        "",
        r#"{"scope":"admin,chat,memory:read,memory:write,status,tasks,time"}"#,
    )
    .await;
    assert_eq!(code, 200, "{tok}");
    let token = serde_json::from_str::<serde_json::Value>(&tok).unwrap()["token"]
        .as_str()
        .unwrap()
        .to_string();

    // 1. Status shows the live peer over mutual TLS.
    let (code, status) = api(
        &g,
        &token,
        "GET",
        "/v1/cortex/status",
        serde_json::json!({}),
    )
    .await;
    assert_eq!(code, 200);
    assert_eq!(status["availability"], "live", "{status}");
    assert!(status["capabilities"]["agents"].as_array().unwrap().len() >= 8);

    // 2. Canonical memory on Device A.
    let (c1, _) = api(
        &g,
        &token,
        "PUT",
        "/v1/facts/user/city",
        serde_json::json!({"value":"Pune"}),
    )
    .await;
    assert_eq!(c1, 200);
    let (c2, _) = api(
        &g,
        &token,
        "POST",
        "/v1/memory/add",
        serde_json::json!({"text":"I am working on Project Orion for Acme."}),
    )
    .await;
    assert_eq!(c2, 200);
    let c2b = api(
        &g,
        &token,
        "POST",
        "/v1/memory/add",
        serde_json::json!({"text":"I am working on Project Atlas for Globex."}),
    )
    .await;
    assert_eq!(c2b.0, 200);
    let (c3, _) = api(&g, &token, "POST", "/v1/decisions", serde_json::json!({"key":"database","choice":"SQLite","reason":"local and durable","source":"chat"})).await;
    assert_eq!(c3, 200);

    // 3. Incremental push sync to the separate process.
    let (code, sync) = api(&g, &token, "POST", "/v1/cortex/sync", serde_json::json!({})).await;
    assert_eq!(code, 200);
    assert_eq!(sync["availability"], "live", "{sync}");
    assert!(sync["data"]["applied"].as_u64().unwrap() >= 4, "{sync}");
    // A second sync sends nothing new.
    let (_, sync2) = api(&g, &token, "POST", "/v1/cortex/sync", serde_json::json!({})).await;
    assert_eq!(sync2["data"]["pushed"].as_u64().unwrap(), 0);

    // 4. Graph evidence through the normal chat pipeline.
    let (code, chat) = api(
        &g,
        &token,
        "POST",
        "/v1/chat",
        serde_json::json!({"text":"why did I decide to use SQLite"}),
    )
    .await;
    assert_eq!(code, 200, "{chat}");
    let reply = chat["reply"].as_str().unwrap();
    assert!(reply.contains("local and durable"), "{reply}");
    println!("why-route={} reply={}", chat["route"], reply);

    let (_, chat) = api(
        &g,
        &token,
        "POST",
        "/v1/chat",
        serde_json::json!({"text":"which projects am I currently working on"}),
    )
    .await;
    println!("projects-route={} reply={}", chat["route"], chat["reply"]);
    assert!(chat["reply"].as_str().unwrap().contains("Orion"), "{chat}");

    // A relation question that local rules cannot answer goes to the graph.
    let (rel_code, chat) = api(
        &g,
        &token,
        "POST",
        "/v1/chat",
        serde_json::json!({"text":"how are Project Orion and Project Atlas connected"}),
    )
    .await;
    println!(
        "relation-code={} route={} reply={}",
        rel_code, chat["route"], chat["reply"]
    );
    assert_eq!(chat["route"], "cortex_graph", "{chat}");
    assert!(
        chat["reply"].as_str().unwrap().contains("-[works_on"),
        "{chat}"
    );
    assert!(
        chat["reply"].as_str().unwrap().contains("source chunks:"),
        "{chat}"
    );
    // Execution metadata is visible in the turn history (routing diagnostics).
    let (_, turns) = api(&g, &token, "GET", "/v1/turns", serde_json::json!({})).await;
    assert!(turns.to_string().contains("cortex"), "{turns}");

    // 5. Deterministic local request never needs Cortex.
    let (_, chat) = api(
        &g,
        &token,
        "POST",
        "/v1/chat",
        serde_json::json!({"text":"what is my city"}),
    )
    .await;
    assert_eq!(chat["route"], "memory", "{chat}");
    assert!(chat["reply"].as_str().unwrap().contains("Pune"));

    // 6. A canary vault value never reaches the graph or the peer response.
    let (vc, vbody) = call(
        &g,
        true,
        "PUT",
        "/v1/vault/item",
        "",
        r#"{"label":"door","value":"JARVIS_CANARY_SECRET_7f3a91"}"#,
    )
    .await;
    assert_eq!(vc, 200, "{vbody}");
    let (_, sync3) = api(&g, &token, "POST", "/v1/cortex/sync", serde_json::json!({})).await;
    assert_eq!(sync3["availability"], "live");
    let (deny, _) = api(
        &g,
        &token,
        "POST",
        "/v1/cortex/graph",
        serde_json::json!({"query":"JARVIS_CANARY_SECRET_7f3a91"}),
    )
    .await;
    assert_eq!(deny, 403);
    let graph_db = std::fs::read(&b_graph).unwrap();
    assert!(!graph_db.windows(12).any(|w| w == b"JARVIS_CANARY"));

    // 7. Graph expansion API for the dashboard.
    let (_, gq) = api(
        &g,
        &token,
        "POST",
        "/v1/cortex/graph",
        serde_json::json!({"query":"database"}),
    )
    .await;
    assert_eq!(gq["availability"], "live", "{gq}");
    assert!(gq["data"]["decisions"].to_string().contains("SQLite"));
    let id = gq["data"]["entities"]
        .as_array()
        .and_then(|a| a.first())
        .and_then(|e| e["id"].as_i64());
    if let Some(id) = id {
        let (_, ex) = api(
            &g,
            &token,
            "POST",
            "/v1/cortex/graph",
            serde_json::json!({"entity_id": id, "depth": 2}),
        )
        .await;
        assert_eq!(ex["availability"], "live", "{ex}");
    }

    // 8. Device B executes agent workloads over the authenticated transport.
    // Configure a simulated local model + embedding provider on Device A and
    // enable owner-gated peer inference/embedding. Device B then runs in model
    // mode through the real mTLS peer channel and scoped tools.
    let (code, model) = api(
        &g,
        &token,
        "POST",
        "/v1/models",
        serde_json::json!({
            "name":"fixture",
            "path":fixture_model.to_string_lossy(),
            "endpoint":format!("http://{fixture}/v1/chat/completions"),
            "enabled":true,
            "context":1024,
            "threads":2,
            "required_mb":0
        }),
    )
    .await;
    assert_eq!(code, 200, "{model}");
    let (code, emb) = api(
        &g,
        &token,
        "PUT",
        "/v1/embedding",
        serde_json::json!({
            "provider":"custom",
            "endpoint":format!("http://{fixture}/v1/embeddings"),
            "model":"fixture-embed",
            "dimensions":8,
            "enabled":true
        }),
    )
    .await;
    assert_eq!(code, 200, "{emb}");
    let (code, peer) = api(
        &g,
        &token,
        "POST",
        "/v1/cortex/peer",
        serde_json::json!({"inference_enabled":true,"embedding_enabled":true,"max_tokens_per_day":100000}),
    )
    .await;
    assert_eq!(code, 200, "{peer}");
    assert_eq!(peer["inference_enabled"], true, "{peer}");

    let agent_cases = [
        (
            "memory",
            "I am working on Project Orion and I will send the report tomorrow",
        ),
        ("knowledge_graph", "database decisions and projects"),
        ("research", "research rust ownership"),
        ("planning", "collect data then write report"),
        ("productivity", "plan my day"),
        ("reflection", "review the week"),
        ("monitoring", "check device health"),
        ("workflow", "list workflows"),
    ];
    for (agent_id, task) in agent_cases {
        let (code, agent) = api(
            &g,
            &token,
            "POST",
            "/v1/cortex/agent/run",
            serde_json::json!({"agent_id":agent_id,"task":task}),
        )
        .await;
        assert_eq!(code, 200, "{agent_id}: {agent}");
        assert_eq!(agent["availability"], "live", "{agent_id}: {agent}");
        assert_eq!(agent["node"], "cortex", "{agent_id}: {agent}");
        let data = &agent["data"]["result"];
        assert_eq!(data["node"], "device_b", "{agent_id}: {agent}");
        assert_eq!(data["status"], "done", "{agent_id}: {agent}");
        assert_eq!(data["mode"], "model", "{agent_id}: {agent}");
        assert!(
            data["model_used"]
                .as_str()
                .is_some_and(|m| m.starts_with("peer:")),
            "{agent_id}: {agent}"
        );
        assert!(
            !data["tools_available"].as_array().unwrap().is_empty(),
            "{agent_id}: {agent}"
        );
        assert!(
            !data["tools_called"].as_array().unwrap().is_empty(),
            "{agent_id}: {agent}"
        );
        assert!(data["duration_ms"].as_f64().unwrap() >= 0.0, "{agent}");
        println!(
            "AGENT_VERIFY {agent_id} device={} model={} tools_available={} tools_called={} duration_ms={} status={}",
            data["node"], data["model_used"], data["tools_available"], data["tools_called"], data["duration_ms"], data["status"]
        );
    }
    // Model failure falls back to the deterministic Device B pipeline.
    let (code, fallback) = api(
        &g,
        &token,
        "POST",
        "/v1/cortex/agent/run",
        serde_json::json!({"agent_id":"planning","task":"MODEL_FAIL collect data then write report"}),
    )
    .await;
    assert_eq!(code, 200, "{fallback}");
    let fdata = &fallback["data"]["result"];
    assert_eq!(fdata["status"], "done", "{fallback}");
    assert_eq!(fdata["mode"], "deterministic", "{fallback}");
    assert_eq!(
        fdata["fallback"], "deterministic_after_model_failure",
        "{fallback}"
    );
    assert!(fdata["model_error"].as_str().is_some(), "{fallback}");
    // Authenticated embedding over the transport: Device B asks Device A's
    // owner-gated peer endpoint, which uses the configured embedding provider.
    let peer_client =
        jarvis_services::cluster::Peer::with_dir(addr, dir_a.to_string_lossy().to_string());
    let cfg = jarvis_cortex::protocol::ClientConfig {
        base_backoff_ms: 100,
        max_attempts: 1,
        max_backoff_ms: 500,
    };
    let emb = jarvis_cortex::protocol::call_peer_timeout(
        &peer_client,
        "embedding.generate",
        serde_json::json!({"texts":["hello world"]}),
        &cfg,
        7,
        Duration::from_secs(15),
    )
    .unwrap();
    assert_eq!(emb["count"], 1, "{emb}");
    assert_eq!(emb["dimensions"], 8, "{emb}");
    assert!(
        emb["vectors"][0].as_str().is_some_and(|v| v.len() == 16),
        "{emb}"
    );
    println!("EMBED_VERIFY {emb}");

    // 9. Disconnect Device B: local memory and essential features keep working.
    drop(child);
    let (_, chat) = api(
        &g,
        &token,
        "POST",
        "/v1/chat",
        serde_json::json!({"text":"what is my city"}),
    )
    .await;
    assert_eq!(chat["route"], "memory", "{chat}");
    assert!(chat["reply"].as_str().unwrap().contains("Pune"));
    let (code, status) = api(
        &g,
        &token,
        "GET",
        "/v1/cortex/status",
        serde_json::json!({}),
    )
    .await;
    assert_eq!(code, 200);
    assert_eq!(status["availability"], "offline", "{status}");
    let (_, chat) = api(
        &g,
        &token,
        "POST",
        "/v1/chat",
        serde_json::json!({"text":"why did I decide to use SQLite"}),
    )
    .await;
    assert_ne!(chat["route"], "cortex_graph", "{chat}");

    // 10. Reconnect: new canonical change propagates incrementally.
    let child2 = spawn_cortex(&dir_b, &b_db, &b_graph, &b_main, addr, &extra);
    // Wait for the old circuit to close before the reconnect sync retries.
    std::thread::sleep(Duration::from_secs(5));
    let (_, sync) = api(&g, &token, "POST", "/v1/cortex/sync", serde_json::json!({})).await;
    assert_eq!(sync["availability"], "live", "{sync}");
    drop(child2);
    let _ = std::fs::remove_dir_all(&root);
}
