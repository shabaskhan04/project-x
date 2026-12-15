use super::*;
use crate::telegram::{step, BotApi};
use axum::{
    body::{to_bytes, Body},
    http::Request,
};
use tower::ServiceExt;

fn setup() -> Shared {
    Gateway::open(":memory:", ":memory:", 30).unwrap()
}
async fn request(g: &Shared, method: &str, path: &str, token: &str, body: &str) -> (u16, String) {
    let response = router(g.clone(), false)
        .oneshot(
            Request::builder()
                .method(method)
                .uri(path)
                .header("authorization", format!("Bearer {token}"))
                .header("accept", "text/event-stream")
                .body(Body::from(body.to_owned()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert!(response.headers().contains_key("x-request-id"));
    let code = response.status().as_u16();
    let bytes = to_bytes(response.into_body(), 65536).await.unwrap();
    (code, String::from_utf8(bytes.to_vec()).unwrap())
}
#[tokio::test]
async fn contract() {
    assert_eq!(
        schema(),
        include_str!("../../../docs/openapi.json").trim_end()
    );
    let g = setup();
    let token = g.lock().unwrap().issue("chat,status").unwrap();
    for &(method, path, scope) in ROUTES {
        let path = path.replace("{subject}", "user").replace("{key}", "name");
        assert_eq!(request(&g, method, &path, "bad", "").await.0, 401);
        if !["chat", "status"].contains(&scope) {
            assert_eq!(request(&g, method, &path, token.expose(), "").await.0, 403);
        }
    }
    let t = token.expose();
    assert_eq!(request(&g, "GET", "/v1/status", t, "").await.0, 200);
    assert_eq!(
        request(&g, "POST", "/v1/chat", t, &"x".repeat(17000))
            .await
            .0,
        413
    );
    assert_eq!(request(&g, "POST", "/v1/chat", t, "{").await.0, 400);
    let (code, s) = request(&g, "POST", "/v1/chat", t, r#"{"text":"calculate 4 / 2"}"#).await;
    assert!(code == 200 && s.contains("data:") && s.contains('2'));
    assert_eq!(
        request(&g, "POST", "/v1/chat", t, r#"{"text":"remember test"}"#)
            .await
            .0,
        403
    );
    let gate = g.lock().unwrap();
    for _ in 0..60 {
        assert!(gate.authorize(t, "status", 60).is_ok());
    }
    assert_eq!(gate.authorize(t, "status", 119).err(), Some(LIMIT));
    assert!(gate.authorize(t, "status", 120).is_ok());
}
#[test]
fn snapshots() {
    assert_eq!(
        cli(&["memory", "search", "red fox"]).unwrap(),
        (
            "GET".into(),
            "/v1/memory/search?q=red%20fox".into(),
            json!({})
        )
    );
    assert_eq!(
        cli(&["status"]).unwrap(),
        ("GET".into(), "/v1/status".into(), json!({}))
    );
    assert!(cli(&["purge"]).is_err());
    assert!(cli(&["vault", "put", "label", "value"]).is_err());
}
use std::collections::VecDeque;
#[derive(Default)]
struct FakeBot {
    updates: VecDeque<Value>,
    sent: Vec<Value>,
    limited: bool,
}
impl BotApi for FakeBot {
    fn call(&mut self, method: &str, body: &Value) -> std::result::Result<Value, i64> {
        match method {
            "getFile" => Err(0),
            "getUpdates" => Ok(Value::Array(self.updates.drain(..).collect())),
            "sendMessage" if self.limited => {
                self.limited = false;
                Err(7)
            }
            "sendMessage" => {
                self.sent.push(body.clone());
                Ok(json!({"message_id":42}))
            }
            "deleteMessage" => {
                self.sent.push(body.clone());
                Ok(json!(true))
            }
            _ => panic!(),
        }
    }
}
fn update(id: i64, chat: i64, s: &str) -> Value {
    json!({"update_id":id,"message":{"chat":{"type":"private","id":chat},"from":{"id":chat},"message_id":id,"text":s}})
}
#[test]
fn telegram_flow() {
    let g = setup();
    let mut fake = FakeBot::default();
    let tick = |api: &mut FakeBot, wall| {
        step(
            &g,
            api,
            &jarvis_core::Fake {
                wall,
                ..Default::default()
            },
        )
        .unwrap()
    };
    let pair = |t| g.lock().unwrap().pair("451723", t).unwrap();
    let old = pair(0);
    fake.updates
        .push_back(update(1, 10, &format!("/pair {}", old.expose())));
    // Poll starts inside the window but returns after expiry.
    struct Crossing(std::cell::Cell<i64>);
    impl Clock for Crossing {
        fn unix_seconds(&self) -> Option<i64> {
            Some(self.0.replace(300))
        }
        fn elapsed_ms(&self) -> u128 {
            0
        }
        fn sleep_ms(&self, _: u64) {}
    }
    step(&g, &mut fake, &Crossing(std::cell::Cell::new(299))).unwrap();
    assert!(fake.sent.is_empty());
    let code = pair(301);
    let cmd = format!("/pair {}", code.expose());
    fake.updates.extend([
        update(2, 10, &cmd),
        update(3, 11, &cmd),
        update(4, 11, "/status"),
        update(2, 10, "/help"),
    ]);
    tick(&mut fake, 302);
    fake.limited = true;
    tick(&mut fake, 302);
    tick(&mut fake, 308);
    assert!(fake.sent.is_empty());
    tick(&mut fake, 309);
    assert_eq!(fake.sent.len(), 1);
    assert!(g.lock().unwrap().pair("451723", 310).is_err());
    let needle = Secret::new(random::<24>().unwrap().to_vec());
    {
        let gate = g.lock().unwrap();
        gate.db.vault("box", &[], &needle, 310).unwrap();
        assert!(!gate.verify_pin("wrong", 310).unwrap());
        assert!(!gate.verify_pin("451723", 311).unwrap());
        assert!(!gate.verify_pin("wrong", 341).unwrap());
        assert!(!gate.verify_pin("451723", 372).unwrap());
    }
    fake.updates.push_back(update(5, 10, "/vault box 451723"));
    for _ in 0..3 {
        tick(&mut fake, 402);
    }
    assert!(fake
        .sent
        .iter()
        .any(|v| v["text"].as_str().is_some_and(|t| t.contains("local"))));
    assert!(!fake.sent.iter().any(|v| v["message_id"] == 42));
    {
        let gate = g.lock().unwrap();
        assert_eq!(gate.redeem("other", 403), Err(DENY));
        assert_eq!(gate.redeem("box", 432), Err(DENY));
        assert_eq!(gate.redeem("box", 403), Ok(()));
        assert_eq!(gate.redeem("box", 404), Err(DENY));
    }
    tick(&mut fake, 432);
    assert!(fake.sent.iter().any(|v| v["message_id"] == 42));
}

#[tokio::test]
async fn records_and_vault_policy() {
    let g = setup();
    let token = g
        .lock()
        .unwrap()
        .issue("memory:read,memory:write,vault:read,vault:write,time")
        .unwrap();
    let t = token.expose();
    for (method, path, body, code) in [
        ("PUT", "/v1/facts/user/city", r#"{"value":"Delhi"}"#, 200),
        ("GET", "/v1/facts/user/city", "", 200),
        ("DELETE", "/v1/facts/user/city", "", 200),
        ("GET", "/v1/facts/user/city", "", 404),
        (
            "POST",
            "/v1/reminders",
            r#"{"when":"in 10 minutes","text":"check mail"}"#,
            200,
        ),
        ("GET", "/v1/reminders", "", 200),
        ("DELETE", "/v1/reminders", r#"{"id":1}"#, 200),
        ("POST", "/v1/memory/add", r#"{"text":"copper river"}"#, 200),
        ("GET", "/v1/memory/search?q=copper", "", 200),
    ] {
        let (actual, v) = request(&g, method, path, t, body).await;
        assert_eq!(actual, code, "{method} {path}");
        if path.ends_with("copper") {
            assert!(v.contains("copper river") && v.contains("score"))
        }
    }
    for _ in 0..2 {
        let secret = Secret::new(format!("{:x}", u128::from_le_bytes(random().unwrap())));
        let payload = Secret::new(json!({"label":"test","value":secret.expose()}).to_string());
        let (code, out) = request(&g, "PUT", "/v1/vault/item", t, payload.expose()).await;
        assert!(code == 200 && !out.contains(secret.expose()));
        let (code, out) = request(
            &g,
            "POST",
            "/v1/vault/get",
            t,
            r#"{"label":"test","confirm":true}"#,
        )
        .await;
        assert!(code == 403 && !out.contains(secret.expose()));
        let gate = g.lock().unwrap();
        assert!(gate.db.lookup("test").unwrap().unwrap().expose() == secret.expose().as_bytes());
    }
    assert_eq!(
        g.lock()
            .unwrap()
            .state
            .query_row("select count(*) from audit where code=403", [], |r| r
                .get::<_, u32>(0))
            .unwrap(),
        2
    );
}

#[test]
fn telegram_task_actions_and_resume() {
    let g = setup();
    g.lock()
        .unwrap()
        .state
        .execute("update bot set owner=9", [])
        .unwrap();
    let id = {
        let mut gate = g.lock().unwrap();
        let id = gate
            .db
            .task_create("chat", "calculate 8 / 2", "telegram", 1)
            .unwrap();
        gate.db
            .task_update(id, "waiting_approval", None, Some("owner approval"), 2)
            .unwrap();
        id
    };
    let mut fake = FakeBot::default();
    let clock = jarvis_core::Fake {
        wall: 10,
        ..Default::default()
    };
    fake.updates
        .push_back(update(1, 9, &format!("/approve {id}")));
    step(&g, &mut fake, &clock).unwrap();
    assert_eq!(
        g.lock().unwrap().db.task(id).unwrap().unwrap().status,
        "running"
    );
    // Another chat cannot approve tasks.
    let mut other = FakeBot::default();
    other
        .updates
        .push_back(update(2, 8, &format!("/cancel {id}")));
    step(&g, &mut other, &clock).unwrap();
    assert_eq!(
        g.lock().unwrap().db.task(id).unwrap().unwrap().status,
        "running"
    );
    // The resume loop executes the approved task and records the result.
    assert_eq!(g.lock().unwrap().resume_tasks(11).unwrap(), 1);
    let task = g.lock().unwrap().db.task(id).unwrap().unwrap();
    assert_eq!(
        (task.status.as_str(), task.result.as_deref()),
        ("done", Some("4"))
    );
    assert_eq!(task.approvals, 1);
    // Invalid or finished transitions keep the old state.
    fake.updates
        .push_back(update(3, 9, &format!("/cancel {id}")));
    step(&g, &mut fake, &clock).unwrap();
    assert_eq!(
        g.lock().unwrap().db.task(id).unwrap().unwrap().status,
        "done"
    );
}

#[test]
fn calendar_task_waits_for_approval_and_reads_back() {
    let mut s = Store::open(":memory:").unwrap();
    let ts = system().unix_seconds().unwrap();
    let payload = json!({"server":"calendar","when":"in 1 hour","duration":30}).to_string();
    let id = s
        .task_create_payload("calendar", "Dentist", "api", Some(&payload), ts)
        .unwrap();
    assert!(s
        .task_update(id, "waiting_approval", None, Some("owner approval"), ts)
        .unwrap());
    assert!(s.task_approve(id, ts).unwrap());
    let task = s.task(id).unwrap().unwrap();
    let seen = std::cell::RefCell::new(Vec::new());
    let mut call = |req: &Value, _: &Store, _: &Connection| -> Result<Value> {
        seen.borrow_mut().push(req.clone());
        match req["tool"].as_str() {
            Some("create_event") => {
                assert_eq!(req["server"], "calendar");
                assert_eq!(req["arguments"]["title"], "Dentist");
                assert_eq!(
                    req["arguments"]["idempotency_key"],
                    format!("jarvis-task-{id}")
                );
                Ok(json!({"untrusted":[{"type":"text","text":json!({"id":"evt-7"}).to_string()}]}))
            }
            Some("get_event") => {
                let create = seen.borrow().first().unwrap().clone();
                let start = create["arguments"]["start"].clone();
                assert_eq!(req["arguments"]["id"], "evt-7");
                Ok(
                    json!({"untrusted":[{"type":"text","text":json!({"id":"evt-7","title":"Dentist","start":start}).to_string()}]}),
                )
            }
            _ => Err(BAD),
        }
    };
    let state = Connection::open_in_memory().unwrap();
    calendar_run(&mut s, &state, &task, ts, &mut call).unwrap();
    let done = s.task(id).unwrap().unwrap();
    assert_eq!(done.status, "done");
    assert!(done.result.as_deref().unwrap().contains("evt-7"));
    let calls = seen.borrow();
    assert_eq!(calls.len(), 2);
    let start: jiff::Timestamp = calls[0]["arguments"]["start"]
        .as_str()
        .unwrap()
        .parse()
        .unwrap();
    let end: jiff::Timestamp = calls[0]["arguments"]["end"]
        .as_str()
        .unwrap()
        .parse()
        .unwrap();
    let (start, end) = (start.as_second(), end.as_second());
    assert_eq!(end - start, 1800);

    // A lost write acknowledgement is unknown, not a retry.
    let payload = json!({"server":"calendar","when":"in 2 hours","duration":30}).to_string();
    let id = s
        .task_create_payload("calendar", "Call", "api", Some(&payload), ts)
        .unwrap();
    s.task_update(id, "waiting_approval", None, Some("owner approval"), ts)
        .unwrap();
    s.task_approve(id, ts).unwrap();
    let task = s.task(id).unwrap().unwrap();
    let mut lost = |_: &Value, _: &Store, _: &Connection| -> Result<Value> { Err(DOWN) };
    calendar_run(&mut s, &state, &task, ts, &mut lost).unwrap();
    let unknown = s.task(id).unwrap().unwrap();
    assert_eq!(unknown.status, "unknown");
    assert!(unknown
        .next_action
        .as_deref()
        .is_some_and(|s| s.contains("check calendar")));

    // A denied or unconfigured server fails without claiming a write.
    let payload = json!({"server":"calendar","when":"in 3 hours","duration":30}).to_string();
    let id = s
        .task_create_payload("calendar", "Call", "api", Some(&payload), ts)
        .unwrap();
    s.task_update(id, "waiting_approval", None, Some("owner approval"), ts)
        .unwrap();
    s.task_approve(id, ts).unwrap();
    let task = s.task(id).unwrap().unwrap();
    let mut denied = |_: &Value, _: &Store, _: &Connection| -> Result<Value> { Err(DENY) };
    calendar_run(&mut s, &state, &task, ts, &mut denied).unwrap();
    assert_eq!(s.task(id).unwrap().unwrap().status, "failed");
}

#[tokio::test]
async fn calendar_task_api_and_unknown_not_retried() {
    let g = setup();
    let token = g
        .lock()
        .unwrap()
        .issue("tasks")
        .unwrap()
        .expose()
        .to_string();
    let (code, body) = request(
        &g,
        "POST",
        "/v1/tasks",
        &token,
        r#"{"kind":"calendar","title":"Dentist","when":"in 1 hour"}"#,
    )
    .await;
    assert_eq!(code, 200);
    assert!(body.contains("waiting_approval"));
    let id = {
        let gate = g.lock().unwrap();
        gate.db.task(1).unwrap().unwrap()
    };
    assert_eq!(id.status, "waiting_approval");
    assert_eq!(
        request(
            &g,
            "POST",
            "/v1/tasks",
            &token,
            r#"{"kind":"calendar","title":"x"}"#
        )
        .await
        .0,
        400
    );
    // An unknown calendar write stays unknown even when the loop runs.
    let mut gate = g.lock().unwrap();
    gate.db.task_approve(id.id, 1).unwrap();
    gate.db
        .task_update(id.id, "unknown", None, Some("check calendar"), 2)
        .unwrap();
    assert_eq!(gate.resume_tasks(3).unwrap(), 0);
    assert_eq!(gate.db.task(id.id).unwrap().unwrap().status, "unknown");
}

#[tokio::test]
async fn context_packet_and_brief_routes() {
    let g = setup();
    let token = g
        .lock()
        .unwrap()
        .issue("memory:read,tasks")
        .unwrap()
        .expose()
        .to_string();
    {
        let mut gate = g.lock().unwrap();
        gate.db.fact("user", "city", "Delhi", 1, 1.).unwrap();
        gate.db.chunk("client site is mobile first", 1).unwrap();
    }
    let (code, body) = request(
        &g,
        "POST",
        "/v1/context/packet",
        &token,
        r#"{"query":"what is my city","provider":"groq"}"#,
    )
    .await;
    assert_eq!(code, 200, "{body}");
    assert!(body.contains("user city: Delhi") && body.contains("\"confirmed\":true"));
    assert_eq!(
        request(
            &g,
            "POST",
            "/v1/context/packet",
            &token,
            r#"{"query":"city","provider":"bad"}"#
        )
        .await
        .0,
        400
    );
    // The morning brief is paused by default (opt-in).
    let (code, body) = request(&g, "GET", "/v1/brief", &token, "").await;
    assert_eq!(code, 200);
    assert!(body.contains("\"paused\":true"));
    let (code, body) = request(&g, "POST", "/v1/brief", &token, r#"{"action":"run"}"#).await;
    assert_eq!(code, 200);
    assert!(body.contains("\"processed\":0") && body.contains("\"paused\":true"));
    let brief_task = g.lock().unwrap().db.task(1).unwrap().unwrap();
    assert_eq!(
        (brief_task.kind.as_str(), brief_task.status.as_str()),
        ("brief", "queued")
    );
    // Resume lets the loop try the configured read tools. Without mcp.json it
    // fails cleanly and records a next action.
    assert_eq!(
        request(&g, "POST", "/v1/brief", &token, r#"{"action":"resume"}"#)
            .await
            .0,
        200
    );
    let (code, _) = request(&g, "POST", "/v1/tasks/run", &token, "{}").await;
    assert_eq!(code, 200);
    let brief_task = g.lock().unwrap().db.task(1).unwrap().unwrap();
    assert_eq!(brief_task.status, "failed");
    assert_eq!(
        brief_task.next_action.as_deref(),
        Some("check approved read tools")
    );
}

#[test]
fn voice_owner_and_replay() {
    let g = Gateway::open(":memory:", ":memory:", 30).unwrap();
    g.lock()
        .unwrap()
        .state
        .execute("update bot set owner=9", [])
        .unwrap();
    let mut bot = FakeBot::default();
    let clock = jarvis_core::Fake::default();
    for (id, chat, expected) in [(1, 8, 0), (2, 9, 1)] {
        let mut u = update(id, chat, "/vault");
        u["message"]["voice"] = json!({"file_id":"test","duration":1});
        bot.updates.extend([u.clone(), u]);
        step(&g, &mut bot, &clock).unwrap();
        let count: i64 = g
            .lock()
            .unwrap()
            .state
            .query_row("select count(*) from outbox", [], |r| r.get(0))
            .unwrap();
        assert_eq!(count, expected);
    }
}

#[test]
#[ignore = "requires local Stage 14 llama-server with the adapter enabled"]
fn stage14_router() {
    use jarvis_brain::{Brain, Completion, Context, Model, Prompt, Reply, Task};
    struct Live;
    impl Model for Live {
        fn complete(&mut self, p: &Prompt) -> Option<Completion> {
            assert_eq!(p.task(), Task::Router);
            let body = json!({"messages":[{"role":"system","content":p.system()},{"role":"user","content":p.data()}],"grammar":p.grammar()?,"temperature":0,"max_tokens":96});
            let agent: ureq::Agent = ureq::Agent::config_builder()
                .timeout_global(Some(std::time::Duration::from_secs(30)))
                .max_redirects(0)
                .proxy(None)
                .build()
                .into();
            let bytes = agent
                .post("http://127.0.0.1:18094/v1/chat/completions")
                .header("Content-Type", "application/json")
                .send(body.to_string().as_bytes())
                .ok()?
                .body_mut()
                .with_config()
                .limit(65536)
                .read_to_vec()
                .ok()?;
            let v: Value = serde_json::from_slice(&bytes).ok()?;
            let text = v["choices"][0]["message"]["content"].as_str()?.to_string();
            assert!(
                serde_json::from_str::<Value>(&text).ok()
                    == Some(json!({"tool":"clarify","args":{}}))
            );
            Some(Completion {
                text,
                log_probs: vec![],
            })
        }
    }
    let mut brain = Brain::new(
        jarvis_storage::Store::open(":memory:").unwrap(),
        Live,
        jarvis_core::Fake::default(),
        jarvis_storage::retrieval::FakeEmbedder,
        "UTC",
    );
    brain.tape = jarvis_brain::Tape::Record(vec![]);
    assert!(
        matches!(brain.handle("which one did you mean",Context::default()),Ok(Reply::Text(t)) if t=="Could you clarify?")
    );
    assert!(matches!(brain.tape,jarvis_brain::Tape::Record(ref calls) if calls.len()==1));
}

#[tokio::test]
async fn mcp_protocol() {
    let g = setup();
    let token = g.lock().unwrap().issue("mcp,status,memory:read").unwrap();
    async fn rpc(g: &Shared, t: &str, v: Value) -> Value {
        let (c, s) = request(g, "POST", "/v1/mcp", t, &v.to_string()).await;
        assert_eq!(c, 200);
        serde_json::from_str(&s).unwrap()
    }
    let call = |method: &str, p: Value| {
        rpc(
            &g,
            token.expose(),
            json!({"jsonrpc":"2.0","id":7,"method":method,"params":p}),
        )
    };
    assert!(
        call("initialize", json!({"protocolVersion":"2025-03-26"})).await["result"]["capabilities"]
            ["tools"]
            .is_object()
    );
    let first = call("tools/list", json!({})).await;
    assert!(first["result"]["nextCursor"].is_string());
    assert!(call(
        "tools/list",
        json!({"cursor":first["result"]["nextCursor"]})
    )
    .await["result"]["tools"]
        .is_array());
    assert_eq!(call("bad", json!({})).await["error"]["code"], -32601);
    assert_eq!(
        call("tools/call", json!({"name":"status"})).await["result"]["isError"],
        false
    );
    assert_eq!(
        call(
            "tools/call",
            json!({"name":"vault_get","arguments":{"label":"door","pin":"0000","confirm":true}})
        )
        .await["result"]["isError"],
        true
    );
    assert_eq!(
        request(
            &g,
            "POST",
            "/v1/mcp",
            token.expose(),
            r#"{"jsonrpc":"2.0","method":"notifications/cancelled","params":{"requestId":7}}"#
        )
        .await
        .0,
        202
    );
}

#[test]
fn mcp_local_scope_and_audit() {
    let g = setup();
    let mut g = g.lock().unwrap();
    let ts = system().unix_seconds().unwrap();
    g.pair("463721", ts).unwrap();
    let value = Secret::new(b"fake-private-test-fixture".to_vec());
    g.db.put_item("door", &value, ts).unwrap();
    for (scope, failed) in [("mcp", true), ("mcp,vault:read", false)] {
        let key = g.issue(scope).unwrap();
        let (parts, _) = axum::http::Request::builder()
            .method("POST")
            .uri("/v1/mcp")
            .header("authorization", format!("Bearer {}", key.expose()))
            .body(())
            .unwrap()
            .into_parts();
        let body=br#"{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"vault_get","arguments":{"label":"door","confirm":true,"pin":"463721"}}}"#;
        let reply = Secret::new(g.dispatch(&parts, body, true).unwrap());
        assert!(reply.expose()["result"]["isError"] == failed);
        assert!(g.db.contains_secret(&reply.expose().to_string()).unwrap() != failed);
        assert!(g.dispatch(&parts, body, false).unwrap()["result"]["isError"] == true);
    }
    let count: i64 = g
        .state
        .query_row(
            "select count(*) from mcp_audit where tool='vault_get' and code=200",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(count, 1);
}

#[tokio::test]
async fn queued_and_interrupted_tasks_resume_after_restart() {
    let dir = std::env::temp_dir().join(format!("jarvis-gw-resume-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let db = dir.join("jarvis.db");
    let state = dir.join("state.db");
    let _ = std::fs::remove_file(&db);
    let _ = std::fs::remove_file(&state);
    let (p, st) = (
        db.to_str().unwrap().to_string(),
        state.to_str().unwrap().to_string(),
    );
    let token = {
        let g = Gateway::open(&p, &st, 30).unwrap();
        let token = g
            .lock()
            .unwrap()
            .issue("tasks,chat,status")
            .unwrap()
            .expose()
            .to_string();
        // A queued chat task waits for the resume loop, not for the request.
        let (code, _) = request(
            &g,
            "POST",
            "/v1/tasks",
            &token,
            r#"{"title":"calculate 6 / 2","kind":"chat"}"#,
        )
        .await;
        assert_eq!(code, 200);
        // A running row left by a dead process must become unknown, then run.
        let crashed = {
            let mut gate = g.lock().unwrap();
            let id = gate
                .db
                .task_create("chat", "calculate 8 / 2", "api", 1)
                .unwrap();
            gate.db.task_update(id, "running", None, None, 2).unwrap();
            id
        };
        // An owner task of another kind is never sent to the chat brain.
        let (code, _) = request(
            &g,
            "POST",
            "/v1/tasks",
            &token,
            r#"{"title":"review build","kind":"review"}"#,
        )
        .await;
        assert_eq!(code, 200);
        (token, crashed)
    };
    let (token, crashed) = token;
    let g = Gateway::open(&p, &st, 30).unwrap();
    {
        let gate = g.lock().unwrap();
        let done = gate.db.task(1).unwrap().unwrap();
        assert_eq!(
            (done.status.as_str(), done.result.as_deref()),
            ("done", Some("3"))
        );
        let recovered = gate.db.task(crashed).unwrap().unwrap();
        assert_eq!(
            (recovered.status.as_str(), recovered.result.as_deref()),
            ("done", Some("4"))
        );
        assert!(gate
            .db
            .task_events(crashed)
            .unwrap()
            .iter()
            .any(|e| e.contains("outcome unknown")));
        let owner = gate.db.task(3).unwrap().unwrap();
        assert_eq!(owner.status, "queued");
    }
    // The authenticated route runs ready tasks on demand and is idempotent.
    let (code, body) = request(&g, "POST", "/v1/tasks/run", &token, "{}").await;
    assert_eq!(code, 200);
    assert!(body.contains("\"processed\":0"));
    drop(g);
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn one_pipeline_and_tasks_survive_restart() {
    let dir = std::env::temp_dir().join(format!("jarvis-gw-tasks-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let db = dir.join("jarvis.db");
    let state = dir.join("state.db");
    let _ = std::fs::remove_file(&db);
    let _ = std::fs::remove_file(&state);
    let (p, st) = (
        db.to_str().unwrap().to_string(),
        state.to_str().unwrap().to_string(),
    );
    let token = {
        let g = Gateway::open(&p, &st, 30).unwrap();
        let token = g
            .lock()
            .unwrap()
            .issue("chat,tasks,status,time")
            .unwrap()
            .expose()
            .to_string();
        // CLI and Telegram use the same brain call, so a chat request must leave
        // a task record with the result.
        let (code, body) = request(
            &g,
            "POST",
            "/v1/chat",
            &token,
            r#"{"text":"calculate 4 / 2"}"#,
        )
        .await;
        assert_eq!(code, 200);
        assert!(body.contains("\"task\""));
        let (code, list) = request(&g, "GET", "/v1/tasks", &token, "").await;
        assert_eq!(code, 200);
        assert!(list.contains("\"status\":\"done\""));
        // Retention runs through the same authenticated route.
        let (code, pruned) = request(
            &g,
            "POST",
            "/v1/tasks/prune",
            &token,
            r#"{"keep_days":30,"max_rows":500}"#,
        )
        .await;
        assert_eq!(code, 200);
        assert!(pruned.contains("\"deleted\":0"));
        // A task that needs owner approval before it can run.
        let (code, _) = request(
            &g,
            "POST",
            "/v1/tasks",
            &token,
            r#"{"title":"review build","kind":"review","approval":true}"#,
        )
        .await;
        assert_eq!(code, 200);
        assert_eq!(
            request(&g, "POST", "/v1/tasks/9/approve", &token, "")
                .await
                .0,
            404
        );
        token
    };

    // Restart on the same SQLite files. The task IDs and states must remain.
    let g = Gateway::open(&p, &st, 30).unwrap();
    let (code, list) = request(&g, "GET", "/v1/tasks", &token, "").await;
    assert_eq!(code, 200);
    assert!(list.contains("review build"));
    assert!(list.contains("\"status\":\"done\""));
    let (code, one) = request(&g, "GET", "/v1/tasks/2", &token, "").await;
    assert_eq!(code, 200);
    assert!(one.contains("waiting_approval"));
    assert_eq!(
        request(&g, "POST", "/v1/tasks/2/approve", &token, "")
            .await
            .0,
        200
    );
    assert_eq!(
        request(&g, "POST", "/v1/tasks/2/cancel", &token, "")
            .await
            .0,
        200
    );
    let (_, one) = request(&g, "GET", "/v1/tasks/2", &token, "").await;
    assert!(one.contains("\"status\":\"cancelled\""));
    // An approved task that is not executing yet still resumes after cancel.
    assert_eq!(
        request(&g, "POST", "/v1/tasks/2/resume", &token, "")
            .await
            .0,
        200
    );
    // A late result cannot reopen a finished task.
    assert_eq!(
        request(&g, "POST", "/v1/tasks/1/approve", &token, "")
            .await
            .0,
        409
    );
    drop(g);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn calendar_update_cancel_and_availability() {
    let mut s = Store::open(":memory:").unwrap();
    let ts = system().unix_seconds().unwrap();
    let state = Connection::open_in_memory().unwrap();

    // update: update_event then get_event read-back
    let payload = json!({"server":"calendar","action":"update","event_id":"evt-1","when":"in 1 hour","duration":30}).to_string();
    let id = s
        .task_create_payload("calendar", "Dentist", "api", Some(&payload), ts)
        .unwrap();
    s.task_update(id, "waiting_approval", None, Some("owner approval"), ts)
        .unwrap();
    s.task_approve(id, ts).unwrap();
    let task = s.task(id).unwrap().unwrap();
    let seen = std::cell::RefCell::new(Vec::new());
    let mut call = |req: &Value, _: &Store, _: &Connection| -> Result<Value> {
        seen.borrow_mut().push(req.clone());
        match req["tool"].as_str() {
            Some("update_event") => {
                assert_eq!(req["arguments"]["id"], "evt-1");
                Ok(json!({"untrusted":[{"type":"text","text":json!({"id":"evt-1"}).to_string()}]}))
            }
            Some("get_event") => {
                let start = seen.borrow()[0]["arguments"]["start"].clone();
                Ok(
                    json!({"untrusted":[{"type":"text","text":json!({"id":"evt-1","title":"Dentist","start":start}).to_string()}]}),
                )
            }
            _ => Err(BAD),
        }
    };
    calendar_run(&mut s, &state, &task, ts, &mut call).unwrap();
    let done = s.task(id).unwrap().unwrap();
    assert_eq!(done.status, "done");
    assert!(done.result.as_deref().unwrap().contains("updated"));

    // cancel: delete_event acknowledgement
    let payload = json!({"server":"calendar","action":"cancel","event_id":"evt-2"}).to_string();
    let id = s
        .task_create_payload("calendar", "Call", "api", Some(&payload), ts)
        .unwrap();
    s.task_update(id, "waiting_approval", None, Some("owner approval"), ts)
        .unwrap();
    s.task_approve(id, ts).unwrap();
    let task = s.task(id).unwrap().unwrap();
    let mut cancel = |req: &Value, _: &Store, _: &Connection| -> Result<Value> {
        assert_eq!(req["tool"], "delete_event");
        assert_eq!(req["arguments"]["id"], "evt-2");
        Ok(json!({"untrusted":[{"type":"text","text":"ok"}]}))
    };
    calendar_run(&mut s, &state, &task, ts, &mut cancel).unwrap();
    let done = s.task(id).unwrap().unwrap();
    assert_eq!(done.status, "done");
    assert!(done.result.as_deref().unwrap().contains("cancelled"));

    // availability: read-only list_events, no approval needed
    let payload =
        json!({"server":"calendar","action":"availability","when":"in 1 hour","duration":30})
            .to_string();
    let id = s
        .task_create_payload("calendar", "Slot", "api", Some(&payload), ts)
        .unwrap();
    let task = s.task(id).unwrap().unwrap();
    let mut avail = |req: &Value, _: &Store, _: &Connection| -> Result<Value> {
        assert_eq!(req["tool"], "list_events");
        Ok(json!({"untrusted":[{"type":"text","text":"[\"free\"]"}]}))
    };
    calendar_run(&mut s, &state, &task, ts, &mut avail).unwrap();
    let done = s.task(id).unwrap().unwrap();
    assert_eq!(done.status, "done");
    assert!(done.result.as_deref().unwrap().starts_with("Availability:"));
}

#[test]
fn gateway_complexity_routing_queues_only_complex_unknowns() {
    let g = Gateway::open(":memory:", ":memory:", 30).unwrap();
    let mut gate = g.lock().unwrap();
    gate.db.set_cloud(true).unwrap();
    gate.brain.set_route_complexity(Some(2));
    let reply = gate
        .talk("what is the capital of France?", Channel::Api)
        .unwrap();
    assert!(reply.contains("queued"));
    assert_eq!(gate.db.listing(Listing::Jobs).unwrap().len(), 1);
    let reply = gate.talk("hello there", Channel::Api).unwrap();
    assert_eq!(reply, "Could you clarify?");
    assert_eq!(gate.db.listing(Listing::Jobs).unwrap().len(), 1);
    gate.db.set_cloud(false).unwrap();
    let reply = gate
        .talk("what is the capital of France?", Channel::Api)
        .unwrap();
    assert_eq!(reply, "Could you clarify?");
    assert_eq!(gate.db.listing(Listing::Jobs).unwrap().len(), 1);
}

#[tokio::test]
async fn cancel_executing_task_sets_checkpoint_flag() {
    let g = setup();
    let token = g
        .lock()
        .unwrap()
        .issue("tasks")
        .unwrap()
        .expose()
        .to_string();
    let id = {
        let mut gate = g.lock().unwrap();
        let id = gate
            .db
            .task_create("chat", "calculate 6 / 2", "api", 1)
            .unwrap();
        assert!(gate.db.task_update(id, "running", None, None, 2).unwrap());
        gate.executing.insert(id);
        id
    };
    assert_eq!(
        request(&g, "POST", &format!("/v1/tasks/{id}/cancel"), &token, "")
            .await
            .0,
        200
    );
    let task = g.lock().unwrap().db.task(id).unwrap().unwrap();
    assert_eq!(task.status, "running");
    assert!(task.cancel_requested);
    g.lock().unwrap().executing.remove(&id);
    assert_eq!(g.lock().unwrap().resume_tasks(4).unwrap(), 1);
    assert_eq!(
        g.lock().unwrap().db.task(id).unwrap().unwrap().status,
        "cancelled"
    );
}

#[test]
fn cancel_running_task_stops_at_checkpoint() {
    let g = Gateway::open(":memory:", ":memory:", 30).unwrap();
    let mut gate = g.lock().unwrap();
    let id = gate
        .db
        .task_create("chat", "calculate 6 / 2", "api", 1)
        .unwrap();
    assert!(gate.db.task_update(id, "running", None, None, 2).unwrap());
    assert!(gate.db.task_request_cancel(id, 3).unwrap());
    let task = gate.db.task(id).unwrap().unwrap();
    assert_eq!(task.status, "running");
    assert!(task.cancel_requested);
    assert_eq!(gate.resume_tasks(4).unwrap(), 1);
    assert_eq!(gate.db.task(id).unwrap().unwrap().status, "cancelled");
}

#[test]
fn workflow_presets_and_approval_run() {
    let (_, read) = super::workflows::request("gmail_search", &json!({"query":"invoice"})).unwrap();
    assert!(!read);
    let (_, write) = super::workflows::request(
        "gmail_draft",
        &json!({"to":"a@b.c","subject":"Hi","body":"Hello"}),
    )
    .unwrap();
    assert!(write);
    // A long Gmail draft body is accepted and its task payload fits storage.
    let body = "Dear team,\n".repeat(200);
    let (draft, write_draft) = super::workflows::request(
        "gmail_draft",
        &json!({"to":"a@b.c","subject":"Update","body":body}),
    )
    .unwrap();
    assert!(write_draft);
    let long_payload = json!({"name":"gmail_draft","request":draft}).to_string();
    assert!(long_payload.len() > 1024);
    let mut store_db = Store::open(":memory:").unwrap();
    let long_id = store_db
        .task_create_payload("workflow", "gmail_draft", "api", Some(&long_payload), 1)
        .unwrap();
    assert_eq!(
        store_db.task(long_id).unwrap().unwrap().payload,
        Some(long_payload)
    );
    assert!(super::workflows::request(
        "gmail_draft",
        &json!({"to":"a","subject":"b","body":"x\u{0007}y"})
    )
    .is_err());
    let (gh, write_gh) = super::workflows::request(
        "github_pr_create",
        &json!({"repo":"o/r","title":"T","head":"h","base":"main","body":"B"}),
    )
    .unwrap();
    assert!(write_gh);
    assert_eq!(gh["server"], "github");
    let (_, read_gh) = super::workflows::request("github_ci", &json!({"repo":"o/r"})).unwrap();
    assert!(!read_gh);
    assert!(super::workflows::request("gmail_search", &json!({"query":"x","extra":"y"})).is_err());
    assert!(super::workflows::request("unknown", &json!({})).is_err());
    let mut s = Store::open(":memory:").unwrap();
    let ts = system().unix_seconds().unwrap();
    let (req, _) = super::workflows::request("tasks_create", &json!({"title":"Buy milk"})).unwrap();
    let payload = json!({"name":"tasks_create","request":req}).to_string();
    let id = s
        .task_create_payload("workflow", "tasks_create", "api", Some(&payload), ts)
        .unwrap();
    s.task_update(id, "waiting_approval", None, None, ts)
        .unwrap();
    s.task_approve(id, ts).unwrap();
    let task = s.task(id).unwrap().unwrap();
    let state = Connection::open_in_memory().unwrap();
    let mut call = |req: &Value, _: &Store, _: &Connection| -> Result<Value> {
        assert_eq!(req["server"], "tasks");
        assert_eq!(req["tool"], "create_task");
        Ok(json!({"untrusted":[{"type":"text","text":"created task 9"}]}))
    };
    super::workflows::run(&mut s, &state, &task, "tasks_create", &req, ts, &mut call).unwrap();
    let done = s.task(id).unwrap().unwrap();
    assert_eq!(done.status, "done");
    assert!(done.result.unwrap().contains("created task 9"));
}
