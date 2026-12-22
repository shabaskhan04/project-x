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

/// Run all 200 scenarios and return a JSON report.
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
        "notes": "Host-only deterministic evaluation. No live model, no network and no Android device were used."
    })
}
