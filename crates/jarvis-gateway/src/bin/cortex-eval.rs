//! Run the intelligence evaluation and print the JSON report.
//! Default: deterministic scenarios only.
//! With `--live`: held-out scenarios through the configured local model
//! (EVAL_MODEL_ENDPOINT, default http://127.0.0.1:18094/v1/chat/completions).
//! Exit code is non-zero when any scenario fails.

use serde_json::Value;

fn main() {
    let live = std::env::args().any(|a| a == "--live");
    let report: Value = if live {
        jarvis_gateway::evaluation::run_live()
    } else {
        jarvis_gateway::evaluation::run()
    };
    println!(
        "{}",
        serde_json::to_string_pretty(&report).unwrap_or_default()
    );
    if report["failed"].as_u64().unwrap_or(1) != 0 {
        std::process::exit(1);
    }
}
