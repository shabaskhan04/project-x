//! Shared Google account connection layer. One user-facing account manager
//! supports multiple accounts, incremental authorization (PKCE authorization
//! code flow with offline access), secure refresh-token storage, token renewal,
//! revocation detection and disconnect. Tokens are never returned by an API.

use super::*;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine;
use rusqlite::{params, Connection, OptionalExtension};
use std::sync::Mutex;
use std::time::Duration;

const AUTH_URL: &str = "https://accounts.google.com/o/oauth2/v2/auth";
const DEFAULT_TOKEN_URL: &str = "https://oauth2.googleapis.com/token";
const USERINFO_URL: &str = "https://openidconnect.googleapis.com/v1/userinfo";

static REFRESH_LOCK: Mutex<()> = Mutex::new(());
type AccountTokenRow = (String, Vec<u8>, Option<Vec<u8>>, Option<String>, i64, bool);

fn token_url() -> String {
    match std::env::var("JARVIS_GOOGLE_TOKEN_URL") {
        Ok(u) if crate::cloud::valid_endpoint(&u) && (u.starts_with("https://") || cfg!(test)) => u,
        _ => DEFAULT_TOKEN_URL.into(),
    }
}

fn form(s: &str) -> String {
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

fn valid_scopes(scopes: &str) -> bool {
    !scopes.is_empty()
        && scopes.len() <= 1024
        && scopes.split_whitespace().count() <= 24
        && scopes
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"_.:/- ".contains(&b))
}

fn valid_redirect(uri: &str) -> bool {
    if uri.len() > 512 || uri.contains('#') || uri.chars().any(char::is_control) {
        return false;
    }
    uri.starts_with("https://") || crate::cloud::valid_endpoint(uri)
}

fn valid_client_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 256
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"_.-".contains(&b))
}

/// Create a PKCE verifier and S256 challenge.
pub fn pkce_pair() -> Result<(Secret<String>, String)> {
    let raw = random::<32>()?;
    let verifier = URL_SAFE_NO_PAD.encode(raw);
    let digest = Sha256::digest(verifier.as_bytes());
    Ok((Secret::new(verifier), URL_SAFE_NO_PAD.encode(digest)))
}

pub fn authorize_url(conn: &Connection, v: &Value, ts: i64) -> Result<Value> {
    let client_id = v["client_id"]
        .as_str()
        .filter(|s| valid_client_id(s))
        .ok_or(BAD)?;
    let redirect_uri = v["redirect_uri"]
        .as_str()
        .filter(|s| valid_redirect(s))
        .ok_or(BAD)?;
    let scopes = v["scopes"]
        .as_str()
        .filter(|s| valid_scopes(s))
        .ok_or(BAD)?;
    if v.get("account_id").is_some() {
        return Err(BAD);
    }
    let (verifier, challenge) = pkce_pair()?;
    let state = format!("{:032x}", u128::from_le_bytes(random::<16>()?));
    let _ = sql(conn.execute(
        "delete from google_pending where created_at<?",
        [ts.saturating_sub(600)],
    ));
    let count: i64 = sql(conn.query_row("select count(*) from google_pending", [], |r| r.get(0)))?;
    if count >= 16 {
        return Err(LIMIT);
    }
    sql(conn.execute(
        "insert into google_pending(state,verifier,scopes,redirect_uri,created_at) values(?,?,?,?,?)",
        params![state, verifier.expose().as_bytes(), scopes, redirect_uri, ts],
    ))?;
    let url = format!(
        "{AUTH_URL}?client_id={}&redirect_uri={}&response_type=code&scope={}&state={}&code_challenge={}&code_challenge_method=S256&access_type=offline&prompt=consent&include_granted_scopes=true",
        form(client_id),
        form(redirect_uri),
        form(scopes),
        form(&state),
        form(&challenge)
    );
    Ok(json!({"url":url,"state":state,"expires_in":600}))
}

struct TokenResponse {
    access: Secret<String>,
    refresh: Option<Secret<String>>,
    expires_in: i64,
    scope: Option<String>,
}

fn parse_token(v: &Value) -> Result<TokenResponse> {
    let access = v["access_token"]
        .as_str()
        .filter(|t| !t.is_empty() && t.len() <= 8192 && !t.chars().any(char::is_control))
        .ok_or(DOWN)?;
    let refresh = v["refresh_token"]
        .as_str()
        .filter(|t| !t.is_empty() && t.len() <= 8192 && !t.chars().any(char::is_control))
        .map(|t| Secret::new(t.to_string()));
    let expires_in = v["expires_in"].as_i64().unwrap_or(3600).clamp(30, 86400);
    let scope = v["scope"].as_str().map(String::from);
    Ok(TokenResponse {
        access: Secret::new(access.to_string()),
        refresh,
        expires_in,
        scope,
    })
}

fn post_token(url: &str, body: &str, allow_loopback: bool) -> Result<TokenResponse> {
    if !(url.starts_with("https://") || allow_loopback && crate::cloud::valid_endpoint(url)) {
        return Err(BAD);
    }
    let mut res = crate::cloud::agent(Duration::from_secs(15))
        .post(url)
        .header("content-type", "application/x-www-form-urlencoded")
        .header("accept", "application/json")
        .send(body.as_bytes())
        .map_err(|_| DOWN)?;
    let status = res.status().as_u16();
    let bytes = res
        .body_mut()
        .with_config()
        .limit(32768)
        .read_to_vec()
        .map_err(|_| DOWN)?;
    if matches!(status, 400 | 401 | 403) {
        // invalid_grant means revoked or expired authorization.
        return Err(DENY);
    }
    if status != 200 {
        return Err(DOWN);
    }
    let v: Value = serde_json::from_slice(&bytes).map_err(|_| DOWN)?;
    parse_token(&v)
}

fn fetch_email(access: &Secret<String>, url: &str) -> Option<String> {
    if !url.starts_with("https://") && !cfg!(test) {
        return None;
    }
    let mut res = crate::cloud::agent(Duration::from_secs(8))
        .get(url)
        .header("authorization", format!("Bearer {}", access.expose()))
        .call()
        .ok()?;
    if !res.status().is_success() {
        return None;
    }
    let bytes = res
        .body_mut()
        .with_config()
        .limit(8192)
        .read_to_vec()
        .ok()?;
    let v: Value = serde_json::from_slice(&bytes).ok()?;
    v["email"]
        .as_str()
        .filter(|e| {
            !e.is_empty() && e.len() <= 254 && e.contains('@') && !e.chars().any(char::is_control)
        })
        .map(String::from)
}

#[allow(clippy::too_many_arguments)]
fn store_account(
    conn: &Connection,
    email: &str,
    granted: &str,
    refresh: Option<&Secret<String>>,
    access: &Secret<String>,
    expires: i64,
    ts: i64,
    account_id: Option<i64>,
) -> Result<i64> {
    let existing: Option<(i64, String, Option<Vec<u8>>)> = match account_id {
        Some(id) => sql(conn
            .query_row(
                "select id,scopes,refresh_token from google_accounts where id=?",
                [id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .optional())?,
        None => sql(conn
            .query_row(
                "select id,scopes,refresh_token from google_accounts where email=? order by id limit 1",
                [email],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .optional())?,
    };
    if let Some((id, old_scopes, old_refresh)) = existing {
        let mut merged: Vec<&str> = old_scopes.split_whitespace().collect();
        for s in granted.split_whitespace() {
            if !merged.contains(&s) {
                merged.push(s);
            }
        }
        let scopes = merged.join(" ");
        let refresh_bytes = match refresh {
            Some(r) => Some(crate::secrets::seal(r.expose().as_bytes())?),
            None => old_refresh,
        };
        let access_sealed = crate::secrets::seal(access.expose().as_bytes())?;
        sql(conn.execute(
            "update google_accounts set scopes=?,refresh_token=?,access_token=?,access_audience='default',access_expires=?,revoked=0,updated_at=? where id=?",
            params![scopes, refresh_bytes, access_sealed, expires, ts, id],
        ))?;
        Ok(id)
    } else {
        let refresh_bytes = match refresh {
            Some(r) => Some(crate::secrets::seal(r.expose().as_bytes())?),
            None => None,
        };
        let access_sealed = crate::secrets::seal(access.expose().as_bytes())?;
        sql(conn.execute(
            "insert into google_accounts(email,scopes,refresh_token,access_token,access_audience,access_expires,created_at,updated_at) values(?,?,?,?,'default',?,?,?)",
            params![email, granted, refresh_bytes, access_sealed, expires, ts, ts],
        ))?;
        Ok(sql(conn.query_row(
            "select last_insert_rowid()",
            [],
            |r| r.get(0),
        ))?)
    }
}

/// Exchange an authorization code after validating state and PKCE verifier.
pub(crate) fn complete_code(conn: &Connection, v: &Value, ts: i64) -> Result<Value> {
    complete_with(conn, v, ts, &token_url(), USERINFO_URL, false)
}

fn complete_with(
    conn: &Connection,
    v: &Value,
    ts: i64,
    token_url: &str,
    userinfo_url: &str,
    allow_loopback: bool,
) -> Result<Value> {
    let code = v["code"]
        .as_str()
        .filter(|s| !s.is_empty() && s.len() <= 4096 && !s.chars().any(char::is_control))
        .ok_or(BAD)?;
    let state = v["state"]
        .as_str()
        .filter(|s| s.len() == 32 && s.bytes().all(|b| b.is_ascii_hexdigit()))
        .ok_or(BAD)?;
    let client_id = v["client_id"]
        .as_str()
        .filter(|s| valid_client_id(s))
        .ok_or(BAD)?;
    let pending: Option<(Vec<u8>, String, String, i64)> = sql(conn
        .query_row(
            "select verifier,scopes,redirect_uri,created_at from google_pending where state=?",
            [state],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )
        .optional())?;
    let Some((verifier, scopes, redirect_uri, created_at)) = pending else {
        return Err(DENY);
    };
    if created_at > ts + 60 || created_at < ts - 600 {
        let _ = conn.execute("delete from google_pending where state=?", [state]);
        return Err(DENY);
    }
    // Single use: delete the pending state before contacting Google.
    if sql(conn.execute("delete from google_pending where state=?", [state]))? != 1 {
        return Err(DENY);
    }
    let verifier = String::from_utf8(verifier).map_err(|_| BAD)?;
    let mut body = format!(
        "grant_type=authorization_code&code={}&client_id={}&redirect_uri={}&code_verifier={}",
        form(code),
        form(client_id),
        form(&redirect_uri),
        form(&verifier)
    );
    if let Some(secret) = v["client_secret"]
        .as_str()
        .filter(|s| !s.is_empty() && s.len() <= 4096 && !s.chars().any(char::is_control))
    {
        body.push_str(&format!("&client_secret={}", form(secret)));
    }
    let token = post_token(token_url, &body, allow_loopback)?;
    let granted = token.scope.clone().unwrap_or_else(|| scopes.clone());
    let email = v["email"]
        .as_str()
        .filter(|e| e.contains('@') && e.len() <= 254)
        .map(String::from)
        .or_else(|| fetch_email(&token.access, userinfo_url))
        .unwrap_or_else(|| "google-account".into());
    let account_id = v["account_id"].as_i64();
    let id = store_account(
        conn,
        &email,
        &granted,
        token.refresh.as_ref(),
        &token.access,
        ts + token.expires_in,
        ts,
        account_id,
    )?;
    Ok(json!({"id":id,"email":email,"scopes":granted}))
}

pub fn list_accounts(conn: &Connection) -> Result<Vec<Value>> {
    let mut stmt = sql(conn.prepare(
        "select id,email,scopes,revoked,updated_at,refresh_token is not null from google_accounts order by id limit 16",
    ))?;
    let rows = sql(stmt.query_map([], |r| {
        Ok((
            r.get::<_, i64>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, String>(2)?,
            r.get::<_, bool>(3)?,
            r.get::<_, i64>(4)?,
            r.get::<_, bool>(5)?,
        ))
    }))?
    .collect::<rusqlite::Result<Vec<_>>>()
    .map_err(|_| BAD)?;
    Ok(rows
        .into_iter()
        .map(|(id, email, scopes, revoked, updated, has_refresh)| {
            json!({"id":id,"email":email,"scopes":scopes,"revoked":revoked,"updated_at":updated,"has_refresh":has_refresh})
        })
        .collect())
}

pub fn disconnect(conn: &Connection, id: i64, ts: i64) -> Result<bool> {
    if id <= 0 {
        return Err(BAD);
    }
    Ok(sql(conn.execute(
        "update google_accounts set refresh_token=null,access_token=null,access_audience=null,access_expires=0,revoked=1,updated_at=? where id=?",
        params![ts, id],
    ))? == 1)
}

/// Return a valid access token for one account. Concurrent refreshes are
/// serialized so a rotating refresh token is not used twice in parallel.
pub fn access_token(
    conn: &Connection,
    account_id: i64,
    needed_scope: Option<&str>,
    ts: i64,
) -> Result<Secret<String>> {
    access_with(conn, account_id, needed_scope, ts, &token_url(), false)
}

fn access_with(
    conn: &Connection,
    account_id: i64,
    needed_scope: Option<&str>,
    ts: i64,
    token_url: &str,
    allow_loopback: bool,
) -> Result<Secret<String>> {
    let _guard = REFRESH_LOCK.lock().map_err(|_| DOWN)?;
    let row: Option<AccountTokenRow> = sql(conn
        .query_row(
            "select scopes,access_token,refresh_token,access_audience,access_expires,revoked from google_accounts where id=?",
            [account_id],
            |r| {
                Ok((
                    r.get(0)?,
                    r.get::<_, Option<Vec<u8>>>(1)?.unwrap_or_default(),
                    r.get(2)?,
                    r.get(3)?,
                    r.get(4)?,
                    r.get(5)?,
                ))
            },
        )
        .optional())?;
    let Some((scopes, cached, refresh, _audience, expires, revoked)) = row else {
        return Err(MISS);
    };
    if revoked {
        return Err(DENY);
    }
    if let Some(needed) = needed_scope {
        if !needed
            .split_whitespace()
            .all(|s| scopes.split_whitespace().any(|g| g == s))
        {
            return Err(DENY);
        }
    }
    if !cached.is_empty() && expires > ts + 30 {
        let opened = crate::secrets::open(&cached)?;
        return std::str::from_utf8(&opened)
            .map(|t| Secret::new(t.to_string()))
            .map_err(|_| DOWN);
    }
    let Some(refresh) = refresh.filter(|r| !r.is_empty()) else {
        return Err(DENY);
    };
    let refresh = String::from_utf8(crate::secrets::open(&refresh)?).map_err(|_| DENY)?;
    let client_id = std::env::var("GOOGLE_CLIENT_ID")
        .ok()
        .filter(|s| valid_client_id(s))
        .ok_or(DENY)?;
    let mut body = format!(
        "grant_type=refresh_token&refresh_token={}&client_id={}",
        form(&refresh),
        form(&client_id)
    );
    if let Ok(secret) = std::env::var("GOOGLE_CLIENT_SECRET") {
        if !secret.is_empty() && secret.len() <= 4096 && !secret.chars().any(char::is_control) {
            body.push_str(&format!("&client_secret={}", form(&secret)));
        }
    }
    let token = match post_token(token_url, &body, allow_loopback) {
        Ok(t) => t,
        Err(e) => {
            if e == DENY {
                // A revoked or expired grant must be visible to the owner.
                let _ = conn.execute(
                    "update google_accounts set revoked=1,updated_at=? where id=?",
                    params![ts, account_id],
                );
            }
            return Err(e);
        }
    };
    if let Some(rotated) = &token.refresh {
        let sealed = crate::secrets::seal(rotated.expose().as_bytes())?;
        sql(conn.execute(
            "update google_accounts set refresh_token=? where id=?",
            params![sealed, account_id],
        ))?;
    }
    let access_sealed = crate::secrets::seal(token.access.expose().as_bytes())?;
    sql(conn.execute(
        "update google_accounts set access_token=?,access_expires=?,updated_at=? where id=?",
        params![access_sealed, ts + token.expires_in, ts, account_id],
    ))?;
    Ok(token.access)
}

impl Gateway {
    pub(super) fn google_authorize(&self, v: &Value, ts: i64) -> Result<Value> {
        authorize_url(&self.state, v, ts)
    }
    pub(super) fn google_complete(&self, v: &Value, ts: i64) -> Result<Value> {
        complete_code(&self.state, v, ts)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::secrets::{is_sealed, open};
    use std::io::{Read, Write};
    use std::net::TcpListener;

    fn serve(responses: Vec<(u16, &'static str)>) -> (String, std::thread::JoinHandle<()>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let handle = std::thread::spawn(move || {
            for (status, body) in responses {
                let (mut s, _) = listener.accept().unwrap();
                s.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
                let mut raw = Vec::new();
                let mut buf = [0u8; 4096];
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
                            let req = text.to_string();
                            assert!(
                                req.contains("code_verifier=") || req.contains("refresh_token=")
                            );
                            break;
                        }
                    }
                }
                write!(
                    s,
                    "HTTP/1.1 {status} X\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
                    body.len()
                )
                .unwrap();
            }
        });
        (format!("http://127.0.0.1:{}/token", addr.port()), handle)
    }

    #[test]
    fn pkce_authorize_complete_refresh_and_disconnect() {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(include_str!("state.sql")).unwrap();
        let auth = authorize_url(
            &conn,
            &json!({
                "client_id":"cid.apps.googleusercontent.com",
                "redirect_uri":"http://127.0.0.1:8766/callback",
                "scopes":"openid email https://www.googleapis.com/auth/calendar.readonly"
            }),
            100,
        )
        .unwrap();
        let url = auth["url"].as_str().unwrap();
        assert!(url.contains("code_challenge_method=S256") && url.contains("access_type=offline"));
        let state = auth["state"].as_str().unwrap().to_string();
        let (tok_url, token_server) = serve(vec![(
            200,
            r#"{"access_token":"acc-1","refresh_token":"ref-1","expires_in":3600,"scope":"openid email https://www.googleapis.com/auth/calendar.readonly"}"#,
        )]);
        let done = complete_with(
            &conn,
            &json!({"code":"auth-code","state":state,"client_id":"cid.apps.googleusercontent.com","email":"owner@example.com"}),
            110,
            &tok_url,
            "https://openidconnect.googleapis.com/v1/userinfo",
            true,
        )
        .unwrap();
        token_server.join().unwrap();
        let id = done["id"].as_i64().unwrap();
        assert_eq!(done["email"], "owner@example.com");
        // Code replay is rejected because the state is consumed.
        assert!(complete_with(
            &conn,
            &json!({"code":"auth-code","state":state,"client_id":"cid.apps.googleusercontent.com"}),
            111,
            &tok_url,
            "https://openidconnect.googleapis.com/v1/userinfo",
            true,
        )
        .is_err());
        // Stored tokens are not listed.
        let accounts = list_accounts(&conn).unwrap();
        assert!(!json!(accounts).to_string().contains("acc-1"));
        assert!(!json!(accounts).to_string().contains("ref-1"));
        assert_eq!(accounts[0]["has_refresh"], true);
        // Required scope check rejects missing authorization before any network.
        assert_eq!(
            access_with(
                &conn,
                id,
                Some("https://www.googleapis.com/auth/gmail.modify"),
                120,
                &tok_url,
                true
            )
            .err(),
            Some(DENY)
        );
        // Disconnect removes credentials and marks revoked.
        assert!(disconnect(&conn, id, 130).unwrap());
        assert_eq!(
            access_with(&conn, id, None, 131, &tok_url, true).err(),
            Some(DENY)
        );
        assert!(list_accounts(&conn).unwrap()[0]["revoked"] == true);
    }

    #[test]
    fn refresh_rotates_and_caches_access_token() {
        std::env::set_var("GOOGLE_CLIENT_ID", "cid.apps.googleusercontent.com");
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(include_str!("state.sql")).unwrap();
        let auth = authorize_url(
            &conn,
            &json!({"client_id":"cid.apps.googleusercontent.com","redirect_uri":"http://127.0.0.1:8766/cb","scopes":"openid email"}),
            100,
        )
        .unwrap();
        let state = auth["state"].as_str().unwrap().to_string();
        let (tok_url, token_server) = serve(vec![
            (
                200,
                r#"{"access_token":"acc-1","refresh_token":"ref-1","expires_in":60,"scope":"openid email"}"#,
            ),
            (
                200,
                r#"{"access_token":"acc-2","refresh_token":"ref-2","expires_in":3600,"scope":"openid email"}"#,
            ),
        ]);
        let done = complete_with(
            &conn,
            &json!({"code":"c","state":state,"client_id":"cid.apps.googleusercontent.com","email":"a@b.c"}),
            100,
            &tok_url,
            "https://invalid.example",
            true,
        )
        .unwrap();
        let id = done["id"].as_i64().unwrap();
        // Cached token is still valid at ts=110.
        assert_eq!(
            access_with(&conn, id, None, 110, &tok_url, true)
                .unwrap()
                .expose(),
            "acc-1"
        );
        // After expiry the refresh token is used once and rotated.
        assert_eq!(
            access_with(&conn, id, None, 200, &tok_url, true)
                .unwrap()
                .expose(),
            "acc-2"
        );
        token_server.join().unwrap();
        let stored: Vec<u8> = conn
            .query_row(
                "select refresh_token from google_accounts where id=?",
                [id],
                |r| r.get(0),
            )
            .unwrap();
        assert!(is_sealed(&stored));
        assert!(!stored.windows(5).any(|w| w == b"ref-2"));
        assert_eq!(open(&stored).unwrap(), b"ref-2");
    }
}
