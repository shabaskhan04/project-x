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
fn setup_file(name: &str) -> (Shared, std::path::PathBuf, std::path::PathBuf) {
    let dir = std::env::temp_dir();
    let db = dir.join(format!("jarvis-{name}-{}-db.sqlite", std::process::id()));
    let state = dir.join(format!("jarvis-{name}-{}-state.sqlite", std::process::id()));
    let _ = std::fs::remove_file(&db);
    let _ = std::fs::remove_file(&state);
    let gate = Gateway::open(db.to_str().unwrap(), state.to_str().unwrap(), 30).unwrap();
    (gate, db, state)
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
    // Set JARVIS_WRITE_OPENAPI=1 to regenerate the checked-in OpenAPI document
    // after adding or changing routes.
    if std::env::var("JARVIS_WRITE_OPENAPI").as_deref() == Ok("1") {
        std::fs::write(
            concat!(env!("CARGO_MANIFEST_DIR"), "/../../docs/openapi.json"),
            format!("{}\n", schema()),
        )
        .unwrap();
    }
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
            // One fresh token per probe keeps the per-token rate limit out of
            // the authorization contract check.
            let t = g.lock().unwrap().issue("chat,status").unwrap();
            assert_eq!(request(&g, method, &path, t.expose(), "").await.0, 403);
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
    for _ in 0..120 {
        assert!(gate.authorize(t, "status", 60).is_ok());
    }
    assert_eq!(gate.authorize(t, "status", 119).err(), Some(LIMIT));
    assert!(gate.authorize(t, "status", 120).is_ok());
}
#[test]
fn instant_time_command_skips_model_and_queue() {
    let g = setup();
    let mut gate = g.lock().unwrap();
    let (_, turn) = gate
        .task_turn_confirmed("time", Channel::Api, "api", "chat", 1736172300, false, None)
        .unwrap();
    assert_eq!(turn.route, "command");
    assert!(turn.reply.starts_with("It is ") && turn.reply.ends_with('.'));
    assert!(turn.job_id.is_none());
}

#[tokio::test]
async fn telemetry_reports_device_and_api_usage() {
    let g = setup();
    let token = g.lock().unwrap().issue("status").unwrap();
    let (code, body) = request(&g, "GET", "/v1/telemetry", token.expose(), "").await;
    assert_eq!(code, 200);
    let v: Value = serde_json::from_str(&body).unwrap();
    assert!(v["device"].is_object());
    assert!(v["device"]["battery"].is_object());
    assert!(v["device"]["cpu"].is_object());
    assert!(v["device"]["memory"].is_object());
    assert!(v["api"].is_object());
    assert_eq!(v["api"]["routing_mode"], "automatic");
    assert!(v["api"]["budget"]["tokens_cap"].as_i64().unwrap() > 0);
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
            Some("list_events") => {
                Ok(json!({"untrusted":[{"type":"text","text":"{\"items\":[]}"}]}))
            }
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
                let create = seen
                    .borrow()
                    .iter()
                    .find(|r| r["tool"] == "create_event")
                    .unwrap()
                    .clone();
                let start = create["arguments"]["start"].clone();
                let end = create["arguments"]["end"].clone();
                let tz = create["arguments"]["time_zone"].clone();
                assert_eq!(req["arguments"]["id"], "evt-7");
                Ok(
                    json!({"untrusted":[{"type":"text","text":json!({"id":"evt-7","title":"Dentist","start":start,"end":end,"time_zone":tz}).to_string()}]}),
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
    assert_eq!(calls.len(), 3);
    let create = calls.iter().find(|r| r["tool"] == "create_event").unwrap();
    let start: jiff::Timestamp = create["arguments"]["start"]
        .as_str()
        .unwrap()
        .parse()
        .unwrap();
    let end: jiff::Timestamp = create["arguments"]["end"]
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
            Some("list_events") => {
                Ok(json!({"untrusted":[{"type":"text","text":"{\"items\":[]}"}]}))
            }
            Some("update_event") => {
                assert_eq!(req["arguments"]["id"], "evt-1");
                Ok(json!({"untrusted":[{"type":"text","text":json!({"id":"evt-1"}).to_string()}]}))
            }
            Some("get_event") => {
                let update = seen
                    .borrow()
                    .iter()
                    .find(|r| r["tool"] == "update_event")
                    .unwrap()
                    .clone();
                let start = update["arguments"]["start"].clone();
                let end = update["arguments"]["end"].clone();
                let tz = update["arguments"]["time_zone"].clone();
                Ok(
                    json!({"untrusted":[{"type":"text","text":json!({"id":"evt-1","title":"Dentist","start":start,"end":end,"time_zone":tz}).to_string()}]}),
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
fn calendar_find_free_creates_approval_bound_absolute_task() {
    let mut s = Store::open(":memory:").unwrap();
    let ts = system().unix_seconds().unwrap();
    let state = Connection::open_in_memory().unwrap();
    let date = resolve_date("tomorrow", ts).unwrap();
    let day: jiff::civil::Date = date.parse().unwrap();
    let z = zone();
    let busy_start = z
        .to_ambiguous_timestamp(day.at(10, 0, 0, 0))
        .earlier()
        .unwrap()
        .as_second();
    let busy_end = z
        .to_ambiguous_timestamp(day.at(11, 0, 0, 0))
        .earlier()
        .unwrap()
        .as_second();
    let payload = json!({"server":"calendar","action":"find_free","date":date,"duration":60,"time_zone":"UTC","working_start":540,"working_end":1080}).to_string();
    let id = s
        .task_create_payload("calendar", "Khan Designs", "api", Some(&payload), ts)
        .unwrap();
    let task = s.task(id).unwrap().unwrap();
    let mut list = |req: &Value, _: &Store, _: &Connection| -> Result<Value> {
        assert_eq!(req["tool"], "list_events");
        let text = json!({"items":[
            {"start":{"dateTime":jiff::Timestamp::from_second(busy_start).unwrap().to_string()},
             "end":{"dateTime":jiff::Timestamp::from_second(busy_end).unwrap().to_string()}},
            {"start":{"dateTime":jiff::Timestamp::from_second(busy_end + 1800).unwrap().to_string()},
             "end":{"dateTime":jiff::Timestamp::from_second(busy_end + 2700).unwrap().to_string()},
             "status":"cancelled"}
        ]})
        .to_string();
        Ok(json!({"untrusted":[{"type":"text","text":text}]}))
    };
    calendar_run(&mut s, &state, &task, ts, &mut list).unwrap();
    assert_eq!(s.task(id).unwrap().unwrap().status, "done");
    let child = s.task(2).unwrap().unwrap();
    assert_eq!(child.status, "waiting_approval");
    assert_eq!(child.title, "Khan Designs");
    let cp: Value = serde_json::from_str(child.payload.as_deref().unwrap()).unwrap();
    let expected = z
        .to_ambiguous_timestamp(day.at(9, 0, 0, 0))
        .earlier()
        .unwrap()
        .as_second();
    assert_eq!(
        cp["start"].as_str().unwrap(),
        jiff::Timestamp::from_second(expected).unwrap().to_string()
    );
    assert_eq!(cp["duration"], 60);
    assert!(cp.get("when").is_none());
    // Approval binds the canonical absolute payload.
    assert!(s.task_approve(child.id, ts).unwrap());
    let task = s.task(child.id).unwrap().unwrap();
    assert!(s.task_approved_exact(&task));
    // Calling create with approved payload succeeds after read-back.
    let created = std::cell::RefCell::new(Vec::new());
    let mut call = |req: &Value, _: &Store, _: &Connection| -> Result<Value> {
        created.borrow_mut().push(req.clone());
        match req["tool"].as_str() {
            Some("list_events") => {
                Ok(json!({"untrusted":[{"type":"text","text":"{\"items\":[]}"}]}))
            }
            Some("create_event") => {
                Ok(json!({"untrusted":[{"type":"text","text":json!({"id":"evt-k"}).to_string()}]}))
            }
            Some("get_event") => {
                let calls = created.borrow();
                let a = &calls.iter().find(|r| r["tool"] == "create_event").unwrap()["arguments"];
                Ok(
                    json!({"untrusted":[{"type":"text","text":json!({"id":"evt-k","title":"Khan Designs","start":a["start"],"end":a["end"],"time_zone":a["time_zone"]}).to_string()}]}),
                )
            }
            _ => Err(BAD),
        }
    };
    calendar_run(&mut s, &state, &task, ts, &mut call).unwrap();
    assert_eq!(s.task(child.id).unwrap().unwrap().status, "done");

    // Changing the start after approval invalidates the approval digest and
    // the write does not execute.
    let payload2 = json!({"server":"calendar","action":"create","start":jiff::Timestamp::from_second(expected + 7200).unwrap().to_string(),"duration":60,"time_zone":"UTC"}).to_string();
    let id2 = s
        .task_create_payload("calendar", "Khan Designs", "api", Some(&payload2), ts)
        .unwrap();
    s.task_update(id2, "waiting_approval", None, Some("owner approval"), ts)
        .unwrap();
    s.task_approve(id2, ts).unwrap();
    let mut tampered = s.task(id2).unwrap().unwrap();
    tampered.payload = Some(
        json!({"server":"calendar","action":"create","start":jiff::Timestamp::from_second(expected + 10800).unwrap().to_string(),"duration":60,"time_zone":"UTC"})
            .to_string(),
    );
    let mut no_call = |_: &Value, _: &Store, _: &Connection| -> Result<Value> {
        panic!("changed arguments must not execute")
    };
    calendar_run(&mut s, &state, &tampered, ts, &mut no_call).unwrap();
    let after = s.task(id2).unwrap().unwrap();
    assert_eq!(after.status, "failed");
    assert!(after
        .next_action
        .as_deref()
        .is_some_and(|s| s.contains("approval arguments changed")));
}

#[test]
fn calendar_conflict_after_approval_proposes_fresh_approval_without_writing() {
    let mut s = Store::open(":memory:").unwrap();
    let ts = system().unix_seconds().unwrap();
    let state = Connection::open_in_memory().unwrap();
    let start = ts + 3600;
    let end = start + 3600;
    let start_text = jiff::Timestamp::from_second(start).unwrap().to_string();
    let end_text = jiff::Timestamp::from_second(end).unwrap().to_string();
    let payload = json!({
        "server":"calendar","action":"create","start":start_text,
        "duration":60,"time_zone":"UTC"
    })
    .to_string();
    let id = s
        .task_create_payload("calendar", "Khan Designs", "api", Some(&payload), ts)
        .unwrap();
    s.task_update(id, "waiting_approval", None, Some("owner approval"), ts)
        .unwrap();
    s.task_approve(id, ts).unwrap();
    let task = s.task(id).unwrap().unwrap();
    let seen = std::cell::RefCell::new(Vec::new());
    let mut call = |req: &Value, _: &Store, _: &Connection| -> Result<Value> {
        seen.borrow_mut().push(req.clone());
        assert_eq!(
            req["tool"], "list_events",
            "no external write before recheck"
        );
        let busy = json!({"items":[{
            "id":"other-event",
            "start":{"dateTime":start_text},
            "end":{"dateTime":end_text}
        }]})
        .to_string();
        Ok(json!({"untrusted":[{"type":"text","text":busy}]}))
    };
    calendar_run(&mut s, &state, &task, ts, &mut call).unwrap();
    let original = s.task(id).unwrap().unwrap();
    assert_eq!(original.status, "failed");
    let result = original.result.unwrap_or_default();
    assert!(result.contains("no longer free"), "{result}");
    assert!(result.contains("Proposed"), "{result}");
    assert!(seen.borrow().iter().all(|r| r["tool"] == "list_events"));
    let child = s.task(id + 1).unwrap().unwrap();
    assert_eq!(child.status, "waiting_approval");
    assert_eq!(child.title, "Khan Designs");
    let cp: Value = serde_json::from_str(child.payload.as_deref().unwrap()).unwrap();
    assert_ne!(cp["start"], json!(start_text));
    assert!(s.task_approved_exact(&child));
}

#[test]
fn gateway_complexity_routing_queues_only_complex_unknowns() {
    let g = Gateway::open(":memory:", ":memory:", 30).unwrap();
    let mut gate = g.lock().unwrap();
    gate.db.set_cloud(true).unwrap();
    gate.brain.set_route_complexity(Some(2));
    cloud::test_set_cloud(Some(cloud::TestCloudDecision::Unavailable(
        cloud::CloudReason::Disabled,
    )));
    let reply = gate
        .talk("what is the capital of France?", Channel::Api)
        .unwrap();
    assert!(reply.contains("job #"), "{reply}");
    assert_eq!(gate.db.listing(Listing::Jobs).unwrap().len(), 1);
    let reply = gate.talk("hello there", Channel::Api).unwrap();
    assert_eq!(reply, "Could you clarify?");
    assert_eq!(gate.db.listing(Listing::Jobs).unwrap().len(), 1);
    gate.db.set_cloud(false).unwrap();
    let reply = gate
        .talk("what is the capital of France?", Channel::Api)
        .unwrap();
    assert!(reply.contains("job #1"), "{reply}");
    assert_eq!(gate.db.listing(Listing::Jobs).unwrap().len(), 1);
    cloud::test_set_cloud(None);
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

#[tokio::test]
#[allow(clippy::await_holding_lock)]
async fn google_write_waits_for_approval_and_reads_back() {
    use std::io::{Read, Write};
    use std::net::TcpListener;
    let _env = GOOGLE_ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let server = std::thread::spawn(move || {
        for body in [
            r#"{"items":[]}"#,
            r#"{"items":[]}"#,
            r#"{"id":"ev-9"}"#,
            r#"{"id":"ev-9","summary":"Khan Designs","start":{"dateTime":"2026-12-16T10:00:00Z"},"end":{"dateTime":"2026-12-16T11:00:00Z"}}"#,
        ] {
            let (mut s, _) = listener.accept().unwrap();
            s.set_read_timeout(Some(std::time::Duration::from_secs(5)))
                .unwrap();
            let mut raw = Vec::new();
            let mut buf = [0u8; 8192];
            loop {
                let n = s.read(&mut buf).unwrap();
                if n == 0 {
                    break;
                }
                raw.extend_from_slice(&buf[..n]);
                let text = String::from_utf8_lossy(&raw);
                if let Some((head, b)) = text.split_once("\r\n\r\n") {
                    let len = head
                        .lines()
                        .find_map(|l| l.strip_prefix("content-length: "))
                        .and_then(|v| v.trim().parse::<usize>().ok())
                        .unwrap_or(0);
                    if b.len() >= len {
                        break;
                    }
                }
            }
            write!(s, "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}", body.len()).unwrap();
        }
    });
    std::env::set_var(
        "JARVIS_GOOGLE_API_BASE",
        format!("http://127.0.0.1:{}", addr.port()),
    );
    let g = setup();
    let account = {
        let gate = g.lock().unwrap();
        gate.state.execute(
            "insert into google_accounts(email,scopes,refresh_token,access_token,access_expires,created_at,updated_at) values('owner@example.com','https://www.googleapis.com/auth/calendar',?1,?2,9999999999,1,1)",
            params![crate::secrets::seal(b"refresh").unwrap(), crate::secrets::seal(b"access").unwrap()],
        ).unwrap();
        gate.state
            .query_row("select last_insert_rowid()", [], |r| r.get::<_, i64>(0))
            .unwrap()
    };
    let token = g.lock().unwrap().issue("admin,tasks").unwrap();
    let body = json!({"action":"calendar.create","account_id":account,"title":"Khan Designs","args":{"title":"Khan Designs","start":"2026-12-16T10:00:00Z","end":"2026-12-16T11:00:00Z","idempotency_key":"jarvis-task-9"}}).to_string();
    let (code, text) = request(&g, "POST", "/v1/google/call", token.expose(), &body).await;
    assert_eq!(code, 200, "{text}");
    let id = serde_json::from_str::<Value>(&text).unwrap()["id"]
        .as_i64()
        .unwrap();
    assert_eq!(
        request(
            &g,
            "POST",
            &format!("/v1/tasks/{id}/approve"),
            token.expose(),
            "{}"
        )
        .await
        .0,
        200
    );
    let (code, text) = request(&g, "POST", "/v1/tasks/run", token.expose(), "{}").await;
    assert_eq!(code, 200, "{text}");
    let (code, text) = request(&g, "GET", &format!("/v1/tasks/{id}"), token.expose(), "").await;
    assert_eq!(code, 200);
    let task: Value = serde_json::from_str(&text).unwrap();
    assert_eq!(task["status"], "done", "{task}");
    assert!(task["result"].as_str().unwrap().contains("ev-9"));
    assert!(!text.contains("access") && !text.contains("refresh"));
    server.join().unwrap();
    std::env::remove_var("JARVIS_GOOGLE_API_BASE");
}

#[tokio::test]
async fn provider_routes_keep_keys_sealed_and_refuse_sensitive_cloud() {
    let g = setup();
    let token = g.lock().unwrap().issue("admin,status").unwrap();
    let t = token.expose();
    let canary = "JARVIS_CANARY_SECRET_7f3a91";
    let create = json!({
        "name": "groq",
        "kind": "groq",
        "model": "llama-3.1-8b-instant",
        "api_key": canary,
        "enabled": true
    })
    .to_string();
    let (code, out) = request(&g, "POST", "/v1/providers", t, &create).await;
    assert_eq!(code, 200, "{out}");
    assert!(!out.contains(canary) && !out.contains("CANARY"));
    let (code, out) = request(&g, "GET", "/v1/providers", t, "").await;
    assert_eq!(code, 200, "{out}");
    assert!(out.contains("has_key") && out.contains("true"));
    assert!(!out.contains(canary) && !out.contains("CANARY"));
    // Sensitive work must never select a cloud provider, even when enabled.
    let (code, out) = request(
        &g,
        "POST",
        "/v1/route",
        t,
        r#"{"role":"conversation","online":true,"sensitive":true}"#,
    )
    .await;
    assert_eq!(code, 200, "{out}");
    assert!(!out.contains("groq"), "{out}");
    let (code, out) = request(
        &g,
        "POST",
        "/v1/providers/enable",
        t,
        r#"{"name":"groq","enabled":false}"#,
    )
    .await;
    assert_eq!(code, 200, "{out}");
    assert_eq!(
        request(
            &g,
            "POST",
            "/v1/providers/enable",
            t,
            r#"{"name":"missing","enabled":true}"#
        )
        .await
        .0,
        404
    );
    assert_eq!(
        request(
            &g,
            "POST",
            "/v1/providers",
            t,
            r#"{"name":"bad","kind":"unknown","model":"x"}"#
        )
        .await
        .0,
        400
    );
    assert_eq!(
        request(&g, "POST", "/v1/providers/test", t, r#"{"name":"missing"}"#)
            .await
            .0,
        404
    );
    assert_eq!(
        request(&g, "DELETE", "/v1/providers", t, r#"{"name":"groq"}"#)
            .await
            .0,
        200
    );
    assert_eq!(
        request(&g, "DELETE", "/v1/providers", t, r#"{"name":"groq"}"#)
            .await
            .0,
        404
    );
    let (_, out) = request(&g, "GET", "/v1/providers", t, "").await;
    assert!(!out.contains("groq"));
}

#[tokio::test]
async fn google_routes_never_return_tokens_or_vault_values() {
    let g = setup();
    let token = g.lock().unwrap().issue("admin,vault:write").unwrap();
    let t = token.expose();
    let canary = "JARVIS_CANARY_SECRET_7f3a91";
    {
        let gate = g.lock().unwrap();
        gate.db
            .vault("door", &[], &Secret::new(canary.as_bytes().to_vec()), 1)
            .unwrap();
        gate.state
            .execute(
                "insert into google_accounts(email,scopes,refresh_token,access_token,access_expires,created_at,updated_at) values('owner@example.com','https://www.googleapis.com/auth/calendar',?1,?2,9999999999,1,1)",
                params![
                    crate::secrets::seal(canary.as_bytes()).unwrap(),
                    crate::secrets::seal(canary.as_bytes()).unwrap()
                ],
            )
            .unwrap();
    }
    let (code, out) = request(&g, "GET", "/v1/google/accounts", t, "").await;
    assert_eq!(code, 200, "{out}");
    assert!(out.contains("owner@example.com"));
    assert!(!out.contains(canary) && !out.contains("CANARY"));
    let auth = json!({
        "client_id": "cid.apps.googleusercontent.com",
        "redirect_uri": "http://127.0.0.1:8766/callback",
        "scopes": "openid email https://www.googleapis.com/auth/calendar.readonly"
    })
    .to_string();
    let (code, out) = request(&g, "POST", "/v1/google/authorize", t, &auth).await;
    assert_eq!(code, 200, "{out}");
    assert!(out.contains("code_challenge_method=S256"));
    assert!(!out.contains(canary) && !out.contains("CANARY"));
    assert_eq!(
        request(
            &g,
            "POST",
            "/v1/google/authorize",
            t,
            r#"{"client_id":"cid"}"#
        )
        .await
        .0,
        400
    );
    // A vault value must be refused before a Google write task is created.
    let write = json!({
        "action": "calendar.create",
        "account_id": 1,
        "title": "Khan Designs",
        "args": {
            "title": "Khan Designs",
            "start": "2026-12-16T10:00:00Z",
            "end": "2026-12-16T11:00:00Z",
            "note": canary
        }
    })
    .to_string();
    let (code, out) = request(&g, "POST", "/v1/google/call", t, &write).await;
    assert_eq!(code, 403, "{out}");
    assert!(!out.contains(canary) && !out.contains("CANARY"));
    assert_eq!(
        g.lock()
            .unwrap()
            .db
            .tasks(20)
            .unwrap()
            .iter()
            .filter(|x| x.kind == "google")
            .count(),
        0
    );
    assert_eq!(
        request(
            &g,
            "POST",
            "/v1/google/call",
            t,
            r#"{"action":"unknown","account_id":1}"#
        )
        .await
        .0,
        400
    );
    assert_eq!(
        request(
            &g,
            "POST",
            "/v1/google/call",
            t,
            r#"{"action":"calendar.list","account_id":0}"#
        )
        .await
        .0,
        400
    );
    let (code, out) = request(&g, "POST", "/v1/google/disconnect", t, r#"{"id":1}"#).await;
    assert_eq!(code, 200, "{out}");
    assert!(!out.contains(canary) && !out.contains("CANARY"));
    let (code, out) = request(&g, "GET", "/v1/google/accounts", t, "").await;
    assert_eq!(code, 200, "{out}");
    assert!(out.contains("revoked"));
    assert!(!out.contains(canary) && !out.contains("CANARY"));
    assert_eq!(
        request(&g, "POST", "/v1/google/disconnect", t, r#"{"id":999}"#)
            .await
            .0,
        404
    );
    assert_eq!(
        request(&g, "POST", "/v1/google/disconnect", t, r#"{"id":0}"#)
            .await
            .0,
        400
    );
}

#[tokio::test]
async fn indexing_routes_create_activate_step_stale_and_delete() {
    let g = setup();
    let token = g.lock().unwrap().issue("admin").unwrap();
    let t = token.expose();
    let (code, out) = request(&g, "GET", "/v1/indexing", t, "").await;
    assert_eq!(code, 200, "{out}");
    let before: Value = serde_json::from_str(&out).unwrap();
    assert_eq!(before["items"].as_array().unwrap().len(), 0);
    let (code, out) = request(
        &g,
        "PUT",
        "/v1/embedding",
        t,
        r#"{"provider":"local","model":"mini","enabled":true}"#,
    )
    .await;
    assert_eq!(code, 200, "{out}");
    let create = json!({
        "action": "create",
        "provider": "local",
        "model": "local:mini",
        "revision": "v1",
        "dimensions": 8
    })
    .to_string();
    let (code, out) = request(&g, "POST", "/v1/indexing", t, &create).await;
    assert_eq!(code, 200, "{out}");
    let id = serde_json::from_str::<Value>(&out).unwrap()["id"]
        .as_i64()
        .unwrap();
    assert_eq!(
        request(
            &g,
            "POST",
            "/v1/indexing",
            t,
            &json!({"action":"activate","id":id}).to_string()
        )
        .await
        .0,
        200
    );
    let (code, out) = request(&g, "GET", "/v1/indexing", t, "").await;
    assert_eq!(code, 200, "{out}");
    let listed: Value = serde_json::from_str(&out).unwrap();
    assert_eq!(listed["items"][0]["model"], "local:mini");
    assert_eq!(listed["items"][0]["active"], true);
    assert_eq!(listed["storage"]["vectors"], 0);
    let (code, out) = request(
        &g,
        "POST",
        "/v1/indexing",
        t,
        &json!({"action":"step","id":id}).to_string(),
    )
    .await;
    assert_eq!(code, 200, "{out}");
    assert_eq!(serde_json::from_str::<Value>(&out).unwrap()["written"], 0);
    let (code, out) = request(&g, "POST", "/v1/indexing", t, r#"{"action":"stale"}"#).await;
    assert_eq!(code, 200, "{out}");
    assert_eq!(serde_json::from_str::<Value>(&out).unwrap()["stale"], 1);
    assert_eq!(
        request(
            &g,
            "POST",
            "/v1/indexing",
            t,
            &json!({"action":"rebuild","id":id}).to_string()
        )
        .await
        .0,
        200
    );
    assert_eq!(
        request(&g, "POST", "/v1/indexing", t, r#"{"action":"bogus"}"#)
            .await
            .0,
        400
    );
    assert_eq!(
        request(
            &g,
            "POST",
            "/v1/indexing",
            t,
            r#"{"action":"activate","id":999}"#
        )
        .await
        .0,
        404
    );
    assert_eq!(
        request(
            &g,
            "POST",
            "/v1/indexing",
            t,
            &json!({"action":"delete","id":id}).to_string()
        )
        .await
        .0,
        200
    );
    let (_, out) = request(&g, "GET", "/v1/indexing", t, "").await;
    let after: Value = serde_json::from_str(&out).unwrap();
    assert_eq!(after["items"].as_array().unwrap().len(), 0);
}

#[tokio::test]
async fn settings_and_backup_status_routes_report_real_state_without_secrets() {
    let g = setup();
    let token = g.lock().unwrap().issue("admin,status").unwrap();
    let t = token.expose();
    let canary = "JARVIS_CANARY_SECRET_7f3a91";
    let create = json!({
        "name": "groq",
        "kind": "groq",
        "model": "llama-3.1-8b-instant",
        "api_key": canary,
        "enabled": true
    })
    .to_string();
    assert_eq!(
        request(&g, "POST", "/v1/providers", t, &create).await.0,
        200
    );
    {
        let gate = g.lock().unwrap();
        gate.state
            .execute(
                "insert into google_accounts(email,scopes,refresh_token,access_token,access_expires,created_at,updated_at) values('owner@example.com','https://www.googleapis.com/auth/calendar',?1,?2,9999999999,1,1)",
                params![
                    crate::secrets::seal(canary.as_bytes()).unwrap(),
                    crate::secrets::seal(canary.as_bytes()).unwrap()
                ],
            )
            .unwrap();
        gate.state
            .execute(
                "update sync_status set last_attempt=120,last_success=110,ok=1,error=null,attempts=3 where id=1",
                [],
            )
            .unwrap();
    }
    let (code, out) = request(&g, "GET", "/v1/settings", t, "").await;
    assert_eq!(code, 200, "{out}");
    let settings: Value = serde_json::from_str(&out).unwrap();
    assert_eq!(settings["providers"], 1);
    assert_eq!(settings["google_accounts"], 1);
    assert_eq!(settings["privacy"]["vault_cloud"], false);
    assert_eq!(settings["privacy"]["credentials_returned"], false);
    assert!(settings["embedding"].is_object());
    assert!(!out.contains(canary) && !out.contains("CANARY"));
    let (code, out) = request(&g, "GET", "/v1/backup/status", t, "").await;
    assert_eq!(code, 200, "{out}");
    let backup: Value = serde_json::from_str(&out).unwrap();
    assert_eq!(backup["last_attempt"], 120);
    assert_eq!(backup["last_success"], 110);
    assert_eq!(backup["ok"], true);
    assert_eq!(backup["attempts"], 3);
    assert!(backup["pending_ops"].as_i64().unwrap() >= 0);
    assert_eq!(backup["configured"], false);
    assert!(!out.contains(canary) && !out.contains("CANARY"));
}

#[tokio::test]
async fn worker_routes_lease_renew_progress_cancel_complete_and_release() {
    let g = setup();
    let token = g.lock().unwrap().issue("worker,status").unwrap();
    let t = token.expose();
    let canary = "JARVIS_CANARY_SECRET_7f3a91";
    let first = {
        let mut gate = g.lock().unwrap();
        gate.db
            .vault("door", &[], &Secret::new(canary.as_bytes().to_vec()), 1)
            .unwrap();
        gate.db
            .task_create("coding", "fenced job", "api", 1)
            .unwrap()
    };
    assert_eq!(
        request(
            &g,
            "POST",
            "/v1/workers/register",
            t,
            r#"{"name":"laptop"}"#
        )
        .await
        .0,
        200
    );
    assert_eq!(
        request(
            &g,
            "POST",
            "/v1/workers/heartbeat",
            t,
            r#"{"name":"laptop"}"#
        )
        .await
        .0,
        200
    );
    assert_eq!(
        request(
            &g,
            "POST",
            "/v1/workers/heartbeat",
            t,
            r#"{"name":"missing"}"#
        )
        .await
        .0,
        404
    );
    let (code, out) = request(
        &g,
        "POST",
        "/v1/workers/lease",
        t,
        r#"{"name":"laptop","lease_seconds":60}"#,
    )
    .await;
    assert_eq!(code, 200, "{out}");
    let lease: Value = serde_json::from_str(&out).unwrap();
    assert_eq!(lease["task"]["id"], first);
    let attempt = lease["attempt_id"].as_str().unwrap().to_string();
    let fence = lease["fence"].as_i64().unwrap();
    assert!(!attempt.is_empty() && fence > 0);
    let (_, out) = request(
        &g,
        "POST",
        "/v1/workers/lease",
        t,
        r#"{"name":"laptop","lease_seconds":60}"#,
    )
    .await;
    assert_eq!(
        serde_json::from_str::<Value>(&out).unwrap()["task"],
        Value::Null
    );
    let renew = json!({"name":"laptop","task_id":first,"lease_seconds":60}).to_string();
    let (code, out) = request(&g, "POST", "/v1/workers/renew", t, &renew).await;
    assert_eq!(code, 200, "{out}");
    assert_eq!(
        serde_json::from_str::<Value>(&out).unwrap()["attempt_id"],
        attempt
    );
    assert_eq!(serde_json::from_str::<Value>(&out).unwrap()["fence"], fence);
    let progress = json!({"name":"laptop","task_id":first,"note":"half done"}).to_string();
    let (code, out) = request(&g, "POST", "/v1/workers/progress", t, &progress).await;
    assert_eq!(code, 200, "{out}");
    let leak = json!({"name":"laptop","task_id":first,"note":canary}).to_string();
    let (code, out) = request(&g, "POST", "/v1/workers/progress", t, &leak).await;
    assert_eq!(code, 400, "{out}");
    assert!(!out.contains(canary) && !out.contains("CANARY"));
    {
        let mut gate = g.lock().unwrap();
        gate.db.task_request_cancel(first, 1).unwrap();
    }
    let cancel = json!({"name":"laptop","task_id":first}).to_string();
    let (code, out) = request(&g, "POST", "/v1/workers/cancel", t, &cancel).await;
    assert_eq!(code, 200, "{out}");
    assert_eq!(serde_json::from_str::<Value>(&out).unwrap()["cancel"], true);
    let wrong = json!({
        "name": "laptop",
        "task_id": first,
        "status": "failed",
        "result": "cancelled by owner",
        "attempt_id": "wrong",
        "fence": fence
    })
    .to_string();
    assert_eq!(
        request(&g, "POST", "/v1/workers/complete", t, &wrong)
            .await
            .0,
        409
    );
    let done = json!({
        "name": "laptop",
        "task_id": first,
        "status": "failed",
        "result": "cancelled by owner",
        "attempt_id": attempt,
        "fence": fence
    })
    .to_string();
    let (code, out) = request(&g, "POST", "/v1/workers/complete", t, &done).await;
    assert_eq!(code, 200, "{out}");
    // A second coding task is leased and then released for another worker.
    let second = {
        let mut gate = g.lock().unwrap();
        gate.db
            .task_create("coding", "release job", "api", 2)
            .unwrap()
    };
    let (_, out) = request(
        &g,
        "POST",
        "/v1/workers/lease",
        t,
        r#"{"name":"laptop","lease_seconds":60}"#,
    )
    .await;
    assert_eq!(
        serde_json::from_str::<Value>(&out).unwrap()["task"]["id"],
        second
    );
    let release = json!({"name":"laptop","task_id":second}).to_string();
    let (code, out) = request(&g, "POST", "/v1/workers/release", t, &release).await;
    assert_eq!(code, 200, "{out}");
    let (code, out) = request(&g, "GET", "/v1/workers", t, "").await;
    assert_eq!(code, 200, "{out}");
    assert!(out.contains("laptop"));
    assert!(!out.contains(canary) && !out.contains("CANARY"));
}

static GOOGLE_ENV_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
static WORKER_ENV_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn sse_json(body: &str) -> Value {
    let line = body
        .lines()
        .find(|l| l.starts_with("data:"))
        .expect("sse data line");
    serde_json::from_str(line.trim_start_matches("data:").trim()).unwrap()
}

/// Natural-language requests must select and invoke the same durable gateway
/// tasks as explicit API calls. Reads run at once through a Google fixture.
/// Writes wait for owner approval, then run and read back.
#[tokio::test]
#[allow(clippy::await_holding_lock)]
async fn natural_language_requests_use_the_gateway_tool_pipeline() {
    use std::io::{Read, Write};
    use std::net::TcpListener;
    let _env = GOOGLE_ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let _worker_env = WORKER_ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let responses = [
        r#"{"messages":[{"id":"m1"}]}"#,
        r#"{"files":[{"id":"f1","name":"Khan Designs proposal"}]}"#,
        r#"{"results":[{"person":{"names":[{"displayName":"Khan Designs"}]}}]}"#,
        r#"{"messages":[{"id":"m9"}]}"#,
        r#"{"id":"m9","threadId":"th9","payload":{"headers":[{"name":"From","value":"Client <client@example.com>"},{"name":"Subject","value":"Invoice question"}]}}"#,
        r#"{"id":"d1"}"#,
        r#"{"id":"d1","message":{"id":"m9"}}"#,
        r#"{"id":"t1"}"#,
        r#"{"id":"t1","title":"Follow up with the client on Friday","status":"needsAction"}"#,
    ];
    let server = std::thread::spawn(move || {
        let mut seen = vec![];
        for body in responses {
            let (mut s, _) = listener.accept().unwrap();
            s.set_read_timeout(Some(std::time::Duration::from_secs(5)))
                .unwrap();
            let mut raw = Vec::new();
            let mut buf = [0u8; 8192];
            loop {
                let n = s.read(&mut buf).unwrap();
                if n == 0 {
                    break;
                }
                raw.extend_from_slice(&buf[..n]);
                let text = String::from_utf8_lossy(&raw);
                if let Some((head, b)) = text.split_once("\r\n\r\n") {
                    let len = head
                        .lines()
                        .find_map(|l| l.strip_prefix("content-length: "))
                        .and_then(|v| v.trim().parse::<usize>().ok())
                        .unwrap_or(0);
                    if b.len() >= len {
                        break;
                    }
                }
            }
            seen.push(
                String::from_utf8_lossy(&raw)
                    .lines()
                    .next()
                    .unwrap_or("")
                    .to_string(),
            );
            write!(s, "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}", body.len()).unwrap();
        }
        seen
    });
    std::env::set_var(
        "JARVIS_GOOGLE_API_BASE",
        format!("http://127.0.0.1:{}", addr.port()),
    );
    let marker = std::env::temp_dir().join(format!("jarvis-approved-{}", std::process::id()));
    std::env::set_var("JARVIS_WORKER_REPOS", &marker);
    let g = setup();
    {
        let gate = g.lock().unwrap();
        gate.state
            .execute(
                "insert into google_accounts(email,scopes,refresh_token,access_token,access_expires,created_at,updated_at) values('owner@example.com',?1,?2,?3,9999999999,1,1)",
                params![
                    "https://www.googleapis.com/auth/calendar https://www.googleapis.com/auth/gmail.readonly https://www.googleapis.com/auth/gmail.modify https://www.googleapis.com/auth/drive.readonly https://www.googleapis.com/auth/tasks https://www.googleapis.com/auth/contacts.readonly",
                    crate::secrets::seal(b"refresh").unwrap(),
                    crate::secrets::seal(b"access").unwrap()
                ],
            )
            .unwrap();
    }
    let token = g
        .lock()
        .unwrap()
        .issue("admin,tasks,status,time,memory:read,memory:write,chat")
        .unwrap()
        .expose()
        .to_string();
    let chat = |text: &str| {
        let g = g.clone();
        let token = token.clone();
        let text = text.to_string();
        async move {
            let body = json!({"text":text}).to_string();
            let (code, out) = request(&g, "POST", "/v1/chat", &token, &body).await;
            assert_eq!(code, 200, "{out}");
            sse_json(&out)
        }
    };
    // Read-only Google requests run immediately and return the fixture data.
    let invoice = chat("Find my latest invoice in Gmail.").await;
    assert!(
        invoice["reply"].as_str().unwrap().contains("m1"),
        "{invoice}"
    );
    let drive = chat("Find the Khan Designs proposal in Google Drive.").await;
    assert!(drive["reply"].as_str().unwrap().contains("f1"), "{drive}");
    let contact = chat("Find an authorized contact.").await;
    assert!(
        contact["reply"].as_str().unwrap().contains("Khan Designs"),
        "{contact}"
    );
    // Write requests wait for approval, then run once with read-back.
    let draft = chat("Draft a reply to the latest client email.").await;
    let draft_id = draft["id"].as_i64().unwrap();
    let (code, text) = request(&g, "GET", &format!("/v1/tasks/{draft_id}"), &token, "").await;
    assert_eq!(code, 200);
    let task: Value = serde_json::from_str(&text).unwrap();
    assert_eq!(task["kind"], "google");
    assert_eq!(task["status"], "waiting_approval");
    assert_eq!(
        request(
            &g,
            "POST",
            &format!("/v1/tasks/{draft_id}/approve"),
            &token,
            ""
        )
        .await
        .0,
        200
    );
    assert_eq!(
        request(&g, "POST", "/v1/tasks/run", &token, "{}").await.0,
        200
    );
    let (_, text) = request(&g, "GET", &format!("/v1/tasks/{draft_id}"), &token, "").await;
    let task: Value = serde_json::from_str(&text).unwrap();
    assert_eq!(task["status"], "done", "{task}");
    assert!(task["result"].as_str().unwrap().contains("d1"), "{task}");
    let add = chat("Add a task to follow up with the client on Friday.").await;
    let add_id = add["id"].as_i64().unwrap();
    let (_, text) = request(&g, "GET", &format!("/v1/tasks/{add_id}"), &token, "").await;
    let task: Value = serde_json::from_str(&text).unwrap();
    assert_eq!(task["status"], "waiting_approval");
    assert!(
        task["title"]
            .as_str()
            .unwrap()
            .contains("Follow up with the client"),
        "{task}"
    );
    assert_eq!(
        request(
            &g,
            "POST",
            &format!("/v1/tasks/{add_id}/approve"),
            &token,
            ""
        )
        .await
        .0,
        200
    );
    assert_eq!(
        request(&g, "POST", "/v1/tasks/run", &token, "{}").await.0,
        200
    );
    let (_, text) = request(&g, "GET", &format!("/v1/tasks/{add_id}"), &token, "").await;
    let task: Value = serde_json::from_str(&text).unwrap();
    assert_eq!(task["status"], "done", "{task}");
    // Calendar free slot is queued with an absolute date and the project title.
    let free = chat("Find a free hour tomorrow and block it for Khan Designs.").await;
    let free_id = free["id"].as_i64().unwrap();
    let (_, text) = request(&g, "GET", &format!("/v1/tasks/{free_id}"), &token, "").await;
    let task: Value = serde_json::from_str(&text).unwrap();
    assert_eq!(task["kind"], "calendar");
    assert_eq!(task["title"], "Khan Designs");
    let payload: Value = serde_json::from_str(task["payload"].as_str().unwrap()).unwrap();
    assert_eq!(payload["action"], "find_free");
    assert!(payload["date"].as_str().is_some_and(|d| d.len() == 10));
    // GitHub reads select read-only workflows with an explicit repository.
    let issues = chat("Summarize my open GitHub issues for shabaskhan04/project-x.").await;
    let issues_id = issues["id"].as_i64().unwrap();
    let (_, text) = request(&g, "GET", &format!("/v1/tasks/{issues_id}"), &token, "").await;
    let task: Value = serde_json::from_str(&text).unwrap();
    assert_eq!(task["kind"], "workflow");
    let payload: Value = serde_json::from_str(task["payload"].as_str().unwrap()).unwrap();
    assert_eq!(payload["name"], "github_issues");
    assert_eq!(payload["request"]["tool"], "list_issues");
    assert_eq!(
        payload["request"]["arguments"]["repo"],
        "shabaskhan04/project-x"
    );
    let ci = chat("Check why my latest GitHub workflow failed for shabaskhan04/project-x.").await;
    let ci_id = ci["id"].as_i64().unwrap();
    let (_, text) = request(&g, "GET", &format!("/v1/tasks/{ci_id}"), &token, "").await;
    let task: Value = serde_json::from_str(&text).unwrap();
    let payload: Value = serde_json::from_str(task["payload"].as_str().unwrap()).unwrap();
    assert_eq!(payload["name"], "github_ci");
    assert_eq!(payload["request"]["tool"], "get_workflow_runs");
    // Coding request needs owner approval and an approved repository path.
    let review = chat("Review my approved repository and return a patch.").await;
    let review_id = review["id"].as_i64().unwrap();
    let (_, text) = request(&g, "GET", &format!("/v1/tasks/{review_id}"), &token, "").await;
    let task: Value = serde_json::from_str(&text).unwrap();
    assert_eq!(task["kind"], "coding");
    assert_eq!(task["status"], "waiting_approval");
    let payload: Value = serde_json::from_str(task["payload"].as_str().unwrap()).unwrap();
    assert_eq!(payload["job"]["repo"], marker.to_str().unwrap());
    // Natural-language reminder stays in the brain and creates a real reminder.
    let remind = chat("Remind me tomorrow morning to contact the client.").await;
    assert!(remind["reply"].as_str().is_some(), "{remind}");
    let seen = server.join().unwrap();
    assert_eq!(seen.len(), 9, "{seen:?}");
    assert!(seen[1]
        .starts_with("GET /drive/v3/files?q=name%20contains%20%27Khan%20Designs%20proposal%27"));
    std::env::remove_var("JARVIS_GOOGLE_API_BASE");
    std::env::remove_var("JARVIS_WORKER_REPOS");
}

/// Normal chat records personal facts, decisions, corrections and a future
/// reminder. Provenance stays intact, and all of it survives a gateway restart
/// and a reasoning-provider routing change.
#[tokio::test]
async fn personal_memory_chat_survives_restart_and_provider_switch() {
    let dir = std::env::temp_dir().join(format!("jarvis-gw-memory-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let db = dir.join("jarvis.db");
    let state = dir.join("state.db");
    let _ = std::fs::remove_file(&db);
    let _ = std::fs::remove_file(&state);
    let (p, st) = (
        db.to_str().unwrap().to_string(),
        state.to_str().unwrap().to_string(),
    );
    let g = Gateway::open(&p, &st, 30).unwrap();
    let token = g
        .lock()
        .unwrap()
        .issue("admin,tasks,status,time,memory:read,memory:write,chat")
        .unwrap()
        .expose()
        .to_string();
    let chat = |g: &Shared, token: &str, text: &str| {
        let g = g.clone();
        let token = token.to_string();
        let text = text.to_string();
        async move {
            let body = json!({"text":text}).to_string();
            let (code, out) = request(&g, "POST", "/v1/chat", &token, &body).await;
            assert_eq!(code, 200, "{out}");
            sse_json(&out)["reply"].as_str().unwrap_or("").to_string()
        }
    };
    // Remember a fact, then recall it with different wording.
    assert_eq!(chat(&g, &token, "i live in Pune").await, "Got it.");
    assert!(chat(&g, &token, "what is my city?").await.contains("Pune"));
    // Record a decision and its reason, then recall why.
    assert_eq!(
        chat(
            &g,
            &token,
            "decide database for project-x because it must work offline"
        )
        .await,
        "Decision recorded."
    );
    let why = chat(&g, &token, "why did I decide database?").await;
    assert!(why.contains("offline"), "{why}");
    // Conversational decision memory through normal chat, including a
    // concept query and a later reason that keeps the original timestamp.
    assert_eq!(
        chat(
            &g,
            &token,
            "Remember that I chose Rust because my A10 has limited RAM."
        )
        .await,
        "Decision recorded."
    );
    let why = chat(&g, &token, "Why did I choose Rust?").await;
    assert!(why.contains("limited RAM"), "{why}");
    let concept = chat(
        &g,
        &token,
        "Why did I choose a memory-efficient programming language?",
    )
    .await;
    assert!(concept.contains("Rust"), "{concept}");
    assert_eq!(
        chat(
            &g,
            &token,
            "Actually, there was another reason. I wanted a small binary."
        )
        .await,
        "Reason added."
    );
    let reasons = chat(&g, &token, "What were my reasons for choosing Rust?").await;
    assert!(
        reasons.contains("limited RAM") && reasons.contains("small binary"),
        "{reasons}"
    );
    let when = chat(&g, &token, "When did I originally tell you that?").await;
    assert!(when.contains("source: conversation"), "{when}");
    let original_when = when.clone();
    // Correct the fact, see the current value and the original source.
    assert_eq!(
        chat(&g, &token, "correct my city to Mumbai").await,
        "Corrected."
    );
    assert!(chat(&g, &token, "what is my city?")
        .await
        .contains("Mumbai"));
    let source = chat(&g, &token, "where did you learn my city?").await;
    assert!(
        source.contains("Mumbai") && source.contains("Source:"),
        "{source}"
    );
    // A future reminder is pending, not completed.
    let reminder = chat(&g, &token, "remind tomorrow at 9 | contact the client").await;
    assert!(!reminder.is_empty(), "reminder reply");
    let (code, list) = request(&g, "GET", "/v1/reminders", &token, "").await;
    assert_eq!(code, 200);
    assert!(list.contains("contact the client"), "{list}");
    // Restart on the same files and switch the reasoning route.
    drop(g);
    let g = Gateway::open(&p, &st, 30).unwrap();
    let token = g
        .lock()
        .unwrap()
        .issue("admin,tasks,status,time,memory:read,memory:write,chat")
        .unwrap()
        .expose()
        .to_string();
    let (code, out) = request(
        &g,
        "POST",
        "/v1/providers",
        &token,
        r#"{"name":"fake","kind":"custom","model":"fake-model","endpoint":"https://example.invalid/v1"}"#,
    )
    .await;
    assert_eq!(code, 200, "{out}");
    let (code, out) = request(
        &g,
        "POST",
        "/v1/routing",
        &token,
        r#"{"mode":"manual","roles":{"conversation":"fake"}}"#,
    )
    .await;
    assert_eq!(code, 200, "{out}");
    assert!(chat(&g, &token, "what is my city?")
        .await
        .contains("Mumbai"));
    let why = chat(&g, &token, "why did I decide database?").await;
    assert!(why.contains("offline"), "{why}");
    let why = chat(&g, &token, "Why did I choose Rust?").await;
    assert!(why.contains("limited RAM"), "{why}");
    let concept = chat(
        &g,
        &token,
        "Why did I choose a memory-efficient programming language?",
    )
    .await;
    assert!(concept.contains("Rust"), "{concept}");
    let reasons = chat(&g, &token, "What were my reasons for choosing Rust?").await;
    assert!(
        reasons.contains("limited RAM") && reasons.contains("small binary"),
        "{reasons}"
    );
    let when = chat(&g, &token, "When did I originally tell you that?").await;
    assert_eq!(when, original_when, "timestamp survives restart");
    let source = chat(&g, &token, "where did you learn my city?").await;
    assert!(
        source.contains("Mumbai") && source.contains("Source:"),
        "{source}"
    );
    let (_, list) = request(&g, "GET", "/v1/reminders", &token, "").await;
    assert!(list.contains("contact the client"), "{list}");
    // History still holds the prior value with its provenance.
    let (code, text) = request(&g, "GET", "/v1/facts/user/city", &token, "").await;
    assert_eq!(code, 200);
    let fact: Value = serde_json::from_str(&text).unwrap();
    assert_eq!(fact["value"], "Mumbai");
    drop(g);
    let _ = std::fs::remove_dir_all(&dir);
}

/// Complete offline acceptance scenario through authenticated gateway routes.
/// Connectivity is off: no worker can reach the gateway and the reminder sink
/// is offline. The gateway still keeps the decision, reminder and ten ordered
/// jobs. After a real restart the owner recalls the decision, the missed
/// reminder fires locally, task ids and retry settings remain, and the owner
/// approves the eligible jobs. Connectivity returns through the worker routes;
/// eligible jobs complete once with fenced results, one result is delivered
/// through the Telegram code path, duplicate updates are ignored, and the
/// cancelled job never runs.
#[tokio::test]
#[allow(clippy::await_holding_lock)]
async fn offline_acceptance_scenario_survives_restart_and_recovers() {
    let _worker_env = WORKER_ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let dir = std::env::temp_dir().join(format!("jarvis-gw-offline-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let repo = dir.join("repo");
    std::fs::create_dir_all(&repo).unwrap();
    let repo_text = repo.to_str().unwrap().to_string();
    std::env::set_var("JARVIS_WORKER_REPOS", &repo_text);
    let db = dir.join("jarvis.db");
    let state = dir.join("state.db");
    let (p, st) = (
        db.to_str().unwrap().to_string(),
        state.to_str().unwrap().to_string(),
    );
    let token = {
        let g = Gateway::open(&p, &st, 30).unwrap();
        let token = g
            .lock()
            .unwrap()
            .issue("admin,tasks,status,time,memory:read,memory:write,chat,worker")
            .unwrap()
            .expose()
            .to_string();
        // 1. Disable connectivity: cloud is off, brief paused, open tasks cleared.
        let (code, out) = request(&g, "POST", "/v1/admin/disable", &token, "{}").await;
        assert_eq!(code, 200, "{out}");
        // 2. Save a decision and its reason through normal chat.
        let (code, out) = request(
            &g,
            "POST",
            "/v1/chat",
            &token,
            r#"{"text":"decide database for project-x because it must work offline"}"#,
        )
        .await;
        assert_eq!(code, 200, "{out}");
        assert_eq!(sse_json(&out)["reply"], "Decision recorded.");
        // 3. Schedule a reminder.
        let (code, out) = request(
            &g,
            "POST",
            "/v1/reminders",
            &token,
            r#"{"when":"in 10 minutes","text":"follow up with client"}"#,
        )
        .await;
        assert_eq!(code, 200, "{out}");
        // 4. Queue ten network-dependent coding jobs for a remote worker.
        let mut ids = Vec::new();
        for i in 0..10 {
            let body = json!({
                "kind": "coding",
                "title": format!("offline job {i}"),
                "job": {"repo": repo_text, "task": format!("do offline work {i}")},
                "max_retries": 2
            })
            .to_string();
            let (code, out) = request(&g, "POST", "/v1/tasks", &token, &body).await;
            assert_eq!(code, 200, "{out}");
            let v: Value = serde_json::from_str(&out).unwrap();
            assert_eq!(v["status"], "waiting_approval", "{v}");
            ids.push(v["id"].as_i64().unwrap());
        }
        // 5. Cancel one pending job.
        let cancelled = ids[2];
        let (code, out) = request(
            &g,
            "POST",
            &format!("/v1/tasks/{cancelled}/cancel"),
            &token,
            "",
        )
        .await;
        assert_eq!(code, 200, "{out}");
        (token, ids, cancelled)
    };
    let (token, ids, cancelled) = token;
    // 6. Restart the gateway process on the same SQLite files.
    let g = Gateway::open(&p, &st, 30).unwrap();
    // 7. Recall the original decision and its source.
    let (code, out) = request(
        &g,
        "POST",
        "/v1/chat",
        &token,
        r#"{"text":"why did I decide database?"}"#,
    )
    .await;
    assert_eq!(code, 200, "{out}");
    let reply = sse_json(&out)["reply"].as_str().unwrap_or("").to_string();
    assert!(reply.contains("offline"), "{reply}");
    // 8. Verify reminder recovery: an offline missed reminder fires after restart.
    struct OfflineSink {
        online: bool,
        keys: std::collections::HashSet<String>,
        events: Vec<String>,
    }
    impl jarvis_storage::scheduler::Delivery for OfflineSink {
        fn online(&self) -> bool {
            self.online
        }
        fn send(&mut self, key: &str, channel: &str, body: &str) -> bool {
            if self.keys.insert(key.to_string()) {
                self.events.push(format!("{channel} {body}"));
            }
            channel != "telegram" || self.online
        }
    }
    let real_now = system().unix_seconds().unwrap();
    let mut sink = OfflineSink {
        online: false,
        keys: Default::default(),
        events: Vec::new(),
    };
    let missed_clock = jarvis_core::Fake {
        wall: real_now + 700,
        ..Default::default()
    };
    g.lock()
        .unwrap()
        .db
        .tick(&missed_clock, &mut sink, true, false)
        .unwrap();
    assert!(
        sink.events
            .iter()
            .any(|e| e.contains("[missed] follow up with client")),
        "{:?}",
        sink.events
    );
    assert!(
        !sink.events.iter().any(|e| e.starts_with("telegram ")),
        "offline reminder must not try Telegram"
    );
    // 9. Verify task ids and retry state after restart.
    for (i, &id) in ids.iter().enumerate() {
        let (code, out) = request(&g, "GET", &format!("/v1/tasks/{id}"), &token, "").await;
        assert_eq!(code, 200, "{out}");
        let t: Value = serde_json::from_str(&out).unwrap();
        assert_eq!(t["id"], id);
        assert_eq!(t["title"], format!("offline job {i}"));
        assert_eq!(t["max_retries"], 2);
        assert_eq!(t["retries"], 0);
        assert!(t["next_retry_at"].is_null());
        if id == cancelled {
            assert_eq!(t["status"], "cancelled");
        } else {
            assert_eq!(t["status"], "waiting_approval");
        }
    }
    // Pair the Telegram owner for asynchronous result delivery.
    let ts = real_now + 10;
    let mut bot = FakeBot::default();
    let pair_code = g.lock().unwrap().pair("451723", ts).unwrap();
    bot.updates
        .push_back(update(700, 9, &format!("/pair {}", pair_code.expose())));
    let bot_clock = jarvis_core::Fake {
        wall: ts,
        ..Default::default()
    };
    step(&g, &mut bot, &bot_clock).unwrap();
    step(&g, &mut bot, &bot_clock).unwrap();
    assert!(bot.sent.iter().any(|m| m["text"] == "Paired."));
    bot.sent.clear();
    // 10. Restore connectivity: the remote worker registers over the real route.
    let (code, out) = request(
        &g,
        "POST",
        "/v1/workers/register",
        &token,
        r#"{"name":"laptop"}"#,
    )
    .await;
    assert_eq!(code, 200, "{out}");
    for &id in &ids {
        if id == cancelled {
            continue;
        }
        let (code, out) = request(&g, "POST", &format!("/v1/tasks/{id}/approve"), &token, "").await;
        assert_eq!(code, 200, "{out}");
    }
    // 11. Complete eligible jobs: lease and fenced complete each approved job.
    let mut completed = Vec::new();
    for _ in 0..9 {
        let (code, out) = request(
            &g,
            "POST",
            "/v1/workers/lease",
            &token,
            r#"{"name":"laptop","lease_seconds":60}"#,
        )
        .await;
        assert_eq!(code, 200, "{out}");
        let lease: Value = serde_json::from_str(&out).unwrap();
        let task = &lease["task"];
        assert!(!task.is_null(), "expected a queued job: {lease}");
        let id = task["id"].as_i64().unwrap();
        assert_ne!(id, cancelled, "cancelled job was leased");
        assert!(!completed.contains(&id), "duplicate completion for {id}");
        let body = json!({
            "name": "laptop",
            "task_id": id,
            "status": "done",
            "result": format!("result for job {id}"),
            "attempt_id": lease["attempt_id"],
            "fence": lease["fence"],
            "patch": "diff --git a/file b/file\n+ok\n"
        })
        .to_string();
        let (code, out) = request(&g, "POST", "/v1/workers/complete", &token, &body).await;
        assert_eq!(code, 200, "{out}");
        completed.push(id);
    }
    assert_eq!(completed.len(), 9);
    let (code, out) = request(
        &g,
        "POST",
        "/v1/workers/lease",
        &token,
        r#"{"name":"laptop","lease_seconds":60}"#,
    )
    .await;
    assert_eq!(code, 200, "{out}");
    assert!(serde_json::from_str::<Value>(&out).unwrap()["task"].is_null());
    // 12. Deliver one result through the Telegram code path.
    step(&g, &mut bot, &bot_clock).unwrap();
    assert!(
        bot.sent.iter().any(|m| {
            m["text"]
                .as_str()
                .is_some_and(|s| s.starts_with("Task ") && s.contains("done: result for job"))
        }),
        "{:?}",
        bot.sent
    );
    // Drain the remaining queued result notices before the duplicate-update check.
    for _ in 0..8 {
        step(&g, &mut bot, &bot_clock).unwrap();
    }
    // 13. Duplicate Telegram updates are ignored.
    bot.sent.clear();
    bot.updates.extend([
        update(701, 9, "calculate 9 / 3"),
        update(701, 9, "calculate 9 / 3"),
    ]);
    step(&g, &mut bot, &bot_clock).unwrap();
    step(&g, &mut bot, &bot_clock).unwrap();
    let replies: Vec<_> = bot.sent.iter().filter(|m| m["text"] == "3").collect();
    assert_eq!(replies.len(), 1, "{:?}", bot.sent);
    // 14. The cancelled job never executed.
    let (code, out) = request(&g, "GET", &format!("/v1/tasks/{cancelled}"), &token, "").await;
    assert_eq!(code, 200, "{out}");
    let c: Value = serde_json::from_str(&out).unwrap();
    assert_eq!(c["status"], "cancelled");
    let (code, events) = request(
        &g,
        "GET",
        &format!("/v1/tasks/{cancelled}/events"),
        &token,
        "",
    )
    .await;
    assert_eq!(code, 200, "{events}");
    assert!(events.contains("cancelled") && !events.contains("leased to worker"));
    let (code, patches) = request(&g, "GET", "/v1/patches", &token, "").await;
    assert_eq!(code, 200);
    assert!(!patches.contains(&format!("\"task_id\":{cancelled},")));
    drop(g);
    std::env::remove_var("JARVIS_WORKER_REPOS");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn memory_pipeline_examples_a_to_d() {
    cloud::test_set_cloud(None);
    let (g, dbp, sp) = setup_file("pipeline-memory");
    let mut gate = g.lock().unwrap();
    let ts = now().unwrap();
    let (_, turn) = gate
        .task_turn_confirmed(
            "remember I saw Priya at Luigi's yesterday.",
            Channel::Telegram,
            "telegram",
            "chat",
            ts,
            false,
            Some("9"),
        )
        .unwrap();
    assert_eq!(turn.reply, "Saved.");
    let chunks = gate.db.list_chunks(10).unwrap();
    let chunk = chunks
        .iter()
        .find(|c| c["text"].as_str().is_some_and(|t| t.contains("Priya")))
        .unwrap();
    assert_eq!(chunk["people"], "priya");
    assert_eq!(chunk["place"], "luigi's");
    let tags = chunk["tags"].as_str().unwrap();
    assert!(
        tags.contains("visit") && tags.contains("restaurant"),
        "{tags}"
    );

    let turn = gate
        .answer_turn(
            "when did I see her?",
            Channel::Api,
            "api",
            None,
            false,
            ts + 1,
        )
        .unwrap();
    assert_eq!(turn.route, "memory", "{}", turn.reply);
    assert!(turn.reply.contains("Priya"), "{}", turn.reply);
    assert!(turn.reply.contains("Luigi's"), "{}", turn.reply);
    assert!(turn.reply.contains("Source: memory #"), "{}", turn.reply);
    assert!(turn.reply.contains(" on "), "{}", turn.reply);
    assert_eq!(cloud::test_cloud_calls(), 0);

    let turn = gate
        .answer_turn(
            "what is the name of that restaurant?",
            Channel::Api,
            "api",
            None,
            false,
            ts + 2,
        )
        .unwrap();
    assert_eq!(turn.route, "memory", "{}", turn.reply);
    assert!(turn.reply.contains("Luigi's"), "{}", turn.reply);
    assert_eq!(cloud::test_cloud_calls(), 0);

    // No stored memory: personal recall must not ask cloud to invent.
    cloud::test_set_cloud(Some(cloud::TestCloudDecision::Answer(
        "invented answer".into(),
    )));
    let g2 = setup();
    let mut gate2 = g2.lock().unwrap();
    let turn = gate2
        .answer_turn(
            "what is the name of that restaurant?",
            Channel::Api,
            "api",
            None,
            false,
            ts + 3,
        )
        .unwrap();
    assert_eq!(turn.reply, "I don't have that in memory.");
    assert_eq!(turn.route, "memory_miss");
    assert_eq!(cloud::test_cloud_calls(), 0);
    assert!(gate2.db.cloud_queue(10).unwrap().is_empty());
    cloud::test_set_cloud(None);
    drop(gate2);
    drop(gate);
    drop(g2);
    drop(g);
    let _ = std::fs::remove_file(dbp);
    let _ = std::fs::remove_file(sp);
}

#[test]
fn ambiguous_pronoun_and_place_ask_clarification() {
    cloud::test_set_cloud(None);
    let (g, dbp, sp) = setup_file("pipeline-ambiguous");
    let mut gate = g.lock().unwrap();
    let ts = now().unwrap();
    gate.answer_turn(
        "remember I saw Priya at Luigi's yesterday.",
        Channel::Api,
        "api",
        None,
        false,
        ts,
    )
    .unwrap();
    gate.answer_turn(
        "remember I met Sam at Blue Tokai today.",
        Channel::Api,
        "api",
        None,
        false,
        ts + 1,
    )
    .unwrap();
    let turn = gate
        .answer_turn(
            "when did I see her?",
            Channel::Api,
            "api",
            None,
            false,
            ts + 2,
        )
        .unwrap();
    assert_eq!(turn.route, "clarify");
    assert!(turn.reply.contains("Which person"), "{}", turn.reply);
    let turn = gate
        .answer_turn(
            "what is the name of that restaurant?",
            Channel::Api,
            "api",
            None,
            false,
            ts + 3,
        )
        .unwrap();
    assert_eq!(turn.route, "clarify");
    assert!(turn.reply.contains("Which place"), "{}", turn.reply);
    drop(gate);
    drop(g);
    let _ = std::fs::remove_file(dbp);
    let _ = std::fs::remove_file(sp);
}

#[test]
fn cloud_general_miss_queues_once_and_sync_answers_once() {
    let (g, dbp, sp) = setup_file("pipeline-cloud");
    let mut gate = g.lock().unwrap();
    let ts = now().unwrap();
    gate.db.set_cloud(false).unwrap();
    cloud::test_set_cloud(Some(cloud::TestCloudDecision::Unavailable(
        cloud::CloudReason::Disabled,
    )));
    let turn = gate
        .answer_turn(
            "What is the capital of France?",
            Channel::Telegram,
            "telegram",
            Some("9"),
            false,
            ts,
        )
        .unwrap();
    assert_eq!(turn.route, "cloud_queued");
    let job = turn.job_id.expect("job id");
    assert!(
        turn.reply.contains(&format!("job #{job}")),
        "{}",
        turn.reply
    );
    let again = gate
        .answer_turn(
            "  what is the capital of france? ",
            Channel::Api,
            "api",
            None,
            false,
            ts + 1,
        )
        .unwrap();
    assert_eq!(again.job_id, Some(job));
    assert_eq!(gate.db.cloud_queue(10).unwrap().len(), 1);
    let target = gate.db.cloud_job_target(job).unwrap().unwrap();
    assert_eq!(target.0.as_deref(), Some("telegram"));
    assert_eq!(target.1.as_deref(), Some("9"));
    assert!(!target.2);

    // Cloud ready: one synchronous call answers, no queue item.
    gate.db.set_cloud(true).unwrap();
    cloud::test_set_cloud(Some(cloud::TestCloudDecision::Answer("Paris.".into())));
    let turn = gate
        .answer_turn(
            "What is the capital of France?",
            Channel::Api,
            "api",
            None,
            false,
            ts + 2,
        )
        .unwrap();
    assert_eq!(turn.route, "cloud");
    assert_eq!(turn.reply, "Paris.");
    assert_eq!(cloud::test_cloud_calls(), 1);
    assert_eq!(gate.db.cloud_queue(10).unwrap().len(), 1);

    // Retryable outcome queues without calling the provider synchronously.
    gate.db.set_cloud(false).unwrap();
    cloud::test_set_cloud(Some(cloud::TestCloudDecision::Retryable(
        cloud::CloudReason::Offline,
    )));
    let turn = gate
        .answer_turn(
            "What is the population of Venus?",
            Channel::Api,
            "api",
            None,
            false,
            ts + 3,
        )
        .unwrap();
    assert_eq!(turn.route, "cloud_queued");
    assert_eq!(cloud::test_cloud_calls(), 0);
    assert_eq!(gate.db.cloud_queue(10).unwrap().len(), 2);

    // Attempted provider failure never duplicates a queued paid send.
    gate.db.set_cloud(true).unwrap();
    cloud::test_set_cloud(Some(cloud::TestCloudDecision::Failed));
    let turn = gate
        .answer_turn(
            "What is the population of Mars?",
            Channel::Api,
            "api",
            None,
            false,
            ts + 4,
        )
        .unwrap();
    assert_eq!(turn.route, "cloud_failed");
    assert!(turn.reply.contains("did not queue"), "{}", turn.reply);
    assert_eq!(gate.db.cloud_queue(10).unwrap().len(), 2);

    // Policy never is not queued.
    gate.db.set_cloud(false).unwrap();
    cloud::test_set_cloud(Some(cloud::TestCloudDecision::Unavailable(
        cloud::CloudReason::PolicyNever,
    )));
    let turn = gate
        .answer_turn(
            "Which river runs through Egypt?",
            Channel::Api,
            "api",
            None,
            false,
            ts + 5,
        )
        .unwrap();
    assert_eq!(turn.route, "cloud_unavailable");
    assert_eq!(gate.db.cloud_queue(10).unwrap().len(), 2);
    cloud::test_set_cloud(None);
    drop(gate);
    drop(g);
    let _ = std::fs::remove_file(dbp);
    let _ = std::fs::remove_file(sp);
}

#[tokio::test]
async fn conversation_queue_and_voice_routes_hide_secrets() {
    cloud::test_set_cloud(Some(cloud::TestCloudDecision::Answer("ok".into())));
    let g = setup();
    let token = g
        .lock()
        .unwrap()
        .issue("status,memory:read,memory:write,time,admin,chat")
        .unwrap();
    let t = token.expose();
    let canary = "JARVIS_CANARY_SECRET_7f3a91";
    {
        let gate = g.lock().unwrap();
        gate.db
            .vault("box", &[], &Secret::new(canary.as_bytes().to_vec()), 1)
            .unwrap();
        gate.db.set_cloud(false).unwrap();
    }
    let secret_text = format!("my key is {canary}");
    let (code, body) = request(
        &g,
        "POST",
        "/v1/chat",
        t,
        &json!({"text":secret_text}).to_string(),
    )
    .await;
    assert_eq!(code, 200, "{body}");
    assert!(!body.contains(canary));
    let (code, turns) = request(&g, "GET", "/v1/turns", t, "").await;
    assert_eq!(code, 200);
    assert!(!turns.contains(canary));
    assert!(turns.contains("[redacted]"));
    let (code, chunks) = request(&g, "GET", "/v1/memory/chunks", t, "").await;
    assert_eq!(code, 200);
    assert!(!chunks.contains(canary));
    let (code, queue) = request(&g, "GET", "/v1/queue", t, "").await;
    assert_eq!(code, 200);
    assert!(!queue.contains(canary));
    let (code, voice) = request(&g, "GET", "/v1/voice/status", t, "").await;
    assert_eq!(code, 200);
    let v: Value = serde_json::from_str(&voice).unwrap();
    assert!(v["button"].is_object());
    assert!(!voice.contains(canary));
    let job = g
        .lock()
        .unwrap()
        .db
        .queue_cloud_question(
            "what is the capital of France?",
            100,
            "api",
            None,
            100,
            "disabled",
        )
        .unwrap()
        .unwrap();
    let (code, cancelled) = request(&g, "POST", &format!("/v1/queue/{job}/cancel"), t, "{}").await;
    assert_eq!(code, 200, "{cancelled}");
    assert!(cancelled.contains("cancelled"));
    cloud::test_set_cloud(None);
}

#[test]
fn recent_context_is_opt_in_and_never_sends_assistant_turns() {
    let (g, dbp, sp) = setup_file("pipeline-context");
    let mut gate = g.lock().unwrap();
    let ts = now().unwrap();
    gate.db.set_cloud(true).unwrap();
    gate.answer_turn(
        "I visited the science museum",
        Channel::Api,
        "api",
        None,
        false,
        ts,
    )
    .unwrap();
    // Auto-captured personal statements are memory, not cloud context.
    assert!(gate
        .recent_context("What is the capital of France?", ts + 1)
        .is_none());
    gate.answer_turn(
        "The garden looked peaceful",
        Channel::Api,
        "api",
        None,
        false,
        ts + 1,
    )
    .unwrap();
    let context = gate
        .recent_context("What is the capital of France?", ts + 3)
        .unwrap();
    assert!(
        context.contains("garden") && !context.contains("museum"),
        "{context}"
    );
    std::env::set_var("JARVIS_CLOUD_CONTEXT", "recent");
    cloud::test_set_cloud(Some(cloud::TestCloudDecision::Answer("answer".into())));
    let turn = gate
        .answer_turn(
            "What is the capital of France?",
            Channel::Api,
            "api",
            None,
            false,
            ts + 3,
        )
        .unwrap();
    assert_eq!(turn.route, "cloud");
    assert!(turn.context_sent);
    let meta = gate.db.turns(1).unwrap();
    assert!(meta[0]
        .meta_json
        .as_deref()
        .is_some_and(|m| m.contains("\"context_sent\":true")));
    std::env::remove_var("JARVIS_CLOUD_CONTEXT");
    cloud::test_set_cloud(None);
    drop(gate);
    drop(g);
    let _ = std::fs::remove_file(dbp);
    let _ = std::fs::remove_file(sp);
}

#[tokio::test]
async fn chat_stream_route_authenticates_and_emits_events() {
    let g = setup();
    let t = g.lock().unwrap().issue("chat,status").unwrap();
    let (code, _) = request(
        &g,
        "POST",
        "/v1/chat/stream",
        "bad",
        r#"{"text":"calculate 24 * 7"}"#,
    )
    .await;
    assert_eq!(code, 401);
    let (code, body) = request(
        &g,
        "POST",
        "/v1/chat/stream",
        t.expose(),
        r#"{"text":"calculate 24 * 7"}"#,
    )
    .await;
    assert_eq!(code, 200);
    assert!(body.contains("\"type\":\"done\""), "{body}");
    assert!(body.contains("168"), "{body}");
}

#[tokio::test]
async fn devices_route_lists_both_devices_and_renames() {
    let g = setup();
    let t = g.lock().unwrap().issue("status,admin").unwrap();
    let (code, body) = request(&g, "GET", "/v1/devices", t.expose(), "").await;
    assert_eq!(code, 200);
    assert!(body.contains("\"id\":\"x-core\""), "{body}");
    assert!(body.contains("\"id\":\"x-cortex\""), "{body}");
    assert!(body.contains("\"process_rss_mb\""), "{body}");
    let rename = r#"{"action":"rename","target":"core","name":"Studio Core"}"#;
    let (code, body) = request(&g, "POST", "/v1/devices", t.expose(), rename).await;
    assert_eq!(code, 200, "{body}");
    let (_, body) = request(&g, "GET", "/v1/devices", t.expose(), "").await;
    assert!(body.contains("Studio Core"), "{body}");
    let pause = r#"{"action":"pause_workloads","target":"core"}"#;
    let (code, _) = request(&g, "POST", "/v1/devices", t.expose(), pause).await;
    assert_eq!(code, 200);
    let resume = r#"{"action":"resume_workloads","target":"core"}"#;
    let (code, _) = request(&g, "POST", "/v1/devices", t.expose(), resume).await;
    assert_eq!(code, 200);
    let logs = r#"{"action":"logs","target":"core"}"#;
    let (code, body) = request(&g, "POST", "/v1/devices", t.expose(), logs).await;
    assert_eq!(code, 200);
    assert!(body.contains("\"ok\":true"), "{body}");
    assert!(body.contains("\"available\""), "{body}");
}
