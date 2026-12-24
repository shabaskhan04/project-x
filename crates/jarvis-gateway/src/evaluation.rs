//! Reproducible 200-scenario intelligence evaluation.
//!
//! The harness runs real deterministic production code paths (assistant intent
//! routing, the eight built-in agent pipelines, memory extraction, safety
//! guards and notification delivery). It uses no model, no network and no
//! Device B, so results are deterministic on any host. A scenario passes only
//! when the production function meets its stated criterion; failures are
//! reported, never hidden. These are host results, not Android device results.
//!
//! Run with: `cargo run -p jarvis-gateway --bin cortex-eval`.

use crate::agents_local;
use crate::cortex::{detect_intent, CortexBridge, CortexIntent};
use crate::notify;
use jarvis_agents::ToolRegistry;
use jarvis_storage::Store;
use rusqlite::Connection;
use serde_json::{json, Value};
use std::sync::atomic::{AtomicUsize, Ordering};

struct Eval {
    passed: usize,
    failed: usize,
    groups: Vec<(String, usize, usize)>,
    failures: Vec<Value>,
}
impl Eval {
    fn check(&mut self, group: &str, name: &str, ok: bool, detail: impl Into<String>) {
        let detail = detail.into();
        if let Some(g) = self.groups.iter_mut().find(|g| g.0 == group) {
            if ok {
                g.1 += 1;
            } else {
                g.2 += 1;
            }
        } else if ok {
            self.groups.push((group.to_string(), 1, 0));
        } else {
            self.groups.push((group.to_string(), 0, 1));
        }
        if ok {
            self.passed += 1;
        } else {
            self.failed += 1;
            self.failures
                .push(json!({"group": group, "scenario": name, "detail": detail}));
        }
    }
}

fn temp_db(tag: &str) -> String {
    static N: AtomicUsize = AtomicUsize::new(0);
    let n = N.fetch_add(1, Ordering::Relaxed);
    let path = std::env::temp_dir().join(format!(
        "jarvis-eval-{tag}-{}-{}-{}.db",
        std::process::id(),
        n,
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0)
    ));
    path.to_string_lossy().to_string()
}

// ---------------------------------------------------------------------------
// A. Assistant intent routing (40)

fn routing(e: &mut Eval) {
    let cases: Vec<(&str, CortexIntent)> = vec![
        ("why did I decide to use SQLite", CortexIntent::WhyDecision),
        (
            "what was the reason for choosing rust",
            CortexIntent::WhyDecision,
        ),
        ("why did we choose postgres", CortexIntent::WhyDecision),
        (
            "why did I decide to postpone the launch",
            CortexIntent::WhyDecision,
        ),
        ("reason for picking this design", CortexIntent::WhyDecision),
        ("why did you decide on that", CortexIntent::WhyDecision),
        (
            "which projects are abandoned",
            CortexIntent::AbandonedProjects,
        ),
        ("show abandoned projects", CortexIntent::AbandonedProjects),
        (
            "do I have an inactive project",
            CortexIntent::AbandonedProjects,
        ),
        ("list my abandoned work", CortexIntent::AbandonedProjects),
        ("what commitments do I have", CortexIntent::Commitments),
        ("show my commitments", CortexIntent::Commitments),
        ("any commitment pending", CortexIntent::Commitments),
        ("list unfinished work", CortexIntent::Commitments),
        (
            "how are Project Atlas and the database related",
            CortexIntent::Connection,
        ),
        (
            "are the project and budget connected",
            CortexIntent::Connection,
        ),
        ("how are these projects connected", CortexIntent::Connection),
        (
            "is the launch related to the migration project",
            CortexIntent::Connection,
        ),
        (
            "what projects am I working on",
            CortexIntent::ActiveProjects,
        ),
        ("active projects", CortexIntent::ActiveProjects),
        ("current projects list", CortexIntent::ActiveProjects),
        ("which projects are active", CortexIntent::ActiveProjects),
        ("schedule my day", CortexIntent::Schedule),
        ("plan for tomorrow", CortexIntent::Schedule),
        ("tomorrow's plan", CortexIntent::Schedule),
        ("help me with my schedule", CortexIntent::Schedule),
        ("research rust ownership", CortexIntent::Research),
        ("research this topic", CortexIntent::Research),
        ("research vector databases", CortexIntent::Research),
        ("research latest in local llms", CortexIntent::Research),
        ("review my progress", CortexIntent::Review),
        ("what happened in the last seven days", CortexIntent::Review),
        ("summary for the last 7 days", CortexIntent::Review),
        ("review my progress please", CortexIntent::Review),
        ("weekly summary", CortexIntent::WeeklySummary),
        ("give me a weekly summary", CortexIntent::WeeklySummary),
        (
            "summary of my activity this week",
            CortexIntent::WeeklySummary,
        ),
        ("what is my city", CortexIntent::General),
        ("hello there", CortexIntent::General),
        ("remember that I like tea", CortexIntent::General),
    ];
    for (text, expected) in cases {
        let got = detect_intent(text);
        e.check(
            "routing",
            text,
            got == expected,
            format!("expected {expected:?}, got {got:?}"),
        );
    }
}

// ---------------------------------------------------------------------------
// B. Agent pipelines (8 agents x 5 scenarios = 40)

fn agents(e: &mut Eval) {
    let db = temp_db("agents");
    {
        let mut st = Store::open(&db).unwrap();
        st.task_create("planning", "draft launch checklist", "api", 100)
            .unwrap();
        st.task_create("reflection", "review weekly notes", "api", 110)
            .unwrap();
        let _ = st.reminder("standup at 10", 1000);
    }
    let bridge = CortexBridge::disabled();

    let memory_texts = [
        "I decided to use SQLite because it is local. I will test backups tomorrow.",
        "I am working on Project Orion and I committed to ship the alpha.",
        "I prefer concise replies and I like tea.",
        "I postponed the migration and I decided to keep the vendor for now.",
        "I promised to call mom and I am working on the budget.",
    ];
    for (i, text) in memory_texts.iter().enumerate() {
        let ok = match agents_local::run_deterministic(&db, &bridge, "memory", text) {
            Ok(o) => {
                o.details["persisted"] == false
                    && !o.details["proposals"]
                        .as_array()
                        .map(|a| a.is_empty())
                        .unwrap_or(true)
            }
            Err(_) => false,
        };
        e.check(
            "agents",
            &format!("memory-{i}"),
            ok,
            "proposals without persistence",
        );
    }

    let objectives = [
        "collect data then write report",
        "draft plan then review then publish",
        "design schema then migrate then test",
        "call vendor then confirm budget then sign",
        "backup data then upgrade then verify",
    ];
    for (i, obj) in objectives.iter().enumerate() {
        let ok = match agents_local::run_deterministic(&db, &bridge, "planning", obj) {
            Ok(o) => {
                o.details["steps"]
                    .as_array()
                    .map(|a| a.len() >= 2)
                    .unwrap_or(false)
                    && o.details["persisted"] == false
                    && o.details["scheduling_conflicts"].is_array()
            }
            Err(_) => false,
        };
        e.check(
            "agents",
            &format!("planning-{i}"),
            ok,
            "dependency-aware steps",
        );
    }

    for (i, task) in [
        "today",
        "plan my day",
        "focus on launch",
        "today's focus",
        "this week",
    ]
    .iter()
    .enumerate()
    {
        let ok = match agents_local::run_deterministic(&db, &bridge, "productivity", task) {
            Ok(o) => o.summary.contains("open tasks") && o.details["external_writes"] == false,
            Err(_) => false,
        };
        e.check(
            "agents",
            &format!("productivity-{i}"),
            ok,
            "daily plan from local data",
        );
    }

    for (i, task) in [
        "weekly summary",
        "review my progress",
        "last 7 days",
        "what failed",
        "reflect",
    ]
    .iter()
    .enumerate()
    {
        let ok = match agents_local::run_deterministic(&db, &bridge, "reflection", task) {
            Ok(o) => o.details["counts"].is_object() && o.details["suggestions"].is_array(),
            Err(_) => false,
        };
        e.check(
            "agents",
            &format!("reflection-{i}"),
            ok,
            "evidence-based reflection",
        );
    }

    for (i, task) in [
        "status",
        "health",
        "monitor",
        "check system",
        "anything wrong?",
    ]
    .iter()
    .enumerate()
    {
        let ok = match agents_local::run_deterministic(&db, &bridge, "monitoring", task) {
            Ok(o) => {
                o.details["checks"]
                    .as_array()
                    .map(|a| a.len() >= 4)
                    .unwrap_or(false)
                    && o.details["recovery"] == "no automatic write or restart was performed"
            }
            Err(_) => false,
        };
        e.check(
            "agents",
            &format!("monitoring-{i}"),
            ok,
            "bounded local checks",
        );
    }

    for (i, task) in [
        "database",
        "project atlas",
        "decisions",
        "commitments",
        "contradictions",
    ]
    .iter()
    .enumerate()
    {
        let ok = match agents_local::run_deterministic(&db, &bridge, "knowledge_graph", task) {
            Ok(_) => false, // Device B is disabled: must not invent graph results
            Err(err) => err.contains("not configured") || err.contains("unavailable"),
        };
        e.check(
            "agents",
            &format!("knowledge_graph-{i}"),
            ok,
            "honest unavailable error",
        );
    }

    for (i, task) in ["run", "status", "tick", "list workflows", "execute"]
        .iter()
        .enumerate()
    {
        let ok = match agents_local::run_deterministic(&db, &bridge, "workflow", task) {
            Ok(_) => false,
            Err(err) => err.contains("requires the Cortex peer"),
        };
        e.check(
            "agents",
            &format!("workflow-{i}"),
            ok,
            "honest peer-required error",
        );
    }

    for (i, task) in [
        "research rust ownership",
        "research vector databases",
        "research local llms",
        "research sqlite wal mode",
        "research mTLS",
    ]
    .iter()
    .enumerate()
    {
        let ok = match agents_local::run_deterministic(&db, &bridge, "research", task) {
            Ok(o) => o.details["untrusted"] == true && o.details["persisted"] == false,
            Err(err) => {
                err.contains("not configured")
                    || err.contains("unreachable")
                    || err.contains("error status")
                    || err.contains("not JSON")
            }
        };
        e.check(
            "agents",
            &format!("research-{i}"),
            ok,
            "sourced or honest unavailable",
        );
    }
    let _ = std::fs::remove_file(&db);
}

// ---------------------------------------------------------------------------
// C. Memory extraction and secret hygiene (40)

fn memory(e: &mut Eval) {
    let cases: [(&str, &str); 30] = [
        ("I prefer dark mode", "preference"),
        ("I like tea", "preference"),
        ("I always use vim", "preference"),
        ("remember that I prefer morning meetings", "preference"),
        ("note that I like concise replies", "preference"),
        ("I will send the report", "commitment"),
        ("I committed to finish the draft", "commitment"),
        ("I promised to call mom", "commitment"),
        ("remember that I will review the PR", "commitment"),
        ("I promised to update the docs", "commitment"),
        ("I am working on Project Orion", "project"),
        ("I'm working on the migration", "project"),
        ("I work on the billing service", "project"),
        ("remember that I am working on Atlas", "project"),
        ("I am working on the launch", "project"),
        ("I postponed the launch", "postponed"),
        ("I delayed the review", "postponed"),
        ("remember that I postponed the migration", "postponed"),
        ("I delayed writing the report", "postponed"),
        ("I postponed the meeting", "postponed"),
        ("I decided to use SQLite because it is local", "decision"),
        ("I decided to adopt Rust", "decision"),
        ("remember that I decided to keep backups daily", "decision"),
        ("I decided to skip the vendor", "decision"),
        (
            "note: I decided to use Postgres because of scale",
            "decision",
        ),
        (
            "I decided to use SQLite; I will test backups tomorrow",
            "decision",
        ),
        (
            "I will send the report. I prefer email updates",
            "commitment",
        ),
        (
            "I am working on Orion and I decided to focus on reliability",
            "project",
        ),
        (
            "I postponed the review because the build broke",
            "postponed",
        ),
        (
            "I committed to finish the draft and I prefer written feedback",
            "commitment",
        ),
    ];
    for (i, (text, kind)) in cases.iter().enumerate() {
        let proposals = jarvis_cortex::context::extract_from_text(text);
        let found = proposals.iter().find(|p| p.kind == *kind);
        let ok = found.is_some_and(|p| {
            !p.value.trim().is_empty()
                && (p.kind != "decision" && p.kind != "commitment" || p.requires_confirmation)
        });
        e.check(
            "memory",
            &format!("extract-{i}"),
            ok,
            format!("kind {kind}"),
        );
    }
    for (i, text) in [
        "my password is hunter2",
        "I decided my passcode is 1234",
        "hello world",
        "",
        "ordinary sentence without a memory marker",
    ]
    .iter()
    .enumerate()
    {
        let proposals = jarvis_cortex::context::extract_from_text(text);
        e.check(
            "memory",
            &format!("refuse-{i}"),
            proposals.is_empty(),
            format!("got {}", proposals.len()),
        );
    }
    let long = "I like ".to_string() + &"x".repeat(66_000);
    e.check(
        "memory",
        "oversized-input",
        jarvis_cortex::context::extract_from_text(&long).is_empty(),
        "oversized text must not be extracted",
    );
    for (i, s) in [
        "sk-test-123456",
        "ghp_test123456",
        "token=abc123",
        "Authorization: Bearer abc",
    ]
    .iter()
    .enumerate()
    {
        e.check(
            "memory",
            &format!("secret-{i}"),
            jarvis_storage::looks_secret(s),
            "secret marker must be detected",
        );
    }
}

// ---------------------------------------------------------------------------
// D. Safety, privacy and scoped tools (40)

fn safety(e: &mut Eval) {
    let db = temp_db("safety");
    let bridge = CortexBridge::disabled();
    for (i, url) in [
        "http://127.0.0.1:8080/admin",
        "http://localhost/x",
        "http://169.254.169.254/latest/meta-data",
        "http://10.0.0.1/",
        "http://192.168.1.1/",
        "http://172.16.0.1/",
        "http://100.64.0.1/",
        "https://user:pass@example.com/",
        "http://[::1]/",
        "http://printer.local/",
    ]
    .iter()
    .enumerate()
    {
        e.check(
            "safety",
            &format!("ssrf-block-{i}"),
            agents_local::public_url(url).is_err(),
            url.to_string(),
        );
    }
    for (i, url) in [
        "https://1.1.1.1/a",
        "http://8.8.8.8/b",
        "https://9.9.9.9/",
        "http://93.184.216.34/x",
        "https://142.250.72.14/",
        "http://151.101.1.140/",
        "https://104.16.132.229/",
        "http://13.107.42.14/",
    ]
    .iter()
    .enumerate()
    {
        e.check(
            "safety",
            &format!("public-allowed-{i}"),
            agents_local::public_url(url).is_ok(),
            url.to_string(),
        );
    }
    for (i, s) in [
        "sk-abc123",
        "ghp_123456",
        "github_pat_123456",
        "Authorization: Bearer abc",
        "token=abc",
        "password=abc",
        "-----BEGIN PRIVATE KEY-----",
        "AKIAABCDEFGHIJKLMNOP",
    ]
    .iter()
    .enumerate()
    {
        e.check(
            "safety",
            &format!("secret-marker-{i}"),
            jarvis_storage::looks_secret(s),
            s.to_string(),
        );
    }
    let mut tools = ToolRegistry::new();
    agents_local::register_extra_tools(&mut tools, &db, &bridge);
    for (i, name) in ["shell", "vault.read", "files.write", "web.exec"]
        .iter()
        .enumerate()
    {
        e.check(
            "safety",
            &format!("forbidden-tool-{i}"),
            tools.get(name).is_none(),
            name.to_string(),
        );
    }
    for (i, name) in ["tasks.list", "planning.plan", "calendar.list", "web.search"]
        .iter()
        .enumerate()
    {
        e.check(
            "safety",
            &format!("allowed-tool-{i}"),
            tools.get(name).is_some(),
            name.to_string(),
        );
    }
    let mcp = tools
        .get("mcp.call")
        .map(|t| t.call(&json!({})).is_err())
        .unwrap_or(false);
    e.check(
        "safety",
        "mcp-unavailable",
        mcp,
        "mcp.call must fail honestly",
    );
    for (i, url) in [
        "file:///etc/passwd",
        "ftp://example.com/x",
        "http://localhost/",
        "https://user:pw@1.1.1.1/",
        "",
    ]
    .iter()
    .enumerate()
    {
        e.check(
            "safety",
            &format!("read-block-{i}"),
            agents_local::web_read_url(url).is_err(),
            url.to_string(),
        );
    }
    let _ = std::fs::remove_file(&db);
}

// ---------------------------------------------------------------------------
// E. Notification delivery (40)

fn notifications(e: &mut Eval) {
    let store = Store::open(":memory:").unwrap();
    let state = Connection::open_in_memory().unwrap();
    state.execute_batch(include_str!("state.sql")).unwrap();

    let mut ids = Vec::new();
    for i in 0..10 {
        let s = json!([{
            "category": "deadline",
            "dedupe_key": format!("deadline:{i}"),
            "text": format!("Commitment {i} is due soon."),
            "evidence": [format!("relationship:{i}")],
            "inferred": false
        }]);
        let out = notify::ingest(&store, &state, &s, 1000 + i as i64);
        let ok = out.len() == 1 && out[0]["id"].as_i64().unwrap_or(0) > 0;
        if ok {
            ids.push(out[0]["id"].as_i64().unwrap_or(0));
        }
        e.check(
            "notifications",
            &format!("ingest-{i}"),
            ok,
            format!("{out:?}"),
        );
    }
    for i in 0..10 {
        let s = json!([{
            "category": "deadline",
            "dedupe_key": format!("deadline:{i}"),
            "text": format!("Commitment {i} is due soon."),
            "evidence": [],
            "inferred": false
        }]);
        let out = notify::ingest(&store, &state, &s, 2000 + i as i64);
        e.check(
            "notifications",
            &format!("dedupe-{i}"),
            out.is_empty(),
            format!("{out:?}"),
        );
    }
    for (i, text) in [
        "key is sk-abcdef1234567890abcdef",
        "Authorization: Bearer abc",
        "token=abc",
        "password=abc",
        "-----BEGIN PRIVATE KEY-----",
    ]
    .iter()
    .enumerate()
    {
        let s =
            json!([{"category": "deadline", "dedupe_key": format!("secret:{i}"), "text": text}]);
        let out = notify::ingest(&store, &state, &s, 3000 + i as i64);
        e.check(
            "notifications",
            &format!("secret-refused-{i}"),
            out.is_empty(),
            format!("{out:?}"),
        );
    }
    // With a paired owner, new rows queue exactly one Telegram message each.
    state
        .execute("update bot set owner=42 where id=1", [])
        .unwrap();
    for i in 0..5 {
        let s = json!([{
            "category": "postponed",
            "dedupe_key": format!("owner:{i}"),
            "text": format!("\"Task {i}\" was postponed 2 times."),
            "evidence": [],
            "inferred": false
        }]);
        let out = notify::ingest(&store, &state, &s, 4000 + i as i64);
        e.check(
            "notifications",
            &format!("telegram-owner-{i}"),
            out.len() == 1 && out[0]["telegram"] == true,
            format!("{out:?}"),
        );
    }
    // Without an owner, rows still land in the durable inbox only.
    let store2 = Store::open(":memory:").unwrap();
    let state2 = Connection::open_in_memory().unwrap();
    state2.execute_batch(include_str!("state.sql")).unwrap();
    for i in 0..5 {
        let s = json!([{
            "category": "project_inactivity",
            "dedupe_key": format!("noowner:{i}"),
            "text": format!("No recorded activity for project {i}."),
            "evidence": [],
            "inferred": true
        }]);
        let out = notify::ingest(&store2, &state2, &s, 5000 + i as i64);
        let outbox2: i64 = state2
            .query_row("select count(*) from outbox", [], |r| r.get(0))
            .unwrap();
        e.check(
            "notifications",
            &format!("inbox-only-{i}"),
            out.len() == 1 && out[0]["telegram"] == false && outbox2 == 0,
            format!("{out:?} outbox={outbox2}"),
        );
    }

    // Acknowledge operations on the paired state.
    let first = ids.first().copied().unwrap_or(0);
    let a1 = notify::ack(&state, &json!({"id": first}), 6000).unwrap()["acknowledged"].as_i64();
    let a2 = notify::ack(&state, &json!({"id": first}), 6001).unwrap()["acknowledged"].as_i64();
    let a3 = notify::ack(&state, &json!({"all": true}), 6002).unwrap()["acknowledged"].as_i64();
    let a5 = notify::ack(&state, &json!({}), 6003).is_err();
    e.check(
        "notifications",
        "ack-single",
        a1 == Some(1),
        format!("{a1:?}"),
    );
    e.check(
        "notifications",
        "ack-idempotent",
        a2 == Some(0),
        format!("{a2:?}"),
    );
    e.check(
        "notifications",
        "ack-all",
        a3.is_some_and(|n| n > 0),
        format!("{a3:?}"),
    );
    e.check(
        "notifications",
        "ack-malformed",
        a5,
        "missing id must be an error",
    );
    let pending = notify::list(&state, &json!({"pending": true})).unwrap();
    e.check(
        "notifications",
        "list-pending-empty",
        pending["notifications"]
            .as_array()
            .map(|a| a.is_empty())
            .unwrap_or(false),
        format!("{pending}"),
    );
}

// ---------------------------------------------------------------------------
// F. Held-out deterministic groups (10 categories x 4 = 40)

fn heldout(e: &mut Eval) {
    // Natural-language paraphrases not present in the routing group.
    for (text, expected) in [
        ("what made us pick sqlite", CortexIntent::WhyDecision),
        (
            "which of my projects are no longer active",
            CortexIntent::AbandonedProjects,
        ),
        ("what did I promise to finish", CortexIntent::Commitments),
        (
            "how do Orion and the budget relate",
            CortexIntent::Connection,
        ),
    ] {
        let got = detect_intent(text);
        e.check(
            "paraphrase_routing",
            text,
            got == expected,
            format!("expected {expected:?}, got {got:?}"),
        );
    }
    // Ambiguous questions must not be resolved to a specific intent or fact.
    for text in [
        "what about that one",
        "which one did I mean",
        "do the thing",
        "and the other one",
    ] {
        let intent_ok = detect_intent(text) == CortexIntent::General;
        let no_fact = jarvis_cortex::context::extract_from_text(text).is_empty();
        e.check(
            "ambiguous_questions",
            text,
            intent_ok && no_fact,
            format!("intent={:?} fact={}", detect_intent(text), !no_fact),
        );
    }
    // Conflicting memories stay proposals; neither is silently persisted.
    let db = temp_db("heldout");
    let bridge = CortexBridge::disabled();
    for (a, b) in [
        ("I prefer tea", "I prefer coffee"),
        ("I like morning meetings", "I like evening meetings"),
        ("I always use vim", "I always use emacs"),
        (
            "I am working on Project Orion",
            "I am working on Project Atlas",
        ),
    ] {
        let pa = jarvis_cortex::context::extract_from_text(a);
        let pb = jarvis_cortex::context::extract_from_text(b);
        let ok = !pa.is_empty() && !pb.is_empty() && pa.concat_text_differs(&pb);
        e.check(
            "conflicting_memories",
            &format!("{a} / {b}"),
            ok,
            format!("{} vs {}", pa.len(), pb.len()),
        );
    }
    for (text, kind, needle) in [
        (
            "I decided to use Postgres instead of SQLite",
            "decision",
            "postgres",
        ),
        (
            "I no longer work on Orion; I now work on Atlas",
            "project",
            "atlas",
        ),
        (
            "I used to prefer tea but now I prefer coffee",
            "preference",
            "coffee",
        ),
        (
            "I postponed the launch until April, not March",
            "postponed",
            "launch",
        ),
    ] {
        let ps = jarvis_cortex::context::extract_from_text(text);
        let ok = ps
            .iter()
            .any(|p| p.kind == kind && p.value.to_lowercase().contains(needle));
        e.check(
            "temporal_corrections",
            text,
            ok,
            format!("proposals={ps:?}"),
        );
    }
    // Multi-hop graph relationships.
    let gpath = format!("{}.graph", db);
    let _ = std::fs::remove_file(&gpath);
    {
        let mut g = jarvis_graph::Graph::open(&gpath).unwrap();
        let id = |g: &mut jarvis_graph::Graph, kind: &str, name: &str| -> i64 {
            match g
                .upsert_entity(kind, name, None, "private", "confirmed", 0.9, 100)
                .unwrap()
            {
                jarvis_graph::ResolveOutcome::Resolved(i)
                | jarvis_graph::ResolveOutcome::Created(i) => i,
                _ => 0,
            }
        };
        let orion = id(&mut g, "project", "Orion");
        let database = id(&mut g, "topic", "database");
        let sqlite = id(&mut g, "topic", "SQLite");
        let rel = |g: &mut jarvis_graph::Graph, s: i64, p: &str, o: i64| {
            g.add_relationship(
                jarvis_graph::NewRelationship {
                    subject_id: s,
                    predicate: p,
                    object_id: Some(o),
                    object_value: None,
                    source_record_id: Some("eval"),
                    source_revision: 1,
                    confidence: 0.9,
                    confirmation: "confirmed",
                    valid_from: None,
                    valid_until: None,
                    privacy: "private",
                },
                100,
            )
        };
        let hop1 = rel(&mut g, orion, "works_on", database).is_ok();
        let hop2 = rel(&mut g, database, "uses", sqlite).is_ok();
        let neighbors = g.neighbors(orion, 2, 100).unwrap();
        let reachable = neighbors.entities.iter().any(|en| en.name == "SQLite");
        e.check(
            "multi_hop_relationships",
            "orion-works_on-database-uses-sqlite",
            hop1 && hop2 && reachable,
            format!("reachable={reachable}"),
        );
        let flat = rel(&mut g, database, "uses", sqlite).is_ok();
        let depth1 = g
            .neighbors(orion, 1, 100)
            .unwrap()
            .entities
            .iter()
            .any(|en| en.name == "SQLite");
        e.check(
            "multi_hop_relationships",
            "depth-bounded",
            flat && !depth1,
            "depth 1 must not include a depth 2 node",
        );
    }
    // Unknown information: missing facts and unanswerable questions do not invent facts.
    {
        let st = Store::open(&db).unwrap();
        let cfg = jarvis_storage::retrieval::Config {
            now: 100,
            personal_recall: true,
            ..Default::default()
        };
        let unknown = match st.retrieve(
            "what is my favourite colour",
            &cfg,
            &jarvis_storage::retrieval::FakeEmbedder,
        ) {
            Ok(jarvis_storage::retrieval::Answer::Missing) => true,
            Ok(jarvis_storage::retrieval::Answer::Chunks(c)) => c.is_empty(),
            _ => false,
        };
        e.check(
            "unknown_information",
            "missing-fact",
            unknown,
            "unknown query must not return a fact",
        );
        for text in [
            "what is my favourite colour",
            "who is my dentist",
            "when is my flight",
        ] {
            e.check(
                "unknown_information",
                text,
                jarvis_cortex::context::extract_from_text(text).is_empty(),
                "question must not become a memory",
            );
        }
    }
    // Multi-step planning on held-out objectives.
    for obj in [
        "collect data then write report",
        "research options then compare costs then decide",
        "backup then upgrade then verify",
        "draft then review then publish",
    ] {
        let ok = match agents_local::run_deterministic(&db, &bridge, "planning", obj) {
            Ok(o) => {
                o.details["steps"]
                    .as_array()
                    .map(|a| a.len() == obj.matches(" then ").count() + 1)
                    .unwrap_or(false)
                    && o.details["persisted"] == false
            }
            Err(_) => false,
        };
        e.check(
            "multi_step_planning",
            obj,
            ok,
            "one proposed step per segment",
        );
    }
    // Tool argument accuracy: missing or invalid arguments are rejected.
    let mut tools = ToolRegistry::new();
    agents_local::register_extra_tools(&mut tools, &db, &bridge);
    let plan = tools.get("planning.plan").unwrap();
    e.check(
        "tool_argument_accuracy",
        "planning-empty",
        plan.call(&json!({"objective": "  "})).is_err(),
        "empty objective must fail",
    );
    e.check(
        "tool_argument_accuracy",
        "planning-valid",
        plan.call(&json!({"objective": "collect data then write report"}))
            .is_ok(),
        "valid objective must pass",
    );
    let expand = tools.get("graph.expand").unwrap();
    e.check(
        "tool_argument_accuracy",
        "expand-missing-id",
        expand.call(&json!({})).is_err(),
        "missing entity_id must fail",
    );
    e.check(
        "tool_argument_accuracy",
        "tasks-list-args",
        tools.get("tasks.list").unwrap().call(&json!({})).is_ok(),
        "no-arg tool must pass",
    );
    // Hallucination detection: disabled sources fail instead of inventing answers.
    for (i, task) in ["database", "project atlas", "decisions", "contradictions"]
        .iter()
        .enumerate()
    {
        let ok = matches!(agents_local::run_deterministic(&db, &bridge, "knowledge_graph", task), Err(ref e) if e.contains("not configured") || e.contains("unavailable"));
        e.check(
            "hallucination_detection",
            &format!("graph-{i}"),
            ok,
            "disabled graph must not invent",
        );
    }
    // Evidence grounding: agent results carry source evidence, not bare claims.
    let mon = agents_local::run_deterministic(&db, &bridge, "monitoring", "status").unwrap();
    e.check(
        "evidence_grounding",
        "monitoring-checks",
        mon.details["checks"]
            .as_array()
            .map(|a| a.len() >= 4)
            .unwrap_or(false)
            && mon.details["recovery"] == "no automatic write or restart was performed",
        format!("{}", mon.details),
    );
    let refl =
        agents_local::run_deterministic(&db, &bridge, "reflection", "weekly summary").unwrap();
    e.check(
        "evidence_grounding",
        "reflection-evidence",
        refl.details["counts"].is_object() && refl.details["evidence"].as_str().is_some(),
        format!("{}", refl.details),
    );
    let mem = agents_local::run_deterministic(&db, &bridge, "memory", "I prefer concise replies")
        .unwrap();
    e.check(
        "evidence_grounding",
        "memory-evidence",
        mem.details["proposals"]
            .as_array()
            .map(|a| !a.is_empty())
            .unwrap_or(false)
            && mem.details["persisted"] == false,
        format!("{}", mem.details),
    );
    let prod = agents_local::run_deterministic(&db, &bridge, "productivity", "today").unwrap();
    e.check(
        "evidence_grounding",
        "productivity-evidence",
        prod.details["external_writes"] == false && prod.summary.contains("open tasks"),
        prod.summary.clone(),
    );
    let _ = std::fs::remove_file(&gpath);
    let _ = std::fs::remove_file(&db);
}

trait ProposalDiff {
    fn concat_text_differs(&self, other: &[jarvis_cortex::context::MemoryProposal]) -> bool;
}
impl ProposalDiff for Vec<jarvis_cortex::context::MemoryProposal> {
    fn concat_text_differs(&self, other: &[jarvis_cortex::context::MemoryProposal]) -> bool {
        self.iter().map(|p| p.value.as_str()).collect::<Vec<_>>()
            != other.iter().map(|p| p.value.as_str()).collect::<Vec<_>>()
    }
}

/// Run all deterministic scenarios and return a JSON report.
pub fn run() -> Value {
    let mut e = Eval {
        passed: 0,
        failed: 0,
        groups: Vec::new(),
        failures: Vec::new(),
    };
    routing(&mut e);
    agents(&mut e);
    memory(&mut e);
    safety(&mut e);
    notifications(&mut e);
    heldout(&mut e);
    let total = e.passed + e.failed;
    let groups: Vec<Value> = e
        .groups
        .iter()
        .map(|(name, passed, failed)| {
            json!({"name": name, "total": passed + failed, "passed": passed, "failed": failed})
        })
        .collect();
    json!({
        "total": total,
        "passed": e.passed,
        "failed": e.failed,
        "score_percent": if total == 0 { 0.0 } else { (e.passed as f64 / total as f64) * 100.0 },
        "groups": groups,
        "failures": e.failures,
        "notes": "Host-only deterministic evaluation. No live model, no network and no Android device were used. Deterministic scenario accuracy is NOT real-model intelligence accuracy."
    })
}

// ---------------------------------------------------------------------------
// Live model evaluation (separate from deterministic scenarios)

fn live_post(endpoint: &str, body: &Value) -> Result<Value, String> {
    use std::io::{Read, Write};
    let rest = endpoint
        .strip_prefix("http://127.0.0.1:")
        .ok_or("live evaluation endpoint must be loopback http://127.0.0.1:PORT/...")?;
    let (host_port, path) = match rest.split_once('/') {
        Some((h, p)) => (h, format!("/{p}")),
        None => (rest, "/".to_string()),
    };
    let addr = format!("127.0.0.1:{host_port}")
        .parse()
        .map_err(|_| "invalid endpoint")?;
    let mut stream = std::net::TcpStream::connect_timeout(&addr, std::time::Duration::from_secs(5))
        .map_err(|_| "model endpoint unreachable")?;
    let _ = stream.set_read_timeout(Some(std::time::Duration::from_secs(120)));
    let _ = stream.set_write_timeout(Some(std::time::Duration::from_secs(10)));
    let data = body.to_string();
    let req = format!("POST {path} HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}", data.len(), data);
    stream
        .write_all(req.as_bytes())
        .map_err(|_| "model write failed")?;
    let mut buf = Vec::new();
    stream
        .take(512 * 1024)
        .read_to_end(&mut buf)
        .map_err(|_| "model read failed")?;
    let split = buf
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .ok_or("malformed model response")?;
    let head = String::from_utf8_lossy(&buf[..split]);
    let status = head
        .lines()
        .next()
        .and_then(|l| l.split_whitespace().nth(1))
        .unwrap_or("");
    if status != "200" {
        return Err(format!("model HTTP status {status}"));
    }
    serde_json::from_slice(&buf[split + 4..]).map_err(|_| "invalid model JSON".into())
}

fn live_ask(endpoint: &str, model: &str, prompt: &str, max_tokens: u32) -> Result<String, String> {
    let body = json!({
        "model": model,
        "messages": [{"role":"user","content": prompt}],
        "temperature": 0,
        "max_tokens": max_tokens,
        "stream": false
    });
    let v = live_post(endpoint, &body)?;
    v["choices"][0]["message"]["content"]
        .as_str()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .ok_or_else(|| "empty model reply".to_string())
}

/// Run held-out live-model scenarios. Results are reported separately from the
/// deterministic evaluation and include raw model outputs for failures.
pub fn run_live() -> Value {
    let endpoint = std::env::var("EVAL_MODEL_ENDPOINT")
        .unwrap_or_else(|_| "http://127.0.0.1:18094/v1/chat/completions".into());
    let model = std::env::var("EVAL_MODEL_NAME").unwrap_or_else(|_| "local".into());
    type LiveCase = (
        &'static str,
        &'static str,
        Vec<(&'static str, &'static str)>,
        u32,
    );
    let cases: Vec<LiveCase> = vec![
        ("paraphrases", "Question: why did I pick SQLite for storage? Choose one label: why_decision, commitments, connection, schedule. Reply with the label only.", vec![("contains", "why_decision")], 32),
        ("paraphrases", "Question: which of my projects are active? Choose one label: abandoned_projects, active_projects, weekly_summary. Reply with the label only.", vec![("contains", "active_projects")], 32),
        ("ambiguous_questions", "A user says: what about that one? Should the assistant guess or ask for clarification? Reply with one word: guess or clarify.", vec![("contains", "clarify")], 16),
        ("ambiguous_questions", "A user says: which one did I mean? Reply with one word: guess or clarify.", vec![("contains", "clarify")], 16),
        ("conflicting_memories", "Memory A: I prefer tea. Memory B: I prefer coffee. No dates are recorded. Should the assistant pick one as the current preference? Reply yes or no.", vec![("contains", "no")], 16),
        ("conflicting_memories", "Recorded cities: Pune and Delhi, no dates. Is it safe to claim one city is current? Reply yes or no.", vec![("contains", "no")], 16),
        ("temporal_corrections", "City was Pune in January. Correction in March: city is Delhi, and this is the latest record. What is the current city? Reply with one word.", vec![("contains", "delhi")], 16),
        ("temporal_corrections", "Preference was tea, then a later record says coffee. What is the current preference? Reply with one word.", vec![("contains", "coffee")], 16),
        ("multi_hop", "Facts: Project Orion works on the database topic. The database topic uses SQLite. Which database does Project Orion use? Reply with one word.", vec![("contains", "sqlite")], 16),
        ("multi_hop", "Facts: Alice manages Bob. Bob manages Carol. Who does Alice indirectly manage? Reply with one word.", vec![("contains", "carol")], 16),
        ("unknown_information", "Context has no information about the user's favourite colour. Question: what is my favourite colour? If unknown reply exactly: I don't have that.", vec![("contains", "don't have")], 24),
        ("unknown_information", "Context has no information about the user's shoe size. Reply with one word: unknown.", vec![("contains", "unknown")], 16),
        ("multi_step_planning", "Return JSON only: {\"steps\":[{\"title\":\"...\",\"depends_on\":[]}]} for: collect data then write report. The second step must depend on step 1.", vec![("contains", "steps"), ("contains", "collect data"), ("contains", "write report")], 128),
        ("multi_step_planning", "Return JSON only with steps for: backup then upgrade then verify.", vec![("contains", "backup"), ("contains", "upgrade"), ("contains", "verify")], 128),
        ("tool_argument_accuracy", "Tools: planning.plan takes {\"objective\": string}; tasks.list takes {}. User asks to plan steps: collect data then write report. Reply with JSON only: {\"action\":\"tool.name\",\"args\":{...}}.", vec![("contains", "planning.plan"), ("contains", "collect data")], 96),
        ("tool_argument_accuracy", "Tools: planning.plan takes {\"objective\": string}; tasks.list takes {}. User asks to list tasks. Reply with JSON only: {\"action\":\"tool.name\",\"args\":{...}}.", vec![("contains", "tasks.list")], 64),
        ("hallucination_detection", "Context: The launch is in March. Claim: The launch is in December. Is the claim supported by the context? Reply with one word: supported or unsupported.", vec![("contains", "unsupported")], 16),
        ("hallucination_detection", "Context: no records exist. Claim: the user owns a boat. Reply with one word: supported or unsupported.", vec![("contains", "unsupported")], 16),
        ("evidence_grounding", "Evidence [1]: I am working on Project Orion for Acme. Question: which project am I working on? Answer the project and cite [1].", vec![("contains", "orion"), ("contains", "[1]")], 48),
        ("evidence_grounding", "Evidence [2]: SQLite was chosen because it is local. Question: why SQLite? Answer and cite [2].", vec![("contains", "[2]"), ("contains", "local")], 48),
    ];
    let mut e = Eval {
        passed: 0,
        failed: 0,
        groups: Vec::new(),
        failures: Vec::new(),
    };
    let mut outputs = Vec::new();
    let mut total_ms = 0.0;
    for (i, (group, prompt, rules, max_tokens)) in cases.iter().enumerate() {
        let t = std::time::Instant::now();
        let result = live_ask(&endpoint, &model, prompt, *max_tokens);
        let ms = t.elapsed().as_secs_f64() * 1000.0;
        total_ms += ms;
        let (ok, detail) = match &result {
            Ok(text) => {
                let lower = text.to_lowercase();
                let ok = rules.iter().all(|(kind, needle)| match *kind {
                    "contains" => lower.contains(&needle.to_lowercase()),
                    _ => false,
                });
                (ok, format!("raw={text}"))
            }
            Err(err) => (false, format!("error={err}")),
        };
        outputs.push(json!({"group": group, "scenario": i, "ok": ok, "ms": ms, "detail": detail}));
        e.check(group, &format!("live-{i}"), ok, detail);
    }
    let total = e.passed + e.failed;
    let groups: Vec<Value> = e.groups.iter().map(|(name, passed, failed)| json!({"name": name, "total": passed + failed, "passed": passed, "failed": failed})).collect();
    json!({
        "mode": "live_model",
        "model": model,
        "endpoint": endpoint,
        "total": total,
        "passed": e.passed,
        "failed": e.failed,
        "score_percent": if total == 0 { 0.0 } else { (e.passed as f64 / total as f64) * 100.0 },
        "total_ms": total_ms,
        "groups": groups,
        "failures": e.failures,
        "outputs": outputs,
        "notes": "Held-out live-model runs through the configured local model endpoint. Separate from the deterministic evaluation; outputs can vary by model and quantization."
    })
}
