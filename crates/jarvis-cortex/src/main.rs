//! cortexd: Cortex runtime CLI for Device B and development hosts.

use jarvis_cortex::context::ContextPacket;
use jarvis_cortex::protocol::{
    call_peer, ClientConfig, CortexHost, CortexRuntime, DefaultHost, Envelope,
};
use jarvis_cortex::{proactive, resources, sync, workflows, CortexDb, PROTOCOL_VERSION};
use jarvis_services::cluster::{daemon_cortex, remove, Peer};
use jarvis_storage::retrieval::FakeEmbedder;
use jarvis_storage::{Store, Store as CanonicalStore};
use serde_json::{json, Value};
use std::time::{SystemTime, UNIX_EPOCH};

fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

fn arg(args: &[String], flag: &str) -> Option<String> {
    args.iter()
        .position(|a| a == flag)
        .and_then(|i| args.get(i + 1))
        .cloned()
}

fn usage() -> ! {
    eprintln!(
        "cortexd — Project X Cortex runtime\n\
Commands:\n\
  cortexd health --db CORTEX_DB --graph GRAPH_DB\n\
  cortexd sync --db CORTEX_DB --graph GRAPH_DB --main MAIN_DB [--rebuild]\n\
  cortexd query --db CORTEX_DB --graph GRAPH_DB --main MAIN_DB [--provider local] [--cloud-authorized] QUESTION\n\
  cortexd agents\n\
  cortexd workflows --db CORTEX_DB --graph GRAPH_DB\n\
  cortexd workflow run|resume|tick --db CORTEX_DB --graph GRAPH_DB --main MAIN_DB [--input TEXT] [--approve|--reject] ID\n\
  cortexd proactive --db CORTEX_DB --graph GRAPH_DB --main MAIN_DB [--enable] [--category NAME] [--tick]\n\
  cortexd extension --db CORTEX_DB --graph GRAPH_DB --main MAIN_DB ADDR\n\
  cortexd nodes list|status|test|pair [ADDR]   (pair uses local identity files)\n\
  cortexd nodes remove"
    );
    std::process::exit(2)
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let Some(cmd) = args.first().map(|s| s.as_str()) else {
        usage();
    };
    let rest = &args[1..];
    let result = match cmd {
        "health" => cmd_health(rest),
        "sync" => cmd_sync(rest),
        "query" => cmd_query(rest),
        "agents" => cmd_agents(),
        "workflows" => cmd_workflows(rest),
        "workflow" => cmd_workflow(rest),
        "proactive" => cmd_proactive(rest),
        "extension" => cmd_extension(rest),
        "nodes" => cmd_nodes(rest),
        _ => usage(),
    };
    if let Err(e) = result {
        eprintln!("error: {e}");
        std::process::exit(1);
    }
}

fn paths(args: &[String]) -> Result<(String, String, Option<String>), String> {
    let db = arg(args, "--db").ok_or("--db required")?;
    let graph = arg(args, "--graph").ok_or("--graph required")?;
    let main = arg(args, "--main");
    Ok((db, graph, main))
}

fn cmd_health(args: &[String]) -> Result<(), String> {
    let (db, graph, _) = paths(args)?;
    let mut rt = CortexRuntime::open(&db, &graph)?;
    let raw = serde_json::to_vec(&Envelope {
        protocol: PROTOCOL_VERSION,
        request_id: "cli-health".into(),
        op: "cluster.health".into(),
        payload: json!({}),
    })
    .map_err(|e| e.to_string())?;
    let mut host = DefaultHost { now: now() };
    let response = rt.dispatch(None, &raw, &mut host);
    println!(
        "{}",
        serde_json::to_string_pretty(
            &serde_json::from_slice::<Value>(&response).map_err(|e| e.to_string())?
        )
        .map_err(|e| e.to_string())?
    );
    Ok(())
}

fn cmd_sync(args: &[String]) -> Result<(), String> {
    let (db, graph, main) = paths(args)?;
    let main = main.ok_or("--main required")?;
    let store = CanonicalStore::open(&main).map_err(|e| format!("{e:?}"))?;
    let mut rt = CortexRuntime::open(&db, &graph)?;
    let report = if args.iter().any(|a| a == "--rebuild") {
        sync::rebuild(&store, &mut rt.graph, &rt.db, now(), rt.budgets.batch)?
    } else {
        sync::sync_all(&store, &mut rt.graph, &rt.db, now(), rt.budgets.batch)?
    };
    println!(
        "{}",
        serde_json::to_string_pretty(&serde_json::to_value(report).map_err(|e| e.to_string())?)
            .map_err(|e| e.to_string())?
    );
    Ok(())
}

fn cmd_query(args: &[String]) -> Result<(), String> {
    let (db, graph, main) = paths(args)?;
    let main = main.ok_or("--main required")?;
    let provider = arg(args, "--provider").unwrap_or_else(|| "local".into());
    let cloud_authorized = args.iter().any(|a| a == "--cloud-authorized");
    let query: Vec<&str> = args
        .iter()
        .skip_while(|a| {
            matches!(
                a.as_str(),
                "--db" | "--graph" | "--main" | "--provider" | "--cloud-authorized"
            ) || args
                .iter()
                .position(|x| std::ptr::eq(x, *a))
                .is_some_and(|i| {
                    i > 0
                        && matches!(
                            args[i - 1].as_str(),
                            "--db" | "--graph" | "--main" | "--provider"
                        )
                })
        })
        .map(|s| s.as_str())
        .filter(|s| !s.starts_with("--"))
        .collect();
    let query = query.join(" ");
    if query.trim().is_empty() {
        return Err("question required".into());
    }
    let store = CanonicalStore::open(&main).map_err(|e| format!("{e:?}"))?;
    let mut rt = CortexRuntime::open(&db, &graph)?;
    let payload = json!({
        "query": query, "provider": provider, "hybrid": true, "cloud_authorized": cloud_authorized
    });
    let raw = serde_json::to_vec(&Envelope {
        protocol: PROTOCOL_VERSION,
        request_id: "cli-query".into(),
        op: "graph.query".into(),
        payload,
    })
    .map_err(|e| e.to_string())?;
    let mut host = DefaultHost { now: now() };
    let response = rt.dispatch(Some(&store), &raw, &mut host);
    println!(
        "{}",
        serde_json::to_string_pretty(
            &serde_json::from_slice::<Value>(&response).map_err(|e| e.to_string())?
        )
        .map_err(|e| e.to_string())?
    );
    Ok(())
}

fn cmd_agents() -> Result<(), String> {
    let set = jarvis_agents::AgentSet::builtin();
    println!(
        "{}",
        serde_json::to_string_pretty(&json!(set.summaries())).map_err(|e| e.to_string())?
    );
    Ok(())
}

fn cmd_workflows(args: &[String]) -> Result<(), String> {
    let (db, graph, _) = paths(args)?;
    let _ = graph;
    let db = CortexDb::open(&db)?;
    println!(
        "{}",
        serde_json::to_string_pretty(&workflows::list_workflows(&db)?).map_err(|e| e.to_string())?
    );
    Ok(())
}

struct PrintHost {
    now: i64,
    notified: Vec<String>,
}
impl CortexHost for PrintHost {
    fn now(&self) -> i64 {
        self.now
    }
    fn notify(&mut self, text: &str) -> Result<(), String> {
        println!("notify: {text}");
        self.notified.push(text.to_string());
        Ok(())
    }
}

fn cmd_workflow(args: &[String]) -> Result<(), String> {
    let (db, graph, main) = paths(args)?;
    let store = match main {
        Some(m) => Some(Store::open(&m).map_err(|e| format!("{e:?}"))?),
        None => None,
    };
    let (runtime_db, graph_path) = (db, graph);
    let mut rt = CortexRuntime::open(&runtime_db, &graph_path)?;
    let mut host = PrintHost {
        now: now(),
        notified: vec![],
    };
    let sub = args.first().map(|s| s.as_str()).unwrap_or("");
    let positional: Vec<&str> = args
        .iter()
        .enumerate()
        .filter(|(i, a)| {
            let a = a.as_str();
            !a.starts_with("--")
                && !(*i > 0
                    && matches!(
                        args[i - 1].as_str(),
                        "--db" | "--graph" | "--main" | "--input"
                    ))
        })
        .map(|(_, a)| a.as_str())
        .collect();
    let op = match sub {
        "run" => "workflow.execute",
        "resume" => "workflow.execute",
        "tick" => "workflow.execute",
        _ => return Err("workflow run|resume|tick".into()),
    };
    let payload = match sub {
        "run" => {
            json!({"workflow_id": positional.get(1).ok_or("workflow id required")?, "input": arg(args, "--input").unwrap_or_default()})
        }
        "resume" => {
            json!({"run_id": positional.get(1).ok_or("run id required")?, "approve": args.iter().any(|a| a == "--approve")})
        }
        "tick" => {
            // Use the dedicated tick path so scheduled workflows start too.
            let graph_ref = &rt.graph;
            let store_ref = store.as_ref();
            struct Env<'a> {
                host: &'a mut PrintHost,
                store: Option<&'a Store>,
                graph: &'a jarvis_graph::Graph,
                now: i64,
            }
            impl workflows::WorkflowEnv for Env<'_> {
                fn now(&self) -> i64 {
                    self.now
                }
                fn memory_query(&mut self, query: &str) -> Result<Value, String> {
                    let store = self.store.ok_or("canonical store unavailable")?;
                    let cfg = jarvis_storage::retrieval::Config {
                        now: self.now,
                        personal_recall: true,
                        ..Default::default()
                    };
                    match store
                        .retrieve(query, &cfg, &FakeEmbedder)
                        .map_err(|e| format!("{e:?}"))?
                    {
                        jarvis_storage::retrieval::Answer::Fact(f) => Ok(json!({"fact": f})),
                        jarvis_storage::retrieval::Answer::Chunks(h) => Ok(json!({
                            "records": h.into_iter().map(|x| json!({"id": x.id, "text": x.text, "ts": x.ts})).collect::<Vec<_>>()
                        })),
                        _ => Ok(json!({"records": []})),
                    }
                }
                fn graph_query(&mut self, query: &str) -> Result<Value, String> {
                    jarvis_cortex::protocol::graph_query(self.graph, query, "local", self.now)
                }
                fn run_agent(&mut self, agent: &str, task: &str) -> Result<Value, String> {
                    self.host.run_agent(agent, task)
                }
                fn mcp_call(&mut self, s: &str, t: &str, a: &Value) -> Result<Value, String> {
                    self.host.mcp_call(s, t, a)
                }
                fn notify(&mut self, text: &str) -> Result<(), String> {
                    self.host.notify(text)
                }
            }
            let now_value = host.now;
            let mut env = Env {
                host: &mut host,
                store: store_ref,
                graph: graph_ref,
                now: now_value,
            };
            let t = workflows::tick(&rt.db, &mut env)?;
            let p = proactive::ProactiveSettings::load(&rt.db);
            let state = resources::ResourceState::evaluate(
                &jarvis_core::System::new(Default::default()),
                resources::Profile::Balanced,
                rt.budgets.reserve_mb,
            );
            let suggestions = match store_ref {
                Some(s) => {
                    proactive::evaluate(graph_ref, s, &rt.db, &p, now_value).unwrap_or_default()
                }
                None => vec![],
            };
            for s in &suggestions {
                let _ = host.notify(&s.text);
            }
            println!(
                "{}",
                serde_json::to_string_pretty(&json!({
                    "tick": t,
                    "proactive": suggestions,
                    "profile": state.effective.as_str(),
                }))
                .map_err(|e| e.to_string())?
            );
            return Ok(());
        }
        _ => unreachable!(),
    };
    let raw = serde_json::to_vec(&Envelope {
        protocol: PROTOCOL_VERSION,
        request_id: "cli-workflow".into(),
        op: op.into(),
        payload,
    })
    .map_err(|e| e.to_string())?;
    let response = rt.dispatch(store.as_ref(), &raw, &mut host);
    println!(
        "{}",
        serde_json::to_string_pretty(
            &serde_json::from_slice::<Value>(&response).map_err(|e| e.to_string())?
        )
        .map_err(|e| e.to_string())?
    );
    Ok(())
}

fn cmd_proactive(args: &[String]) -> Result<(), String> {
    let (db, graph, main) = paths(args)?;
    let main = main.ok_or("--main required")?;
    let store = Store::open(&main).map_err(|e| format!("{e:?}"))?;
    let rt = CortexRuntime::open(&db, &graph)?;
    let mut settings = proactive::ProactiveSettings::load(&rt.db);
    if args.iter().any(|a| a == "--enable") {
        settings.enabled = true;
    }
    if let Some(cat) = arg(args, "--category") {
        settings.categories.insert(cat, true);
    }
    settings.save(&rt.db)?;
    if args.iter().any(|a| a == "--tick") {
        let suggestions = proactive::evaluate(&rt.graph, &store, &rt.db, &settings, now())?;
        println!(
            "{}",
            serde_json::to_string_pretty(
                &json!({"settings": settings, "suggestions": suggestions})
            )
            .map_err(|e| e.to_string())?
        );
    } else {
        println!(
            "{}",
            serde_json::to_string_pretty(
                &json!({"settings": settings, "history": proactive::history(&rt.db, 20)?})
            )
            .map_err(|e| e.to_string())?
        );
    }
    Ok(())
}

fn cmd_extension(args: &[String]) -> Result<(), String> {
    let (db, graph, main) = paths(args)?;
    let main = main.ok_or("--main required")?;
    let addr = args
        .iter()
        .find(|a| a.parse::<std::net::SocketAddr>().is_ok())
        .ok_or("ADDR required")?
        .parse::<std::net::SocketAddr>()
        .map_err(|e| e.to_string())?;
    let mut rt = CortexRuntime::open(&db, &graph)?;
    let store = Store::open(&main).map_err(|e| format!("{e:?}"))?;
    // Production host: real scoped tools over the graph/workflow database plus
    // optional local model/embedding endpoints or owner-authorized peer
    // inference through Device A. Missing configuration fails honestly.
    let mut host = jarvis_cortex::host::RuntimeHost::from_env(now(), &graph, &db, Some(&main));
    let mut handler = |op: &str, body: &[u8]| -> std::io::Result<Vec<u8>> {
        // The transport already validated the operation name; the envelope
        // must match it so a frame cannot smuggle another operation.
        let env: Envelope = serde_json::from_slice(body)
            .map_err(|_| std::io::Error::from(std::io::ErrorKind::InvalidData))?;
        if env.op != op {
            return Err(std::io::ErrorKind::InvalidData.into());
        }
        host.now = now();
        let mut out = rt.dispatch(Some(&store), body, &mut host);
        // Workflow `notify` steps record into the host sink. Attach them to the
        // tick response (bounded) so the gateway can deliver them durably
        // through its notification inbox and Telegram outbox.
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
    daemon_cortex(addr, &mut handler).map_err(|e| e.to_string())
}

fn cmd_nodes(args: &[String]) -> Result<(), String> {
    match args.first().map(|s| s.as_str()) {
        Some("remove") => remove().map_err(|e| e.to_string()),
        Some("pair") => {
            let addr = args
                .get(1)
                .ok_or("ADDR required")?
                .parse()
                .map_err(|_| "bad address")?;
            Peer::new(addr).pair_code().map_err(|e| e.to_string())
        }
        Some("test") | Some("status") => {
            let addr = args
                .get(1)
                .ok_or("ADDR required")?
                .parse()
                .map_err(|_| "bad address")?;
            let peer = Peer::new(addr);
            let v = call_peer(
                &peer,
                "cluster.health",
                json!({}),
                &ClientConfig::default(),
                1,
            )?;
            println!(
                "{}",
                serde_json::to_string_pretty(&v).map_err(|e| e.to_string())?
            );
            Ok(())
        }
        Some("list") => {
            println!("Identity files in the working directory:");
            for f in ["node.der", "key.der", "pending.der", "peer.der"] {
                println!(
                    "  {f}: {}",
                    if std::path::Path::new(f).exists() {
                        "present"
                    } else {
                        "missing"
                    }
                );
            }
            Ok(())
        }
        _ => Err("nodes list|status|pair|remove|test".into()),
    }
}

#[allow(dead_code)]
fn open_local_packet(store: &Store, query: &str, provider: &str) -> Result<Value, String> {
    ContextPacket::local_only(store, query, provider, now(), &FakeEmbedder, 4000)
}
