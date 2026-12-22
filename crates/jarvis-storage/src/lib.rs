use jarvis_core::{Fs, Secret, System};
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};

// SQLite opens the actual database through its VFS. Reserve private files before it does.
trait DatabaseFs: Fs {
    fn reserve(path: &str, exclusive: bool) -> Result<()>;
}
impl DatabaseFs for System {
    fn reserve(path: &str, exclusive: bool) -> Result<()> {
        let file = std::fs::OpenOptions::new()
            .create_new(true)
            .write(true)
            .mode(0o600)
            .open(path);
        match file {
            Ok(_) => Ok(()),
            Err(e) if !exclusive && e.kind() == std::io::ErrorKind::AlreadyExists => {
                let meta = std::fs::symlink_metadata(path).map_err(|_| Error::Database)?;
                if meta.is_file() && meta.permissions().mode() & 0o077 == 0 {
                    Ok(())
                } else {
                    Err(Error::Invalid)
                }
            }
            Err(_) => Err(Error::Database),
        }
    }
}
use rusqlite::{
    functions::FunctionFlags as Flags, params, Connection, OptionalExtension, TransactionBehavior,
};
use sha2::{Digest, Sha256};

/// Where a live fact came from: when it was learned, when it happened, and the
/// original message or chunk that stated it.
pub struct FactProvenance {
    pub subject: String,
    pub key: String,
    pub value: String,
    pub learned_at: i64,
    pub event_time: Option<i64>,
    pub source_msg: Option<i64>,
    pub source_chunk: Option<i64>,
    pub source_text: Option<String>,
}

mod archive;
mod bundle;
mod cortex;
mod decisions;
mod indexing;
mod tasks;
mod turns;
mod workers;
pub use archive::MAX_ARCHIVE;
pub use cortex::CanonicalRecord;
pub use decisions::Decision;
pub use indexing::IndexRow;
pub use tasks::{Task, STATES as TASK_STATES};
pub use turns::{extract_capture, looks_secret, Capture, QueueJob, Turn};
pub use workers::{Patch, Worker};
#[cfg(test)]
mod tests;

#[derive(Debug)]
pub enum Error {
    Unavailable,
    Database,
    Invalid,
    Corrupt,
    TooLarge,
}
impl From<rusqlite::Error> for Error {
    fn from(_: rusqlite::Error) -> Self {
        Self::Database
    }
}
pub type Result<T> = std::result::Result<T, Error>;
pub struct Store(Connection);
/// A recorded contradiction between two versions of the same fact.
#[derive(Clone, Debug, PartialEq)]
pub struct FactConflict {
    pub id: i64,
    pub subject: String,
    pub key: String,
    pub old_value: Option<String>,
    pub new_value: Option<String>,
    pub status: String,
    pub created_at: i64,
}

pub enum Message<'a> {
    Plain(&'a str),
    Sensitive,
}

fn norm(s: &str) -> String {
    s.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}
fn name(s: &str) -> Result<String> {
    if s.len() > 1024 || s.contains('\0') {
        return Err(Error::Invalid);
    }
    let n = norm(s);
    if n.is_empty() {
        Err(Error::Invalid)
    } else {
        Ok(n)
    }
}
fn hash(b: &[u8]) -> String {
    format!("{:x}", Sha256::digest(b))
}

const TRACKED: &[&str] = &[
    "messages",
    "chunks",
    "facts",
    "vault",
    "reminders",
    "schedules",
    "pack_entries",
];

fn add_task_enhancements(tx: &rusqlite::Transaction<'_>) -> Result<()> {
    for (col, ddl) in [
        (
            "priority",
            "ALTER TABLE tasks ADD COLUMN priority INTEGER NOT NULL DEFAULT 0",
        ),
        ("depends_on", "ALTER TABLE tasks ADD COLUMN depends_on TEXT"),
        (
            "retries",
            "ALTER TABLE tasks ADD COLUMN retries INTEGER NOT NULL DEFAULT 0",
        ),
        (
            "max_retries",
            "ALTER TABLE tasks ADD COLUMN max_retries INTEGER NOT NULL DEFAULT 3",
        ),
        (
            "next_retry_at",
            "ALTER TABLE tasks ADD COLUMN next_retry_at INTEGER",
        ),
        ("checkpoint", "ALTER TABLE tasks ADD COLUMN checkpoint TEXT"),
        (
            "approval_digest",
            "ALTER TABLE tasks ADD COLUMN approval_digest TEXT",
        ),
        (
            "cancel_requested",
            "ALTER TABLE tasks ADD COLUMN cancel_requested INTEGER NOT NULL DEFAULT 0",
        ),
    ] {
        let exists: bool = tx.query_row(
            "select exists(select 1 from pragma_table_info('tasks') where name=?1)",
            [col],
            |r| r.get(0),
        )?;
        if !exists {
            tx.execute_batch(ddl)?;
        }
    }
    tx.execute_batch("CREATE INDEX IF NOT EXISTS tasks_priority ON tasks(priority)")?;
    tx.execute_batch("CREATE INDEX IF NOT EXISTS tasks_next_retry ON tasks(next_retry_at)")?;
    tx.execute_batch(include_str!("009.sql"))?;
    tx.execute_batch(include_str!("010.sql"))?;
    tx.execute_batch(include_str!("011.sql"))?;
    let emb_ready: bool = tx.query_row(
        "select exists(select 1 from pragma_table_info('chunks') where name='emb_provider')",
        [],
        |r| r.get(0),
    )?;
    if emb_ready {
        tx.execute_batch("pragma user_version=12")?;
    } else {
        tx.execute_batch(include_str!("012.sql"))?;
    }
    let index_ready: bool = tx.query_row(
        "select exists(select 1 from pragma_table_info('embedding_indexes') where name='cursor')",
        [],
        |r| r.get(0),
    )?;
    if index_ready {
        tx.execute_batch("pragma user_version=13")?;
    } else {
        tx.execute_batch(include_str!("013.sql"))?;
    }
    let fence_ready: bool = tx.query_row(
        "select exists(select 1 from pragma_table_info('worker_leases') where name='fence')",
        [],
        |r| r.get(0),
    )?;
    if fence_ready {
        tx.execute_batch("pragma user_version=14")?;
    } else {
        tx.execute_batch(include_str!("014.sql"))?;
    }
    let turns_ready: bool = tx.query_row(
        "select exists(select 1 from sqlite_master where type='table' and name='turns')",
        [],
        |r| r.get(0),
    )?;
    if turns_ready {
        tx.execute_batch("pragma user_version=15")?;
    } else {
        tx.execute_batch(include_str!("015.sql"))?;
    }
    let cortex_ready: bool = tx.query_row(
        "select exists(select 1 from sqlite_master where type='table' and name='cortex_changes')",
        [],
        |r| r.get(0),
    )?;
    if cortex_ready {
        tx.execute_batch("pragma user_version=16")?;
    } else {
        tx.execute_batch(include_str!("016.sql"))?;
        tx.execute_batch("pragma user_version=16")?;
    }
    Ok(())
}

fn add_task_payload(tx: &rusqlite::Transaction<'_>) -> Result<()> {
    let exists: bool = tx.query_row(
        "select exists(select 1 from pragma_table_info('tasks') where name='payload')",
        [],
        |r| r.get(0),
    )?;
    if exists {
        tx.execute_batch("pragma user_version=4")?;
        Ok(())
    } else {
        tx.execute_batch(include_str!("004.sql"))?;
        Ok(())
    }
}
fn migrate(c: &mut Connection) -> Result<()> {
    let tx = c.transaction_with_behavior(TransactionBehavior::Immediate)?;
    match tx.query_row("pragma user_version", [], |r| r.get::<_, i64>(0))? {
        16 => return Ok(()),
        15 => {
            add_task_enhancements(&tx)?;
            tx.commit()?;
            return Ok(());
        }
        14 => {
            add_task_enhancements(&tx)?;
            tx.commit()?;
            return Ok(());
        }
        7..=13 => {
            add_task_enhancements(&tx)?;
            tx.commit()?;
            return Ok(());
        }
        6 => {
            add_task_enhancements(&tx)?;
            tx.commit()?;
            return Ok(());
        }
        5 => {
            tx.execute_batch(include_str!("006.sql"))?;
            add_task_enhancements(&tx)?;
            tx.commit()?;
            return Ok(());
        }
        4 => {
            tx.execute_batch(include_str!("005.sql"))?;
            tx.execute_batch(include_str!("006.sql"))?;
            add_task_enhancements(&tx)?;
            tx.commit()?;
            return Ok(());
        }
        3 => {
            add_task_payload(&tx)?;
            tx.execute_batch(include_str!("005.sql"))?;
            tx.execute_batch(include_str!("006.sql"))?;
            add_task_enhancements(&tx)?;
            tx.commit()?;
            return Ok(());
        }
        2 => {
            tx.execute_batch(include_str!("003.sql"))?;
            add_task_payload(&tx)?;
            tx.execute_batch(include_str!("005.sql"))?;
            tx.execute_batch(include_str!("006.sql"))?;
            add_task_enhancements(&tx)?;
            tx.commit()?;
            return Ok(());
        }
        1 => {
            tx.execute_batch(include_str!("002.sql"))?;
            tx.execute_batch(include_str!("003.sql"))?;
            add_task_payload(&tx)?;
            tx.execute_batch(include_str!("005.sql"))?;
            tx.execute_batch(include_str!("006.sql"))?;
            add_task_enhancements(&tx)?;
            tx.commit()?;
            return Ok(());
        }
        0 => (),
        _ => return Err(Error::Invalid),
    }
    tx.execute_batch(include_str!("001.sql"))?;
    for table in TRACKED {
        for (event, row, op) in [
            ("insert", "new", "put"),
            ("update", "new", "put"),
            ("delete", "old", "del"),
        ] {
            tx.execute_batch(&format!(
                "create trigger log_{table}_{event} after {event} on {table} begin
 insert into oplog(ts,tbl,pk,op) values(unixepoch(),'{table}',{row}.id,'{op}'); end;"
            ))?;
        }
    }
    for (table, index, fields) in [
        ("chunks", "chunks_fts", "text,people,tags"),
        ("chunks", "chunks_tri", "text"),
        ("facts", "facts_fts", "subject,key,value"),
        ("pack_entries", "pack_fts", "title,body,keywords"),
        ("vault", "vault_fts", "label,aliases,description"),
        ("vault", "vault_tri", "label,aliases"),
        ("vault", "vault_value_tri", "value"),
    ] {
        let old = fields.replace(',', ",old.");
        let new = fields.replace(',', ",new.");
        let remove = format!(
            "insert into {index}({index},rowid,{fields}) values('delete',old.id,old.{old});"
        );
        let add = format!("insert into {index}(rowid,{fields}) values(new.id,new.{new});");
        for (event, body) in [
            ("insert", add.clone()),
            ("delete", remove.clone()),
            ("update", remove + &add),
        ] {
            tx.execute_batch(&format!(
                "create trigger sync_{index}_{event} after {event} on {table} begin {body} end;"
            ))?;
        }
    }
    tx.execute_batch(include_str!("002.sql"))?;
    tx.execute_batch(include_str!("003.sql"))?;
    add_task_payload(&tx)?;
    tx.execute_batch(include_str!("005.sql"))?;
    tx.execute_batch(include_str!("006.sql"))?;
    add_task_enhancements(&tx)?;
    tx.commit()?;
    Ok(())
}

impl Store {
    pub fn open(path: &str) -> Result<Self> {
        if path != ":memory:" {
            System::reserve(path, false)?;
        }
        let mut c = Connection::open_with_flags(
            path,
            rusqlite::OpenFlags::SQLITE_OPEN_READ_WRITE | rusqlite::OpenFlags::SQLITE_OPEN_NOFOLLOW,
        )?;
        c.busy_timeout(std::time::Duration::from_secs(3))?;
        c.set_limit(rusqlite::limits::Limit::SQLITE_LIMIT_LENGTH, 1024 * 1024)?;
        c.execute_batch("pragma journal_mode=WAL;pragma synchronous=NORMAL;pragma foreign_keys=ON;pragma temp_store=MEMORY;pragma cache_size=-4096;pragma secure_delete=ON;")?;
        c.create_scalar_function(
            "normalise",
            1,
            Flags::SQLITE_UTF8 | Flags::SQLITE_DETERMINISTIC,
            |ctx| Ok(norm(&ctx.get::<String>(0)?)),
        )?;
        migrate(&mut c)?;
        archive::guard_public_tables(&c)?;
        Ok(Self(c))
    }
    fn canonical(&self, domain: &str, input: &str) -> Result<String> {
        let n = name(input)?;
        Ok(self
            .0
            .query_row(
                "select canonical from synonyms where domain=? and alias=?",
                [domain, &n],
                |r| r.get(0),
            )
            .optional()?
            .unwrap_or(n))
    }
    pub fn fact(
        &mut self,
        subject: &str,
        key: &str,
        value: &str,
        time: i64,
        confidence: f64,
    ) -> Result<()> {
        if !(0.0..=1.0).contains(&confidence) || value.trim().is_empty() {
            return Err(Error::Invalid);
        }
        let subject = self.canonical("subject", subject)?;
        let key = self.canonical("key", key)?;
        // Detect a conflict: a live fact with the same subject/key but a
        // different value. The old fact id is captured before the write so the
        // conflict row can link both versions.
        let old: Option<(i64, String)> = self
            .0
            .query_row(
                "select id,value from facts where subject=? and key=? and deleted=0 and superseded_by is null",
                params![subject, key],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        let tx = self
            .0
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let live = "subject=?1 and key=?2 and deleted=0 and superseded_by is null";
        let conflict = old.as_ref().map(|(id, v)| (id, v != value));
        if tx.execute(
            &format!("update facts set learned_at=?4,confidence=?5 where {live} and value=?3"),
            params![subject, key, value, time, confidence],
        )? == 0
        {
            // Reserve the next AUTOINCREMENT id under the writer lock. The FK is deferred to commit.
            tx.execute(&format!("update facts set superseded_by=(select seq+1 from sqlite_sequence where name='facts') where {live}"),[&subject,&key])?;
            tx.execute(
                "insert into facts(subject,key,value,learned_at,confidence) values(?,?,?,?,?)",
                params![subject, key, value, time, confidence],
            )?;
            let new_id = tx.last_insert_rowid();
            if let Some((old_id, true)) = conflict {
                tx.execute(
                    "insert into fact_conflicts(subject,key,old_fact,new_fact,status,created_at) values(?,?,?,?, 'open', ?)",
                    params![subject, key, old_id, new_id, time],
                )?;
            }
        }
        tx.commit()?;
        Ok(())
    }
    pub fn latest_message_id(&self) -> Result<Option<i64>> {
        Ok(self
            .0
            .query_row("select max(id) from messages where role='user'", [], |r| {
                r.get::<_, Option<i64>>(0)
            })
            .optional()?
            .flatten())
    }
    /// Attach source and event time to the live fact for this subject and key.
    pub fn fact_source_set(
        &self,
        subject: &str,
        key: &str,
        source_msg: Option<i64>,
        source_chunk: Option<i64>,
        event_time: Option<i64>,
    ) -> Result<()> {
        let subject = self.canonical("subject", subject)?;
        let key = self.canonical("key", key)?;
        let changed = self.0.execute(
            "update facts set source_msg=coalesce(?1,source_msg), source_chunk=coalesce(?2,source_chunk), event_time=coalesce(?3,event_time) where subject=?4 and key=?5 and deleted=0 and superseded_by is null",
            params![source_msg, source_chunk, event_time, subject, key],
        )?;
        if changed != 1 {
            return Err(Error::Invalid);
        }
        Ok(())
    }
    /// Return the live fact with its source statement, timestamps and links.
    pub fn fact_provenance(&self, subject: &str, key: &str) -> Result<Option<FactProvenance>> {
        let subject = self.canonical("subject", subject)?;
        let key = self.canonical("key", key)?;
        Ok(self
            .0
            .query_row(
                "select f.subject,f.key,f.value,f.learned_at,f.event_time,f.source_msg,f.source_chunk,coalesce(m.text,c.text) from facts f left join messages m on m.id=f.source_msg left join chunks c on c.id=f.source_chunk where f.subject=?1 and f.key=?2 and f.deleted=0 and f.superseded_by is null",
                params![subject, key],
                |r| {
                    Ok(FactProvenance {
                        subject: r.get(0)?,
                        key: r.get(1)?,
                        value: r.get(2)?,
                        learned_at: r.get(3)?,
                        event_time: r.get(4)?,
                        source_msg: r.get(5)?,
                        source_chunk: r.get(6)?,
                        source_text: r.get(7)?,
                    })
                },
            )
            .optional()?)
    }
    /// Apply an explicit owner correction. The old value stays in history, the
    /// new live fact keeps the correction source, and open conflicts are closed.
    pub fn correct_fact(
        &mut self,
        subject: &str,
        key: &str,
        value: &str,
        source_msg: Option<i64>,
        now: i64,
    ) -> Result<()> {
        let subject = self.canonical("subject", subject)?;
        let key = self.canonical("key", key)?;
        self.fact(&subject, &key, value, now, 1.0)?;
        self.fact_source_set(&subject, &key, source_msg, None, None)?;
        self.0.execute(
            "update fact_conflicts set status='resolved',resolved_choice='new',resolved_at=? where subject=? and key=? and status='open'",
            params![now, subject, key],
        )?;
        Ok(())
    }
    pub fn history(&self, subject: &str, key: &str) -> Result<Vec<String>> {
        let mut q=self.0.prepare("select value from facts where subject=? and key=? and deleted=0 order by id desc limit 100")?;
        let rows = q.query_map(
            [
                self.canonical("subject", subject)?,
                self.canonical("key", key)?,
            ],
            |r| r.get(0),
        )?;
        let mut values = rows.collect::<rusqlite::Result<Vec<_>>>()?;
        values.reverse();
        Ok(values)
    }
    pub fn message(&self, ts: i64, channel: &str, role: &str, msg: Message) -> Result<()> {
        let (text, redacted) = match msg {
            Message::Plain(t) => (t, false),
            Message::Sensitive => ("[redacted]", true),
        };
        self.0.execute(
            "insert into messages(ts,channel,role,text,redacted) values(?,?,?,?,?)",
            params![ts, channel, role, text, redacted],
        )?;
        Ok(())
    }
    pub fn chunk(&self, text: &str, ts: i64) -> Result<()> {
        if text.trim().is_empty() {
            return Err(Error::Invalid);
        }
        self.0.execute(
            "insert into chunks(text,ts,sha256) values(?,?,?) on conflict(sha256) do nothing",
            params![text, ts, hash(text.as_bytes())],
        )?;
        Ok(())
    }
    pub fn reminder(&self, text: &str, due: i64) -> Result<()> {
        self.0.execute(
            "insert into reminders(text,due) values(?,?)",
            params![text, due],
        )?;
        Ok(())
    }
    pub fn schedule(&self, text: &str, cron: &str, tz: &str, next: i64) -> Result<()> {
        self.0.execute(
            "insert into schedules(text,cron,tz,next_due) values(?,?,?,?)",
            params![text, cron, tz, next],
        )?;
        Ok(())
    }
    pub fn enqueue(&self, idem: &str, channel: &str, body: &str) -> Result<()> {
        self.0.execute(
            "insert into outbox(idem,channel,body) values(?,?,?) on conflict(idem) do nothing",
            [idem, channel, body],
        )?;
        Ok(())
    }
    pub fn job(&self, idem: &str, kind: &str, payload: &str, ts: i64) -> Result<()> {
        self.0.execute("insert into jobs(idem,kind,payload,created_at,updated_at) values(?,?,?,?,?4) on conflict(idem) do nothing",params![idem,kind,payload,ts])?;
        Ok(())
    }
    pub fn pack(
        &self,
        pack: &str,
        title: &str,
        body: &str,
        note: &str,
        version: &str,
    ) -> Result<()> {
        self.0.execute(
            "insert into pack_entries(pack,title,body,source_note,version) values(?,?,?,?,?)",
            [pack, title, body, note, version],
        )?;
        Ok(())
    }
}

fn contains_secret(c: &Connection, bytes: &[u8]) -> Result<bool> {
    Ok(c.query_row(
        "select exists(select 1 from vault where instr(?,value)>0)",
        [bytes],
        |r| r.get(0),
    )?)
}

fn checked(bytes: Vec<u8>, digest: String) -> Result<Secret<Vec<u8>>> {
    let value = Secret::new(bytes);
    if hash(value.expose()) != digest {
        return Err(Error::Corrupt);
    }
    Ok(value)
}
fn scrub(c: &Connection, text: &str) -> Result<()> {
    if text.is_empty() {
        return Err(Error::Invalid);
    }
    c.execute(
        "delete from messages where instr(normalise(text),?)>0",
        [text],
    )?;
    Ok(())
}
impl Store {
    pub fn vault(
        &self,
        label: &str,
        aliases: &[&str],
        secret: &Secret<Vec<u8>>,
        ts: i64,
    ) -> Result<()> {
        self.write_item(label, aliases, secret, ts, false)
    }
    pub fn put_item(&self, label: &str, secret: &Secret<Vec<u8>>, ts: i64) -> Result<()> {
        self.write_item(label, &[], secret, ts, true)
    }
    fn write_item(
        &self,
        label: &str,
        aliases: &[&str],
        secret: &Secret<Vec<u8>>,
        ts: i64,
        replace: bool,
    ) -> Result<()> {
        if aliases.len() > 64 || secret.expose().is_empty() || secret.expose().len() > 65536 {
            return Err(Error::Invalid);
        }
        let label = name(label)?;
        let aliases = aliases
            .iter()
            .map(|a| name(a))
            .collect::<Result<Vec<_>>>()?;
        let tx = self.0.unchecked_transaction()?;
        if replace
            && tx.execute(
                "update vault set value=?,value_sha256=?,updated_at=? where label=? and deleted=0",
                params![secret.expose(), hash(secret.expose()), ts, label],
            )? != 0
        {
            let names: String = tx.query_row(
                "select label||' '||coalesce(aliases,'') from vault where label=?",
                [label],
                |r| r.get(0),
            )?;
            if contains_secret(&tx, names.as_bytes())? {
                return Err(Error::Invalid);
            }
        } else {
            tx.execute("insert into vault(label,aliases,value,value_sha256,created_at,updated_at) values(?,?,?,?,?5,?5)",params![label,aliases.join("\n"),secret.expose(),hash(secret.expose()),ts])?;
            let id = tx.last_insert_rowid();
            if contains_secret(&tx, format!("{} {} ", label, aliases.join("\n")).as_bytes())? {
                return Err(Error::Invalid);
            }
            for n in std::iter::once(label).chain(aliases) {
                tx.execute(
                    "insert into vault_names(name,owner) values(?,?)",
                    params![n, id],
                )?;
            }
        }
        tx.execute(
            "update messages set text='[redacted]',redacted=1,
             channel=case when instr(cast(channel as blob),?1)>0 then '[redacted]' else channel end,
             role=case when instr(cast(role as blob),?1)>0 then '[redacted]' else role end
             where instr(cast(text as blob),?1)>0 or instr(cast(channel as blob),?1)>0
                or instr(cast(role as blob),?1)>0",
            [secret.expose()],
        )?;
        tx.commit()?;
        Ok(())
    }
    pub fn lookup(&self, label: &str) -> Result<Option<Secret<Vec<u8>>>> {
        let row=self.0.query_row("select value,value_sha256 from vault join vault_names on owner=id where name=? and deleted=0",[name(label)?],|r|Ok((r.get(0)?,r.get(1)?))).optional()?;
        row.map(|(v, h)| checked(v, h)).transpose()
    }
    pub fn forget_vault(&mut self, label: &str) -> Result<()> {
        let tx = self
            .0
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let id: i64 = tx.query_row(
            "select owner from vault_names where name=?",
            [name(label)?],
            |r| r.get(0),
        )?;
        tx.execute("delete from messages where exists(select 1 from vault_names where owner=? and instr(normalise(text),name)>0)",[id])?;
        tx.execute("delete from vault where id=?", [id])?;
        tx.commit()?;
        Ok(())
    }
    /// Open (unresolved) contradictions for a subject/key, or all if None.
    pub fn open_conflicts(
        &self,
        subject: Option<&str>,
        key: Option<&str>,
    ) -> Result<Vec<FactConflict>> {
        // Fetch all open conflicts then filter in Rust.
        let mut stmt = self.0.prepare(
            "select fc.id, fc.subject, fc.key, f1.value, f2.value, fc.status, fc.created_at \
             from fact_conflicts fc \
             left join facts f1 on f1.id=fc.old_fact \
             left join facts f2 on f2.id=fc.new_fact \
             where fc.status='open' order by fc.id",
        )?;
        let rows = stmt
            .query_map([], |r| {
                Ok(FactConflict {
                    id: r.get(0)?,
                    subject: r.get(1)?,
                    key: r.get(2)?,
                    old_value: r.get(3)?,
                    new_value: r.get(4)?,
                    status: r.get(5)?,
                    created_at: r.get(6)?,
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        let out = rows
            .into_iter()
            .filter(|c| subject.is_none_or(|s| c.subject == s) && key.is_none_or(|k| c.key == k))
            .collect();
        Ok(out)
    }

    /// Resolve a contradiction by choosing 'old' or 'new'. The chosen fact
    /// stays live; the other is superseded. Marks the conflict resolved.
    pub fn resolve_conflict(&mut self, id: i64, choice: &str, now: i64) -> Result<bool> {
        if id <= 0 || (choice != "old" && choice != "new") {
            return Err(Error::Invalid);
        }
        let conflict = self
            .0
            .query_row(
                "select subject,key,old_fact,new_fact,status from fact_conflicts where id=?",
                [id],
                |r| {
                    Ok((
                        r.get::<_, String>(0)?,
                        r.get::<_, String>(1)?,
                        r.get::<_, Option<i64>>(2)?,
                        r.get::<_, Option<i64>>(3)?,
                        r.get::<_, String>(4)?,
                    ))
                },
            )
            .optional()?;
        let Some((subject, key, old_fact, new_fact, status)) = conflict else {
            return Ok(false);
        };
        if status != "open" {
            return Ok(false);
        }
        let (keep, drop) = if choice == "old" {
            (old_fact, new_fact)
        } else {
            (new_fact, old_fact)
        };
        let tx = self
            .0
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        // Supersede the dropped fact if it is still live.
        if let Some(drop_id) = drop {
            tx.execute(
                "update facts set superseded_by=? where id=? and superseded_by is null",
                params![keep.unwrap_or(drop_id), drop_id],
            )?;
        }
        tx.execute(
            "update fact_conflicts set status='resolved', resolved_choice=?, resolved_at=? where id=?",
            params![choice, now, id],
        )?;
        tx.commit()?;
        let _ = (subject, key);
        Ok(true)
    }

    pub fn forget_fact(&mut self, subject: &str, key: &str) -> Result<()> {
        let s = self.canonical("subject", subject)?;
        let k = self.canonical("key", key)?;
        let tx = self
            .0
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        tx.execute("delete from messages where exists(select 1 from facts where subject=? and key=? and length(normalise(value))>0 and instr(normalise(text),normalise(value))>0)",[&s,&k])?;
        tx.execute("delete from facts where subject=? and key=?", [s, k])?;
        scrub(&tx, &name(subject)?)?;
        tx.commit()?;
        Ok(())
    }
    pub fn forget_chunk(&mut self, text: &str) -> Result<()> {
        let tx = self
            .0
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        if tx.execute("delete from chunks where text=?", [text])? > 0 {
            scrub(&tx, &norm(text))?;
        }
        tx.commit()?;
        Ok(())
    }
}
pub mod retrieval;

mod brain;
mod cloud;
mod migration;
pub use cloud::CloudJob;
pub mod scheduler;
#[cfg(test)]
mod stage03;
pub mod time;
pub use brain::Listing;
pub mod sync;
