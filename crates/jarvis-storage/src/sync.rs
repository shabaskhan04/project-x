use super::*;
#[cfg(test)]
mod tests {
    use super::*;
    fn db_corruption_check(db: &mut Store, remote: &mut Memory, key: &Key) {
        db.0.execute("update vault set value_sha256='bad'", [])
            .unwrap();
        assert!(matches!(backup(db, remote, key, true), Err(Error::Corrupt)));
    }
    #[test]
    fn interrupted_duplicate_and_restore() {
        let mut db = Store::open(":memory:").unwrap();
        db.vault(
            "safe",
            &["door"],
            &Secret::new(b"private-test-bytes".to_vec()),
            1,
        )
        .unwrap();
        let key = derive(b"test", "fixture").unwrap();
        let mut remote = Memory {
            fail: true,
            ..Default::default()
        };
        assert!(backup(&mut db, &mut remote, &key, true).is_err());
        assert_eq!(pending(&db).unwrap(), 1);
        backup(&mut db, &mut remote, &key, true).unwrap();
        db.message(2, "api", "user", Message::Plain("distinctive message"))
            .unwrap();
        backup(&mut db, &mut remote, &key, false).unwrap();
        assert_eq!(pending(&db).unwrap(), 0);
        assert_eq!(remote.ops.len(), 2);
        assert!(remote
            .blocks
            .values()
            .all(|b| !b.windows(19).any(|s| s == b"distinctive message")));
        let expected = db.export().unwrap();
        drop(db);
        let mut target = Store::open(":memory:").unwrap();
        restore(&mut target, &mut remote, &key, None).unwrap();
        assert!(target.export().unwrap() == expected);
        assert!(target
            .lookup("door")
            .unwrap()
            .is_some_and(|v| v.expose() == b"private-test-bytes"));
        assert!(restore(
            &mut Store::open(":memory:").unwrap(),
            &mut remote,
            &Secret::new([0; 32]),
            None
        )
        .is_err());
        let mut protected = Store::open(":memory:").unwrap();
        protected.0.execute("delete from synonyms", []).unwrap();
        assert!(restore(&mut protected, &mut remote, &key, None).is_err());
        db_corruption_check(&mut target, &mut remote, &key);
        remote.ops.remove(&2);
        assert!(restore(
            &mut Store::open(":memory:").unwrap(),
            &mut remote,
            &key,
            None
        )
        .is_err());
    }

    /// Every SQLite table in the database must have an explicit backup
    /// decision. A new authoritative table without a policy fails this test.
    #[test]
    fn backup_policy_covers_every_table() {
        let db = Store::open(":memory:").unwrap();
        let virtuals: Vec<String> = db
            .0
            .prepare("select name from sqlite_master where type='table' and sql like 'CREATE VIRTUAL TABLE%'")
            .unwrap()
            .query_map([], |r| r.get(0))
            .unwrap()
            .collect::<rusqlite::Result<Vec<_>>>()
            .unwrap();
        let mut names: Vec<String> =
            db.0.prepare("select name from sqlite_master where type='table' order by name")
                .unwrap()
                .query_map([], |r| r.get(0))
                .unwrap()
                .collect::<rusqlite::Result<Vec<_>>>()
                .unwrap();
        // SQLite internal tables are excluded. FTS shadow tables are derived
        // from their virtual table and rebuilt by triggers on restore.
        names.retain(|n| {
            !n.starts_with("sqlite_")
                && !virtuals
                    .iter()
                    .any(|v| n == v || n.starts_with(&format!("{v}_")))
        });
        for name in names {
            let backed = TABLES.contains(&name.as_str());
            let local = DEVICE_LOCAL_TABLES.iter().any(|(t, _)| *t == name);
            assert!(
                backed || local,
                "table {name} has no backup policy; add it to TABLES or DEVICE_LOCAL_TABLES"
            );
            assert!(!(backed && local), "table {name} has two backup policies");
        }
    }

    #[test]
    fn restore_recovers_memory_tasks_and_unknown_work_safely() {
        let mut db = Store::open(":memory:").unwrap();
        let key = derive(b"drill-pass", "device-1").unwrap();
        db.fact("user", "city", "Delhi", 1, 1.).unwrap();
        db.correct_fact("user", "city", "Pune", None, 2).unwrap();
        db.record_decision(
            "user",
            "database",
            "SQLite",
            "local and durable",
            Some("chat"),
            3,
            1.,
        )
        .unwrap();
        db.reminder("Check the oven", 4).unwrap();
        db.task_create("chat", "remember the plan", "api", 5)
            .unwrap();
        let running = db.task_create("calendar", "Dentist", "api", 6).unwrap();
        db.task_update(running, "waiting_approval", None, Some("owner approval"), 7)
            .unwrap();
        db.task_approve(running, 8).unwrap();
        db.task_update(running, "running", None, None, 8).unwrap();
        db.worker_register("laptop", 9).unwrap();
        db.0.execute(
            "insert into worker_leases(task_id,worker_id,leased_at,expires_at) values(?,?,?,?)",
            rusqlite::params![running, 1, 8, 100],
        )
        .unwrap();
        let mut remote = Memory::default();
        backup(&mut db, &mut remote, &key, true).unwrap();
        let expected_history = db.history("user", "city").unwrap();
        let expected_decisions = db.decisions(10).unwrap();
        drop(db);
        let mut target = Store::open(":memory:").unwrap();
        restore(&mut target, &mut remote, &key, None).unwrap();
        assert_eq!(target.history("user", "city").unwrap(), expected_history);
        assert_eq!(
            target.decisions(10).unwrap().len(),
            expected_decisions.len()
        );
        assert_eq!(target.listing(Listing::Reminders).unwrap().len(), 1);
        assert_eq!(target.task(1).unwrap().unwrap().status, "queued");
        // In-flight calendar write is not automatically executable after restore.
        let restored = target.task(running).unwrap().unwrap();
        assert_eq!(restored.status, "unknown");
        assert!(restored.next_action.unwrap().contains("restored"));
        // Expired or active worker leases are never restored.
        let leases: i64 = target
            .0
            .query_row("select count(*) from worker_leases", [], |r| r.get(0))
            .unwrap();
        assert_eq!(leases, 0);
        let status: String = target
            .0
            .query_row("select status from workers", [], |r| r.get(0))
            .unwrap();
        assert_eq!(status, "offline");
    }
}

use chacha20poly1305::{
    aead::{Aead, Payload},
    KeyInit, XChaCha20Poly1305,
};
use ring::hmac;
use serde_json::{json, Value as Json};
use std::collections::BTreeMap;
pub type Key = Secret<[u8; 32]>;
pub fn derive(pass: &[u8], device: &str) -> Result<Key> {
    if pass.is_empty() || device.is_empty() {
        return Err(Error::Invalid);
    }
    let salt = Sha256::digest(format!("jarvis-backup-v1/{device}"));
    let mut key = [0; 32];
    argon2::Argon2::new(
        argon2::Algorithm::Argon2id,
        argon2::Version::V0x13,
        argon2::Params::new(32768, 3, 1, None).map_err(|_| Error::Invalid)?,
    )
    .hash_password_into(pass, &salt, &mut key)
    .map_err(|_| Error::Invalid)?;
    Ok(Secret::new(key))
}
fn cipher(key: &Key) -> XChaCha20Poly1305 {
    XChaCha20Poly1305::new(key.expose().into())
}
fn seal(key: &Key, id: &str, data: &[u8]) -> Result<Vec<u8>> {
    let mut nonce = [0; 24];
    getrandom::fill(&mut nonce).map_err(|_| Error::Unavailable)?;
    let mut out = nonce.to_vec();
    out.extend(
        cipher(key)
            .encrypt(
                (&nonce).into(),
                Payload {
                    msg: data,
                    aad: id.as_bytes(),
                },
            )
            .map_err(|_| Error::Invalid)?,
    );
    Ok(out)
}
fn open(key: &Key, id: &str, data: &[u8]) -> Result<Secret<Vec<u8>>> {
    let (nonce, msg) = data.split_at_checked(24).ok_or(Error::Corrupt)?;
    cipher(key)
        .decrypt(
            nonce.into(),
            Payload {
                msg,
                aad: id.as_bytes(),
            },
        )
        .map(Secret::new)
        .map_err(|_| Error::Corrupt)
}
#[derive(Clone)]
pub struct Op {
    pub seq: i64,
    pub ts: i64,
    pub table: String,
    pub pk: String,
    pub action: String,
    pub encrypted: Vec<u8>,
}
pub trait Remote {
    fn put(&mut self, id: &str, data: &[u8]) -> Result<()>;
    fn get(&mut self, id: &str) -> Result<Vec<u8>>;
    fn append(&mut self, ops: &[Op]) -> Result<()>;
    fn read(&mut self, after: i64, through: i64) -> Result<Vec<Op>>;
    fn publish(&mut self, id: &str, digest: &str, full: bool) -> Result<()>;
    fn latest(&mut self, full: bool) -> Result<Option<(String, String)>>;
}
/// Tables copied into encrypted snapshots and restores, in dependency order.
/// Every authoritative personal table must be listed here or in
/// `DEVICE_LOCAL_TABLES`; the schema coverage test enforces this.
pub const TABLES: &[&str] = &[
    "meta",
    "sources",
    "messages",
    "turns",
    "chunks",
    "embedding_indexes",
    "embedding_vectors",
    "facts",
    "vault",
    "vault_names",
    "reminders",
    "schedules",
    "outbox",
    "jobs",
    "pack_entries",
    "nodes",
    "synonyms",
    "cloud_budget",
    "cloud_control",
    "decisions",
    "fact_conflicts",
    "tasks",
    "task_events",
    "workers",
    "patches",
    "oplog",
    "sqlite_sequence",
];

/// Tables that are deliberately not restored from a backup because they are
/// device-local leases or regenerable state. Active leases must never be
/// restored as executable work on the phone.
pub const DEVICE_LOCAL_TABLES: &[(&str, &str)] = &[
    (
        "worker_leases",
        "active worker leases are device-local and expire on their own",
    ),
    (
        "cortex_changes",
        "canonical change feed is rebuilt from row history and is device-local",
    ),
];
const LIMIT: usize = 8 * 1024 * 1024;
type Blocks = BTreeMap<String, Vec<String>>;
fn block(remote: &mut dyn Remote, key: &Key, data: &[u8]) -> Result<String> {
    let tag = hmac::sign(&hmac::Key::new(hmac::HMAC_SHA256, key.expose()), data);
    let id = hash(tag.as_ref());
    remote.put(&id, &seal(key, &id, data)?)?;
    Ok(id)
}
fn load(remote: &mut dyn Remote, key: &Key, id: &str) -> Result<Secret<Vec<u8>>> {
    if id.len() != 64 || !id.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(Error::Corrupt);
    }
    open(key, id, &remote.get(id)?)
}
pub fn pending(db: &Store) -> Result<i64> {
    Ok(db
        .0
        .query_row("select count(*) from oplog where synced=0", [], |r| {
            r.get(0)
        })?)
}
fn verify(c: &Connection) -> Result<()> {
    let mut q = c.prepare("select value,value_sha256 from vault")?;
    let mut rows = q.query([])?;
    while let Some(r) = rows.next()? {
        checked(r.get(0)?, r.get(1)?)?;
    }
    Ok(())
}
fn manifest(remote: &mut dyn Remote, key: &Key, full: bool) -> Result<Option<(i64, Blocks)>> {
    let Some((id, digest)) = remote.latest(full)? else {
        return Ok(None);
    };
    let bytes = load(remote, key, &id)?;
    if hash(bytes.expose()) != digest {
        return Err(Error::Corrupt);
    }
    serde_json::from_slice(bytes.expose())
        .map(Some)
        .map_err(|_| Error::Corrupt)
}
fn operation(seq: i64, ts: i64, table: &str, pk: &str, action: &str) -> Vec<u8> {
    json!([seq, ts, table, pk, action]).to_string().into_bytes()
}
pub fn backup(db: &mut Store, remote: &mut dyn Remote, key: &Key, full: bool) -> Result<()> {
    let previous = manifest(remote, key, true)?;
    let head = manifest(remote, key, false)?;
    if head.is_some() != previous.is_some() {
        return Err(Error::Corrupt);
    }
    let full = full || previous.is_none();
    let tx = db.0.transaction()?;
    verify(&tx)?;
    let end: i64 = tx.query_row("select coalesce(max(seq),0) from oplog", [], |r| r.get(0))?;
    if head.as_ref().is_some_and(|(seq, _)| *seq > end) {
        return Err(Error::Invalid);
    }
    let mut batch = Vec::new();
    {
        let mut q = tx.prepare("select seq,ts,tbl,pk,op from oplog where synced=0 order by seq")?;
        let mut rows = q.query([])?;
        while let Some(row) = rows.next()? {
            let mut op = Op {
                seq: row.get(0)?,
                ts: row.get(1)?,
                table: row.get(2)?,
                pk: row.get(3)?,
                action: row.get(4)?,
                encrypted: vec![],
            };
            op.encrypted = seal(
                key,
                &format!("op/{}", op.seq),
                &operation(op.seq, op.ts, &op.table, &op.pk, &op.action),
            )?;
            batch.push(op);
            if batch.len() == 64 {
                remote.append(&batch)?;
                batch.clear();
            }
        }
        if !batch.is_empty() {
            remote.append(&batch)?;
        }
    }
    let mut blocks = Blocks::new();
    for &table in TABLES {
        let mut q = tx.prepare(&format!("select * from {table} order by rowid"))?;
        let n = q.column_count();
        let mut rows = q.query([])?;
        let mut buf = Secret::new(Vec::new());
        let ids = blocks.entry(table.into()).or_default();
        while let Some(r) = rows.next()? {
            let mut fields = Vec::new();
            for i in 0..n {
                fields.push(archive::encode(r.get_ref(i)?)?)
            }
            if table == "oplog" {
                fields[6] = 1.into();
            }
            let data = buf.expose_mut();
            serde_json::to_writer(&mut *data, &fields).map_err(|_| Error::Invalid)?;
            data.push(b'\n');
            if data.len() > LIMIT {
                return Err(Error::TooLarge);
            }
            if data.len() >= 128 * 1024 {
                ids.push(block(remote, key, data)?);
                data.clear();
            }
            if ids.len() > 16384 {
                return Err(Error::TooLarge);
            }
        }
        if !buf.expose().is_empty() {
            ids.push(block(remote, key, buf.expose())?)
        }
    }
    tx.commit()?;
    // Incrementals replace only changed table maps, including empty tables.
    if !full {
        if let Some((_, base)) = previous {
            blocks.retain(|name, ids| base.get(name) != Some(ids));
        }
    }
    if !full
        && head
            .as_ref()
            .is_some_and(|(seq, current)| *seq == end && current == &blocks)
    {
        db.0.execute("update oplog set synced=1 where seq<=? and synced=0", [end])?;
        return Ok(());
    }
    let data = serde_json::to_vec(&(end, blocks)).map_err(|_| Error::Invalid)?;
    if data.len() > LIMIT {
        return Err(Error::TooLarge);
    }
    let id = block(remote, key, &data)?;
    remote.publish(&id, &hash(&data), full)?;
    db.0.execute("update oplog set synced=1 where seq<=? and synced=0", [end])?;
    Ok(())
}
pub fn restore(
    db: &mut Store,
    remote: &mut dyn Remote,
    key: &Key,
    model: Option<&dyn retrieval::Embedder>,
) -> Result<()> {
    let (start, mut blocks) = manifest(remote, key, true)?.ok_or(Error::Unavailable)?;
    let (end, changes) = manifest(remote, key, false)?.ok_or(Error::Unavailable)?;
    if end < start {
        return Err(Error::Corrupt);
    }
    blocks.extend(changes);
    let tx = db.0.transaction()?;
    tx.execute_batch("pragma defer_foreign_keys=on")?;
    if !tx.query_row("select (select count(*) from synonyms)=2 and (select count(*) from synonyms where (domain,alias,canonical) in (('subject','my brother','brother'),('key','colour','color')))=2 and (select count(*) from cloud_control where enabled=0 and approved is null)=1",[],|r|r.get::<_,bool>(0))? {return Err(Error::Invalid)}
    for &table in TABLES {
        if !matches!(table, "cloud_control" | "synonyms")
            && tx.query_row(&format!("select exists(select 1 from {table})"), [], |r| {
                r.get::<_, bool>(0)
            })?
        {
            return Err(Error::Invalid);
        }
    }
    // Oplog triggers must not fire while archived rows are inserted: the
    // archived oplog is restored verbatim and verified below.
    let log_triggers: Vec<(String, String)> = {
        let mut q = tx.prepare(
            "select name,sql from sqlite_master where type='trigger' and name like 'log\\_%' escape '\\'",
        )?;
        let rows = q
            .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        rows
    };
    for (name, _) in &log_triggers {
        tx.execute_batch(&format!("drop trigger \"{}\"", name.replace('"', "\"\"")))?;
    }
    for &table in TABLES {
        if matches!(
            table,
            "cloud_control" | "synonyms" | "oplog" | "sqlite_sequence"
        ) {
            tx.execute(&format!("delete from {table}"), [])?;
        }
        let n = tx
            .prepare(&format!("select * from {table}"))?
            .column_count();
        let mut insert = tx.prepare(&format!(
            "insert into {table} values({})",
            vec!["?"; n].join(",")
        ))?;
        let mut count = 0i64;
        for id in blocks.get(table).ok_or(Error::Corrupt)? {
            let bytes = load(remote, key, id)?;
            for line in bytes
                .expose()
                .split(|b| *b == b'\n')
                .filter(|l| !l.is_empty())
            {
                let fields: Vec<Json> = serde_json::from_slice(line).map_err(|_| Error::Corrupt)?;
                let values = fields
                    .iter()
                    .map(archive::decode)
                    .collect::<Result<Vec<_>>>()?;
                insert.execute(rusqlite::params_from_iter(values))?;
                count += 1;
            }
        }
        if tx.query_row(&format!("select count(*) from {table}"), [], |r| {
            r.get::<_, i64>(0)
        })? != count
        {
            return Err(Error::Corrupt);
        }
    }
    // Restore safety: interrupted or in-flight work is never made
    // automatically executable. The owner must inspect it first. Workers
    // come back offline with no lease, so another worker can be paired.
    tx.execute(
        "update tasks set status='unknown', next_action='restored: check before resuming', updated_at=updated_at where status='running'",
        [],
    )?;
    tx.execute(
        "update workers set status='offline', lease_task=null, lease_expires=null",
        [],
    )?;
    tx.execute("delete from worker_leases", [])?;
    // The authenticated changed blocks contain the final row images. Validate every
    // post-snapshot trigger against the independent remote journal before commit.
    if tx.query_row("select coalesce(max(seq),0) from oplog", [], |r| {
        r.get::<_, i64>(0)
    })? != end
    {
        return Err(Error::Corrupt);
    }
    let mut cursor = start;
    while cursor < end {
        let ops = remote.read(cursor, end)?;
        if ops.is_empty() || ops.len() > 64 {
            return Err(Error::Corrupt);
        }
        for op in ops {
            let next: i64 =
                tx.query_row("select min(seq) from oplog where seq>?", [cursor], |r| {
                    r.get(0)
                })?;
            let data = open(key, &format!("op/{}", op.seq), &op.encrypted)?;
            if op.seq != next
                || op.seq > end
                || *data.expose() != operation(op.seq, op.ts, &op.table, &op.pk, &op.action)
                || tx.query_row(
                    "select count(*) from oplog where seq=? and ts=? and tbl=? and pk=? and op=?",
                    params![op.seq, op.ts, op.table, op.pk, op.action],
                    |r| r.get::<_, i64>(0),
                )? != 1
            {
                return Err(Error::Corrupt);
            }
            cursor = next;
        }
    }
    for (_, ddl) in &log_triggers {
        tx.execute_batch(ddl)?;
    }
    verify(&tx)?;
    tx.commit()?;
    if let Some(m) = model {
        while retrieval::BatchEmbedder(m).step(db)? > 0 {}
    }
    Ok(())
}

#[cfg(test)]
#[derive(Default)]
pub struct Memory {
    blocks: BTreeMap<String, Vec<u8>>,
    ops: BTreeMap<i64, Op>,
    base: Option<(String, String)>,
    head: Option<(String, String)>,
    fail: bool,
}
#[cfg(test)]
impl Remote for Memory {
    fn put(&mut self, id: &str, data: &[u8]) -> Result<()> {
        self.blocks
            .entry(id.into())
            .or_insert_with(|| data.to_vec());
        Ok(())
    }
    fn get(&mut self, id: &str) -> Result<Vec<u8>> {
        self.blocks.get(id).cloned().ok_or(Error::Unavailable)
    }
    fn append(&mut self, ops: &[Op]) -> Result<()> {
        for op in ops {
            self.ops.entry(op.seq).or_insert_with(|| op.clone());
        }
        if std::mem::take(&mut self.fail) {
            return Err(Error::Unavailable);
        }
        Ok(())
    }
    fn read(&mut self, after: i64, through: i64) -> Result<Vec<Op>> {
        Ok(self
            .ops
            .range(after + 1..=through)
            .take(64)
            .map(|(_, v)| v.clone())
            .collect())
    }
    fn publish(&mut self, id: &str, digest: &str, full: bool) -> Result<()> {
        self.head = Some((id.into(), digest.into()));
        if full {
            self.base = self.head.clone()
        }
        Ok(())
    }
    fn latest(&mut self, full: bool) -> Result<Option<(String, String)>> {
        Ok(if full {
            self.base.clone()
        } else {
            self.head.clone()
        })
    }
}
pub fn drill(remote: &mut dyn Remote, key: &Key) -> Result<()> {
    let mut source = Store::open(":memory:")?;
    let mut random = [0; 32];
    getrandom::fill(&mut random).map_err(|_| Error::Unavailable)?;
    let secret = Secret::new(hash(&random).into_bytes());
    source.vault("fixture", &[], &secret, 1)?;
    backup(&mut source, remote, key, true)?;
    source.message(2, "api", "user", Message::Plain("restore drill"))?;
    backup(&mut source, remote, key, false)?;
    let export = source.export()?;
    drop(source);
    let mut target = Store::open(":memory:")?;
    restore(&mut target, remote, key, None)?;
    if target.export()? != export
        || target
            .lookup("fixture")?
            .is_none_or(|v| v.expose() != secret.expose())
    {
        return Err(Error::Corrupt);
    }
    Ok(())
}

#[derive(PartialEq, Eq)]
pub enum Command {
    Status,
    Snapshot,
}
pub fn command(key: &Key, id: &str, body: &[u8], signature: &[u8]) -> Result<Command> {
    if body.len() > 64 || id.len() != 36 {
        return Err(Error::Invalid);
    }
    let signing = hmac::Key::new(hmac::HMAC_SHA256, key.expose());
    hmac::verify(&signing, &[id.as_bytes(), body].concat(), signature)
        .map_err(|_| Error::Invalid)?;
    match open(key, id, body)?.expose().as_slice() {
        b"status" => Ok(Command::Status),
        b"snapshot" => Ok(Command::Snapshot),
        _ => Err(Error::Invalid),
    }
}
pub fn sign_command(key: &Key, id: &str, action: &str) -> Result<(Vec<u8>, Vec<u8>)> {
    if !matches!(action, "status" | "snapshot") {
        return Err(Error::Invalid);
    }
    let body = seal(key, id, action.as_bytes())?;
    let tag = hmac::sign(
        &hmac::Key::new(hmac::HMAC_SHA256, key.expose()),
        &[id.as_bytes(), &body].concat(),
    );
    Ok((body, tag.as_ref().to_vec()))
}
#[test]
fn unsigned_mail_rejected() {
    let id = "00000000-0000-4000-8000-000000000001";
    let key = Secret::new([1; 32]);
    let (body, sig) = sign_command(&key, id, "status").unwrap();
    assert!(command(&key, id, &body, &[]).is_err());
    assert!(matches!(
        command(&key, id, &body, &sig),
        Ok(Command::Status)
    ));
    assert!(sign_command(&key, id, "shell").is_err());
}
pub fn public_search(db: &Store, tables: &[String]) -> Result<Vec<Json>> {
    let tx = db.0.unchecked_transaction()?;
    let mut data = Vec::new();
    let mut size = 0;
    for table in tables {
        let sql = match table.as_str() {
            "chunks" => "select id,text,emb from chunks where deleted=0 order by id desc limit 500",
            "pack_entries" => {
                "select id,title||' '||body,emb from pack_entries order by id desc limit 500"
            }
            _ => return Err(Error::Invalid),
        };
        let mut q = tx.prepare(sql)?;
        let mut rows = q.query([])?;
        while let Some(row) = rows.next()? {
            let text: String = row.get(1)?;
            if contains_secret(&tx, text.as_bytes())? {
                continue;
            }
            let vector: Option<Vec<u8>> = row.get(2)?;
            let vector = vector
                .filter(|v| !v.is_empty() && v.len() <= 4096)
                .map(|v| v.into_iter().map(|b| b as i8).collect::<Vec<_>>());
            let entry =
                json!({"source":table,"pk":row.get::<_,i64>(0)?,"body":text,"embedding":vector});
            let bytes = serde_json::to_vec(&entry).map_err(|_| Error::Invalid)?;
            size += bytes.len();
            if size > 512 * 1024 {
                return Ok(data);
            }
            if !contains_secret(&tx, &bytes)? {
                data.push(entry)
            }
        }
    }
    Ok(data)
}
