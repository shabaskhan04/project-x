use super::*;
use serde_json::Value;

fn field<'a>(row: &'a Value, key: &str, max: usize) -> Result<&'a str> {
    row[key]
        .as_str()
        .filter(|s| s.len() <= max && !s.contains('\0'))
        .ok_or(Error::Invalid)
}
fn timestamp(v: &Value) -> Result<Option<i64>> {
    if v.is_null() {
        return Ok(None);
    }
    v.as_i64()
        .filter(|t| (-62135596800..=253402300799).contains(t))
        .map(Some)
        .ok_or(Error::Invalid)
}
impl Store {
    pub fn import_bundle(&mut self, path: &str) -> Result<usize> {
        use rusqlite::OpenFlags as F;
        let input =
            Connection::open_with_flags(path, F::SQLITE_OPEN_READ_ONLY | F::SQLITE_OPEN_NOFOLLOW)?;
        input.set_limit(rusqlite::limits::Limit::SQLITE_LIMIT_LENGTH, 262144)?;
        input.execute_batch("pragma trusted_schema=off;pragma cache_size=-2048;begin")?;
        let tables: i64 = input.query_row(
            "select count(*) from sqlite_schema where type='table'
             and name in ('manifest','items') and sql like 'CREATE TABLE%'",
            [],
            |r| r.get(0),
        )?;
        if tables != 2 {
            return Err(Error::Invalid);
        }
        let (model, count, digest): (String, i64, String) = input.query_row(
            "select model,n,digest from manifest where version=1 and complete=1",
            [],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )?;
        if !(0..=1_000_000).contains(&count)
            || model.is_empty()
            || model.len() > 256
            || self.contains_secret(&model)?
        {
            return Err(Error::Invalid);
        }
        let tx = self.0.transaction()?;
        let mut stmt = input.prepare("select payload,emb,checksum from items order by rowid")?;
        let mut rows = stmt.query([])?;
        let mut sum = Sha256::new();
        sum.update(model.as_bytes());
        let mut added = 0;
        for _ in 0..count {
            let row = rows.next()?.ok_or(Error::Corrupt)?;
            let payload = Secret::new(row.get::<_, String>(0)?);
            let emb: Vec<u8> = row.get(1)?;
            let checksum: String = row.get(2)?;
            if emb.is_empty()
                || emb.len() > 4096
                || hash(&[payload.expose().as_bytes(), &emb].concat()) != checksum
            {
                return Err(Error::Corrupt);
            }
            sum.update(checksum);
            let v: Value = serde_json::from_str(payload.expose()).map_err(|_| Error::Invalid)?;
            let text = field(&v, "text", 65536)?;
            let source = field(&v, "source", 64)?;
            let people = field(&v, "people", 1024)?;
            let place = field(&v, "place", 1024)?;
            if text.trim().is_empty()
                || source.len() != 64
                || !source.bytes().all(|b| b.is_ascii_hexdigit())
            {
                return Err(Error::Invalid);
            }
            for s in [text, people, place] {
                if contains_secret(&tx, s.as_bytes())? {
                    return Err(Error::Invalid);
                }
            }
            tx.prepare_cached(
                "insert into sources(kind,sha256,imported_at) values('bundle',?,unixepoch())
                 on conflict(sha256) do nothing",
            )?
            .execute([source])?;
            added += tx
                .prepare_cached(
                    "insert into chunks(source_id,text,ts,ts_end,people,place,sha256,
                                    emb_model,emb_dim,emb,emb_scale)
                 values((select id from sources where sha256=?),?,?,?,?,?,?,?,?,?,1)
                 on conflict(sha256) do nothing",
                )?
                .execute(params![
                    source,
                    text,
                    timestamp(&v["ts"])?,
                    timestamp(&v["end"])?,
                    people,
                    place,
                    hash(text.as_bytes()),
                    model,
                    emb.len() as i64,
                    emb
                ])?;
        }
        if rows.next()?.is_some() || format!("{:x}", sum.finalize()) != digest {
            return Err(Error::Corrupt);
        }
        tx.commit()?;
        Ok(added)
    }
}
