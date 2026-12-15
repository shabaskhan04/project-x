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

mod archive;
mod bundle;
mod decisions;
mod tasks;
pub use archive::MAX_ARCHIVE;
pub use decisions::Decision;
pub use tasks::{Task, STATES as TASK_STATES};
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
        5 => return Ok(()),
        4 => {
            tx.execute_batch(include_str!("005.sql"))?;
            tx.commit()?;
            return Ok(());
        }
        3 => {
            add_task_payload(&tx)?;
            tx.execute_batch(include_str!("005.sql"))?;
            tx.commit()?;
            return Ok(());
        }
        2 => {
            tx.execute_batch(include_str!("003.sql"))?;
            add_task_payload(&tx)?;
            tx.execute_batch(include_str!("005.sql"))?;
            tx.commit()?;
            return Ok(());
        }
        1 => {
            tx.execute_batch(include_str!("002.sql"))?;
            tx.execute_batch(include_str!("003.sql"))?;
            add_task_payload(&tx)?;
            tx.execute_batch(include_str!("005.sql"))?;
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
        let tx = self
            .0
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let live = "subject=?1 and key=?2 and deleted=0 and superseded_by is null";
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
        }
        tx.commit()?;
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
pub use cloud::CloudJob;
pub mod scheduler;
#[cfg(test)]
mod stage03;
pub mod time;
pub use brain::Listing;
pub mod sync;
