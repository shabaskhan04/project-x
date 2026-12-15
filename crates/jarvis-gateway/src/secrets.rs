//! At-rest sealing for credentials stored in `gateway.db` (provider API keys,
//! embedding keys, Google access and refresh tokens, client secrets).
//!
//! The master key lives in a private 32-byte file (`gateway.key`, mode 0600)
//! or the path named by `JARVIS_STATE_KEY_FILE`. Records are sealed with
//! XChaCha20-Poly1305 under a random 24-byte nonce and the fixed associated
//! data `jarvis-state-v1`. An existing plaintext row is still readable once
//! so an upgrade can encrypt it in place; every new write is sealed.
//!
//! Errors never include key material or plaintext.

use super::*;
use chacha20poly1305::{
    aead::{Aead, KeyInit, Payload},
    XChaCha20Poly1305,
};
use rusqlite::Connection;

const MAGIC: &[u8; 4] = b"PXE1";
const AAD: &[u8] = b"jarvis-state-v1";
#[cfg(not(test))]
const DEFAULT_KEY_FILE: &str = "gateway.key";

/// Load a 32-byte key from `path`. If missing, create it exclusively with mode
/// 0600. Reject symlinks, wrong sizes and files that grant group or other
/// access. This always works on a real file so tests can check permissions.
pub fn load_or_create_key_at(path: &str) -> Result<[u8; 32]> {
    use std::io::{Read, Write};
    use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
    let read = |path: &str| -> Result<[u8; 32]> {
        let meta = std::fs::symlink_metadata(path).map_err(|_| DENY)?;
        if !meta.is_file() || meta.permissions().mode() & 0o077 != 0 || meta.len() != 32 {
            return Err(DENY);
        }
        let mut file = std::fs::File::open(path).map_err(|_| DENY)?;
        let mut key = [0u8; 32];
        file.read_exact(&mut key).map_err(|_| DENY)?;
        Ok(key)
    };
    match read(path) {
        Ok(key) => Ok(key),
        Err(_) => {
            let mut key = [0u8; 32];
            getrandom::fill(&mut key).map_err(|_| DOWN)?;
            match std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .mode(0o600)
                .open(path)
            {
                Ok(mut file) => {
                    file.write_all(&key).map_err(|_| DOWN)?;
                    file.sync_all().map_err(|_| DOWN)?;
                    Ok(key)
                }
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => read(path),
                Err(_) => Err(DOWN),
            }
        }
    }
}

#[cfg(not(test))]
fn key_path() -> String {
    std::env::var("JARVIS_STATE_KEY_FILE")
        .ok()
        .filter(|p| !p.is_empty() && p.len() <= 512 && !p.chars().any(char::is_control))
        .unwrap_or_else(|| DEFAULT_KEY_FILE.to_string())
}

#[cfg(not(test))]
fn master_key() -> Result<[u8; 32]> {
    load_or_create_key_at(&key_path())
}

#[cfg(test)]
fn master_key() -> Result<[u8; 32]> {
    use std::sync::OnceLock;
    static KEY: OnceLock<[u8; 32]> = OnceLock::new();
    Ok(*KEY.get_or_init(|| {
        let mut key = [0u8; 32];
        getrandom::fill(&mut key).expect("random master key for tests");
        key
    }))
}

fn cipher(key: &[u8; 32]) -> Result<XChaCha20Poly1305> {
    XChaCha20Poly1305::new_from_slice(key).map_err(|_| DOWN)
}

/// True when the stored bytes carry the sealed-record header.
pub fn is_sealed(bytes: &[u8]) -> bool {
    bytes.starts_with(MAGIC)
}

/// Seal arbitrary secret bytes with the process master key.
pub fn seal(plain: &[u8]) -> Result<Vec<u8>> {
    let key = master_key()?;
    let mut nonce = [0u8; 24];
    getrandom::fill(&mut nonce).map_err(|_| DOWN)?;
    let ciphertext = cipher(&key)?
        .encrypt(
            (&nonce).into(),
            Payload {
                msg: plain,
                aad: AAD,
            },
        )
        .map_err(|_| DOWN)?;
    let mut out = Vec::with_capacity(4 + 24 + ciphertext.len());
    out.extend_from_slice(MAGIC);
    out.extend_from_slice(&nonce);
    out.extend_from_slice(&ciphertext);
    Ok(out)
}

/// Open one stored record. Legacy plaintext (no header) is returned as is so
/// the owner can migrate in place; a damaged sealed record is an error.
pub fn open(bytes: &[u8]) -> Result<Vec<u8>> {
    if !is_sealed(bytes) {
        return Ok(bytes.to_vec());
    }
    if bytes.len() < 4 + 24 + 16 {
        return Err(DENY);
    }
    let key = master_key()?;
    let nonce = &bytes[4..28];
    cipher(&key)?
        .decrypt(
            nonce.into(),
            Payload {
                msg: &bytes[28..],
                aad: AAD,
            },
        )
        .map_err(|_| DENY)
}

/// Encrypt any legacy plaintext credentials in place. Idempotent.
pub fn migrate(conn: &Connection) -> Result<()> {
    let tx = conn.unchecked_transaction().map_err(|_| DOWN)?;
    // Encrypt legacy plaintext provider keys and Google tokens in place.
    let keys: Vec<(String, Vec<u8>)> = {
        let mut q = tx
            .prepare("select name,key from provider_keys")
            .map_err(|_| DOWN)?;
        let rows = q
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
            .map_err(|_| DOWN)?
            .collect::<rusqlite::Result<Vec<_>>>()
            .map_err(|_| DOWN)?;
        rows
    };
    for (name, bytes) in keys {
        if !bytes.is_empty() && !is_sealed(&bytes) {
            let sealed = seal(&bytes)?;
            tx.execute(
                "update provider_keys set key=? where name=?",
                params![sealed, name],
            )
            .map_err(|_| DOWN)?;
        }
    }
    type AccountTokens = (i64, Option<Vec<u8>>, Option<Vec<u8>>);
    let accounts: Vec<AccountTokens> = {
        let mut q = tx
            .prepare("select id,refresh_token,access_token from google_accounts")
            .map_err(|_| DOWN)?;
        let rows = q
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
            .map_err(|_| DOWN)?
            .collect::<rusqlite::Result<Vec<_>>>()
            .map_err(|_| DOWN)?;
        rows
    };
    for (id, refresh, access) in accounts {
        let refresh = match refresh {
            Some(b) if !b.is_empty() && !is_sealed(&b) => Some(seal(&b)?),
            other => other,
        };
        let access = match access {
            Some(b) if !b.is_empty() && !is_sealed(&b) => Some(seal(&b)?),
            other => other,
        };
        tx.execute(
            "update google_accounts set refresh_token=?,access_token=? where id=?",
            params![refresh, access, id],
        )
        .map_err(|_| DOWN)?;
    }
    tx.commit().map_err(|_| DOWN)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_path(tag: &str) -> String {
        std::env::temp_dir()
            .join(format!("jarvis-key-{tag}-{}", std::process::id()))
            .to_string_lossy()
            .into_owned()
    }

    #[test]
    fn key_file_is_private_and_cipher_round_trips() {
        use std::os::unix::fs::PermissionsExt;
        let path = temp_path("private");
        let _ = std::fs::remove_file(&path);
        let key = load_or_create_key_at(&path).unwrap();
        let mode = std::fs::metadata(&path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600);
        assert_eq!(load_or_create_key_at(&path).unwrap(), key);
        // A group-readable key file is refused.
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o640)).unwrap();
        assert!(load_or_create_key_at(&path).is_err());
        let _ = std::fs::remove_file(&path);
        let sealed = seal(b"JARVIS_CANARY_SECRET_7f3a91").unwrap();
        assert!(is_sealed(&sealed));
        assert!(!sealed.windows(20).any(|w| w == b"JARVIS_CANARY_SECRET"));
        assert_eq!(open(&sealed).unwrap(), b"JARVIS_CANARY_SECRET_7f3a91");
        let mut damaged = sealed.clone();
        let last = damaged.len() - 1;
        damaged[last] ^= 1;
        assert!(open(&damaged).is_err());
        // Legacy plaintext opens once and migrates on the next write.
        assert_eq!(open(b"legacy").unwrap(), b"legacy");
    }

    #[test]
    fn migration_seals_legacy_provider_and_google_rows() {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(include_str!("state.sql")).unwrap();
        conn.execute(
            "insert into provider_keys(name,key) values('groq',?1)",
            params![b"plain-key".as_slice()],
        )
        .unwrap();
        conn.execute(
            "insert into google_accounts(email,refresh_token,access_token,created_at,updated_at) values('a@b.c',?1,?2,1,1)",
            params![b"ref-plain".as_slice(), b"acc-plain".as_slice()],
        )
        .unwrap();
        migrate(&conn).unwrap();
        let key: Vec<u8> = conn
            .query_row("select key from provider_keys where name='groq'", [], |r| {
                r.get(0)
            })
            .unwrap();
        assert!(is_sealed(&key) && open(&key).unwrap() == b"plain-key");
        let (refresh, access): (Vec<u8>, Vec<u8>) = conn
            .query_row(
                "select refresh_token,access_token from google_accounts limit 1",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        assert!(is_sealed(&refresh) && open(&refresh).unwrap() == b"ref-plain");
        assert!(is_sealed(&access) && open(&access).unwrap() == b"acc-plain");
        // Idempotent.
        migrate(&conn).unwrap();
    }
}
