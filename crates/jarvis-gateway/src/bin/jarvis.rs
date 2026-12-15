#[tokio::main(flavor = "current_thread")]
async fn main() -> std::process::ExitCode {
    let args: Vec<_> = std::env::args().skip(1).collect();
    if args == ["doctor"] && jarvis_gateway::backup::plaintext_warning() {
        eprintln!("Warning — selected search data is uploaded in plaintext.")
    }
    let args = if args == ["selftest", "restore"] {
        vec!["drill".into()]
    } else if args == ["restore", "--from", "supabase"] {
        vec![
            "restore".into(),
            std::env::var("JARVIS_DB").unwrap_or_else(|_| "jarvis.db".into()),
        ]
    } else {
        args
    };
    if matches!(
        args.first().map(String::as_str),
        Some("sync" | "restore" | "drill" | "snapshot" | "mail")
    ) {
        return match jarvis_gateway::backup::run(&args) {
            Ok(()) => std::process::ExitCode::SUCCESS,
            Err(_) => {
                eprintln!("jarvis: backup operation failed");
                std::process::ExitCode::FAILURE
            }
        };
    }
    if args == ["nodes", "remove"] {
        return if jarvis_services::cluster::remove().is_ok() {
            std::process::ExitCode::SUCCESS
        } else {
            std::process::ExitCode::FAILURE
        };
    }
    if let Err(code) =
        jarvis_gateway::run(&args.iter().map(String::as_str).collect::<Vec<_>>()).await
    {
        eprintln!("jarvis: {code}");
        return std::process::ExitCode::FAILURE;
    }
    std::process::ExitCode::SUCCESS
}
