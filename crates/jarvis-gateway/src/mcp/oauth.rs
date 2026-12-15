use super::*;
use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

type Cache = Mutex<HashMap<String, (String, Instant)>>;

fn cache() -> &'static Cache {
    static CACHE: OnceLock<Cache> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

fn env_value(
    o: &Value,
    key: &str,
    getenv: &dyn Fn(&str) -> Option<String>,
) -> Result<Secret<String>> {
    let name = o[key]
        .as_str()
        .filter(|n| {
            !n.is_empty()
                && n.len() <= 64
                && n.bytes()
                    .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'_')
        })
        .ok_or(DENY)?;
    let value = getenv(name).ok_or(DENY)?;
    if value.is_empty() || value.len() > 4096 || value.chars().any(char::is_control) {
        return Err(DENY);
    }
    Ok(Secret::new(value))
}

fn encode(s: &str) -> String {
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

/// Return a usable access token for an MCP server. With an `oauth` object in
/// mcp.json, use the cached token or renew it with the refresh token from the
/// named environment variable. When `oauth.google_account` names a shared
/// Google account id, use that account manager token instead (separate token
/// audiences are supported by an optional `oauth.scope` check). Without
/// `oauth`, use `auth_env` as before.
pub(crate) fn access_token(server: &str, cfg: &Value) -> Result<Secret<String>> {
    access_token_with(server, cfg, &|name| std::env::var(name).ok())
}

pub(crate) fn access_token_with_state(
    server: &str,
    cfg: &Value,
    state: &Connection,
) -> Result<Secret<String>> {
    if let Some(account) = cfg["oauth"].get("google_account").and_then(|v| v.as_i64()) {
        let scope = cfg["oauth"].get("scope").and_then(|v| v.as_str());
        let ts = crate::now()?;
        return crate::accounts::access_token(state, account, scope, ts);
    }
    access_token(server, cfg)
}

fn access_token_with(
    server: &str,
    cfg: &Value,
    getenv: &dyn Fn(&str) -> Option<String>,
) -> Result<Secret<String>> {
    let o = cfg.get("oauth").ok_or(DENY)?;
    if !o.is_object() {
        return Err(DENY);
    }
    let url = o["token_url"]
        .as_str()
        .filter(|u| {
            u.len() <= 1024
                && !u.contains('@')
                && (u.starts_with("https://") || cfg!(test) && u.starts_with("http://127.0.0.1:"))
        })
        .ok_or(DENY)?;
    let key = format!("{server}\0{url}");
    if let Some(token) = cache()
        .lock()
        .ok()
        .and_then(|c| c.get(&key).cloned())
        .filter(|(_, expires)| Instant::now() < *expires)
        .map(|(token, _)| token)
    {
        return Ok(Secret::new(token));
    }
    let client_id = o["client_id"]
        .as_str()
        .filter(|s| !s.is_empty() && s.len() <= 128 && s.bytes().all(|b| b.is_ascii_graphic()))
        .ok_or(DENY)?;
    let refresh = env_value(o, "refresh_token_env", getenv)?;
    let secret = match o.get("client_secret_env") {
        Some(_) => Some(env_value(o, "client_secret_env", getenv)?),
        None => None,
    };
    let mut form = format!(
        "grant_type=refresh_token&refresh_token={}&client_id={}",
        encode(refresh.expose()),
        encode(client_id)
    );
    if let Some(s) = &secret {
        form.push_str(&format!("&client_secret={}", encode(s.expose())));
    }
    let mut res = cloud::agent(Duration::from_secs(10))
        .post(url)
        .header("content-type", "application/x-www-form-urlencoded")
        .header("accept", "application/json")
        .send(form.as_str())
        .map_err(|_| DOWN)?;
    let status = res.status().as_u16();
    let bytes = res
        .body_mut()
        .with_config()
        .limit(16384)
        .read_to_vec()
        .map_err(|_| DOWN)?;
    if status == 400 || status == 401 || status == 403 {
        return Err(DENY);
    }
    if status != 200 {
        return Err(DOWN);
    }
    let v: Value = serde_json::from_slice(&bytes).map_err(|_| DOWN)?;
    let token = v["access_token"]
        .as_str()
        .filter(|t| !t.is_empty() && t.len() <= 4096 && !t.chars().any(char::is_control))
        .ok_or(DOWN)?;
    let expires_in = v["expires_in"].as_u64().unwrap_or(300).clamp(1, 86400);
    let ttl = Duration::from_secs(expires_in.saturating_sub(60).max(1));
    if let Ok(mut c) = cache().lock() {
        c.insert(key, (token.to_owned(), Instant::now() + ttl));
    }
    Ok(Secret::new(token.to_owned()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::net::TcpListener;

    #[test]
    fn oauth_refreshes_and_caches_token() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let handle = std::thread::spawn(move || {
            let (mut s, _) = listener.accept().unwrap();
            s.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
            let mut raw = Vec::new();
            let mut chunk = [0u8; 2048];
            loop {
                let n = s.read(&mut chunk).unwrap();
                if n == 0 {
                    break;
                }
                raw.extend_from_slice(&chunk[..n]);
                let text = String::from_utf8_lossy(&raw);
                if let Some((head, body)) = text.split_once("\r\n\r\n") {
                    let length = head
                        .lines()
                        .find_map(|l| {
                            l.to_ascii_lowercase()
                                .strip_prefix("content-length:")
                                .map(|v| v.trim().parse::<usize>().unwrap_or(0))
                        })
                        .unwrap_or(0);
                    if body.len() >= length {
                        break;
                    }
                }
            }
            let req = String::from_utf8_lossy(&raw).to_string();
            assert!(req.contains("grant_type=refresh_token"));
            assert!(req.contains("refresh_token=ref%2F1"));
            assert!(req.contains("client_id=cid"));
            let body = r#"{"access_token":"tok-123","expires_in":3600}"#;
            write!(
                s,
                "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{}",
                body.len(),
                body
            )
            .unwrap();
        });
        let cfg = json!({"oauth":{"token_url":format!("http://127.0.0.1:{port}/token"),"client_id":"cid","refresh_token_env":"PROJECT_X_TEST_RT"}});
        let get = |name: &str| (name == "PROJECT_X_TEST_RT").then(|| "ref/1".to_string());
        let first = access_token_with("test-oauth-server", &cfg, &get).unwrap();
        assert_eq!(first.expose(), "tok-123");
        handle.join().unwrap();
        // The cached token is used on the next call, so no second request is made.
        let again = access_token_with("test-oauth-server", &cfg, &|_| None).unwrap();
        assert_eq!(again.expose(), "tok-123");
        // Reject non-https token endpoints outside tests and missing env names.
        let bad = json!({"oauth":{"token_url":"http://example.com/token","client_id":"cid","refresh_token_env":"RT"}});
        assert_eq!(access_token_with("bad", &bad, &get).unwrap_err(), DENY);
    }
}
