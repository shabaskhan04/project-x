use base64::prelude::*;
use jarvis_core::{Clock, Fs, Secret, System};
use jarvis_storage::{sync::*, Error, Result, Store};
use serde_json::{json, Value};
use std::time::Duration;
fn env(name: &str) -> Result<String> {
    std::env::var(name)
        .ok()
        .filter(|s| !s.is_empty() && s.len() < 8192)
        .ok_or(Error::Invalid)
}
fn field<'a>(v: &'a Value, k: &str) -> Result<&'a str> {
    v[k].as_str().ok_or(Error::Invalid)
}
fn num(v: &Value, k: &str) -> Result<i64> {
    v[k].as_i64().ok_or(Error::Invalid)
}
fn decode(v: &Value, k: &str) -> Result<Vec<u8>> {
    BASE64_STANDARD
        .decode(field(v, k)?)
        .map_err(|_| Error::Invalid)
}
fn uuid(s: &str) -> bool {
    s.len() == 36
        && s.bytes().enumerate().all(|(i, b)| {
            if matches!(i, 8 | 13 | 18 | 23) {
                b == b'-'
            } else {
                b.is_ascii_hexdigit()
            }
        })
}
fn binary(row: &Value, name: &str) -> Result<Vec<u8>> {
    let hex = field(row, name)?
        .strip_prefix(r"\x")
        .ok_or(Error::Invalid)?;
    if hex.len() > 4096 || !hex.len().is_multiple_of(2) {
        return Err(Error::Invalid);
    }
    let mut bytes = vec![0; hex.len() / 2];
    faster_hex::hex_decode(hex.as_bytes(), &mut bytes).map_err(|_| Error::Invalid)?;
    Ok(bytes)
}
struct Api {
    owner: String,
    clock: System,
    agent: ureq::Agent,
    url: String,
    device: String,
    anon: Secret<String>,
    jwt: Secret<String>,
}
impl Api {
    fn connect() -> Result<Self> {
        let url = env("SUPABASE_URL")?;
        let device = env("JARVIS_DEVICE")?;
        if !(url.starts_with("https://") || url == "http://127.0.0.1:54321") || !uuid(&device) {
            return Err(Error::Invalid);
        }
        #[allow(deprecated)]
        let _ = rustls::crypto::ring::default_provider().install_default();
        let mut api = Self {
            owner: String::new(),
            clock: System::new(Default::default()),
            agent: ureq::Agent::config_builder()
                .proxy(None)
                .max_redirects(0)
                .timeout_global(Some(Duration::from_secs(30)))
                .build()
                .into(),
            url,
            device,
            anon: Secret::new(env("SUPABASE_ANON_KEY")?),
            jwt: Secret::new(env("SUPABASE_TOKEN")?),
        };
        api.owner = api
            .request("rpc/backup_owner", Some(json!({})), false)?
            .as_str()
            .filter(|s| uuid(s))
            .ok_or(Error::Invalid)?
            .into();
        Ok(api)
    }
    fn object(&self, id: &str) -> String {
        format!(
            "{}/storage/v1/object/jarvis/{}/{}/{}",
            self.url, self.owner, self.device, id
        )
    }
    fn request(&self, path: &str, body: Option<Value>, merge: bool) -> Result<Value> {
        let url = format!("{}/rest/v1/{path}", self.url);
        let auth = format!("Bearer {}", self.jwt.expose());
        let mut response = if let Some(body) = body {
            self.agent
                .post(url)
                .header("apikey", self.anon.expose())
                .header("Authorization", &auth)
                .header("Content-Type", "application/json")
                .header(
                    "Prefer",
                    if merge {
                        "resolution=merge-duplicates"
                    } else {
                        "resolution=ignore-duplicates"
                    },
                )
                .send(body.to_string().as_bytes())
        } else {
            self.agent
                .get(url)
                .header("apikey", self.anon.expose())
                .header("Authorization", &auth)
                .call()
        }
        .map_err(|_| Error::Unavailable)?;
        let bytes = response
            .body_mut()
            .with_config()
            .limit(12 * 1024 * 1024)
            .read_to_vec()
            .map_err(|_| Error::Unavailable)?;
        if bytes.is_empty() {
            return Ok(Value::Null);
        }
        serde_json::from_slice(&bytes).map_err(|_| Error::Corrupt)
    }
    fn rows(&self, table: &str, query: &str) -> Result<Vec<Value>> {
        let result = self.request(
            &format!("{table}?device_id=eq.{}&{query}", self.device),
            None,
            false,
        )?;
        match result {
            Value::Array(a) => Ok(a),
            _ => Err(Error::Invalid),
        }
    }
    fn post(&self, table: &str, value: Value) -> Result<()> {
        self.request(
            table,
            Some(value),
            matches!(table, "devices" | "heartbeats" | "web_search"),
        )?;
        Ok(())
    }
    fn poll(&self, key: &Key) -> Result<bool> {
        let mut snapshot = false;
        for mail in self.rows("commands", "state=eq.pending&order=created_at&limit=32")? {
            let id = field(&mail, "id")?;
            let action = decode(&mail["args"], "cmd_enc")
                .and_then(|b| command(key, id, &b, &decode(&mail, "sig")?));
            if self.request(
                "rpc/claim_mail",
                Some(json!({"device":self.device,"mail":id})),
                false,
            )? == true
            {
                let outcome = match action {
                    Ok(Command::Snapshot) => {
                        snapshot = true;
                        "accepted"
                    }
                    Ok(Command::Status) => "online",
                    Err(_) => "rejected",
                };
                self.post(
                    "rpc/finish_mail",
                    json!({"device":self.device,"mail":id,"outcome":outcome}),
                )?;
            }
        }
        Ok(snapshot)
    }
}
impl Remote for Api {
    fn put(&mut self, id: &str, data: &[u8]) -> Result<()> {
        let url = self.object(id);
        let auth = format!("Bearer {}", self.jwt.expose());
        if self
            .agent
            .head(&url)
            .header("apikey", self.anon.expose())
            .header("Authorization", &auth)
            .call()
            .is_ok()
        {
            return Ok(());
        }
        self.agent
            .post(url)
            .header("apikey", self.anon.expose())
            .header("Authorization", &auth)
            .header("Content-Type", "application/octet-stream")
            .send(data)
            .map_err(|_| Error::Unavailable)?;
        self.clock.sleep_ms(data.len() as u64 / 256);
        Ok(())
    }
    fn get(&mut self, id: &str) -> Result<Vec<u8>> {
        self.agent
            .get(self.object(id))
            .header("apikey", self.anon.expose())
            .header("Authorization", format!("Bearer {}", self.jwt.expose()))
            .call()
            .map_err(|_| Error::Unavailable)?
            .body_mut()
            .with_config()
            .limit(9000000)
            .read_to_vec()
            .map_err(|_| Error::Unavailable)
    }
    fn append(&mut self, ops: &[Op]) -> Result<()> {
        let mut rows = Vec::new();
        for o in ops {
            let (nonce, payload) = o.encrypted.split_at_checked(24).ok_or(Error::Invalid)?;
            rows.push(json!({"device_id":self.device,"seq":o.seq,"ts":o.ts,"tbl":o.table,"pk":o.pk,"op":o.action,
 "nonce":format!(r"\x{}",faster_hex::hex_string(nonce)),"payload":format!(r"\x{}",faster_hex::hex_string(payload))}));
        }
        self.post("oplog_remote", Value::Array(rows))?;
        self.clock.sleep_ms(100);
        Ok(())
    }
    fn read(&mut self, after: i64, through: i64) -> Result<Vec<Op>> {
        self.rows(
            "oplog_remote",
            &format!("seq=gt.{after}&seq=lte.{through}&order=seq&limit=64"),
        )?
        .iter()
        .map(|r| {
            Ok(Op {
                seq: num(r, "seq")?,
                ts: num(r, "ts")?,
                table: field(r, "tbl")?.into(),
                pk: field(r, "pk")?.into(),
                action: field(r, "op")?.into(),
                encrypted: [binary(r, "nonce")?, binary(r, "payload")?].concat(),
            })
        })
        .collect()
    }
    fn publish(&mut self, id: &str, digest: &str, full: bool) -> Result<()> {
        self.post(
            "snapshots",
            json!({"device_id":self.device,"sha256":digest,"full_snapshot":full,"blob_path":id}),
        )
    }
    fn latest(&mut self, full: bool) -> Result<Option<(String, String)>> {
        let filter = if full { "full_snapshot=eq.true&" } else { "" };
        self.rows("snapshots", &format!("{filter}order=revision.desc&limit=1"))?
            .first()
            .map(|v| Ok((field(v, "blob_path")?.into(), field(v, "sha256")?.into())))
            .transpose()
    }
}
pub fn run(args: &[String]) -> Result<()> {
    System::protect_process().map_err(|_| Error::Unavailable)?;
    if args == ["sync", "setup"] {
        return setup();
    }
    let settings = Settings::load(&System::new(Default::default()))?;
    let mut api = Api::connect()?;
    let pass = Secret::new(env("JARVIS_RECOVERY")?);
    let key = derive(pass.expose().as_bytes(), &api.device)?;
    match args {
        [mode] if mode == "drill" => {
            if api.latest(false)?.is_some() {
                return Err(Error::Invalid);
            }
            api.post("devices", json!({"device_id":api.device,"name":"drill"}))?;
            drill(&mut api, &key)
        }
        [mode, id, action] if mode == "mail" && uuid(id) => {
            let signing = Secret::new(env("JARVIS_MAIL_KEY")?);
            let (body, sig) = sign_command(
                &derive(signing.expose().as_bytes(), &api.device)?,
                id,
                action,
            )?;
            api.post("commands",json!({"device_id":api.device,"id":id,"args":{"cmd_enc":BASE64_STANDARD.encode(body)},"sig":BASE64_STANDARD.encode(sig)}))
        }
        [mode, path] if mode == "restore" => {
            let mut db = Store::open(path)?;
            let net = System::new(Default::default());
            let model = env("JARVIS_EMBED_MODEL").ok();
            let embed = jarvis_storage::retrieval::HttpEmbedder {
                net: &net,
                port: 8081,
                model: model.as_deref().unwrap_or_default(),
            };
            restore(&mut db, &mut api, &key, model.as_ref().map(|_| &embed as _))
        }
        [mode, path] if matches!(mode.as_str(), "sync" | "snapshot") => {
            let mut db = Store::open(path)?;
            api.post("devices", json!({"device_id":api.device,"name":"primary"}))?;
            api.post("heartbeats", json!({"device_id":api.device,"ts":"now"}))?;
            let mut full = mode == "snapshot"
                || api.request(
                    "rpc/snapshot_due",
                    Some(json!({"device":api.device})),
                    false,
                )? == true;
            if let Ok(secret) = env("JARVIS_MAIL_KEY") {
                let secret = Secret::new(secret);
                let signing = derive(secret.expose().as_bytes(), &api.device)?;
                if mode == "sync" && api.rows("commands", "state=eq.pending&limit=1")?.is_empty() {
                    let _ = api.wait_for_mail();
                }
                full |= api.poll(&signing)?;
            }
            if full
                && cfg!(target_os = "android")
                && !api
                    .clock
                    .read("/sys/class/power_supply/battery/status")
                    .is_ok_and(|s| matches!(s.trim_ascii(), b"Charging" | b"Full"))
            {
                return Err(Error::Unavailable);
            }

            backup(&mut db, &mut api, &key, full)?;
            if !settings.tables.is_empty() {
                api.post(
                    "rpc/replace_search",
                    json!({"device":api.device,"entries":public_search(&db,&settings.tables)?}),
                )?;
            } else {
                api.post("rpc/clear_search", json!({"device":api.device}))?;
            }
            Ok(())
        }
        _ => Err(Error::Invalid),
    }
}

fn setup() -> Result<()> {
    use std::io::{IsTerminal, Read, Write};
    let mut terminal = std::io::stdout();
    if !terminal.is_terminal() || !std::io::stdin().is_terminal() {
        return Err(Error::Invalid);
    }
    let mut random = Secret::new([0u8; 32]);
    getrandom::fill(random.expose_mut()).map_err(|_| Error::Unavailable)?;
    let recovery = Secret::new(BASE64_URL_SAFE_NO_PAD.encode(random.expose()));
    writeln!(
        terminal,
        "Save this recovery key offline. It will appear once.\n{}\nType SAVED to confirm.",
        recovery.expose()
    )
    .map_err(|_| Error::Unavailable)?;
    terminal.flush().map_err(|_| Error::Unavailable)?;
    let mut answer = [0; 6];
    std::io::stdin()
        .read_exact(&mut answer)
        .map_err(|_| Error::Invalid)?;
    if &answer != b"SAVED\n" {
        return Err(Error::Invalid);
    }
    Ok(())
}

#[derive(Default)]
struct Settings {
    tables: Vec<String>,
    plaintext: bool,
}
impl Settings {
    fn load(fs: &dyn Fs) -> Result<Self> {
        let Some(path) = std::env::var_os("JARVIS_CONFIG") else {
            return Ok(Self::default());
        };
        let data = Secret::new(
            fs.read(path.to_str().ok_or(Error::Invalid)?)
                .map_err(|_| Error::Unavailable)?,
        );
        let cfg: toml::Table =
            toml::from_str(std::str::from_utf8(data.expose()).map_err(|_| Error::Invalid)?)
                .map_err(|_| Error::Invalid)?;
        Self::parse(&cfg)
    }
    fn parse(cfg: &toml::Table) -> Result<Self> {
        let Some(sync) = cfg.get("sync") else {
            return Ok(Self::default());
        };
        let table = sync.as_table().ok_or(Error::Invalid)?;
        let mut settings = Self::default();
        if let Some(enabled) = table.get("enabled") {
            if !enabled.as_bool().ok_or(Error::Invalid)? {
                return Err(Error::Unavailable);
            }
        }
        if let Some(flag) = table.get("encrypt") {
            settings.plaintext = !flag.as_bool().ok_or(Error::Invalid)?;
        }
        if let Some(names) = table.get("plaintext_tables") {
            for name in names.as_array().ok_or(Error::Invalid)? {
                match name.as_str() {
                    Some(s @ ("chunks" | "pack_entries")) => settings.tables.push(s.into()),
                    _ => return Err(Error::Invalid),
                }
            }
        }
        if settings.plaintext && settings.tables.is_empty() {
            settings.tables.push("pack_entries".into())
        }
        Ok(settings)
    }
}
pub fn plaintext_warning() -> bool {
    Settings::load(&System::new(Default::default()))
        .is_ok_and(|s| s.plaintext || !s.tables.is_empty())
}
#[test]
fn mirror_rejects_private_tables() {
    let cfg: toml::Table = toml::from_str("[sync]\nplaintext_tables=['vault']").unwrap();
    assert!(Settings::parse(&cfg).is_err());
}

// Notifications only wake the authenticated poll. Never execute event contents.
impl Api {
    fn wait_for_mail(&self) -> Result<()> {
        use std::net::{TcpStream, ToSocketAddrs};
        use tungstenite::{protocol::WebSocketConfig, Message};
        let uri = self.url.parse::<hyper::Uri>().map_err(|_| Error::Invalid)?;
        let host = uri.host().ok_or(Error::Invalid)?;
        let port = uri.port_u16().unwrap_or(443);
        let address = (host, port)
            .to_socket_addrs()
            .map_err(|_| Error::Unavailable)?
            .next()
            .ok_or(Error::Unavailable)?;
        let timeout = Duration::from_secs(5);
        let socket =
            TcpStream::connect_timeout(&address, timeout).map_err(|_| Error::Unavailable)?;
        socket
            .set_read_timeout(Some(timeout))
            .map_err(|_| Error::Unavailable)?;
        socket
            .set_write_timeout(Some(timeout))
            .map_err(|_| Error::Unavailable)?;
        let endpoint = format!(
            "{}/realtime/v1/websocket?apikey={}&vsn=1.0.0",
            self.url.replacen("http", "ws", 1),
            self.anon.expose()
        );
        let config = WebSocketConfig::default()
            .max_message_size(Some(65536))
            .max_frame_size(Some(65536));
        let (mut ws, _) = tungstenite::client_tls_with_config(endpoint, socket, Some(config), None)
            .map_err(|_| Error::Unavailable)?;
        let join = json!({"topic":"realtime:jarvis","event":"phx_join","ref":"1","payload":{"access_token":self.jwt.expose(),"config":{"postgres_changes":[{"event":"INSERT","schema":"public","table":"commands","filter":format!("device_id=eq.{}",self.device)}]}}});
        ws.send(Message::text(join.to_string()))
            .map_err(|_| Error::Unavailable)?;
        for _ in 0..6 {
            let message = ws.read().map_err(|_| Error::Unavailable)?;
            if let Message::Text(text) = message {
                let value: Value = serde_json::from_str(&text).map_err(|_| Error::Invalid)?;
                if value["event"] == "postgres_changes" {
                    return Ok(());
                }
            }
        }
        Err(Error::Unavailable)
    }
}
