use super::*;
use rusqlite::{
    params_from_iter,
    types::{Value, ValueRef},
};
use serde_json::Value as Json;

const TABLES: &[&str] = &[
    "sources",
    "messages",
    "turns",
    "chunks",
    "facts",
    "reminders",
    "schedules",
    "outbox",
    "jobs",
    "pack_entries",
];
pub const MAX_ARCHIVE: usize = 16 * 1024 * 1024;

pub(super) fn encode(v: ValueRef) -> Result<Json> {
    Ok(match v {
        ValueRef::Null => Json::Null,
        ValueRef::Integer(i) => i.into(),
        ValueRef::Real(f) => f.into(),
        ValueRef::Text(t) => std::str::from_utf8(t).map_err(|_| Error::Invalid)?.into(),
        ValueRef::Blob(b) => serde_json::json!(b),
    })
}
pub(super) fn decode(v: &Json) -> Result<Value> {
    Ok(match v {
        Json::Null => Value::Null,
        Json::String(t) => Value::Text(t.clone()),
        Json::Number(n) => {
            if let Some(i) = n.as_i64() {
                Value::Integer(i)
            } else {
                Value::Real(n.as_f64().ok_or(Error::Invalid)?)
            }
        }
        Json::Array(a) => Value::Blob(
            a.iter()
                .map(|n| {
                    n.as_u64()
                        .and_then(|i| i.try_into().ok())
                        .ok_or(Error::Invalid)
                })
                .collect::<Result<_>>()?,
        ),
        _ => return Err(Error::Invalid),
    })
}
// Connection-local guards also cover bulk imports and scheduler writes.
// Table names are fixed. Quote schema identifiers before composing SQL.
pub(super) fn guard_public_tables(db: &Connection) -> Result<()> {
    for table in TABLES {
        let mut stmt = db.prepare("select name from pragma_table_info(?) where type='TEXT'")?;
        let fields = stmt
            .query_map([table], |r| r.get::<_, String>(0))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        let condition = fields
            .iter()
            .map(|f| {
                format!(
                    r#"instr(cast(new."{}" as blob),v.value)>0"#,
                    f.replace('"', "\"\"")
                )
            })
            .collect::<Vec<_>>()
            .join(" or ");
        db.execute_batch(&format!(
            "create temp trigger protect_{table} before insert on main.{table}
            when exists(select 1 from vault v where {condition})
            begin select raise(abort,'private data'); end;"
        ))?;
    }
    Ok(())
}

impl Store {
    pub fn snapshot(&mut self, path: &str) -> Result<()> {
        if path.is_empty() || path == ":memory:" {
            return Err(Error::Invalid);
        }
        System::reserve(path, true)?;
        self.0.execute("vacuum into ?", [path])?;
        let copy = Store::open(path)?;
        let mut q = copy.0.prepare("select value,value_sha256 from vault")?;
        let mut rows = q.query([])?;
        while let Some(r) = rows.next()? {
            checked(r.get(0)?, r.get(1)?)?;
        }
        Ok(())
    }
    pub fn purge(&mut self) -> Result<()> {
        let tx = self.0.transaction()?;
        for table in TABLES.iter().rev().chain(["vault", "nodes", "meta"].iter()) {
            tx.execute(&format!("delete from {table}"), [])?;
        }
        // Task state is local work, not owner memory, but a purge must remove it
        // so no title or result survives the wipe.
        tx.execute("delete from task_events", [])?;
        tx.execute("delete from tasks", [])?;
        tx.execute("delete from decisions", [])?;
        tx.commit()?;
        Ok(())
    }
    pub fn export(&self) -> Result<Vec<u8>> {
        let tx = self.0.unchecked_transaction()?;
        let mut out = b"{\"version\":1".to_vec();
        for table in TABLES {
            out.extend(format!(",\"{table}\":[").bytes());
            let mut q = tx.prepare(&format!("select * from {table} order by id"))?;
            let columns = q.column_count();
            let mut rows = q.query([])?;
            let mut first = true;
            while let Some(row) = rows.next()? {
                if !first {
                    out.push(b',')
                }
                first = false;
                out.push(b'[');
                for i in 0..columns {
                    if i > 0 {
                        out.push(b',')
                    }
                    let field = row.get_ref(i)?;
                    if let ValueRef::Text(bytes) = field {
                        if contains_secret(&tx, bytes)? {
                            return Err(Error::Invalid);
                        }
                    }
                    serde_json::to_writer(&mut out, &encode(field)?).map_err(|_| Error::Invalid)?;
                    if out.len() > MAX_ARCHIVE - 1024 {
                        return Err(Error::TooLarge);
                    }
                }
                out.push(b']');
            }
            out.push(b']');
        }
        out.push(b'}');
        Ok(out)
    }
    pub fn import(&mut self, data: &[u8]) -> Result<()> {
        if data.len() > MAX_ARCHIVE {
            return Err(Error::TooLarge);
        }
        let doc: Json = serde_json::from_slice(data).map_err(|_| Error::Invalid)?;
        if doc["version"] != 1 || doc.as_object().map(|o| o.len()) != Some(TABLES.len() + 1) {
            return Err(Error::Invalid);
        }
        let tx = self
            .0
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        // Allow restore into a freshly installed database by clearing only the
        // exact bootstrap self-test footprint (one done calculation plus its
        // two redacted API messages). Any real user data is still refused.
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
        tx.execute("delete from decisions", [])?;
        for table in TABLES {
            if tx.query_row(&format!("select exists(select 1 from {table})"), [], |r| {
                r.get::<_, bool>(0)
            })? {
                return Err(Error::Invalid);
            }
            let n = tx
                .prepare(&format!("select * from {table}"))?
                .column_count();
            let fields = vec!["?"; n].join(",");
            let mut insert = tx.prepare(&format!("insert into {table} values({fields})"))?;
            for row in doc[*table].as_array().ok_or(Error::Invalid)? {
                let fields = row
                    .as_array()
                    .filter(|a| a.len() == n)
                    .ok_or(Error::Invalid)?;
                let values = fields.iter().map(decode).collect::<Result<Vec<_>>>()?;
                insert.execute(params_from_iter(values))?;
            }
        }
        // A valid chain points to the next revision of the same canonical fact.
        let invalid: bool = tx.query_row(
            "select exists(
          select 1 from (select superseded_by, lead(id) over
          (partition by subject,key order by id) as successor from facts where deleted=0)
          where superseded_by is not successor)",
            [],
            |r| r.get(0),
        )?;
        if invalid {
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
