use super::*;
use argon2::{password_hash::SaltString, Argon2, PasswordHash, PasswordHasher, PasswordVerifier};

impl Gateway {
    pub(super) fn pair(&self, pin: &str, ts: i64) -> Result<Secret<String>> {
        if !(6..=12).contains(&pin.len()) || !pin.bytes().all(|b| b.is_ascii_digit()) {
            return Err(BAD);
        }
        let code = Secret::new(format!("{:016x}", u64::from_le_bytes(random()?)));
        let salt = SaltString::encode_b64(&random::<16>()?).map_err(|_| DOWN)?;
        let hash = Argon2::default()
            .hash_password(pin.as_bytes(), &salt)
            .map_err(|_| DOWN)?
            .to_string();
        if sql(self.state.execute(
            "update bot set code=?,expires=?,pin=?,failures=0,locked=0 where owner is null",
            params![digest(code.expose()), ts + 300, hash],
        ))? == 0
        {
            return Err(DENY);
        }
        Ok(code)
    }
    pub(super) fn verify_pin(&self, pin: &str, ts: i64) -> Result<bool> {
        let Some(hash) = sql(self
            .state
            .query_row(
                "select pin from bot where pin is not null and locked<=?",
                [ts],
                |r| r.get::<_, String>(0),
            )
            .optional())?
        else {
            return Ok(false);
        };
        let parsed = PasswordHash::new(&hash).map_err(|_| DOWN)?;
        if Argon2::default()
            .verify_password(pin.as_bytes(), &parsed)
            .is_ok()
        {
            sql(self.state.execute("update bot set failures=0,locked=0", []))?;
            return Ok(true);
        }
        sql(self.state.execute("update bot set alert=?1,locked=?1+(30 << min(failures,7)),failures=min(8,failures+1),grant=null",[ts]))?;
        eprintln!("Jarvis security alert. Vault PIN rejected. Access temporarily locked.");
        Ok(false)
    }
    fn queue(&self, body: Option<&str>, message: Option<i64>, due: i64, temp: bool) -> Result<()> {
        if sql(self.state.execute("insert into outbox(body,message,due,temporary) select ?,?,?,? where (select count(*) from outbox)<256",params![body,message,due,temp]))?==0{return Err(LIMIT)}
        Ok(())
    }
    /// Queue an asynchronous task result for the paired owner. No owner means
    /// no delivery; secrets are refused before the outbox is touched.
    pub(super) fn notify_owner(&self, body: &str, ts: i64) -> Result<()> {
        let owner: Option<i64> = sql(self
            .state
            .query_row("select owner from bot", [], |r| r.get(0)))?;
        if owner.is_none()
            || body.is_empty()
            || body.len() > 1024
            || body.chars().any(char::is_control)
            || store(self.db.contains_secret(body))?
            || jarvis_storage::looks_secret(body)
        {
            return Ok(());
        }
        self.queue(Some(body), None, ts, false)
    }
    fn claim(&mut self, u: &Value) -> Result<Option<i64>> {
        let Some(id) = u["update_id"]
            .as_i64()
            .filter(|id| (0..i64::MAX).contains(id))
        else {
            return Ok(None);
        };
        // Claim before calling the brain so replay cannot repeat a write.
        if sql(self
            .state
            .execute("update bot set offset=?1+1 where offset<=?1", [id]))?
            == 0
        {
            return Ok(None);
        }
        let m = &u["message"];
        let Some(chat) = m["chat"]["id"].as_i64().filter(|id| *id > 0) else {
            return Ok(None);
        };
        if m["chat"]["type"] != "private"
            || m["from"]["id"] != chat
            || !m["forward_origin"].is_null()
            || !m["via_bot"].is_null()
        {
            return Ok(None);
        }
        Ok(Some(chat))
    }
    fn update(&mut self, m: &Value, chat: i64, ts: i64) -> Result<()> {
        let Some(s) = m["text"]
            .as_str()
            .filter(|s| s.len() <= 1024 && !s.chars().any(char::is_control))
        else {
            return Ok(());
        };
        let owner: Option<i64> = sql(self
            .state
            .query_row("select owner from bot", [], |r| r.get(0)))?;
        if owner.is_none() {
            let Some(code) = s.strip_prefix("/pair ") else {
                return Ok(());
            };
            if sql(self.state.execute(
                "update bot set owner=?,code=null where owner is null and code=? and expires>? and expires<=?",
                params![chat,digest(code),ts,ts+300],
            ))? != 0
            {
                self.queue(Some("Paired."), None, ts, false)?
            }
            return Ok(());
        }
        if owner != Some(chat) || s.starts_with("/pair") {
            return Ok(());
        }
        let temp = s.starts_with("/vault");
        if (store(self.db.contains_secret(s))? || jarvis_storage::looks_secret(s)) && !temp {
            return Ok(());
        }
        let reply = if temp {
            if let Some(mid) = m["message_id"].as_i64() {
                self.queue(None, Some(mid), ts, false)?
            }
            sql(self
                .state
                .execute("insert into audit(ts,code) values(?,0)", [ts]))?;
            if let Some((label, pin)) = s.strip_prefix("/vault ").and_then(|s| s.rsplit_once(' ')) {
                if self.verify_pin(pin, ts)? && store(self.db.lookup(label))?.is_some() {
                    sql(self.state.execute(
                        "update bot set grant=?,until=?",
                        params![digest(label), ts + self.delay],
                    ))?;
                    "Confirm on the local console before this notice expires."
                } else {
                    "Access denied."
                }
            } else {
                "Use /vault LABEL PIN. Confirm locally."
            }
            .to_owned()
        } else {
            let command = match s {
                "/help" | "/start" => {
                    return self.queue(
                        Some("/status /reminders /tasks /approve ID /resume ID /cancel ID /emergency /vault /queue /help"),
                        None,
                        ts,
                        false,
                    )
                }
                _ if ["/approve ", "/resume ", "/cancel "]
                    .iter()
                    .any(|p| s.starts_with(p)) =>
                {
                    let (action, raw) = s.split_once(' ').unwrap_or_default();
                    let id = raw.trim().parse::<i64>().ok().filter(|id| *id > 0);
                    let (note, changed) = match (action, id) {
                        ("/approve", Some(id))
                            if store(self.db.task(id))?.is_some() =>
                        {
                            ("Task approved.", store(self.db.task_approve(id, ts))?)
                        }
                        ("/resume", Some(id))
                            if store(self.db.task(id))?.is_some() =>
                        {
                            ("Task resumed.", store(self.db.task_resume(id, ts))?)
                        }
                        ("/cancel", Some(id))
                            if store(self.db.task(id))?.is_some() =>
                        {
                            ("Task cancelled.", self.request_cancel(id, ts)?)
                        }
                        _ => ("Task not found.", false),
                    };
                    let body = if changed { note } else { "Not allowed in this state." };
                    return self.queue(Some(body), None, ts, false);
                }
                "/status" => "status".into(),
                "/reminders" => "list reminders".into(),
                "/nodes" => "nodes".into(),
                "/tasks" => "tasks".into(),
                "/queue" => {
                    let pending = store(self.db.listing(Listing::Questions))?;
                    if pending.is_empty() {
                        return self.queue(Some("No queued questions."), None, ts, false);
                    } else {
                        let text: String = pending.join("\n").chars().take(1024).collect();
                        if store(self.db.contains_secret(&text))?
                            || jarvis_storage::looks_secret(&text)
                        {
                            return Err(DENY);
                        }
                        return self.queue(Some(&text), None, ts, false);
                    }
                }
                "/emergency" => "emergency help".into(),
                _ if s.starts_with("/emergency ") || s.starts_with("/remind ") => s[1..].to_owned(),
                _ if s.starts_with('/') => return Ok(()),
                _ => s.to_owned(),
            };
            let (_, turn) = self.task_turn_confirmed(
                &command,
                Channel::Telegram,
                "telegram",
                "chat",
                ts,
                false,
                Some(&chat.to_string()),
            )?;
            turn.reply
        };
        let text: String = reply.chars().take(1024).collect();
        self.queue(Some(&text), None, ts, temp)
    }
}
pub(super) trait BotApi {
    fn token(&self) -> Option<&str> {
        None
    }
    fn download(&mut self, _path: &str) -> Option<Vec<u8>> {
        None
    }
    fn upload(&mut self, _chat: i64, _note: &[u8]) {}

    fn call(&mut self, method: &str, body: &Value) -> std::result::Result<Value, i64>;
}
struct Telegram {
    agent: ureq::Agent,
    token: Secret<String>,
    origin: String,
}
impl BotApi for Telegram {
    fn token(&self) -> Option<&str> {
        Some(self.token.expose())
    }
    fn download(&mut self, path: &str) -> Option<Vec<u8>> {
        if !path.starts_with("voice/")
            || path.contains("..")
            || !path
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || b"_./-".contains(&c))
        {
            return None;
        }
        let mut response = self
            .agent
            .get(format!(
                "{}/file/bot{}/{}",
                self.origin,
                self.token.expose(),
                path
            ))
            .call()
            .ok()?;
        if !response.status().is_success() {
            return None;
        }
        response
            .body_mut()
            .with_config()
            .limit(2_000_000)
            .read_to_vec()
            .ok()
    }
    fn upload(&mut self, chat: i64, note: &[u8]) {
        let boundary = "jarvisAudioBoundary";
        let mut body=format!("--{boundary}\r\nContent-Disposition: form-data; name=\"chat_id\"\r\n\r\n{chat}\r\n--{boundary}\r\nContent-Disposition: form-data; name=\"voice\"; filename=\"reply.ogg\"\r\nContent-Type: audio/ogg\r\n\r\n").into_bytes();
        body.extend_from_slice(note);
        body.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());
        let _ = self
            .agent
            .post(format!(
                "{}/bot{}/sendVoice",
                self.origin,
                self.token.expose()
            ))
            .header(
                "Content-Type",
                format!("multipart/form-data; boundary={boundary}"),
            )
            .send(body);
    }

    fn call(&mut self, method: &str, body: &Value) -> std::result::Result<Value, i64> {
        let url = format!("{}/bot{}/{}", self.origin, self.token.expose(), method);
        let data = self
            .agent
            .post(url)
            .header("Content-Type", "application/json")
            .send(body.to_string())
            .map_err(|_| 0)?
            .body_mut()
            .with_config()
            .limit(262144)
            .read_to_vec()
            .map_err(|_| 0)?;
        let mut response: Value = serde_json::from_slice(&data).map_err(|_| 0)?;
        if response["ok"] != true {
            return Err(response["parameters"]["retry_after"].as_i64().unwrap_or(0));
        }
        Ok(response["result"].take())
    }
}
pub(super) fn step(g: &Shared, api: &mut impl BotApi, clock: &impl Clock) -> Result<i64> {
    let ts = clock.unix_seconds().ok_or(DOWN)?;
    let (offset, wait, next) = {
        // Each block takes a detached session when the store is file-backed, so
        // no shared gateway lock is held across Telegram network calls.
        let gate = g.session()?;
        if let Some(token) = api.token() {
            if store(gate.db.contains_secret(token))? {
                return Err(DENY);
            }
        }
        let (offset, owner): (i64, Option<i64>) =
            sql(gate
                .state
                .query_row("select offset,owner from bot", [], |r| {
                    Ok((r.get(0)?, r.get(1)?))
                }))?;
        let next = sql(gate
            .state
            .query_row(
                "select id,body,message,due,temporary,tries from outbox order by due,id limit 1",
                [],
                |r| {
                    Ok((
                        r.get::<_, i64>(0)?,
                        r.get::<_, Option<String>>(1)?,
                        r.get::<_, Option<i64>>(2)?,
                        r.get::<_, i64>(3)?,
                        r.get::<_, bool>(4)?,
                        r.get::<_, i64>(5)?,
                    ))
                },
            )
            .optional())?;
        let wait = next.as_ref().map_or(50, |n| (n.3 - ts).clamp(0, 50));
        let pending = if let Some((id, text, mid, _, temp, tries)) = next.filter(|_| wait == 0) {
            let chat = owner.ok_or(DOWN)?;
            let (method, body) = if let Some(mid) = mid {
                ("deleteMessage", json!({"chat_id":chat,"message_id":mid}))
            } else {
                let text = text.ok_or(DOWN)?;
                if store(gate.db.contains_secret(&text))? || jarvis_storage::looks_secret(&text) {
                    sql(gate.state.execute("delete from outbox where id=?", [id]))?;
                    return Ok(0);
                }
                (
                    "sendMessage",
                    json!({"chat_id":chat,"text":text,"link_preview_options":{"is_disabled":true}}),
                )
            };
            Some((id, method, body, temp, tries))
        } else {
            None
        };
        (offset, wait, pending)
    };
    if let Some((id, method, body, temp, tries)) = next {
        let result = api.call(method, &body);
        let ts = clock.unix_seconds().ok_or(DOWN)?;
        let gate = g.session()?;
        match result {
            Ok(v) if temp => {
                let mid = v["message_id"].as_i64().ok_or(DOWN)?;
                sql(gate.state.execute(
                    "update outbox set message=?,body=null,temporary=0,due=?,tries=0 where id=?",
                    params![mid, ts + gate.delay, id],
                ))?;
            }
            Err(after) if tries < 8 => {
                let delay = after.clamp(0, 86400).max(1 << tries);
                sql(gate.state.execute(
                    "update outbox set due=?,tries=tries+1 where id=?",
                    params![ts + delay, id],
                ))?;
                return Ok(after.clamp(0, 86400));
            }
            _ => {
                sql(gate.state.execute("delete from outbox where id=?", [id]))?;
            }
        }
    } else {
        let result = match api.call(
            "getUpdates",
            &json!({"offset":offset,"timeout":wait,"limit":8,"allowed_updates":["message"]}),
        ) {
            Ok(v) => v,
            Err(n) if n > 0 => return Ok(n.min(86400)),
            _ => return Err(DOWN),
        };
        let ts = clock.unix_seconds().ok_or(DOWN)?;
        for u in result.as_array().ok_or(DOWN)?.iter().take(8) {
            let mut gate = g.session()?;
            let Some(chat) = gate.claim(u)? else { continue };
            let m = &u["message"];
            let v = &m["voice"];
            if v.is_null() {
                gate.update(m, chat, ts)?;
                continue;
            }
            let owner: Option<i64> = sql(gate
                .state
                .query_row("select owner from bot", [], |r| r.get(0)))?;
            if owner != Some(chat) || !v["duration"].as_u64().is_some_and(|d| d <= 30) {
                continue;
            }
            let Some(id) = v["file_id"].as_str().filter(|s| s.len() <= 512) else {
                continue;
            };
            if store(gate.db.contains_secret(id))? {
                continue;
            }
            drop(gate);
            let (text, note) = voice_note(g, api, id, chat)
                .unwrap_or_else(|| ("Voice unavailable. Please send text.".into(), None));
            let gate = g.session()?;
            if store(gate.db.contains_secret(&text))? || jarvis_storage::looks_secret(&text) {
                continue;
            }
            gate.queue(Some(&text), None, ts, false)?;
            drop(gate);
            if let Some(data) = note {
                api.upload(chat, &data)
            }
        }
    }
    Ok(0)
}
pub fn poll(g: Shared, token: Secret<String>) -> Result<()> {
    if token.expose().is_empty()
        || !token
            .expose()
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b":_-".contains(&b))
    {
        return Err(BAD);
    }
    // Explicit ring selection for the target RAM and build budget.
    #[allow(deprecated)]
    let _ = rustls::crypto::ring::default_provider().install_default();
    let agent = ureq::Agent::config_builder()
        .proxy(None)
        .max_redirects(0)
        .http_status_as_error(false)
        .timeout_global(Some(Duration::from_secs(65)))
        .build()
        .into();
    let mut api = Telegram {
        agent,
        token,
        origin: "https://api.telegram.org".into(),
    };
    let mut retry = 1;
    loop {
        let delay = match step(&g, &mut api, &system()) {
            Ok(n) => {
                retry = 1;
                n
            }
            Err(_) => {
                retry = (retry * 2).min(120);
                retry
            }
        };
        if delay > 0 {
            system().sleep_ms(delay as u64 * 1000)
        }
    }
}

#[tokio::test]
async fn bot_http() {
    use axum::{extract::Path, routing::post};
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let origin = format!("http://{}", listener.local_addr().unwrap());
    let app=Router::new().route("/botfixture/{method}",post(|Path(method):Path<String>,Json(v):Json<Value>|async move{
 match method.as_str(){
 "getUpdates" if v["timeout"]==50 && v["offset"]==0=>
 Json(json!({"ok":true,"result":[{"update_id":17,"message":{"chat":{"id":9,"type":"private"},"from":{"id":9},"text":"calculate 9 / 3"}}]})).into_response(),
 "sendMessage" if v["chat_id"]==9 && v["text"].as_str().is_some_and(|s|s.contains('3'))=>
 (LIMIT,Json(json!({"ok":false,"parameters":{"retry_after":23}}))).into_response(),
 _=>BAD.into_response()
 }
 }));
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    tokio::task::spawn_blocking(move || {
        let mut api = Telegram {
            agent: ureq::Agent::config_builder()
                .proxy(None)
                .http_status_as_error(false)
                .timeout_global(Some(Duration::from_secs(3)))
                .build()
                .into(),
            token: Secret::new("fixture".into()),
            origin,
        };
        let g = Gateway::open(":memory:", ":memory:", 30).unwrap();
        g.lock()
            .unwrap()
            .state
            .execute("update bot set owner=9", [])
            .unwrap();
        let clock = jarvis_core::Fake::default();
        assert_eq!(step(&g, &mut api, &clock), Ok(0));
        assert_eq!(step(&g, &mut api, &clock), Ok(23));
        g.lock()
            .unwrap()
            .db
            .put_item("bot", &Secret::new(b"fixture".to_vec()), 1)
            .unwrap();
        assert_eq!(step(&g, &mut api, &clock), Err(DENY));
    })
    .await
    .unwrap();
    server.abort()
}

fn voice_note(
    g: &Shared,
    api: &mut impl BotApi,
    id: &str,
    chat: i64,
) -> Option<(String, Option<Vec<u8>>)> {
    let model = std::env::var("WHISPER_MODEL").ok()?;
    let file = api.call("getFile", &json!({"file_id":id})).ok()?;
    if file["file_size"].as_u64()? > 2_000_000 {
        return None;
    }
    let note = api.download(file["file_path"].as_str()?)?;
    let p = jarvis_voice::decode(&note).ok()?;
    voice::remote(
        g,
        &p,
        model,
        std::env::var("JARVIS_VOICE_REPLY").as_deref() == Ok("1"),
        Some(chat.to_string()),
    )
    .ok()
}
