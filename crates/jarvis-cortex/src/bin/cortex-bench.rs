//! Honest host benchmark for the Cortex runtime.
//!
//! Usage: cortex-bench [--records 1000] [--records 10000] ...
//! Synthetic data only. Host numbers are not Android numbers.

use jarvis_cortex::context::ContextPacket;
use jarvis_cortex::protocol::{CortexHost, CortexRuntime};
use jarvis_graph::{Graph, ResolveOutcome};
use jarvis_storage::retrieval::FakeEmbedder;
use jarvis_storage::Store;
use serde_json::json;
use std::time::Instant;

struct Host {
    now: i64,
}
impl CortexHost for Host {
    fn now(&self) -> i64 {
        self.now
    }
}

fn rss_kb() -> u64 {
    std::fs::read_to_string("/proc/self/status")
        .ok()
        .and_then(|s| {
            s.lines()
                .find(|l| l.starts_with("VmRSS:"))?
                .split_whitespace()
                .nth(1)?
                .parse()
                .ok()
        })
        .unwrap_or(0)
}
fn mem_available_kb() -> u64 {
    std::fs::read_to_string("/proc/meminfo")
        .ok()
        .and_then(|s| {
            s.lines()
                .find(|l| l.starts_with("MemAvailable:"))?
                .split_whitespace()
                .nth(1)?
                .parse()
                .ok()
        })
        .unwrap_or(0)
}

fn stats(mut xs: Vec<f64>) -> serde_json::Value {
    if xs.is_empty() {
        return json!({"p50": null, "p95": null, "max": null, "n": 0});
    }
    xs.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let p = |q: f64| xs[((xs.len() - 1) as f64 * q).round() as usize];
    json!({"p50": p(0.50), "p95": p(0.95), "max": xs[xs.len() - 1], "n": xs.len()})
}

fn file_size(path: &std::path::Path) -> u64 {
    std::fs::metadata(path).map(|m| m.len()).unwrap_or(0)
}

fn timestamp() -> u128 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0)
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut sizes = vec![1000usize];
    let mut i = 0;
    while i < args.len() {
        if args[i] == "--records" {
            if let Some(n) = args.get(i + 1).and_then(|v| v.parse().ok()) {
                sizes.push(n);
            }
            i += 1;
        }
        i += 1;
    }
    sizes.remove(0);
    println!("# Cortex host benchmark (synthetic data, host CPU; NOT an Android measurement)");
    println!("# host_mem_available_kb: {}", mem_available_kb());
    println!("# idle_rss_kb: {}", rss_kb());
    let now = 1_800_000_000i64;
    for n in sizes {
        let base = std::env::temp_dir().join(format!("cortex-bench-{n}-{}", timestamp()));
        let main = base.join("main.db");
        let cdb = base.join("cortex.db");
        let gdb = base.join("graph.db");
        std::fs::create_dir_all(&base).unwrap();
        let mut store = Store::open(main.to_str().unwrap()).unwrap();
        let t = Instant::now();
        // Insert synthetic facts directly through the public fact API.
        for k in 0..n {
            let subject = format!("entity{}", k % 500);
            let key = format!("fact{}", k % 50);
            let value = format!("value-{k}");
            let _ = store.fact(&subject, &key, &value, now + k as i64, 0.9);
        }
        let insert_secs = t.elapsed().as_secs_f64();
        let t = Instant::now();
        let mut rt = CortexRuntime::open(cdb.to_str().unwrap(), gdb.to_str().unwrap()).unwrap();
        let startup_ms = t.elapsed().as_secs_f64() * 1000.0;
        let t = Instant::now();
        let report =
            jarvis_cortex::sync::sync_all(&store, &mut rt.graph, &rt.db, now, 500).unwrap();
        let sync_secs = t.elapsed().as_secs_f64();
        // Graph query latency (search), sampled for percentiles.
        let mut search_samples = vec![];
        for i in 0..20 {
            let t = Instant::now();
            let _ = rt.graph.search(
                &format!("fact{}", 10 + i),
                &["public", "internal", "private", "restricted"],
                10,
            );
            search_samples.push(t.elapsed().as_secs_f64() * 1000.0);
        }
        let search_ms = search_samples[0];
        // Keyword retrieval latency over the canonical store.
        let cfg = jarvis_storage::retrieval::Config {
            now,
            personal_recall: true,
            ..Default::default()
        };
        let mut keyword_samples = vec![];
        for i in 0..20 {
            let t = Instant::now();
            let _ = store.retrieve(&format!("value-{}", i * 7 % n.max(1)), &cfg, &FakeEmbedder);
            keyword_samples.push(t.elapsed().as_secs_f64() * 1000.0);
        }
        // Semantic (embedding) search latency; FakeEmbedder measures the graph/store path only.
        let mut semantic_samples = vec![];
        for i in 0..10 {
            let t = Instant::now();
            let _ = store.retrieve(&format!("semantic probe {}", i), &cfg, &FakeEmbedder);
            semantic_samples.push(t.elapsed().as_secs_f64() * 1000.0);
        }
        // Traversal latency from the user entity.
        let t = Instant::now();
        let user = match rt.graph.resolve_entity("person", "entity0") {
            Ok(ResolveOutcome::Resolved(id)) => Some(id),
            Ok(ResolveOutcome::Created(id)) => Some(id),
            _ => None,
        };
        let nodes = user
            .and_then(|u| rt.graph.neighbors(u, 2, now).ok())
            .map(|p| p.entities.len())
            .unwrap_or(0);
        let traverse_ms = t.elapsed().as_secs_f64() * 1000.0;
        // End-to-end context packet build (local provider).
        let t = Instant::now();
        let packet = ContextPacket::build(
            &store,
            &rt.graph,
            "value 42",
            "local",
            now,
            &FakeEmbedder,
            4000,
        );
        let packet_ms = t.elapsed().as_secs_f64() * 1000.0;
        let packet_ok = packet
            .as_ref()
            .map(|p| {
                p["confirmed_facts"]
                    .as_array()
                    .map(|a| a.len())
                    .unwrap_or(0)
                    + p["unconfirmed_records"]
                        .as_array()
                        .map(|a| a.len())
                        .unwrap_or(0)
            })
            .unwrap_or(0);
        // Recovery: reopen the existing runtime databases.
        let t = Instant::now();
        let reopened = CortexRuntime::open(cdb.to_str().unwrap(), gdb.to_str().unwrap());
        let recovery_ms = t.elapsed().as_secs_f64() * 1000.0;
        drop(reopened);
        let mut host = Host { now };
        let raw = serde_json::to_vec(&jarvis_cortex::protocol::Envelope {
            protocol: jarvis_cortex::PROTOCOL_VERSION,
            request_id: "bench-health".into(),
            op: "cluster.health".into(),
            payload: json!({}),
        })
        .unwrap();
        let t = Instant::now();
        let _ = rt.dispatch(Some(&store), &raw, &mut host);
        let health_ms = t.elapsed().as_secs_f64() * 1000.0;
        println!(
            "{}",
            json!({
                "records": n,
                "canonical_insert_seconds": insert_secs,
                "sync_seconds": sync_secs,
                "sync_records_per_sec": if sync_secs > 0.0 { report.applied as f64 / sync_secs } else { 0.0 },
                "startup_ms": startup_ms,
                "recovery_ms": recovery_ms,
                "main_db_bytes": file_size(&main),
                "cortex_db_bytes": file_size(&cdb),
                "graph_db_bytes": file_size(&gdb),
                "search_ms_stats": stats(search_samples),
                "keyword_retrieval_ms_stats": stats(keyword_samples),
                "semantic_path_ms_stats": stats(semantic_samples),
                "applied": report.applied,
                "complete": report.complete,
                "graph_entities": rt.graph.stats().unwrap().entities,
                "graph_relationships": rt.graph.stats().unwrap().relationships,
                "search_ms": search_ms,
                "traversal_ms": traverse_ms,
                "traversal_entities": nodes,
                "context_packet_ms": packet_ms,
                "context_packet_items": packet_ok,
                "health_dispatch_ms": health_ms,
                "peak_rss_kb_after_run": rss_kb(),
            })
        );
        let _ = Graph::open(":memory:");
        drop(rt);
        drop(store);
        let _ = std::fs::remove_dir_all(&base);
    }
}
