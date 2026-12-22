//! Concurrency regression tests for the gateway request path.
//!
//! Each test uses real file-backed SQLite databases, so every HTTP request runs
//! in its own detached session with its own connections. The tests prove that
//! an unresponsive Cortex peer, slow inference, background sync or a
//! disconnected peer never blocks local requests, and that concurrent task
//! state changes and late results cannot corrupt or overwrite newer state.
//!
//! Tests share process environment variables, so they run one at a time under
//! `SERIAL`. Each test prints `MEASURE ...` lines with the real host latency.
//! The SERIAL guard is intentionally held for the whole test body to keep
//! environment setup ordered; each test awaits only HTTP calls to its own
//! gateway, so holding the lock across those awaits is safe here.
#![allow(clippy::await_holding_lock)]

use axum::body::{to_bytes, Body};
use axum::http::Request;
use jarvis_gateway::{app, Gateway, Shared};
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::sync::Mutex;
use std::time::{Duration, Instant};
use tower::ServiceExt;

static SERIAL: Mutex<()> = Mutex::new(());

fn serial() -> std::sync::MutexGuard<'static, ()> {
    SERIAL.lock().unwrap_or_else(|e| e.into_inner())
}

fn clear_cortex_env() {
    for k in [
        "JARVIS_CORTEX",
        "JARVIS_CORTEX_ADDR",
        "CORTEX_PEER_ADDR",
        "JARVIS_CORTEX_DIR",
        "JARVIS_CORTEX_SYNC_SECONDS",
        "JARVIS_CORTEX_TICK_SECONDS",
        "JARVIS_CORTEX_AGENT_CONFIRM",
        "JARVIS_CORTEX_MODEL",
        "JARVIS_ROUTE_COMPLEXITY",
    ] {
        std::env::remove_var(k);
    }
}

fn temp_root(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "jarvis-concurrency-{name}-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0)
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn free_port() -> u16 {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    l.local_addr().unwrap().port()
}

/// A TCP listener that accepts connections and never answers. It simulates an
/// unresponsive Cortex node whose TLS handshake never completes.
fn stalled_peer() -> SocketAddr {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    std::thread::spawn(move || {
        let mut held: Vec<TcpStream> = Vec::new();
        for stream in listener.incoming().flatten() {
            held.push(stream);
        }
    });
    addr
}

/// A minimal HTTP server that is a slow local model: `/health` answers at once
/// and completions sleep before returning one fixed reply.
fn slow_model(completion_delay: Duration) -> SocketAddr {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let delay = completion_delay;
            std::thread::spawn(move || {
                let mut s = stream;
                let mut buf = [0u8; 8192];
                let n = s.read(&mut buf).unwrap_or(0);
                let head = String::from_utf8_lossy(&buf[..n]).to_string();
                let first = head.lines().next().unwrap_or("").to_string();
                let path = first.split_whitespace().nth(1).unwrap_or("").to_string();
                if path.ends_with("/health") {
                    let _ = s.write_all(
                        b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\nok",
                    );
                    return;
                }
                std::thread::sleep(delay);
                let body = r#"{"choices":[{"message":{"content":"local model reply"}}]}"#;
                let out = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    body.len(),
                    body
                );
                let _ = s.write_all(out.as_bytes());
            });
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

async fn owner(g: &Shared) -> String {
    let (code, body) = call(
        g,
        true,
        "POST",
        "/local/token",
        "",
        r#"{"scope":"admin,chat,memory:read,memory:write,status,tasks,time,worker"}"#,
    )
    .await;
    assert_eq!(code, 200, "{body}");
    serde_json::from_str::<serde_json::Value>(&body).unwrap()["token"]
        .as_str()
        .unwrap()
        .to_string()
}

fn open_gateway(root: &std::path::Path, name: &str) -> Shared {
    let db = root.join(format!("{name}.db"));
    let state = root.join(format!("{name}-gateway.db"));
    Gateway::open(db.to_str().unwrap(), state.to_str().unwrap(), 30).unwrap()
}

fn ms(start: Instant) -> u64 {
    start.elapsed().as_millis() as u64
}

/// 1 and 7a: an unresponsive Cortex node must not block local reminder
/// creation. The Cortex status call runs at the same time and is bounded.
#[tokio::test]
async fn unresponsive_cortex_does_not_block_local_reminders() {
    let _guard = serial();
    clear_cortex_env();
    let root = temp_root("stalled-cortex");
    let peer = stalled_peer();
    std::env::set_var("JARVIS_CORTEX", "on");
    std::env::set_var("JARVIS_CORTEX_ADDR", peer.to_string());
    std::env::set_var("JARVIS_CORTEX_DIR", root.to_str().unwrap());
    let g = open_gateway(&root, "a");
    let token = owner(&g).await;

    let g_status = g.clone();
    let t_status = token.clone();
    let status_task = tokio::spawn(async move {
        let started = Instant::now();
        let (code, v) = api(
            &g_status,
            &t_status,
            "GET",
            "/v1/cortex/status",
            serde_json::json!({}),
        )
        .await;
        (code, v, ms(started))
    });
    tokio::time::sleep(Duration::from_millis(150)).await;

    let started = Instant::now();
    let (code, reminder) = api(
        &g,
        &token,
        "POST",
        "/v1/reminders",
        serde_json::json!({"text":"call the dentist","when":"in 1 hour"}),
    )
    .await;
    let reminder_ms = ms(started);
    assert_eq!(code, 200, "{reminder}");
    assert!(
        reminder_ms < 700,
        "reminder creation took {reminder_ms} ms while Cortex was unresponsive"
    );

    // A local command and chat also stay fast during the hung Cortex request.
    let started = Instant::now();
    let (code, chat) = api(
        &g,
        &token,
        "POST",
        "/v1/chat",
        serde_json::json!({"text":"calculate 6 / 2"}),
    )
    .await;
    let chat_ms = ms(started);
    assert_eq!(code, 200, "{chat}");
    assert!(chat_ms < 700, "local chat took {chat_ms} ms");

    let (code, status, status_ms) = tokio::time::timeout(Duration::from_secs(30), status_task)
        .await
        .expect("Cortex status call is bounded")
        .unwrap();
    assert_eq!(code, 200);
    assert_ne!(status["availability"], "live", "{status}");
    println!(
        "MEASURE unresponsive_cortex reminder_ms={reminder_ms} local_chat_ms={chat_ms} cortex_status_ms={status_ms} availability={}",
        status["availability"]
    );
    clear_cortex_env();
    let _ = std::fs::remove_dir_all(&root);
}

/// 2: slow local inference must not block gateway health checks.
#[tokio::test]
async fn slow_inference_does_not_block_health_checks() {
    let _guard = serial();
    clear_cortex_env();
    let root = temp_root("slow-inference");
    let model = slow_model(Duration::from_millis(1500));
    let g = open_gateway(&root, "a");
    let token = owner(&g).await;

    let model_path = root.join("model.gguf");
    std::fs::write(&model_path, b"gguf-test-file").unwrap();
    let (code, saved) = api(
        &g,
        &token,
        "POST",
        "/v1/models",
        serde_json::json!({
            "name": "slowtest",
            "path": model_path.to_str().unwrap(),
            "endpoint": format!("http://{model}/v1/chat/completions"),
            "command": null,
            "enabled": true,
            "startup_ms": 2000,
            "generation_ms": 5000,
            "required_mb": 0
        }),
    )
    .await;
    assert_eq!(code, 200, "{saved}");
    // The completion endpoint gets a close-delimited reply; tell ureq to wait.
    let g_chat = g.clone();
    let t_chat = token.clone();
    let chat_task = tokio::spawn(async move {
        let started = Instant::now();
        let (code, v) = api(
            &g_chat,
            &t_chat,
            "POST",
            "/v1/chat",
            serde_json::json!({"text":"hello"}),
        )
        .await;
        (code, v, ms(started))
    });
    // Wait until inference is actually in flight.
    tokio::time::sleep(Duration::from_millis(250)).await;
    let mut health_ms = Vec::new();
    for _ in 0..5 {
        let started = Instant::now();
        let (code, _) = api(&g, &token, "GET", "/v1/status", serde_json::json!({})).await;
        assert_eq!(code, 200);
        health_ms.push(ms(started));
    }
    let (code, chat, chat_ms) = tokio::time::timeout(Duration::from_secs(20), chat_task)
        .await
        .expect("slow inference is bounded")
        .unwrap();
    assert_eq!(code, 200, "{chat}");
    let max_health = health_ms.iter().copied().max().unwrap_or(0);
    println!(
        "MEASURE slow_inference chat_ms={chat_ms} health_ms={health_ms:?} max_health_ms={max_health} route={}",
        chat["route"]
    );
    assert!(
        max_health < 700,
        "health check took up to {max_health} ms during slow inference"
    );
    assert!(
        chat_ms >= 1400,
        "slow model was expected to take at least 1.4 s, got {chat_ms} ms"
    );
    clear_cortex_env();
    let _ = std::fs::remove_dir_all(&root);
}

/// 3: background synchronization against an unreachable peer must not block
/// chat or health.
#[tokio::test]
async fn background_sync_does_not_block_chat() {
    let _guard = serial();
    clear_cortex_env();
    let root = temp_root("bg-sync");
    let peer = stalled_peer();
    std::env::set_var("JARVIS_CORTEX", "on");
    std::env::set_var("JARVIS_CORTEX_ADDR", peer.to_string());
    std::env::set_var("JARVIS_CORTEX_DIR", root.to_str().unwrap());
    std::env::set_var("JARVIS_CORTEX_SYNC_SECONDS", "2");
    std::env::set_var("JARVIS_CORTEX_TICK_SECONDS", "10");
    let g = open_gateway(&root, "a");
    let token = owner(&g).await;
    let (code, _) = api(
        &g,
        &token,
        "PUT",
        "/v1/facts/user/city",
        serde_json::json!({"value":"Pune"}),
    )
    .await;
    assert_eq!(code, 200);
    // Give the sync thread time to start its first (hung) Cortex attempt.
    tokio::time::sleep(Duration::from_millis(2600)).await;
    let mut chat_ms = Vec::new();
    for i in 0..4 {
        let started = Instant::now();
        let (code, _) = api(
            &g,
            &token,
            "POST",
            "/v1/chat",
            serde_json::json!({"text": format!("calculate {i} + 1")}),
        )
        .await;
        assert_eq!(code, 200);
        chat_ms.push(ms(started));
    }
    let started = Instant::now();
    let (code, _) = api(&g, &token, "GET", "/v1/status", serde_json::json!({})).await;
    let status_ms = ms(started);
    assert_eq!(code, 200);
    let max_chat = chat_ms.iter().copied().max().unwrap_or(0);
    println!(
        "MEASURE background_sync chat_ms={chat_ms:?} max_chat_ms={max_chat} health_ms={status_ms}"
    );
    assert!(
        max_chat < 700 && status_ms < 700,
        "foreground requests were slowed during background sync: chat={chat_ms:?} health={status_ms}"
    );
    clear_cortex_env();
    let _ = std::fs::remove_dir_all(&root);
}

/// 4: concurrent chat and task requests cannot corrupt task state.
#[tokio::test]
async fn concurrent_requests_keep_task_state_consistent() {
    let _guard = serial();
    clear_cortex_env();
    let root = temp_root("concurrent-tasks");
    let g = open_gateway(&root, "a");
    let token = owner(&g).await;

    let mut chats = Vec::new();
    for _ in 0..12 {
        let g = g.clone();
        let token = token.clone();
        chats.push(tokio::spawn(async move {
            api(
                &g,
                &token,
                "POST",
                "/v1/chat",
                serde_json::json!({"text":"calculate 8 / 2"}),
            )
            .await
        }));
    }
    for handle in chats {
        let (code, body) = handle.await.unwrap();
        assert_eq!(code, 200, "{body}");
        assert_eq!(body["reply"], "4");
    }
    let (code, list) = api(&g, &token, "GET", "/v1/tasks", serde_json::json!({})).await;
    assert_eq!(code, 200);
    let items = list["items"].as_array().unwrap();
    let done = items
        .iter()
        .filter(|t| t["status"] == "done" && t["result"] == "4")
        .count();
    assert_eq!(done, 12, "{list}");
    assert!(!items
        .iter()
        .any(|t| t["status"] == "failed" || t["status"] == "unknown"));

    // Concurrent cancel and queue transitions end in one valid state per task.
    let mut created = Vec::new();
    for i in 0..8 {
        let (code, v) = api(
            &g,
            &token,
            "POST",
            "/v1/tasks",
            serde_json::json!({"title": format!("review item {i}"), "kind": "review", "approval": true}),
        )
        .await;
        assert_eq!(code, 200);
        created.push(v["id"].as_i64().unwrap());
    }
    let mut ops = Vec::new();
    for (i, id) in created.iter().enumerate() {
        let g = g.clone();
        let token = token.clone();
        let id = *id;
        ops.push(tokio::spawn(async move {
            let path = if i % 2 == 0 {
                format!("/v1/tasks/{id}/approve")
            } else {
                format!("/v1/tasks/{id}/cancel")
            };
            let (code, _) = api(&g, &token, "POST", &path, serde_json::json!({})).await;
            (id, path, code)
        }));
    }
    for op in ops {
        let (id, path, code) = op.await.unwrap();
        assert_eq!(code, 200, "{path} failed");
        let _ = id;
    }
    let (_, list) = api(&g, &token, "GET", "/v1/tasks", serde_json::json!({})).await;
    let items = list["items"].as_array().unwrap();
    for id in &created {
        let t = items.iter().find(|t| t["id"] == *id).unwrap();
        assert!(
            ["running", "cancelled"].contains(&t["status"].as_str().unwrap()),
            "unexpected task state: {t}"
        );
    }
    println!(
        "MEASURE concurrent_tasks chat_tasks_done={done} transitioned={}",
        created.len()
    );
    clear_cortex_env();
    let _ = std::fs::remove_dir_all(&root);
}

/// 5 and 6: cancelling an actively running task is cooperative, the late
/// result cannot overwrite the cancelled state, and request slots are released.
#[tokio::test]
async fn cancel_running_task_and_late_response_cannot_overwrite() {
    let _guard = serial();
    clear_cortex_env();
    let root = temp_root("cancel-late");
    let model = slow_model(Duration::from_millis(1500));
    let g = open_gateway(&root, "a");
    let token = owner(&g).await;
    let model_path = root.join("model.gguf");
    std::fs::write(&model_path, b"gguf-test-file").unwrap();
    let (code, saved) = api(
        &g,
        &token,
        "POST",
        "/v1/models",
        serde_json::json!({
            "name": "slowtest",
            "path": model_path.to_str().unwrap(),
            "endpoint": format!("http://{model}/v1/chat/completions"),
            "command": null,
            "enabled": true,
            "startup_ms": 2000,
            "generation_ms": 5000,
            "required_mb": 0
        }),
    )
    .await;
    assert_eq!(code, 200, "{saved}");
    let (code, task) = api(
        &g,
        &token,
        "POST",
        "/v1/tasks",
        serde_json::json!({"title":"hello","kind":"chat"}),
    )
    .await;
    assert_eq!(code, 200, "{task}");
    let id = task["id"].as_i64().unwrap();

    let g_run = g.clone();
    let t_run = token.clone();
    let run = tokio::spawn(async move {
        let started = Instant::now();
        let (code, v) = api(
            &g_run,
            &t_run,
            "POST",
            "/v1/tasks/run",
            serde_json::json!({}),
        )
        .await;
        (code, v, ms(started))
    });
    // Wait until the task is marked running (inference is now in flight).
    let mut running = false;
    for _ in 0..100 {
        let (_, one) = api(
            &g,
            &token,
            "GET",
            &format!("/v1/tasks/{id}"),
            serde_json::json!({}),
        )
        .await;
        if one["status"] == "running" {
            running = true;
            break;
        }
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
    assert!(running, "task did not enter running state");
    let cancel_started = Instant::now();
    let (code, canc) = api(
        &g,
        &token,
        "POST",
        &format!("/v1/tasks/{id}/cancel"),
        serde_json::json!({}),
    )
    .await;
    let cancel_ms = ms(cancel_started);
    assert_eq!(code, 200, "{canc}");
    assert!(
        cancel_ms < 500,
        "cancel waited {cancel_ms} ms for the running task"
    );
    let (code, run_out, run_ms) = tokio::time::timeout(Duration::from_secs(20), run)
        .await
        .expect("run is bounded")
        .unwrap();
    assert_eq!(code, 200, "{run_out}");
    let (_, final_task) = api(
        &g,
        &token,
        "GET",
        &format!("/v1/tasks/{id}"),
        serde_json::json!({}),
    )
    .await;
    assert_eq!(final_task["status"], "cancelled", "{final_task}");
    assert!(
        final_task["result"].is_null() || final_task["result"] == "",
        "a late result overwrote the cancelled task: {final_task}"
    );
    assert_eq!(final_task["cancel_requested"], true);
    // Request slots were released: a burst of health checks below the
    // 16-request concurrency bound all succeed.
    let fresh = owner(&g).await;
    let mut checks = Vec::new();
    for _ in 0..12 {
        let g = g.clone();
        let token = fresh.clone();
        checks.push(tokio::spawn(async move {
            api(&g, &token, "GET", "/v1/status", serde_json::json!({}))
                .await
                .0
        }));
    }
    for c in checks {
        assert_eq!(c.await.unwrap(), 200);
    }
    println!(
        "MEASURE cancel_late run_ms={run_ms} cancel_ms={cancel_ms} final_status={} slots_released=12",
        final_task["status"]
    );
    clear_cortex_env();
    let _ = std::fs::remove_dir_all(&root);
}

/// 7: a disconnected peer (closed port) cannot freeze Device A.
#[tokio::test]
async fn disconnected_peer_does_not_freeze_device_a() {
    let _guard = serial();
    clear_cortex_env();
    let root = temp_root("disconnected");
    let port = free_port();
    std::env::set_var("JARVIS_CORTEX", "on");
    std::env::set_var("JARVIS_CORTEX_ADDR", format!("127.0.0.1:{port}"));
    std::env::set_var("JARVIS_CORTEX_DIR", root.to_str().unwrap());
    let g = open_gateway(&root, "a");
    let token = owner(&g).await;
    let started = Instant::now();
    let (code, chat) = api(
        &g,
        &token,
        "POST",
        "/v1/chat",
        serde_json::json!({"text":"calculate 2 + 2"}),
    )
    .await;
    let chat_ms = ms(started);
    assert_eq!(code, 200, "{chat}");
    let started = Instant::now();
    let (code, reminder) = api(
        &g,
        &token,
        "POST",
        "/v1/reminders",
        serde_json::json!({"text":"check backup","when":"in 2 hours"}),
    )
    .await;
    let reminder_ms = ms(started);
    assert_eq!(code, 200, "{reminder}");
    let (code, status) = api(
        &g,
        &token,
        "GET",
        "/v1/cortex/status",
        serde_json::json!({}),
    )
    .await;
    assert_eq!(code, 200);
    assert_ne!(status["availability"], "live", "{status}");
    let started = Instant::now();
    let (_, again) = api(
        &g,
        &token,
        "POST",
        "/v1/chat",
        serde_json::json!({"text":"calculate 3 + 3"}),
    )
    .await;
    let chat_after_ms = ms(started);
    assert_eq!(again["reply"], "6");
    println!(
        "MEASURE disconnected_peer chat_ms={chat_ms} reminder_ms={reminder_ms} status_after_failure_ms={chat_after_ms} circuit_open={}",
        status["cortex"]["circuit_open"]
    );
    assert!(chat_ms < 700 && reminder_ms < 700 && chat_after_ms < 700);
    clear_cortex_env();
    let _ = std::fs::remove_dir_all(&root);
}

/// Storage-level guard: a stale completion cannot overwrite a cancelled task.
#[test]
fn stale_task_completion_cannot_overwrite_cancelled_state() {
    let mut store = jarvis_storage::Store::open(":memory:").unwrap();
    let id = store.task_create("chat", "late", "api", 1).unwrap();
    assert!(store
        .task_update(id, "running", None, Some("started"), 2)
        .unwrap());
    assert!(store.task_cancel(id, 3).unwrap());
    assert_eq!(store.task(id).unwrap().unwrap().status, "cancelled");
    // The late completion arrives after the cancel.
    assert!(!store
        .task_update(id, "done", Some("late answer"), None, 4)
        .unwrap());
    let task = store.task(id).unwrap().unwrap();
    assert_eq!(task.status, "cancelled");
    assert!(task.result.is_none());
}
