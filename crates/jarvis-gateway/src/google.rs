//! Narrow Google application adapters backed by the official REST APIs and
//! the shared Google account manager. Every call uses one explicitly selected
//! account and the minimum scope for the action. Tokens never leave this
//! module. Writes are executed only from an owner-approved, argument-bound
//! task and are read back before the task is marked done.
//!
//! A loopback fixture base is accepted only in tests or through the explicit
//! `JARVIS_GOOGLE_API_BASE` owner setting. Production defaults to HTTPS.

use super::*;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine;
use rusqlite::Connection;
use std::time::Duration;

const CAL: &str = "https://www.googleapis.com/auth/calendar";
const GMAIL_R: &str = "https://www.googleapis.com/auth/gmail.readonly";
const GMAIL_M: &str = "https://www.googleapis.com/auth/gmail.modify";
const DRIVE_R: &str = "https://www.googleapis.com/auth/drive.readonly";
const DRIVE_F: &str = "https://www.googleapis.com/auth/drive.file";
const DOCS: &str = "https://www.googleapis.com/auth/documents";
const SHEETS: &str = "https://www.googleapis.com/auth/spreadsheets";
const TASKS: &str = "https://www.googleapis.com/auth/tasks";
const CONTACTS: &str = "https://www.googleapis.com/auth/contacts.readonly";
const SLIDES: &str = "https://www.googleapis.com/auth/presentations";

/// action, required scope, write flag.
pub const ACTIONS: &[(&str, &str, bool)] = &[
    ("calendar.list", CAL, false),
    ("calendar.freebusy", CAL, false),
    ("calendar.create", CAL, true),
    ("calendar.update", CAL, true),
    ("calendar.delete", CAL, true),
    ("gmail.search", GMAIL_R, false),
    ("gmail.get", GMAIL_R, false),
    ("gmail.draft", GMAIL_M, true),
    ("gmail.reply", GMAIL_M, true),
    ("gmail.send", GMAIL_M, true),
    ("drive.search", DRIVE_R, false),
    ("drive.get", DRIVE_R, false),
    ("drive.read", DRIVE_R, false),
    ("drive.create", DRIVE_F, true),
    ("docs.get", DOCS, false),
    ("docs.update", DOCS, true),
    ("sheets.get", SHEETS, false),
    ("sheets.update", SHEETS, true),
    ("sheets.append", SHEETS, true),
    ("tasks.list", TASKS, false),
    ("tasks.create", TASKS, true),
    ("tasks.complete", TASKS, true),
    ("contacts.search", CONTACTS, false),
    ("slides.get", SLIDES, false),
    ("slides.update", SLIDES, true),
];

pub fn action_meta(action: &str) -> Option<(&'static str, bool)> {
    ACTIONS
        .iter()
        .find(|(name, _, _)| *name == action)
        .map(|(_, scope, write)| (*scope, *write))
}

pub fn is_write(action: &str) -> bool {
    action_meta(action).is_some_and(|(_, write)| write)
}

fn enc(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || b"-._~".contains(&b) {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

fn text(args: &Value, key: &str, max: usize) -> Result<String> {
    args[key]
        .as_str()
        .filter(|s| {
            !s.trim().is_empty()
                && s.len() <= max
                && !s
                    .chars()
                    .any(|c| c.is_control() && !matches!(c, '\n' | '\r' | '\t'))
        })
        .map(String::from)
        .ok_or(BAD)
}

fn opt_text(args: &Value, key: &str, max: usize) -> Result<Option<String>> {
    match args.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(v) => v
            .as_str()
            .filter(|s| s.len() <= max && !s.chars().any(char::is_control))
            .map(|s| Some(s.to_string()))
            .ok_or(BAD),
    }
}

fn id(args: &Value, key: &str) -> Result<String> {
    let s = text(args, key, 256)?;
    if !s
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || b"_-@.:".contains(&b))
    {
        return Err(BAD);
    }
    Ok(s)
}

fn base_url() -> String {
    std::env::var("JARVIS_GOOGLE_API_BASE")
        .ok()
        .filter(|s| !s.is_empty() && s.len() <= 512 && !s.chars().any(char::is_control))
        .unwrap_or_else(|| "https://www.googleapis.com".into())
}

fn valid_base(base: &str, allow_loopback: bool) -> bool {
    if base.starts_with("https://") {
        return true;
    }
    allow_loopback && crate::cloud::valid_endpoint(base)
}

fn scrub(v: &mut Value) {
    match v {
        Value::Object(map) => {
            map.retain(|k, _| {
                !matches!(
                    k.to_ascii_lowercase().as_str(),
                    "access_token" | "refresh_token" | "id_token" | "authorization"
                )
            });
            for (_, value) in map.iter_mut() {
                scrub(value);
            }
        }
        Value::Array(items) => {
            for item in items {
                scrub(item);
            }
        }
        _ => {}
    }
}

fn request(
    base: &str,
    method: &str,
    path: &str,
    token: &Secret<String>,
    body: Option<&Value>,
    timeout: Duration,
) -> Result<Value> {
    let url = format!("{}{}", base.trim_end_matches('/'), path);
    if !valid_base(base, true) || !crate::cloud::valid_endpoint(&url) {
        return Err(BAD);
    }
    let agent = crate::cloud::agent(timeout);
    let auth = format!("Bearer {}", token.expose());
    let payload = body.map(|b| b.to_string()).unwrap_or_default();
    let mut res = match method {
        "GET" => agent
            .get(&url)
            .header("authorization", &auth)
            .header("accept", "application/json")
            .call(),
        "DELETE" => agent
            .delete(&url)
            .header("authorization", &auth)
            .header("accept", "application/json")
            .call(),
        "POST" => agent
            .post(&url)
            .header("authorization", &auth)
            .header("accept", "application/json")
            .header("content-type", "application/json")
            .send(payload.as_bytes()),
        "PUT" => agent
            .put(&url)
            .header("authorization", &auth)
            .header("accept", "application/json")
            .header("content-type", "application/json")
            .send(payload.as_bytes()),
        "PATCH" => agent
            .patch(&url)
            .header("authorization", &auth)
            .header("accept", "application/json")
            .header("content-type", "application/json")
            .send(payload.as_bytes()),
        _ => return Err(BAD),
    }
    .map_err(|_| DOWN)?;
    let status = res.status().as_u16();
    let bytes = res
        .body_mut()
        .with_config()
        .limit(1024 * 1024)
        .read_to_vec()
        .map_err(|_| DOWN)?;
    match status {
        200 | 201 | 204 => {
            if bytes.is_empty() {
                return Ok(json!({}));
            }
            let mut v: Value = serde_json::from_slice(&bytes).map_err(|_| DOWN)?;
            scrub(&mut v);
            Ok(v)
        }
        401 | 403 => Err(DENY),
        404 => Err(MISS),
        429 => Err(LIMIT),
        _ => Err(DOWN),
    }
}

fn calendar_path(calendar: &str, suffix: &str) -> String {
    format!("/calendar/v3/calendars/{}/events{}", enc(calendar), suffix)
}

fn event_body(args: &Value, key: Option<&str>) -> Result<Value> {
    let title = text(args, "title", 512)?;
    let start = text(args, "start", 64)?;
    let end = text(args, "end", 64)?;
    if start.parse::<jiff::Timestamp>().is_err() || end.parse::<jiff::Timestamp>().is_err() {
        return Err(BAD);
    }
    let tz = opt_text(args, "time_zone", 64)?.unwrap_or_else(|| "UTC".into());
    let mut body = json!({
        "summary": title,
        "start": {"dateTime": start, "timeZone": tz},
        "end": {"dateTime": end, "timeZone": tz}
    });
    if let Some(attendees) = args.get("attendees") {
        let list = attendees.as_array().ok_or(BAD)?;
        if list.len() > 32 {
            return Err(BAD);
        }
        let mut out = vec![];
        for a in list {
            let email = a
                .as_str()
                .filter(|e| e.len() <= 254 && e.contains('@') && !e.chars().any(char::is_control))
                .ok_or(BAD)?;
            out.push(json!({"email": email}));
        }
        body["attendees"] = json!(out);
    }
    if let Some(key) = key {
        body["extendedProperties"] = json!({"private": {"jarvisTaskId": key}});
    }
    Ok(body)
}

fn calendar_duplicate(
    base: &str,
    token: &Secret<String>,
    calendar: &str,
    key: &str,
) -> Result<Option<Value>> {
    let path = calendar_path(
        calendar,
        &format!(
            "?singleEvents=true&maxResults=1&privateExtendedProperty={}",
            enc(&format!("jarvisTaskId={key}"))
        ),
    );
    let data = request(base, "GET", &path, token, None, Duration::from_secs(10))?;
    Ok(data["items"]
        .as_array()
        .and_then(|items| items.first())
        .cloned())
}

fn read_event(base: &str, token: &Secret<String>, calendar: &str, event: &str) -> Result<Value> {
    request(
        base,
        "GET",
        &calendar_path(calendar, &format!("/{}", enc(event))),
        token,
        None,
        Duration::from_secs(10),
    )
}

/// True when a non-cancelled event overlaps the requested interval. An
/// existing event with `exclude` (the event being updated) is ignored. This is
/// a pre-write guard; the approval already binds the exact calendar, account,
/// start, end, time zone, attendees and invitation behavior.
fn calendar_overlap(
    base: &str,
    token: &Secret<String>,
    calendar: &str,
    start: &str,
    end: &str,
    exclude: Option<&str>,
) -> Result<bool> {
    let start_sec = start
        .parse::<jiff::Timestamp>()
        .map_err(|_| BAD)?
        .as_second();
    let end_sec = end.parse::<jiff::Timestamp>().map_err(|_| BAD)?.as_second();
    if end_sec <= start_sec {
        return Err(BAD);
    }
    let path = calendar_path(
        calendar,
        &format!(
            "?singleEvents=true&maxResults=100&timeMin={}&timeMax={}",
            enc(start),
            enc(end)
        ),
    );
    let data = request(base, "GET", &path, token, None, Duration::from_secs(10))?;
    if let Some(items) = data["items"].as_array() {
        for item in items {
            if item["status"].as_str() == Some("cancelled")
                || item["transparency"].as_str() == Some("transparent")
                || exclude.is_some_and(|id| item["id"].as_str() == Some(id))
            {
                continue;
            }
            let parse = |node: &Value| -> Result<i64> {
                node["dateTime"]
                    .as_str()
                    .or_else(|| node["date"].as_str())
                    .ok_or(BAD)?
                    .parse::<jiff::Timestamp>()
                    .map(|t| t.as_second())
                    .map_err(|_| BAD)
            };
            let s = parse(&item["start"])?;
            let e = parse(&item["end"])?;
            if s < end_sec && e > start_sec {
                return Ok(true);
            }
        }
    }
    Ok(false)
}

fn gmail_raw(args: &Value) -> Result<String> {
    if let Some(raw) = args.get("raw").and_then(|r| r.as_str()) {
        if raw.is_empty()
            || raw.len() > 512 * 1024
            || raw
                .chars()
                .any(|c| c.is_control() && !matches!(c, '\n' | '\r' | '\t'))
        {
            return Err(BAD);
        }
        return Ok(URL_SAFE_NO_PAD.encode(raw.as_bytes()));
    }
    let to = text(args, "to", 254)?;
    let subject = text(args, "subject", 256)?;
    let body = text(args, "body", 64 * 1024)?;
    let mime = format!(
        "To: {to}\r\nSubject: {subject}\r\nContent-Type: text/plain; charset=UTF-8\r\n\r\n{body}"
    );
    Ok(URL_SAFE_NO_PAD.encode(mime.as_bytes()))
}

fn call_action(
    conn: &Connection,
    action: &str,
    args: &Value,
    account_id: i64,
    ts: i64,
    base: &str,
) -> Result<Value> {
    let (scope, _) = action_meta(action).ok_or(BAD)?;
    let token = accounts::access_token(conn, account_id, Some(scope), ts)?;
    let t = Duration::from_secs(15);
    let calendar = opt_text(args, "calendar_id", 256)?.unwrap_or_else(|| "primary".into());
    match action {
        "calendar.list" => {
            let max = args["max_results"].as_i64().unwrap_or(50).clamp(1, 250);
            let mut path = calendar_path(
                &calendar,
                &format!("?singleEvents=true&orderBy=startTime&maxResults={max}"),
            );
            if let Some(min) = opt_text(args, "time_min", 64)? {
                path.push_str(&format!("&timeMin={}", enc(&min)));
            }
            if let Some(max) = opt_text(args, "time_max", 64)? {
                path.push_str(&format!("&timeMax={}", enc(&max)));
            }
            request(base, "GET", &path, &token, None, t)
        }
        "calendar.freebusy" => {
            let body = json!({
                "timeMin": text(args, "time_min", 64)?,
                "timeMax": text(args, "time_max", 64)?,
                "items": [{"id": calendar}]
            });
            request(
                base,
                "POST",
                "/calendar/v3/freeBusy",
                &token,
                Some(&body),
                t,
            )
        }
        "calendar.create" => {
            let key = opt_text(args, "idempotency_key", 128)?;
            if let Some(key) = &key {
                if let Some(existing) = calendar_duplicate(base, &token, &calendar, key)? {
                    let event_id = existing["id"].as_str().ok_or(DOWN)?;
                    let event = read_event(base, &token, &calendar, event_id)?;
                    return Ok(json!({"deduplicated":true,"event":event}));
                }
            }
            let body = event_body(args, key.as_deref())?;
            let send = match opt_text(args, "send_updates", 16)?.as_deref() {
                None => "",
                Some("none") => "?sendUpdates=none",
                Some("all") => "?sendUpdates=all",
                Some("externalOnly") => "?sendUpdates=externalOnly",
                Some(_) => return Err(BAD),
            };
            let start = body["start"]["dateTime"].as_str().ok_or(BAD)?;
            let end = body["end"]["dateTime"].as_str().ok_or(BAD)?;
            if calendar_overlap(base, &token, &calendar, start, end, None)? {
                return Err(CONFLICT);
            }
            let created = request(
                base,
                "POST",
                &calendar_path(&calendar, send),
                &token,
                Some(&body),
                t,
            )?;
            let event_id = created["id"].as_str().ok_or(DOWN)?;
            let event = read_event(base, &token, &calendar, event_id)?;
            Ok(json!({"created":true,"event":event}))
        }
        "calendar.update" => {
            let event = id(args, "event_id")?;
            let body = event_body(args, None)?;
            let send = match opt_text(args, "send_updates", 16)?.as_deref() {
                None => "",
                Some("none") => "?sendUpdates=none",
                Some("all") => "?sendUpdates=all",
                Some("externalOnly") => "?sendUpdates=externalOnly",
                Some(_) => return Err(BAD),
            };
            let start = body["start"]["dateTime"].as_str().ok_or(BAD)?;
            let end = body["end"]["dateTime"].as_str().ok_or(BAD)?;
            if calendar_overlap(base, &token, &calendar, start, end, Some(&event))? {
                return Err(CONFLICT);
            }
            request(
                base,
                "PATCH",
                &calendar_path(&calendar, &format!("/{}{send}", enc(&event))),
                &token,
                Some(&body),
                t,
            )?;
            let read = read_event(base, &token, &calendar, &event)?;
            Ok(json!({"updated":true,"event":read}))
        }
        "calendar.delete" => {
            let event = id(args, "event_id")?;
            request(
                base,
                "DELETE",
                &calendar_path(&calendar, &format!("/{}", enc(&event))),
                &token,
                None,
                t,
            )?;
            Ok(json!({"deleted":event}))
        }
        "gmail.search" => {
            let q = text(args, "query", 512)?;
            let max = args["max_results"].as_i64().unwrap_or(20).clamp(1, 100);
            request(
                base,
                "GET",
                &format!("/gmail/v1/users/me/messages?q={}&maxResults={max}", enc(&q)),
                &token,
                None,
                t,
            )
        }
        "gmail.get" => {
            let message = id(args, "message_id")?;
            let format = match args["format"].as_str() {
                Some("metadata") => "metadata",
                _ => "full",
            };
            request(
                base,
                "GET",
                &format!(
                    "/gmail/v1/users/me/messages/{}?format={format}",
                    enc(&message)
                ),
                &token,
                None,
                t,
            )
        }
        "gmail.draft" => {
            let raw = gmail_raw(args)?;
            let body = json!({"message":{"raw":raw}});
            request(
                base,
                "POST",
                "/gmail/v1/users/me/drafts",
                &token,
                Some(&body),
                t,
            )
        }
        "gmail.reply" => {
            // Draft a reply to the latest message matching an optional query.
            // The recipient, subject and thread come from the real message.
            let q = opt_text(args, "query", 512)?.unwrap_or_else(|| "in:inbox".into());
            let list = request(
                base,
                "GET",
                &format!("/gmail/v1/users/me/messages?q={}&maxResults=1", enc(&q)),
                &token,
                None,
                t,
            )?;
            let message = list["messages"][0]["id"].as_str().ok_or(MISS)?;
            let meta = request(
                base,
                "GET",
                &format!(
                    "/gmail/v1/users/me/messages/{}?format=metadata&metadataHeaders=From&metadataHeaders=Subject",
                    enc(message)
                ),
                &token,
                None,
                t,
            )?;
            let header = |name: &str| -> Option<String> {
                meta["payload"]["headers"].as_array()?.iter().find_map(|h| {
                    h["name"]
                        .as_str()
                        .filter(|n| n.eq_ignore_ascii_case(name))
                        .and_then(|_| h["value"].as_str())
                        .map(String::from)
                })
            };
            let from = header("From").ok_or(MISS)?;
            let to = from
                .split('<')
                .nth(1)
                .and_then(|s| s.split('>').next())
                .unwrap_or(from.as_str())
                .trim()
                .to_string();
            if to.is_empty()
                || to.len() > 254
                || to
                    .contains(|c: char| c.is_control() || c.is_whitespace() || c == '>' || c == '<')
            {
                return Err(BAD);
            }
            let subject = header("Subject").unwrap_or_default();
            let subject: String = subject.chars().take(256).collect();
            if subject.chars().any(char::is_control) {
                return Err(BAD);
            }
            let subject = if subject.to_ascii_lowercase().starts_with("re:") {
                subject
            } else {
                format!("Re: {subject}")
            };
            let body = match args.get("body").and_then(|b| b.as_str()) {
                Some(_b) => text(args, "body", 64 * 1024)?,
                None => "Thanks for your email. I will review it and get back to you shortly."
                    .to_string(),
            };
            let thread = meta["threadId"].as_str();
            let mime = format!(
                "To: {to}\r\nSubject: {subject}\r\nIn-Reply-To: {message}\r\nContent-Type: text/plain; charset=UTF-8\r\n\r\n{body}"
            );
            let mut draft = json!({"message":{"raw":URL_SAFE_NO_PAD.encode(mime.as_bytes())}});
            if let Some(tid) = thread.filter(|s| {
                !s.is_empty()
                    && s.len() <= 256
                    && s.bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b"_-@.".contains(&b))
            }) {
                draft["message"]["threadId"] = json!(tid);
            }
            let created = request(
                base,
                "POST",
                "/gmail/v1/users/me/drafts",
                &token,
                Some(&draft),
                t,
            )?;
            let draft_id = created["id"].as_str().ok_or(DOWN)?;
            let read = request(
                base,
                "GET",
                &format!(
                    "/gmail/v1/users/me/drafts/{}?format=metadata",
                    enc(draft_id)
                ),
                &token,
                None,
                t,
            )?;
            Ok(json!({"id":draft_id,"replied_to":message,"draft":read}))
        }
        "gmail.send" => {
            let raw = gmail_raw(args)?;
            let body = json!({"raw":raw});
            let sent = request(
                base,
                "POST",
                "/gmail/v1/users/me/messages/send",
                &token,
                Some(&body),
                t,
            )?;
            let message = sent["id"].as_str().ok_or(DOWN)?;
            let read = request(
                base,
                "GET",
                &format!(
                    "/gmail/v1/users/me/messages/{}?format=metadata",
                    enc(message)
                ),
                &token,
                None,
                t,
            )?;
            Ok(json!({"sent":true,"message":read}))
        }
        "drive.search" => {
            let q = text(args, "query", 512)?;
            let max = args["max_results"].as_i64().unwrap_or(20).clamp(1, 100);
            request(
                base,
                "GET",
                &format!(
                    "/drive/v3/files?q={}&pageSize={max}&fields={}",
                    enc(&q),
                    enc("files(id,name,mimeType,modifiedTime,webViewLink),nextPageToken")
                ),
                &token,
                None,
                t,
            )
        }
        "drive.get" => {
            let file = id(args, "file_id")?;
            request(
                base,
                "GET",
                &format!(
                    "/drive/v3/files/{}?fields={}",
                    enc(&file),
                    enc("id,name,mimeType,size,modifiedTime,webViewLink")
                ),
                &token,
                None,
                t,
            )
        }
        "drive.read" => {
            let file = id(args, "file_id")?;
            let data = request(
                base,
                "GET",
                &format!("/drive/v3/files/{}?alt=media", enc(&file)),
                &token,
                None,
                t,
            )?;
            Ok(json!({"file_id":file,"content":data}))
        }
        "drive.create" => {
            let name = text(args, "name", 256)?;
            let mime = opt_text(args, "mime_type", 128)?
                .unwrap_or_else(|| "application/octet-stream".into());
            let mut body = json!({"name":name,"mimeType":mime});
            if let Some(parent) = opt_text(args, "parent_id", 128)? {
                body["parents"] = json!([parent]);
            }
            request(base, "POST", "/drive/v3/files", &token, Some(&body), t)
        }
        "docs.get" => {
            let doc = id(args, "document_id")?;
            request(
                base,
                "GET",
                &format!("/docs/v1/documents/{}", enc(&doc)),
                &token,
                None,
                t,
            )
        }
        "docs.update" => {
            let doc = id(args, "document_id")?;
            let requests = args["requests"].as_array().ok_or(BAD)?;
            if requests.is_empty()
                || requests.len() > 32
                || serde_json::to_string(requests)
                    .map(|s| s.len())
                    .unwrap_or(usize::MAX)
                    > 16384
            {
                return Err(BAD);
            }
            let body = json!({"requests":requests});
            request(
                base,
                "POST",
                &format!("/docs/v1/documents/{}:batchUpdate", enc(&doc)),
                &token,
                Some(&body),
                t,
            )?;
            let read = request(
                base,
                "GET",
                &format!("/docs/v1/documents/{}", enc(&doc)),
                &token,
                None,
                t,
            )?;
            Ok(json!({"updated":true,"document":read}))
        }
        "sheets.get" => {
            let sheet = id(args, "spreadsheet_id")?;
            let range = text(args, "range", 256)?;
            request(
                base,
                "GET",
                &format!(
                    "/sheets/v4/spreadsheets/{}/values/{}",
                    enc(&sheet),
                    enc(&range)
                ),
                &token,
                None,
                t,
            )
        }
        "sheets.update" => {
            let sheet = id(args, "spreadsheet_id")?;
            let range = text(args, "range", 256)?;
            let values = args["values"].as_array().ok_or(BAD)?;
            if values.is_empty()
                || values.len() > 1000
                || serde_json::to_string(values)
                    .map(|s| s.len())
                    .unwrap_or(usize::MAX)
                    > 65536
            {
                return Err(BAD);
            }
            let body = json!({"values":values});
            request(
                base,
                "PUT",
                &format!(
                    "/sheets/v4/spreadsheets/{}/values/{}?valueInputOption=USER_ENTERED",
                    enc(&sheet),
                    enc(&range)
                ),
                &token,
                Some(&body),
                t,
            )?;
            let read = request(
                base,
                "GET",
                &format!(
                    "/sheets/v4/spreadsheets/{}/values/{}",
                    enc(&sheet),
                    enc(&range)
                ),
                &token,
                None,
                t,
            )?;
            Ok(json!({"updated":true,"values":read}))
        }
        "sheets.append" => {
            let sheet = id(args, "spreadsheet_id")?;
            let range = text(args, "range", 256)?;
            let values = args["values"].as_array().ok_or(BAD)?;
            if values.is_empty()
                || values.len() > 1000
                || serde_json::to_string(values)
                    .map(|s| s.len())
                    .unwrap_or(usize::MAX)
                    > 65536
            {
                return Err(BAD);
            }
            let body = json!({"values":values});
            let appended = request(
                base,
                "POST",
                &format!(
                    "/sheets/v4/spreadsheets/{}/values/{}:append?valueInputOption=USER_ENTERED",
                    enc(&sheet),
                    enc(&range)
                ),
                &token,
                Some(&body),
                t,
            )?;
            let updated = appended["updates"]["updatedRange"]
                .as_str()
                .unwrap_or(&range)
                .to_string();
            let read = request(
                base,
                "GET",
                &format!(
                    "/sheets/v4/spreadsheets/{}/values/{}",
                    enc(&sheet),
                    enc(&updated)
                ),
                &token,
                None,
                t,
            )?;
            Ok(json!({"appended":true,"values":read}))
        }
        "tasks.list" => {
            let list = opt_text(args, "task_list", 256)?.unwrap_or_else(|| "@default".into());
            let max = args["max_results"].as_i64().unwrap_or(50).clamp(1, 100);
            request(
                base,
                "GET",
                &format!(
                    "/tasks/v1/lists/{}/tasks?maxResults={max}&showCompleted={}",
                    enc(&list),
                    args["show_completed"].as_bool().unwrap_or(false)
                ),
                &token,
                None,
                t,
            )
        }
        "tasks.create" => {
            let list = opt_text(args, "task_list", 256)?.unwrap_or_else(|| "@default".into());
            let mut body = json!({"title":text(args, "title", 512)?});
            if let Some(notes) = opt_text(args, "notes", 4096)? {
                body["notes"] = json!(notes);
            }
            if let Some(due) = opt_text(args, "due", 64)? {
                body["due"] = json!(due);
            }
            let created = request(
                base,
                "POST",
                &format!("/tasks/v1/lists/{}/tasks", enc(&list)),
                &token,
                Some(&body),
                t,
            )?;
            let task = created["id"].as_str().ok_or(DOWN)?;
            let read = request(
                base,
                "GET",
                &format!("/tasks/v1/lists/{}/tasks/{}", enc(&list), enc(task)),
                &token,
                None,
                t,
            )?;
            Ok(json!({"created":true,"task":read}))
        }
        "tasks.complete" => {
            let list = opt_text(args, "task_list", 256)?.unwrap_or_else(|| "@default".into());
            let task = id(args, "task_id")?;
            request(
                base,
                "PATCH",
                &format!("/tasks/v1/lists/{}/tasks/{}", enc(&list), enc(&task)),
                &token,
                Some(&json!({"status":"completed"})),
                t,
            )?;
            let read = request(
                base,
                "GET",
                &format!("/tasks/v1/lists/{}/tasks/{}", enc(&list), enc(&task)),
                &token,
                None,
                t,
            )?;
            Ok(json!({"completed":true,"task":read}))
        }
        "contacts.search" => {
            let q = text(args, "query", 256)?;
            let max = args["max_results"].as_i64().unwrap_or(20).clamp(1, 50);
            request(
                base,
                "GET",
                &format!(
                    "/people/v1/people:searchContacts?query={}&pageSize={max}&readMask={}",
                    enc(&q),
                    enc("names,emailAddresses,phoneNumbers")
                ),
                &token,
                None,
                t,
            )
        }
        "slides.get" => {
            let deck = id(args, "presentation_id")?;
            request(
                base,
                "GET",
                &format!("/slides/v1/presentations/{}", enc(&deck)),
                &token,
                None,
                t,
            )
        }
        "slides.update" => {
            let deck = id(args, "presentation_id")?;
            let requests = args["requests"].as_array().ok_or(BAD)?;
            if requests.is_empty()
                || requests.len() > 32
                || serde_json::to_string(requests)
                    .map(|s| s.len())
                    .unwrap_or(usize::MAX)
                    > 16384
            {
                return Err(BAD);
            }
            let body = json!({"requests":requests});
            request(
                base,
                "POST",
                &format!("/slides/v1/presentations/{}:batchUpdate", enc(&deck)),
                &token,
                Some(&body),
                t,
            )?;
            let read = request(
                base,
                "GET",
                &format!("/slides/v1/presentations/{}", enc(&deck)),
                &token,
                None,
                t,
            )?;
            Ok(json!({"updated":true,"presentation":read}))
        }
        _ => Err(BAD),
    }
}

/// Execute one Google action for one account. `v` carries `action`,
/// `account_id` and an optional `args` object. The result never contains a
/// token. Writes are only called from an approved task runner.
pub fn call(conn: &Connection, v: &Value, ts: i64) -> Result<Value> {
    // A loopback base is accepted only when the owner set it explicitly.
    let explicit = std::env::var("JARVIS_GOOGLE_API_BASE").is_ok();
    call_with(conn, v, ts, &base_url(), explicit)
}

pub fn call_with(
    conn: &Connection,
    v: &Value,
    ts: i64,
    base: &str,
    allow_loopback: bool,
) -> Result<Value> {
    if !valid_base(base, allow_loopback) {
        return Err(BAD);
    }
    let action = v["action"]
        .as_str()
        .filter(|a| action_meta(a).is_some())
        .ok_or(BAD)?;
    let account_id = v["account_id"].as_i64().filter(|id| *id > 0).ok_or(BAD)?;
    let args = match v.get("args") {
        None => json!({}),
        Some(a) if a.is_object() && a.to_string().len() <= 16384 => a.clone(),
        _ => return Err(BAD),
    };
    let data = call_action(conn, action, &args, account_id, ts, base)?;
    Ok(json!({"ok":true,"action":action,"account_id":account_id,"data":data}))
}

/// Read-back check for a write. The runner marks a task done only when this
/// returns true; otherwise the outcome is `unknown` and is not retried.
pub fn verified(action: &str, args: &Value, data: &Value) -> bool {
    match action {
        "calendar.create" | "calendar.update" => {
            let event = &data["event"];
            event["id"].as_str().is_some_and(|s| !s.is_empty())
                && event["summary"].as_str() == args["title"].as_str()
                && event["start"]["dateTime"].as_str() == args["start"].as_str()
                && event["end"]["dateTime"].as_str() == args["end"].as_str()
        }
        "calendar.delete" => data["deleted"].as_str().is_some(),
        "gmail.send" => data["message"]["id"].as_str().is_some(),
        "gmail.draft" => data["id"].as_str().is_some(),
        "gmail.reply" => {
            data["id"].as_str().is_some()
                && data["replied_to"].as_str().is_some()
                && data["draft"]["id"].as_str().is_some()
        }
        "drive.create" => data["id"].as_str().is_some(),
        "docs.update" => data["document"]["documentId"].as_str().is_some(),
        "sheets.update" | "sheets.append" => data["values"]["values"].is_array(),
        "tasks.create" => data["task"]["id"].as_str().is_some(),
        "tasks.complete" => data["task"]["status"].as_str() == Some("completed"),
        "slides.update" => data["presentation"]["presentationId"].as_str().is_some(),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::net::TcpListener;

    fn account(conn: &Connection) -> i64 {
        conn.execute(
            "insert into google_accounts(email,scopes,refresh_token,access_token,access_expires,created_at,updated_at) values('owner@example.com',?1,?2,?3,9999999999,1,1)",
            params![
                format!("{CAL} {GMAIL_R} {GMAIL_M} {DRIVE_R} {DRIVE_F} {DOCS} {SHEETS} {TASKS} {CONTACTS} {SLIDES}"),
                crate::secrets::seal(b"refresh").unwrap(),
                crate::secrets::seal(b"access").unwrap()
            ],
        )
        .unwrap();
        conn.query_row("select last_insert_rowid()", [], |r| r.get(0))
            .unwrap()
    }

    fn fixture(
        responses: Vec<(u16, &'static str)>,
    ) -> (String, std::thread::JoinHandle<Vec<String>>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let handle = std::thread::spawn(move || {
            let mut seen = vec![];
            for (status, body) in responses {
                let (mut s, _) = listener.accept().unwrap();
                s.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
                let mut raw = Vec::new();
                let mut buf = [0u8; 8192];
                loop {
                    let n = s.read(&mut buf).unwrap();
                    if n == 0 {
                        break;
                    }
                    raw.extend_from_slice(&buf[..n]);
                    let text = String::from_utf8_lossy(&raw);
                    if let Some((head, b)) = text.split_once("\r\n\r\n") {
                        let len = head
                            .lines()
                            .find_map(|l| {
                                l.strip_prefix("content-length: ")
                                    .or_else(|| l.strip_prefix("Content-Length: "))
                            })
                            .and_then(|v| v.trim().parse::<usize>().ok())
                            .unwrap_or(0);
                        if b.len() >= len {
                            break;
                        }
                    }
                }
                let text = String::from_utf8_lossy(&raw).to_string();
                assert!(text.contains("authorization: Bearer access"));
                seen.push(text);
                write!(
                    s,
                    "HTTP/1.1 {status} X\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
                    body.len()
                )
                .unwrap();
            }
            seen
        });
        (format!("http://127.0.0.1:{}", addr.port()), handle)
    }

    #[test]
    fn calendar_create_deduplicates_and_reads_back() {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(include_str!("state.sql")).unwrap();
        let id = account(&conn);
        let (base, server) = fixture(vec![
            (200, r#"{"items":[]}"#),
            (200, r#"{"items":[]}"#),
            (200, r#"{"id":"ev-1"}"#),
            (
                200,
                r#"{"id":"ev-1","summary":"Khan Designs","start":{"dateTime":"2026-12-16T10:00:00Z"},"end":{"dateTime":"2026-12-16T11:00:00Z"}}"#,
            ),
        ]);
        let args = json!({"title":"Khan Designs","start":"2026-12-16T10:00:00Z","end":"2026-12-16T11:00:00Z","idempotency_key":"jarvis-task-7"});
        let out = call_with(
            &conn,
            &json!({"action":"calendar.create","account_id":id,"args":args}),
            100,
            &base,
            true,
        )
        .unwrap();
        assert_eq!(out["data"]["event"]["id"], "ev-1");
        assert!(verified("calendar.create", &args, &out["data"]));
        let seen = server.join().unwrap();
        assert!(seen[0].contains("privateExtendedProperty=jarvisTaskId%3Djarvis-task-7"));
        assert!(seen[1].contains("timeMin="));
        assert!(seen[2].contains("jarvisTaskId"));
    }

    #[test]
    fn calendar_create_refuses_an_occupied_slot_before_writing() {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(include_str!("state.sql")).unwrap();
        let id = account(&conn);
        let (base, server) = fixture(vec![(
            200,
            r#"{"items":[{"id":"other","start":{"dateTime":"2026-12-16T10:30:00Z"},"end":{"dateTime":"2026-12-16T10:45:00Z"}}]}"#,
        )]);
        let args = json!({"title":"Khan Designs","start":"2026-12-16T10:00:00Z","end":"2026-12-16T11:00:00Z"});
        let result = call_with(
            &conn,
            &json!({"action":"calendar.create","account_id":id,"args":args}),
            100,
            &base,
            true,
        );
        assert_eq!(result.err(), Some(CONFLICT));
        let seen = server.join().unwrap();
        assert_eq!(seen.len(), 1);
        assert!(seen[0].starts_with("GET ") && seen[0].contains("timeMin="));
    }

    #[test]
    fn gmail_sheets_tasks_contacts_and_slides_use_minimum_scopes() {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(include_str!("state.sql")).unwrap();
        let id = account(&conn);
        let (base, server) = fixture(vec![
            (200, r#"{"messages":[{"id":"m1"}]}"#),
            (200, r#"{"id":"m2"}"#),
            (200, r#"{"id":"m2","labelIds":["SENT"]}"#),
            (200, r#"{"updatedRange":"Sheet1!A1:B1"}"#),
            (200, r#"{"values":[["a","b"]]}"#),
            (200, r#"{"id":"t1"}"#),
            (200, r#"{"id":"t1","status":"completed"}"#),
            (
                200,
                r#"{"results":[{"person":{"names":[{"displayName":"Khan"}]}}]}"#,
            ),
            (200, r#"{"presentationId":"p1"}"#),
            (200, r#"{"presentationId":"p1"}"#),
        ]);
        for (action, args) in [
            ("gmail.search", json!({"query":"from:khan"})),
            (
                "gmail.send",
                json!({"to":"khan@example.com","subject":"Hi","body":"Hello"}),
            ),
            (
                "sheets.append",
                json!({"spreadsheet_id":"s1","range":"Sheet1!A1","values":[["a","b"]]}),
            ),
            (
                "tasks.complete",
                json!({"task_id":"t1","task_list":"@default"}),
            ),
            ("contacts.search", json!({"query":"Khan"})),
            (
                "slides.update",
                json!({"presentation_id":"p1","requests":[{"replaceAllText":{"containsText":{"text":"a"},"replaceText":"b"}}]}),
            ),
        ] {
            let out = call_with(
                &conn,
                &json!({"action":action,"account_id":id,"args":args}),
                100,
                &base,
                true,
            )
            .unwrap();
            assert_eq!(out["action"], action);
        }
        let seen = server.join().unwrap();
        assert!(seen[0].starts_with("GET /gmail/v1/users/me/messages?q=from%3Akhan"));
        assert!(seen[1].contains("POST /gmail/v1/users/me/messages/send"));
        assert!(seen[3].contains(":append?valueInputOption=USER_ENTERED"));
        assert!(seen[7].contains("people:searchContacts?query=Khan"));
        assert!(seen[8].contains("presentations/p1:batchUpdate"));
    }

    #[test]
    fn missing_scope_and_bad_action_are_refused() {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(include_str!("state.sql")).unwrap();
        let id = account(&conn);
        assert_eq!(
            call_with(
                &conn,
                &json!({"action":"calendar.list","account_id":id,"args":{}}),
                100,
                "http://127.0.0.1:1",
                false
            )
            .err(),
            Some(BAD)
        );
        assert_eq!(
            call_with(
                &conn,
                &json!({"action":"shell","account_id":id,"args":{}}),
                100,
                "https://example.invalid",
                false
            )
            .err(),
            Some(BAD)
        );
    }
}
