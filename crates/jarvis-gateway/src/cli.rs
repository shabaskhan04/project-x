use super::*;
use axum::body::Body;
use std::os::unix::fs::{FileTypeExt, PermissionsExt};
use tokio::net::{TcpListener, UnixListener, UnixStream};
type Command = (String, String, Value);
pub fn cli(args: &[&str]) -> Result<Command> {
    let get = |p: &str| Ok(("GET".into(), p.to_string(), json!({})));
    let post = |p: &str, v| Ok(("POST".into(), p.to_string(), v));
    match args {
        ["status" | "doctor" | "jobs" | "nodes"] => get(&format!("/v1/{}", args[0])),
        ["nodes", "status"] => get("/v1/devices"),
        ["nodes", "test"] => post(
            "/v1/devices",
            json!({"action":"diagnostics","target":"cortex"}),
        ),
        ["agents"] | ["agents", "list"] => get("/v1/cortex/agents"),
        ["workflows"] | ["workflows", "list"] => get("/v1/cortex/workflows"),
        ["sync", "status"] => get("/v1/cortex/status"),
        ["check"] => get("/local/selftest"),
        ["device", rest @ ..] if !rest.is_empty() => post(
            "/v1/chat",
            json!({"text":format!("device {}",rest.join(" "))}),
        ),
        ["mcp", "list", server] => post(
            "/local/mcp",
            json!({"server":server,"tool":"@list","arguments":{}}),
        ),
        ["mcp", "call", server, tool, input]
        | ["mcp", "call", server, tool, input, "--confirm"] => {
            let arguments: Value = serde_json::from_str(input).map_err(|_| BAD)?;
            post(
                "/local/mcp",
                json!({"server":server,"tool":tool,"arguments":arguments,"confirm":args.len()==6}),
            )
        }
        ["chat", s] => post("/v1/chat", json!({"text":s})),
        ["tasks"] => get("/v1/tasks"),
        ["tasks", "prune"] => post("/v1/tasks/prune", json!({})),
        ["tasks", "run"] => post("/v1/tasks/run", json!({})),
        ["brief"] => get("/v1/brief"),
        ["brief", action @ ("pause" | "resume" | "run")] => {
            post("/v1/brief", json!({"action":action}))
        }
        ["brief", "schedule", "off"] => {
            post("/v1/brief", json!({"action":"schedule","enabled":false}))
        }
        ["brief", "schedule", "on", time, zone] => {
            let (hour, minute) = time.split_once(':').ok_or(BAD)?;
            let hour = hour.parse::<i64>().map_err(|_| BAD)?;
            let minute = minute.parse::<i64>().map_err(|_| BAD)?;
            post(
                "/v1/brief",
                json!({"action":"schedule","enabled":true,"hour":hour,"minute":minute,"timezone":zone}),
            )
        }
        ["task", "add", "calendar", title, when] => post(
            "/v1/tasks",
            json!({"kind":"calendar","title":title,"when":when}),
        ),
        ["task", "add", "free", title, when] => post(
            "/v1/tasks",
            json!({"kind":"calendar","action":"find_free","title":title,"when":when,"duration_minutes":60}),
        ),
        ["task", id] => get(&format!(
            "/v1/tasks/{}",
            id.parse::<i64>().map_err(|_| BAD)?
        )),
        ["task", id, action @ ("cancel" | "resume" | "approve")] => post(
            &format!(
                "/v1/tasks/{}/{}",
                id.parse::<i64>().map_err(|_| BAD)?,
                action
            ),
            json!({}),
        ),
        ["say", s] => post("/v1/voice/say", json!({"text":s})),
        ["voice", "status"] => get("/v1/voice/status"),
        ["token", "new", "--scope", s] => post("/local/token", json!({"scope":s})),
        ["pair"] => post("/local/pair", json!({})),
        ["decisions"] | ["decisions", "list"] => get("/v1/decisions"),
        ["memory", "add", s] => post("/v1/memory/add", json!({"text":s})),
        ["memory", "search", s] => {
            let q = s
                .bytes()
                .map(|b| {
                    if b.is_ascii_alphanumeric() {
                        char::from(b).to_string()
                    } else {
                        format!("%{b:02X}")
                    }
                })
                .collect::<String>();
            get(&format!("/v1/memory/search?q={q}"))
        }
        ["vault", "list"] => get("/v1/vault/labels"),
        ["vault", "put", label] => Ok((
            "PUT".into(),
            "/v1/vault/item".into(),
            json!({"label":label}),
        )),
        ["vault", "get", label, "--confirm"] | ["vault", "get", label, "--confirm", "--grant"] => {
            post(
                "/v1/vault/get",
                json!({"label":label,"confirm":true,"grant":args.len()==5}),
            )
        }
        ["reminders" | "schedules"] | ["reminders" | "schedules", "list"] => {
            get(&format!("/v1/{}", args[0]))
        }
        ["reminders" | "schedules", "add", when, s] => {
            post(&format!("/v1/{}", args[0]), json!({"when":when,"text":s}))
        }
        ["reminders" | "schedules", "cancel", id] => Ok((
            "DELETE".into(),
            format!("/v1/{}", args[0]),
            json!({"id":id.parse::<i64>().map_err(|_|BAD)?}),
        )),
        ["models"] | ["models", "list"] => get("/v1/models"),
        ["models", "add", name, path, rest @ ..] if rest.len() <= 14 => {
            let mut body = json!({"name":name,"path":path});
            let mut i = 0;
            while i < rest.len() {
                let flag = rest[i];
                let value = rest.get(i + 1).ok_or(BAD)?;
                match flag {
                    "--sha256" => body["sha256"] = json!(value),
                    "--context" => {
                        body["context"] = json!(value.parse::<i64>().map_err(|_| BAD)?)
                    }
                    "--threads" => {
                        body["threads"] = json!(value.parse::<i64>().map_err(|_| BAD)?)
                    }
                    "--required-mb" => {
                        body["required_mb"] = json!(value.parse::<i64>().map_err(|_| BAD)?)
                    }
                    "--command" => body["command"] = json!(value),
                    "--endpoint" => body["endpoint"] = json!(value),
                    _ => return Err(BAD),
                }
                i += 2;
            }
            post("/v1/models", body)
        }
        ["models", "enable", name] => {
            post("/v1/models/enable", json!({"name":name,"enabled":true}))
        }
        ["models", "disable", name] => {
            post("/v1/models/enable", json!({"name":name,"enabled":false}))
        }
        ["models", "test", name] => post("/v1/models/test", json!({"name":name})),
        ["models", "remove", name] => {
            Ok(("DELETE".into(), "/v1/models".into(), json!({"name":name})))
        }
        ["providers"] | ["providers", "list"] => get("/v1/providers"),
        ["providers", "add", name, kind, model, rest @ ..] if rest.len() <= 2 => {
            let mut body = json!({"name":name,"kind":kind,"model":model,"enabled":true});
            for item in rest {
                if *item == "--key" {
                    body["api_key"] = json!("__stdin__");
                } else {
                    body["endpoint"] = json!(item);
                }
            }
            post("/v1/providers", body)
        }
        ["providers", "enable", name] => {
            post("/v1/providers/enable", json!({"name":name,"enabled":true}))
        }
        ["providers", "disable", name] => {
            post("/v1/providers/enable", json!({"name":name,"enabled":false}))
        }
        ["providers", "test", name] => post("/v1/providers/test", json!({"name":name})),
        ["providers", "remove", name] => Ok((
            "DELETE".into(),
            "/v1/providers".into(),
            json!({"name":name}),
        )),
        ["google", "accounts"] => get("/v1/google/accounts"),
        ["google", "call", action, account, input] => post(
            "/v1/google/call",
            json!({"action":action,"account_id":account.parse::<i64>().map_err(|_| BAD)?,"args":serde_json::from_str::<Value>(input).map_err(|_| BAD)?}),
        ),
        ["google", "write", action, account, title, input] => post(
            "/v1/google/call",
            json!({"action":action,"account_id":account.parse::<i64>().map_err(|_| BAD)?,"title":title,"args":serde_json::from_str::<Value>(input).map_err(|_| BAD)?}),
        ),
        ["task", "add", "google", title, action, account, input] => post(
            "/v1/tasks",
            json!({"kind":"google","title":title,"action":action,"account_id":account.parse::<i64>().map_err(|_| BAD)?,"args":serde_json::from_str::<Value>(input).map_err(|_| BAD)?}),
        ),
        ["google", "authorize", client_id, redirect_uri, scopes] => post(
            "/v1/google/authorize",
            json!({"client_id":client_id,"redirect_uri":redirect_uri,"scopes":scopes}),
        ),
        ["google", "complete", code, state, client_id]
        | ["google", "complete", code, state, client_id, "--secret"] => {
            let mut body = json!({"code":code,"state":state,"client_id":client_id});
            if args.len() == 6 {
                body["client_secret"] = json!("__stdin__");
            }
            post("/v1/google/complete", body)
        }
        ["google", "disconnect", id] => post(
            "/v1/google/disconnect",
            json!({"id":id.parse::<i64>().map_err(|_| BAD)?}),
        ),
        ["routing"] => get("/v1/routing"),
        ["routing", "resolve", role] => post("/v1/route", json!({"role":role})),
        ["routing", "set", mode, rest @ ..] if rest.len() <= 8 => {
            let mut roles = serde_json::Map::new();
            for pair in rest {
                let (role, provider) = pair.split_once('=').ok_or(BAD)?;
                roles.insert(role.to_string(), json!(provider));
            }
            post(
                "/v1/routing",
                json!({"mode":mode,"roles":Value::Object(roles)}),
            )
        }
        ["indexing"] | ["indexing", "list"] => get("/v1/indexing"),
        ["indexing", "create", provider, model] => post(
            "/v1/indexing",
            json!({"action":"create","provider":provider,"model":model}),
        ),
        ["indexing", "create", provider, model, revision] => post(
            "/v1/indexing",
            json!({"action":"create","provider":provider,"model":model,"revision":revision}),
        ),
        ["indexing", "activate", id] => post(
            "/v1/indexing",
            json!({"action":"activate","id":id.parse::<i64>().map_err(|_| BAD)?}),
        ),
        ["indexing", "rebuild", id] => post(
            "/v1/indexing",
            json!({"action":"rebuild","id":id.parse::<i64>().map_err(|_| BAD)?}),
        ),
        ["indexing", "delete", id] => post(
            "/v1/indexing",
            json!({"action":"delete","id":id.parse::<i64>().map_err(|_| BAD)?}),
        ),
        ["indexing", "step"] => post("/v1/indexing", json!({"action":"step"})),
        ["indexing", "step", id] => post(
            "/v1/indexing",
            json!({"action":"step","id":id.parse::<i64>().map_err(|_| BAD)?}),
        ),
        ["embedding"] => get("/v1/embedding"),
        ["embedding", "off"] => Ok((
            "PUT".into(),
            "/v1/embedding".into(),
            json!({"provider":"disabled","enabled":false}),
        )),
        ["embedding", "set", provider, model, rest @ ..] if rest.len() <= 2 => {
            let mut body = json!({"provider":provider,"model":model,"enabled":true});
            for item in rest {
                if *item == "--key" {
                    body["api_key"] = json!("__stdin__");
                } else {
                    body["endpoint"] = json!(item);
                }
            }
            Ok(("PUT".into(), "/v1/embedding".into(), body))
        }
        ["sync"] | ["sync", "now"] => post("/v1/admin/sync", json!({})),
        ["sync", "cortex"] => post("/v1/cortex/sync", json!({})),
        ["export"] => post("/local/export", json!({})),
        ["migrate-export"] => post("/local/migrate/export", json!({})),
        ["migrate-import", path] => {
            if path.is_empty() || path.len() > 512 || path.chars().any(char::is_control) {
                return Err(BAD);
            }
            let bytes = std::fs::read(path).map_err(|_| BAD)?;
            if bytes.len() > 16 * 1024 * 1024 {
                return Err(LARGE);
            }
            let bundle: Value = serde_json::from_slice(&bytes).map_err(|_| BAD)?;
            post(
                "/local/migrate/import",
                json!({"bundle":bundle,"confirm":true}),
            )
        }
        ["import", path] => {
            if path.is_empty() || path.len() > 512 || path.chars().any(char::is_control) {
                return Err(BAD);
            }
            let bytes = std::fs::read(path).map_err(|_| BAD)?;
            if bytes.len() > 16 * 1024 * 1024 {
                return Err(LARGE);
            }
            let archive: Value = serde_json::from_slice(&bytes).map_err(|_| BAD)?;
            post(
                "/v1/admin/restore",
                json!({"archive":archive,"confirm":true}),
            )
        }
        ["purge", "--confirm"] => post("/local/purge", json!({"confirm":true})),
        ["selftest"] => get("/local/selftest"),
        _ => Err(BAD),
    }
}
const SOCKET: &str = "jarvis.sock";
async fn send((method, path, body): Command) -> Result<Secret<Vec<u8>>> {
    let stream = UnixStream::connect(SOCKET).await.map_err(|_| DOWN)?;
    let (mut client, conn) =
        hyper::client::conn::http1::handshake(hyper_util::rt::TokioIo::new(stream))
            .await
            .map_err(|_| DOWN)?;
    tokio::spawn(conn);
    let mut builder = axum::http::Request::builder();
    if path == "/v1/mcp" {
        let key = Secret::new(std::env::var("JARVIS_MCP_TOKEN").map_err(|_| AUTH)?);
        builder = builder.header("authorization", format!("Bearer {}", key.expose()));
    }
    let req = builder
        .method(method.as_str())
        .uri(path)
        .header("host", "localhost")
        .header("content-type", "application/json")
        .body(Body::from(body.to_string()))
        .map_err(|_| BAD)?;
    let response = client.send_request(req).await.map_err(|_| DOWN)?;
    if !response.status().is_success() {
        return Err(response.status());
    }
    let bytes = to_bytes(Body::new(response.into_body()), 17 * 1024 * 1024)
        .await
        .map_err(|_| DOWN)?;
    Ok(Secret::new(bytes.to_vec()))
}
fn private_directory(owner: u32, current: u32, mode: u32) -> bool {
    owner == current && mode & 0o077 == 0
}

pub async fn run(args: &[&str]) -> Result<()> {
    use std::io::{IsTerminal, Read, Write};
    if args == ["schema", "export"] {
        println!("{}", jarvis_brain::training_contract());
        return Ok(());
    }
    if args == ["openapi"] {
        println!("{}", schema());
        return Ok(());
    }
    use std::os::unix::fs::MetadataExt;
    System::protect_process().map_err(|_| DENY)?;
    let meta = std::fs::metadata(".").map_err(|_| DOWN)?;
    if !private_directory(meta.uid(), unsafe { libc::geteuid() }, meta.mode()) {
        return Err(DENY);
    }
    if args == ["mcp", "stdio"] {
        use std::io::BufRead;
        let mut reader = std::io::stdin().lock();
        loop {
            let mut line = Vec::new();
            if reader
                .by_ref()
                .take(16385)
                .read_until(b'\n', &mut line)
                .map_err(|_| DOWN)?
                == 0
            {
                return Ok(());
            }
            if line.len() > 16384 {
                return Err(LARGE);
            }
            let out = match serde_json::from_slice(&line) {
                Ok(v) => tokio::time::timeout(
                    Duration::from_secs(10),
                    send(("POST".into(), "/v1/mcp".into(), v)),
                )
                .await
                .map_err(|_| DOWN)??,
                Err(_) => Secret::new(mcp::error(Value::Null, -32700).to_string().into_bytes()),
            };
            if !out.expose().is_empty() {
                let mut w = std::io::stdout().lock();
                w.write_all(out.expose())
                    .and_then(|_| w.write_all(b"\n"))
                    .and_then(|_| w.flush())
                    .map_err(|_| DOWN)?;
            }
        }
    }
    if let ["cloud", rest @ ..] = args {
        return super::cloud::control(rest);
    }
    if let ["verify-cloud", rest @ ..] = args {
        return super::cloud::verify(rest);
    }
    if args == ["serve"] {
        return serve().await;
    }
    let mut cmd = cli(args)?;
    let key = match cmd.1.as_str() {
        "/v1/vault/item" => Some("value"),
        "/local/pair" => Some("pin"),
        "/v1/vault/get" if cmd.2["grant"] != true => Some("pin"),
        "/v1/providers" if cmd.2["api_key"] == "__stdin__" => Some("api_key"),
        "/v1/embedding" if cmd.2["api_key"] == "__stdin__" => Some("api_key"),
        "/v1/google/complete" if cmd.2["client_secret"] == "__stdin__" => Some("client_secret"),
        _ => None,
    };
    if let Some(k) = key {
        if std::io::stdin().is_terminal() {
            return Err(DENY);
        }
        let mut buf = String::new();
        std::io::stdin()
            .take(1027)
            .read_to_string(&mut buf)
            .map_err(|_| BAD)?;
        let input = Secret::new(buf);
        cmd.2[k] = json!(input.expose().strip_suffix('\n').unwrap_or(input.expose()));
    }
    let out = tokio::time::timeout(Duration::from_secs(15), send(cmd))
        .await
        .map_err(|_| DOWN)??;
    std::io::stdout()
        .write_all(out.expose())
        .map_err(|_| DOWN)?;
    println!();
    Ok(())
}
fn start_failed(step: &str, code: Code) -> Code {
    eprintln!("jarvis: start failed: {step}");
    code
}

async fn serve() -> Result<()> {
    let lock = std::fs::File::options()
        .create(true)
        .truncate(false)
        .write(true)
        .open("daemon.lock")
        .map_err(|_| start_failed("open daemon.lock", DOWN))?;
    lock.try_lock().map_err(|_| {
        start_failed(
            "lock daemon.lock (is another gateway already running?)",
            DOWN,
        )
    })?;
    if std::fs::symlink_metadata(SOCKET).is_ok_and(|m| m.file_type().is_socket()) {
        std::fs::remove_file(SOCKET)
            .map_err(|_| start_failed("remove the old socket jarvis.sock", DOWN))?;
    }
    let unix = UnixListener::bind(SOCKET)
        .map_err(|_| start_failed("bind the local socket jarvis.sock", DOWN))?;
    std::fs::set_permissions(SOCKET, std::fs::Permissions::from_mode(0o600))
        .map_err(|_| start_failed("set permissions on jarvis.sock", DOWN))?;
    let port = std::env::var("JARVIS_PORT")
        .unwrap_or_else(|_| "8765".into())
        .parse::<u16>()
        .map_err(|_| start_failed("parse JARVIS_PORT", BAD))?;
    let tcp = TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, port))
        .await
        .map_err(|_| {
            start_failed(
                &format!("bind HTTP port 127.0.0.1:{port} (is another service using it?)"),
                DOWN,
            )
        })?;
    let delay = std::env::var("JARVIS_DELETE_SECONDS")
        .unwrap_or_else(|_| "60".into())
        .parse()
        .map_err(|_| start_failed("parse JARVIS_DELETE_SECONDS", BAD))?;
    let gate = Gateway::open("jarvis.db", "gateway.db", delay).map_err(|code| {
        start_failed(
            "open the database files (check free disk space and directory permissions)",
            code,
        )
    })?;
    let loop_gate = gate.clone();
    std::thread::Builder::new()
        .name("tasks".into())
        .spawn(move || loop {
            system().sleep_ms(30_000);
            let Some(ts) = system().unix_seconds() else {
                continue;
            };
            // The loop runs in its own session so a long task, retry delay or
            // external call never holds the shared gateway lock.
            let Ok(mut guard) = loop_gate.detached() else {
                continue;
            };
            if guard.resume_tasks(ts).is_err() {
                eprintln!("Task loop unavailable")
            }
            if guard.brief_tick(ts).is_err() {
                eprintln!("Brief schedule unavailable")
            }
        })
        .map_err(|_| start_failed("start the task and brief loop", DOWN))?;
    let index_gate = gate.clone();
    std::thread::Builder::new()
        .name("indexing".into())
        .spawn(move || loop {
            system().sleep_ms(60_000);
            let Some(ts) = system().unix_seconds() else {
                continue;
            };
            let Ok(mut guard) = index_gate.detached() else {
                continue;
            };
            if guard.index_tick(ts).is_err() {
                eprintln!("Indexing loop unavailable")
            }
        })
        .map_err(|_| start_failed("start the indexing loop", DOWN))?;
    let reminder_gate = gate.clone();
    std::thread::Builder::new()
        .name("reminders".into())
        .spawn(move || loop {
            system().sleep_ms(1000);
            let Ok(mut guard) = reminder_gate.detached() else {
                continue;
            };
            let sys = system();
            let mut sink = jarvis_android::Notifications(&sys);
            if guard.db.tick(&sys, &mut sink, false, false).is_err() {
                eprintln!("Reminder loop unavailable")
            }
        })
        .map_err(|_| start_failed("start the reminder loop", DOWN))?;
    if std::env::var("SUPABASE_URL").is_ok_and(|v| !v.is_empty()) {
        let interval = std::env::var("JARVIS_SYNC_INTERVAL")
            .ok()
            .and_then(|v| v.parse::<u64>().ok())
            .unwrap_or(900)
            .clamp(60, 86400);
        std::thread::Builder::new()
            .name("sync".into())
            .spawn(move || loop {
                system().sleep_ms(interval * 1000);
                if let Some(ts) = system().unix_seconds() {
                    super::start_sync(ts);
                }
            })
            .map_err(|_| start_failed("start the sync loop", DOWN))?;
    }
    super::cloud::start().map_err(|code| start_failed("start the cloud worker", code))?;
    super::voice::start(gate.clone());
    if let Ok(token) = std::env::var("JARVIS_BOT_TOKEN") {
        let g = gate.clone();
        std::thread::Builder::new()
            .spawn(move || {
                if poll(g, Secret::new(token)).is_err() {
                    eprintln!("Telegram unavailable")
                }
            })
            .map_err(|_| start_failed("start the Telegram loop", DOWN))?;
    }
    let lan = std::env::var("JARVIS_LAN")
        .ok()
        .map(|ip| {
            ip.parse::<std::net::Ipv4Addr>()
                .map_err(|_| start_failed("parse JARVIS_LAN", BAD))
        })
        .transpose()?;
    let external = gate.clone();
    let serve_lan = async move {
        if let Some(ip) = lan {
            if !ip.is_private() {
                return Err(std::io::ErrorKind::InvalidInput.into());
            }
            let listener = TcpListener::bind((ip, port)).await?;
            let app = router(external, false).layer(axum::middleware::from_fn(block_sensitive));
            axum::serve(listener, app).await?;
        }
        Ok::<_, std::io::Error>(())
    };
    tokio::try_join!(
        serve_lan,
        axum::serve(unix, router(gate.clone(), true)).into_future(),
        axum::serve(tcp, router(gate, false)).into_future()
    )
    .map_err(|_| start_failed("run the local socket and HTTP servers", DOWN))?;
    Ok(())
}
use std::future::IntoFuture;
async fn block_sensitive(mut req: Request, next: axum::middleware::Next) -> Response {
    if req.uri().path().starts_with("/v1/vault/") || req.uri().path().starts_with("/v1/admin/") {
        req.headers_mut().remove("authorization");
    }
    next.run(req).await
}

#[cfg(test)]
mod security {
    use super::*;

    #[test]
    fn require_private_owner() {
        assert!(private_directory(12, 12, 0o700));
        assert!(!private_directory(13, 12, 0o700));
        assert!(!private_directory(12, 12, 0o750));
    }

    #[test]
    fn voice_status_command_maps_to_route() {
        let (method, path, body) = cli(&["voice", "status"]).unwrap();
        assert_eq!(method, "GET");
        assert_eq!(path, "/v1/voice/status");
        assert_eq!(body, json!({}));
    }

    #[test]
    fn disable_crash_dumps() {
        // Run in isolation because the hard limit is irreversible.
        if std::env::var_os("JARVIS_DUMP_TEST").is_none() {
            assert!(std::process::Command::new(std::env::current_exe().unwrap())
                .args(["--exact", "cli::security::disable_crash_dumps"])
                .env("JARVIS_DUMP_TEST", "1")
                .env_remove("SUPABASE_URL")
                .status()
                .unwrap()
                .success());
            return;
        }

        assert!(crate::backup::run(&["restore".into()]).is_err());
        let mut limit = libc::rlimit {
            rlim_cur: 1,
            rlim_max: 1,
        };
        unsafe {
            assert_eq!(libc::prctl(libc::PR_GET_DUMPABLE), 0);
            assert_eq!(libc::getrlimit(libc::RLIMIT_CORE, &mut limit), 0);
        }
        assert_eq!(limit.rlim_max, 0);
    }
}
