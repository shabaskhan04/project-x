//! Live verification against the real Project X R1 GGUF model served by
//! llama.cpp. Ignored by default because it needs the real model servers.
//!
//! Run with:
//!   R1_CHAT_ENDPOINT=http://127.0.0.1:18094/v1/chat/completions \
//!   R1_EMBED_ENDPOINT=http://127.0.0.1:18095/v1/embeddings \
//!   R1_MODEL_PATH=/tmp/project-x-r1/chat.gguf \
//!   cargo test -p jarvis-gateway --test r1_live -- --ignored --nocapture
//!
//! Device A is the gateway in this test process. Device B is a separate child
//! process (this test binary re-executed) with its own databases and paired
//! mutual-TLS identity. No fixture provider or simulated model is used.

use axum::body::{to_bytes, Body};
use axum::http::Request;
use jarvis_cortex::protocol::{CortexRuntime, Envelope};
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
    let guard = ChildGuard(cmd.spawn().unwrap());
    for _ in 0..100 {
        if TcpStream::connect_timeout(&addr, Duration::from_millis(100)).is_ok() {
            return guard;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    panic!("cortex child did not listen on {addr}");
}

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
        Ok(rt.dispatch(Some(&store), body, &mut host))
    };
    daemon_cortex_in(addr, Some(&dir), &mut handler).unwrap();
}

async fn call(
    g: &jarvis_gateway::Shared,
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
    let response = jarvis_gateway::app(g.clone(), local)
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
    g: &jarvis_gateway::Shared,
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
#[ignore]
async fn r1_live_model_and_distributed_device_b() {
    let Ok(chat) = std::env::var("R1_CHAT_ENDPOINT") else {
        println!("R1_LIVE_SKIP: set R1_CHAT_ENDPOINT, R1_EMBED_ENDPOINT and R1_MODEL_PATH");
        return;
    };
    let embed = std::env::var("R1_EMBED_ENDPOINT").expect("R1_EMBED_ENDPOINT");
    let model_path = std::env::var("R1_MODEL_PATH").expect("R1_MODEL_PATH");
    assert!(
        Path::new(&model_path).is_file(),
        "model path missing: {model_path}"
    );
    let root = std::env::temp_dir().join(format!("cortex-r1-live-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let dir_a = root.join("a");
    let dir_b = root.join("b");
    std::fs::create_dir_all(&dir_a).unwrap();
    std::fs::create_dir_all(&dir_b).unwrap();
    identity(&dir_a);
    identity(&dir_b);
    std::fs::copy(dir_a.join("node.der"), dir_b.join("peer.der")).unwrap();
    std::fs::copy(dir_b.join("node.der"), dir_a.join("peer.der")).unwrap();
    let addr: SocketAddr = format!("127.0.0.1:{}", free_port()).parse().unwrap();
    let peer_addr: SocketAddr = format!("127.0.0.1:{}", free_port()).parse().unwrap();
    let b_db = dir_b.join("cortex.db");
    let b_graph = dir_b.join("graph.db");
    let b_main = dir_b.join("main.db");
    {
        let mut st = jarvis_storage::Store::open(b_main.to_str().unwrap()).unwrap();
        st.task_create("planning", "draft launch checklist", "api", 100)
            .unwrap();
        st.task_create("reflection", "review weekly notes", "api", 110)
            .unwrap();
        let _ = st.reminder("standup at 10", 1000);
    }
    let extra = vec![
        ("CORTEX_INFERENCE_PEER", peer_addr.to_string()),
        ("CORTEX_INFERENCE_DIR", dir_b.to_string_lossy().to_string()),
        ("CORTEX_AGENT_MODE", "model".to_string()),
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
    let g = jarvis_gateway::Gateway::open(a_db.to_str().unwrap(), a_state.to_str().unwrap(), 30)
        .unwrap();
    std::env::remove_var("JARVIS_CORTEX_LISTEN");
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

    // Register the real R1 chat endpoint and embedding endpoint on Device A.
    let (code, model) = api(&g, &token, "POST", "/v1/models", serde_json::json!({
        "name": "r1", "path": model_path, "endpoint": chat, "enabled": true,
        "context": 2048, "threads": 4, "required_mb": 0, "generation_ms": 120000, "idle_seconds": 3600
    })).await;
    assert_eq!(code, 200, "model: {model}");
    let (code, emb) = api(&g, &token, "PUT", "/v1/embedding", serde_json::json!({
        "provider": "custom", "endpoint": embed, "model": "r1-embed", "dimensions": 0, "enabled": true
    })).await;
    assert_eq!(code, 200, "embedding: {emb}");
    let (code, peer) = api(
        &g,
        &token,
        "POST",
        "/v1/cortex/peer",
        serde_json::json!({
            "inference_enabled": true, "embedding_enabled": true, "max_tokens_per_day": 200000
        }),
    )
    .await;
    assert_eq!(code, 200, "peer: {peer}");
    println!(
        "R1_LIVE model={} endpoint={} embedding={}",
        model["sha256"], chat, embed
    );

    // Seed canonical memory and decisions, then sync to Device B.
    for (method, path, body) in [
        (
            "PUT",
            "/v1/facts/user/city",
            serde_json::json!({"value": "Pune"}),
        ),
        (
            "POST",
            "/v1/memory/add",
            serde_json::json!({"text": "I am working on Project Orion for Acme. The launch plan is to ship the beta in March."}),
        ),
        (
            "POST",
            "/v1/memory/add",
            serde_json::json!({"text": "I prefer concise replies and I like tea."}),
        ),
        (
            "POST",
            "/v1/decisions",
            serde_json::json!({"key":"database","choice":"SQLite","reason":"local and durable","source":"chat"}),
        ),
    ] {
        let (c, b) = api(&g, &token, method, path, body).await;
        assert_eq!(c, 200, "{path}: {b}");
    }
    let (_, sync) = api(&g, &token, "POST", "/v1/cortex/sync", serde_json::json!({})).await;
    assert_eq!(sync["availability"], "live", "{sync}");

    // 1. Normal assistant chat through the local R1 adapter (Reader over retrieved memory).
    let (code, chat_resp) = api(
        &g,
        &token,
        "POST",
        "/v1/chat",
        serde_json::json!({"text":"what is the launch plan for Project Orion"}),
    )
    .await;
    println!(
        "R1_CHAT code={} route={} reply={}",
        code, chat_resp["route"], chat_resp["reply"]
    );
    assert_eq!(code, 200, "{chat_resp}");
    // A memory question that needs the local Reader model over retrieved chunks.
    let (_, reader) = api(
        &g,
        &token,
        "POST",
        "/v1/chat",
        serde_json::json!({"text":"what do I prefer about replies"}),
    )
    .await;
    println!(
        "R1_CHAT_READER route={} reply={}",
        reader["route"], reader["reply"]
    );

    // 2. Memory question answering: exact fact and model-backed memory answer.
    let (_, qa) = api(
        &g,
        &token,
        "POST",
        "/v1/chat",
        serde_json::json!({"text":"what is my city"}),
    )
    .await;
    println!("R1_MEMORY_QA route={} reply={}", qa["route"], qa["reply"]);
    assert!(qa["reply"].as_str().unwrap_or("").contains("Pune"), "{qa}");

    // 3. Knowledge graph context retrieval and expansion.
    let (_, graph_qa) = api(
        &g,
        &token,
        "POST",
        "/v1/chat",
        serde_json::json!({"text":"why did I decide to use SQLite"}),
    )
    .await;
    println!(
        "R1_GRAPH_QA route={} reply={}",
        graph_qa["route"], graph_qa["reply"]
    );
    let (_, gq) = api(
        &g,
        &token,
        "POST",
        "/v1/cortex/graph",
        serde_json::json!({"query":"database"}),
    )
    .await;
    println!(
        "R1_GRAPH_CONTEXT availability={} data={}",
        gq["availability"], gq["data"]
    );
    assert_eq!(gq["availability"], "live", "{gq}");

    // 4. All eight agents execute on the separate Device B process through
    // owner-gated peer inference over mutual TLS, using the real R1 model.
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
            serde_json::json!({"agent_id": agent_id, "task": task}),
        )
        .await;
        let data = &agent["data"]["result"];
        println!(
            "R1_AGENT {}",
            serde_json::json!({
                "agent": agent_id, "http": code, "availability": agent["availability"],
                "node": data["node"], "mode": data["mode"], "model_used": data["model_used"],
                "fallback": data["fallback"], "model_error": data["model_error"],
                "tools_available": data["tools_available"], "tools_called": data["tools_called"],
                "duration_ms": data["duration_ms"], "status": data["status"],
                "output": data["output"], "context_retrieved": data["context_retrieved"],
                "error": agent["error"]
            })
        );
        assert_eq!(code, 200, "{agent_id}: {agent}");
        assert_eq!(data["node"], "device_b", "{agent_id}: {agent}");
    }

    // 5. Device A responsiveness while Device B runs a model agent.
    let (busy, local) = tokio::join!(
        api(
            &g,
            &token,
            "POST",
            "/v1/cortex/agent/run",
            serde_json::json!({"agent_id":"planning","task":"design schema then migrate then test"})
        ),
        async {
            let (_, r) = api(
                &g,
                &token,
                "POST",
                "/v1/chat",
                serde_json::json!({"text":"what is my city"}),
            )
            .await;
            r
        }
    );
    println!(
        "R1_RESPONSIVE local_route={} local_reply={} device_b_http={}",
        local["route"], local["reply"], busy.0
    );
    assert!(
        local["reply"].as_str().unwrap_or("").contains("Pune"),
        "{local}"
    );

    // 6. Authenticated embedding over the transport with the real R1 embedder.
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
        Duration::from_secs(30),
    )
    .unwrap();
    println!(
        "R1_EMBED_MTLS count={} dimensions={} vector_hex_len={}",
        emb["count"],
        emb["dimensions"],
        emb["vectors"][0].as_str().map(|s| s.len()).unwrap_or(0)
    );
    assert_eq!(emb["count"], 1, "{emb}");

    // 7. Device B offline: local Device A memory still answers.
    drop(child);
    let (_, offline) = api(
        &g,
        &token,
        "POST",
        "/v1/chat",
        serde_json::json!({"text":"what is my city"}),
    )
    .await;
    println!(
        "R1_OFFLINE route={} reply={}",
        offline["route"], offline["reply"]
    );
    assert!(
        offline["reply"].as_str().unwrap_or("").contains("Pune"),
        "{offline}"
    );
    let _ = std::fs::remove_dir_all(&root);
}
