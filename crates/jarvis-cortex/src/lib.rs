//! Cortex runtime for Device B (and as an optional component on Device A).
//!
//! Cortex holds a derived, rebuildable knowledge graph, the agent runtime
//! wiring, hybrid context packets, the durable workflow engine, proactive
//! rules and the typed peer protocol. Canonical personal memory always stays
//! on Device A.

use rusqlite::{params, Connection, OptionalExtension};
use std::path::Path;

pub mod context;
pub mod host;
pub mod proactive;
pub mod protocol;
pub mod resources;
pub mod sync;
#[cfg(test)]
mod tests;
pub mod workflows;

pub use context::{ContextPacket, MemoryProposal};
pub use resources::{Budgets, HeavyGate, Profile, ResourceState};
pub use sync::{rebuild, sync_all, sync_once, SyncReport};

pub const PROTOCOL_VERSION: u8 = 1;

/// Cortex's own durable database: derived sync bookkeeping, workflow state,
/// agent execution metadata, protocol replay log and proactive settings.
/// None of this is required to restore Device A, which stays canonical.
pub struct CortexDb {
    pub(crate) conn: Connection,
}

const SCHEMA: &str = "
create table if not exists meta(k text primary key, v text not null);
create table if not exists operation_log(
  request_id text primary key,
  op text not null,
  request_hash text not null,
  response text not null,
  created_at integer not null
);
create table if not exists agent_runs(
  id text primary key,
  agent_id text not null,
  task_id text,
  status text not null,
  execution text not null,
  created_at integer not null
);
create index if not exists agent_runs_task on agent_runs(task_id);
create table if not exists workflows(
  id text primary key,
  version integer not null default 1,
  definition text not null,
  enabled integer not null default 1,
  updated_at integer not null
);
create table if not exists workflow_runs(
  id text primary key,
  workflow_id text not null,
  status text not null,
  input text,
  state text not null default '{}',
  cursor integer not null default 0,
  approvals integer not null default 0,
  created_at integer not null,
  updated_at integer not null,
  next_due integer,
  error text
);
create index if not exists workflow_runs_due on workflow_runs(status,next_due);
create table if not exists workflow_steps(
  run_id text not null,
  step_index integer not null,
  step_id text not null,
  status text not null,
  output text,
  finished_at integer not null,
  primary key(run_id, step_index)
);
create table if not exists proactive_settings(k text primary key, v text not null);
create table if not exists proactive_events(
  id integer primary key autoincrement,
  category text not null,
  dedupe_key text not null,
  text text not null,
  evidence text not null,
  inferred integer not null default 0,
  created_at integer not null,
  status text not null default 'sent'
);
create index if not exists proactive_events_key on proactive_events(dedupe_key);
";

impl CortexDb {
    pub fn open(path: &str) -> Result<Self, String> {
        let conn = if path == ":memory:" {
            Connection::open(path)
        } else {
            if let Some(parent) = Path::new(path).parent() {
                if !parent.as_os_str().is_empty() {
                    let _ = std::fs::create_dir_all(parent);
                    #[cfg(unix)]
                    {
                        use std::os::unix::fs::PermissionsExt;
                        let _ = std::fs::set_permissions(
                            parent,
                            std::fs::Permissions::from_mode(0o700),
                        );
                    }
                }
            }
            Connection::open_with_flags(
                path,
                rusqlite::OpenFlags::SQLITE_OPEN_READ_WRITE
                    | rusqlite::OpenFlags::SQLITE_OPEN_CREATE
                    | rusqlite::OpenFlags::SQLITE_OPEN_NOFOLLOW,
            )
        }
        .map_err(|e| e.to_string())?;
        #[cfg(unix)]
        if path != ":memory:" {
            use std::os::unix::fs::PermissionsExt;
            let _ =
                std::fs::set_permissions(Path::new(path), std::fs::Permissions::from_mode(0o600));
        }
        conn.busy_timeout(std::time::Duration::from_secs(3))
            .map_err(|e| e.to_string())?;
        conn.set_limit(rusqlite::limits::Limit::SQLITE_LIMIT_LENGTH, 1024 * 1024)
            .map_err(|e| e.to_string())?;
        conn.execute_batch(
            "pragma journal_mode=WAL;pragma synchronous=NORMAL;pragma foreign_keys=ON;\
             pragma temp_store=MEMORY;pragma cache_size=-2048;pragma secure_delete=ON;",
        )
        .map_err(|e| e.to_string())?;
        conn.execute_batch(SCHEMA).map_err(|e| e.to_string())?;
        Ok(Self { conn })
    }

    pub fn meta(&self, key: &str) -> Option<String> {
        self.conn
            .query_row("select v from meta where k=?", [key], |r| r.get(0))
            .optional()
            .ok()
            .flatten()
    }
    pub fn set_meta(&self, key: &str, value: &str) -> Result<(), String> {
        self.conn
            .execute(
                "insert into meta(k,v) values(?,?) on conflict(k) do update set v=excluded.v",
                params![key, value],
            )
            .map_err(|e| e.to_string())?;
        Ok(())
    }
    pub fn meta_i64(&self, key: &str, default: i64) -> i64 {
        self.meta(key)
            .and_then(|v| v.parse().ok())
            .unwrap_or(default)
    }

    /// Store a completed protocol response for idempotent replay. Returns the
    /// previous response when the same request id and body were already seen.
    pub fn replay(&self, request_id: &str, op: &str, hash: &str, now: i64) -> Option<String> {
        let row: Option<(String, String, String, i64)> = self
            .conn
            .query_row(
                "select op,request_hash,response,created_at from operation_log where request_id=?",
                [request_id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
            )
            .optional()
            .ok()
            .flatten();
        let (prev_op, prev_hash, response, created_at) = row?;
        // Stale replay protection: entries expire after ten minutes.
        if now.saturating_sub(created_at) > 600 || prev_op != op || prev_hash != hash {
            return None;
        }
        Some(response)
    }
    pub fn record_operation(
        &self,
        request_id: &str,
        op: &str,
        hash: &str,
        response: &str,
        now: i64,
    ) -> Result<(), String> {
        self.conn
            .execute(
                "insert or replace into operation_log(request_id,op,request_hash,response,created_at) values(?,?,?,?,?)",
                params![request_id, op, hash, response, now],
            )
            .map_err(|e| e.to_string())?;
        // Bound the log: drop entries older than one hour.
        let _ = self.conn.execute(
            "delete from operation_log where created_at < ?",
            [now.saturating_sub(3600)],
        );
        Ok(())
    }
}
