//! Two-process integration test: Device A is the gateway, Device B is a
//! separate `cortexd`-equivalent process (this test binary re-executed as a
//! child) with its own databases and paired mutual-TLS identity files.

use axum::body::{to_bytes, Body};
use axum::http::Request;
use jarvis_cortex::protocol::{CortexRuntime, DefaultHost, Envelope};
use jarvis_gateway::{app, Gateway, Shared};
use jarvis_services::cluster::daemon_cortex_in;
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

fn spawn_cortex(dir_b: &Path, db: &Path, graph: &Path, addr: SocketAddr) -> ChildGuard {
    let exe = std::env::current_exe().unwrap();
    let child = Command::new(exe)
        .args(["--exact", "cortex_daemon_child", "--nocapture"])
        .env("CORTEX_E2E_CHILD", "1")
        .env("CORTEX_E2E_DIR", dir_b)
        .env("CORTEX_E2E_DB", db)
        .env("CORTEX_E2E_GRAPH", graph)
        .env("CORTEX_E2E_ADDR", addr.to_string())
        .stdout(Stdio::null())
        .spawn()
        .unwrap();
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
    let mut handler = |op: &str, body: &[u8]| -> std::io::Result<Vec<u8>> {
        let env: Envelope =
            serde_json::from_slice(body).map_err(|_| std::io::ErrorKind::InvalidData)?;
        if env.op != op {
            return Err(std::io::ErrorKind::InvalidData.into());
        }
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs() as i64)
            .unwrap_or(0);
        let mut host = DefaultHost { now };
        Ok(rt.dispatch(None, body, &mut host))
    };
    daemon_cortex_in(addr, Some(&dir), &mut handler).unwrap();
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
    let b_db = dir_b.join("cortex.db");
    let b_graph = dir_b.join("graph.db");
    let child = spawn_cortex(&dir_b, &b_db, &b_graph, addr);

    std::env::set_var("JARVIS_CORTEX_ADDR", addr.to_string());
    std::env::set_var("JARVIS_CORTEX_DIR", dir_a.to_str().unwrap());
    std::env::set_var("JARVIS_CORTEX", "on");
    std::env::set_var("JARVIS_CORTEX_SYNC_SECONDS", "3600");
    std::env::remove_var("JARVIS_CORTEX_AGENT_CONFIRM");

    let a_db = root.join("jarvis.db");
    let a_state = root.join("gateway.db");
    let g = Gateway::open(a_db.to_str().unwrap(), a_state.to_str().unwrap(), 30).unwrap();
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

    // 8. The memory agent completes a real deterministic task without a model
    // and never persists model output as a fact.
    let (code, agent) = api(
        &g,
        &token,
        "POST",
        "/v1/cortex/agent/run",
        serde_json::json!({"agent_id":"memory","task":"I am working on Project Orion and I will send the report tomorrow"}),
    )
    .await;
    assert_eq!(code, 200);
    assert_eq!(agent["availability"], "live", "{agent}");
    assert_eq!(agent["data"]["status"], "done", "{agent}");
    assert_eq!(agent["data"]["details"]["persisted"], false, "{agent}");
    assert!(
        agent["data"]["details"]["proposals"]
            .as_array()
            .unwrap()
            .len()
            >= 1,
        "{agent}"
    );
    // A research request without a configured provider returns an honest error
    // instead of fabricated sources (correlates with web.search failing).
    let (code, research) = api(
        &g,
        &token,
        "POST",
        "/v1/cortex/agent/run",
        serde_json::json!({"agent_id":"research","task":"research rust ownership"}),
    )
    .await;
    assert_eq!(code, 200);
    assert_ne!(research["data"]["status"], "done", "{research}");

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
    let child2 = spawn_cortex(&dir_b, &b_db, &b_graph, addr);
    // Wait for the old circuit to close before the reconnect sync retries.
    std::thread::sleep(Duration::from_secs(5));
    let (_, sync) = api(&g, &token, "POST", "/v1/cortex/sync", serde_json::json!({})).await;
    assert_eq!(sync["availability"], "live", "{sync}");
    drop(child2);
    let _ = std::fs::remove_dir_all(&root);
}
