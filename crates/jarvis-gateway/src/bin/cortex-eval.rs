//! Run the 200-scenario intelligence evaluation and print the JSON report.
//! Exit code is non-zero when any scenario fails.

use serde_json::Value;

fn main() {
    let report: Value = jarvis_gateway::evaluation::run();
    println!(
        "{}",
        serde_json::to_string_pretty(&report).unwrap_or_default()
    );
    if report["failed"].as_u64().unwrap_or(1) != 0 {
        std::process::exit(1);
    }
}
