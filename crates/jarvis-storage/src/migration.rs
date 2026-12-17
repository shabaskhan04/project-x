use super::*;
use rusqlite::{
    params_from_iter,
    types::{Value, ValueRef},
};
use serde_json::{json, Value as Json};

// Approved personal data only. Vault, credentials, tokens, workers, leases and
// external queues are intentionally absent and must be reauthorized on the A10.
const TABLES: &[&str] = &[
    "sources",
    "messages",
    "turns",
    "chunks",
    "facts",
    "decisions",
    "fact_conflicts",
    "reminders",
    "schedules",
    "tasks",
    "task_events",
    "pack_entries",
    "embedding_indexes",
    "embedding_vectors",
];

fn column_names(db: &Connection, table: &str) -> Result<Vec<String>> {
    let mut stmt = db.prepare("select name from pragma_table_info(?) order by cid")?;
    let cols = stmt
        .query_map([table], |r| r.get::<_, String>(0))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(cols)
}

impl Store {
    /// Export approved personal data for Linux-to-A10 migration. This is a
    /// portable JSON bundle, not an encrypted backup. Pending reminders, auto
    /// schedules and unfinished jobs are marked so they never duplicate work.
    pub fn migration_export(&self) -> Result<Vec<u8>> {
        let tx = self.0.unchecked_transaction()?;
        let user_version: i64 = tx.query_row("pragma user_version", [], |r| r.get(0))?;
        let mut tables = serde_json::Map::new();
        for table in TABLES {
            let mut rows_out = Vec::new();
            let mut q = tx.prepare(&format!("select * from \"{table}\" order by rowid"))?;
            let cols = column_names(&tx, table)?;
            let mut rows = q.query([])?;
            while let Some(row) = rows.next()? {
                let mut values = Vec::with_capacity(cols.len());
                for i in 0..cols.len() {
                    let field = row.get_ref(i)?;
                    if let ValueRef::Text(bytes) = field {
                        if contains_secret(&tx, bytes)? {
                            return Err(Error::Invalid);
                        }
                    }
                    values.push(archive::encode(field)?);
                }
                rows_out.push(Json::Array(values));
            }
            tables.insert((*table).to_string(), Json::Array(rows_out));
        }
        let doc = json!({
            "version": 2,
            "kind": "project-x-migration",
            "schema_version": user_version,
            "tables": tables,
        });
        let out = serde_json::to_vec(&doc).map_err(|_| Error::Invalid)?;
        if out.len() > MAX_ARCHIVE {
            return Err(Error::TooLarge);
        }
        Ok(out)
    }

    /// Import a migration bundle into an empty personal database. Old pending
    /// work is preserved as history and cancelled; no job or reminder fires.
    pub fn migration_import(&mut self, data: &[u8]) -> Result<()> {
        if data.len() > MAX_ARCHIVE {
            return Err(Error::TooLarge);
        }
        let doc: Json = serde_json::from_slice(data).map_err(|_| Error::Invalid)?;
        let target_version: i64 = self.0.query_row("pragma user_version", [], |r| r.get(0))?;
        if doc["version"] != 2
            || doc["kind"] != "project-x-migration"
            || doc["schema_version"] != target_version
            || doc["tables"].as_object().map(|o| o.len()) != Some(TABLES.len())
        {
            return Err(Error::Invalid);
        }
        let tx = self
            .0
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        for table in TABLES {
            let count: i64 =
                tx.query_row(&format!("select count(*) from \"{table}\""), [], |r| {
                    r.get(0)
                })?;
            if count != 0 && !matches!(*table, "messages" | "turns" | "tasks" | "task_events") {
                return Err(Error::Invalid);
            }
        }
        // A freshly installed gateway runs one bootstrap self-test task and
        // records two redacted API messages for it. That is system data, not
        // owner data, so clear only that exact footprint. Anything else means
        // the target database is already in use and the import must refuse.
        let bootstrap_tasks: i64 = tx.query_row(
            "select count(*) from tasks where not (channel='api' and kind='chat' \
             and status='done' and result='168' and title='calculate 24 * 7')",
            [],
            |r| r.get(0),
        )?;
        if bootstrap_tasks != 0 {
            return Err(Error::Invalid);
        }
        let task_count: i64 = tx.query_row("select count(*) from tasks", [], |r| r.get(0))?;
        let message_count: i64 = tx.query_row("select count(*) from messages", [], |r| r.get(0))?;
        let bad_messages: i64 = if task_count > 0 && message_count <= 2 {
            tx.query_row(
                "select count(*) from messages where not (channel='api' and redacted=1 \
                 and role in ('user','assistant') \
                 and ts=(select min(created_at) from tasks))",
                [],
                |r| r.get(0),
            )?
        } else {
            message_count
        };
        if bad_messages != 0 {
            return Err(Error::Invalid);
        }
        tx.execute("delete from messages", [])?;
        tx.execute("delete from turns", [])?;
        tx.execute("delete from task_events", [])?;
        tx.execute("delete from tasks", [])?;
        for table in TABLES {
            let cols = column_names(&tx, table)?;
            let fields = vec!["?"; cols.len()].join(",");
            let mut insert = tx.prepare(&format!("insert into \"{table}\" values({fields})"))?;
            for row in doc["tables"][*table].as_array().ok_or(Error::Invalid)? {
                let raw = row
                    .as_array()
                    .filter(|a| a.len() == cols.len())
                    .ok_or(Error::Invalid)?;
                let mut values = raw
                    .iter()
                    .map(archive::decode)
                    .collect::<Result<Vec<_>>>()?;
                // Never revive old work, automatic schedules or duplicate reminders.
                match *table {
                    "reminders" => {
                        if let Some(i) = cols.iter().position(|c| c == "state") {
                            if matches!(&values[i], Value::Text(s) if s == "pending") {
                                values[i] = Value::Text("migrated".into());
                            }
                        }
                    }
                    "schedules" => {
                        if let Some(i) = cols.iter().position(|c| c == "enabled") {
                            values[i] = Value::Integer(0);
                        }
                    }
                    "tasks" => {
                        let status_i = cols.iter().position(|c| c == "status");
                        let old_status = status_i
                            .and_then(|i| match &values[i] {
                                Value::Text(s) => Some(s.clone()),
                                _ => None,
                            })
                            .unwrap_or_default();
                        let terminal =
                            matches!(old_status.as_str(), "done" | "failed" | "cancelled");
                        if let Some(i) = status_i {
                            if !terminal {
                                values[i] = Value::Text("cancelled".into());
                            }
                        }
                        if let Some(i) = cols.iter().position(|c| c == "approval_digest") {
                            values[i] = Value::Null;
                        }
                        if let Some(i) = cols.iter().position(|c| c == "cancel_requested") {
                            values[i] = Value::Integer(0);
                        }
                        if let Some(i) = cols.iter().position(|c| c == "next_retry_at") {
                            values[i] = Value::Null;
                        }
                        if !terminal {
                            if let Some(i) = cols.iter().position(|c| c == "payload") {
                                values[i] = Value::Null;
                            }
                        }
                    }
                    _ => {}
                }
                insert.execute(params_from_iter(values))?;
            }
        }
        // Reject broken fact/decision revision chains before commit.
        let bad_facts: bool = tx.query_row(
            "select exists(
              select 1 from (select superseded_by, lead(id) over
              (partition by subject,key order by id) as successor from facts where deleted=0)
              where superseded_by is not successor)",
            [],
            |r| r.get(0),
        )?;
        let bad_decisions: bool = tx.query_row(
            "select exists(
              select 1 from (select superseded_by, lead(id) over
              (partition by subject,key order by id) as successor from decisions where deleted=0)
              where superseded_by is not successor)",
            [],
            |r| r.get(0),
        )?;
        if bad_facts || bad_decisions {
            return Err(Error::Invalid);
        }
        let mut chunks = tx.prepare("select text,sha256 from chunks")?;
        let mut rows = chunks.query([])?;
        while let Some(row) = rows.next()? {
            if hash(row.get::<_, String>(0)?.as_bytes()) != row.get::<_, String>(1)? {
                return Err(Error::Corrupt);
            }
        }
        drop(rows);
        drop(chunks);
        tx.commit()?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn migration_between_independent_databases_sanitizes_pending_work() -> Result<()> {
        let dir = std::env::temp_dir().join(format!(
            "jarvis-migration-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        std::fs::create_dir_all(&dir).map_err(|_| Error::Invalid)?;
        let source_path = dir.join("linux.db");
        let target_path = dir.join("a10.db");
        let source_str = source_path.to_string_lossy().into_owned();
        let target_str = target_path.to_string_lossy().into_owned();
        {
            let mut source = Store::open(&source_str)?;
            source.message(10, "api", "user", Message::Plain("my dentist is Dr Rao"))?;
            source.chunk("my dentist is Dr Rao", 10)?;
            source.fact("user", "dentist", "Dr Rao", 10, 1.0)?;
            source.correct_fact("user", "dentist", "Dr Mehta", Some(1), 20)?;
            source.record_decision(
                "user",
                "language",
                "Rust",
                "A10 has limited RAM",
                Some("conversation:1"),
                10,
                1.0,
            )?;
            source.record_decision(
                "user",
                "language",
                "Rust",
                "A10 has limited RAM and I want a small binary",
                Some("conversation:2"),
                30,
                1.0,
            )?;
            source.reminder("check kettle", 9_999_999_999)?;
            source.schedule("morning brief", "0 8 * * *", "Asia/Kolkata", 9_999_999_999)?;
            source.enqueue("old-telegram", "telegram", "do not resend")?;
            source.0.execute(
                "insert into tasks(kind,title,status,channel,payload,created_at,updated_at,approval_digest) \
                 values('calendar','block Khan Designs','waiting_approval','api','{\"title\":\"x\"}',1,1,'digest')",
                [],
            )?;
            source.0.execute(
                "insert into tasks(kind,title,status,channel,result,created_at,updated_at) \
                 values('calc','calculate 6*7','done','api','42',1,1)",
                [],
            )?;
            source.0.execute(
                "insert into task_events(task_id,ts,status,note) values(1,1,'queued','created'),(1,2,'waiting_approval','approval needed')",
                [],
            )?;
            let bundle = source.migration_export()?;
            let text = std::str::from_utf8(&bundle).map_err(|_| Error::Invalid)?;
            assert!(!text.contains("\"vault\""));
            assert!(!text.contains("\"outbox\""));
            assert!(!text.contains("old-telegram"));
            let mut target = Store::open(&target_str)?;
            // Simulate a clean Linux/A10 install with its bootstrap self-test task.
            target.0.execute(
                "insert into tasks(kind,title,status,channel,result,created_at,updated_at) \
                 values('chat','calculate 24 * 7','done','api','168',1,1)",
                [],
            )?;
            target.0.execute(
                "insert into messages(ts,channel,role,text,redacted) values \
                 (1,'api','user','[redacted]',1),(1,'api','assistant','[redacted]',1)",
                [],
            )?;
            target.migration_import(&bundle)?;
            assert_eq!(
                target.fact_provenance("user", "dentist")?.map(|f| f.value),
                Some("Dr Mehta".to_string())
            );
            let facts = target.history("user", "dentist")?;
            assert_eq!(facts.len(), 2);
            assert!(facts.contains(&"Dr Mehta".to_string()));
            assert!(facts.contains(&"Dr Rao".to_string()));
            assert_eq!(
                target.decision_search("Rust")?[0].reason,
                "A10 has limited RAM and I want a small binary"
            );
            let reminder_state: String =
                target
                    .0
                    .query_row("select state from reminders", [], |r| r.get(0))?;
            assert_eq!(reminder_state, "migrated");
            let enabled: i64 = target
                .0
                .query_row("select enabled from schedules", [], |r| r.get(0))?;
            assert_eq!(enabled, 0);
            let old_status: String = target.0.query_row(
                "select status from tasks where title='block Khan Designs'",
                [],
                |r| r.get(0),
            )?;
            assert_eq!(old_status, "cancelled");
            let old_payload: Option<String> = target.0.query_row(
                "select payload from tasks where title='block Khan Designs'",
                [],
                |r| r.get(0),
            )?;
            assert!(old_payload.is_none());
            let done_status: String = target.0.query_row(
                "select result from tasks where title='calculate 6*7'",
                [],
                |r| r.get(0),
            )?;
            assert_eq!(done_status, "42");
            let events: i64 = target
                .0
                .query_row("select count(*) from task_events", [], |r| r.get(0))?;
            assert_eq!(events, 2);
            // A second import into the same database is refused.
            assert!(target.migration_import(&bundle).is_err());
        }
        let _ = std::fs::remove_dir_all(&dir);
        Ok(())
    }
}
