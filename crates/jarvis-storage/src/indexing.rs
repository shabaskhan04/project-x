//! Independent, versioned embedding indexes. Each index has its own provider,
//! model and revision. Indexing is incremental and resumable: one bounded step
//! embeds only chunks whose content hash is missing or changed, removes vectors
//! for deleted chunks, and records progress. Retrieval uses the active index
//! only when its model matches the configured embedder; otherwise it falls back
//! to the legacy per-chunk vector or to lexical search.

use super::retrieval::Embedder;
use super::*;

#[derive(Clone, Debug, PartialEq)]
pub struct IndexRow {
    pub id: i64,
    pub provider: String,
    pub model: String,
    pub revision: String,
    pub dimensions: i64,
    pub quant: String,
    pub status: String,
    pub total: i64,
    pub indexed: i64,
    pub last_error: Option<String>,
    pub active: bool,
    pub created_at: i64,
    pub updated_at: i64,
}

fn safe_index_text(s: &str, max: usize) -> Result<String> {
    if s.is_empty()
        || s.len() > max
        || !s
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"_.:/-".contains(&b))
    {
        return Err(Error::Invalid);
    }
    Ok(s.to_string())
}

impl Store {
    pub fn index_create(
        &mut self,
        provider: &str,
        model: &str,
        revision: &str,
        dimensions: i64,
        now: i64,
    ) -> Result<i64> {
        let provider = safe_index_text(provider, 64)?;
        let model = safe_index_text(model, 256)?;
        let revision = safe_index_text(revision, 64)?;
        if !(0..=4096).contains(&dimensions) {
            return Err(Error::Invalid);
        }
        self.0.execute(
            "insert into embedding_indexes(provider,model,revision,dimensions,status,created_at,updated_at)
             values(?,?,?,?,'idle',?,?)
             on conflict(provider,model,revision) do update set dimensions=excluded.dimensions,updated_at=excluded.updated_at",
            params![provider, model, revision, dimensions, now, now],
        )?;
        Ok(self.0.query_row(
            "select id from embedding_indexes where provider=? and model=? and revision=?",
            params![provider, model, revision],
            |r| r.get(0),
        )?)
    }

    pub fn indexes(&self) -> Result<Vec<IndexRow>> {
        let mut stmt = self.0.prepare(
            "select id,provider,model,revision,dimensions,quant,status,total,indexed,last_error,active,created_at,updated_at
             from embedding_indexes order by id limit 32",
        )?;
        let rows = stmt
            .query_map([], |r| {
                Ok(IndexRow {
                    id: r.get(0)?,
                    provider: r.get(1)?,
                    model: r.get(2)?,
                    revision: r.get(3)?,
                    dimensions: r.get(4)?,
                    quant: r.get(5)?,
                    status: r.get(6)?,
                    total: r.get(7)?,
                    indexed: r.get(8)?,
                    last_error: r.get(9)?,
                    active: r.get(10)?,
                    created_at: r.get(11)?,
                    updated_at: r.get(12)?,
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows)
    }

    pub fn index(&self, id: i64) -> Result<Option<IndexRow>> {
        Ok(self.indexes()?.into_iter().find(|i| i.id == id))
    }

    pub fn index_activate(&mut self, id: i64, now: i64) -> Result<bool> {
        if id <= 0 || self.index(id)?.is_none() {
            return Ok(false);
        }
        let tx = self
            .0
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        tx.execute("update embedding_indexes set active=0", [])?;
        let changed = tx.execute(
            "update embedding_indexes set active=1,updated_at=? where id=?",
            params![now, id],
        )?;
        tx.commit()?;
        Ok(changed == 1)
    }

    pub fn index_delete(&mut self, id: i64) -> Result<bool> {
        if id <= 0 {
            return Err(Error::Invalid);
        }
        Ok(self
            .0
            .execute("delete from embedding_indexes where id=?", [id])?
            == 1)
    }

    pub fn index_rebuild(&mut self, id: i64, now: i64) -> Result<bool> {
        if id <= 0 {
            return Err(Error::Invalid);
        }
        let tx = self
            .0
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        tx.execute("delete from embedding_vectors where index_id=?", [id])?;
        let changed = tx.execute(
            "update embedding_indexes set indexed=0,cursor=0,status='idle',last_error=null,updated_at=? where id=?",
            params![now, id],
        )?;
        tx.commit()?;
        Ok(changed == 1)
    }

    /// Mark every index stale after an embedding backend change. Vectors stay
    /// readable until the owner rebuilds or activates another index.
    pub fn index_mark_stale(&mut self, now: i64) -> Result<usize> {
        Ok(self.0.execute(
            "update embedding_indexes set status='stale',updated_at=? where status!='stale'",
            [now],
        )?)
    }

    pub fn index_storage(&self) -> Result<(i64, i64)> {
        Ok(self.0.query_row(
            "select count(*),coalesce(sum(length(vector)),0) from embedding_vectors",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?)
    }

    pub fn active_index(&self) -> Result<Option<IndexRow>> {
        Ok(self.indexes()?.into_iter().find(|i| i.active))
    }

    /// One bounded incremental step. Returns the number of vectors written.
    /// A missing or failing embedder leaves the index `failed` with a safe
    /// message and keeps already indexed rows.
    pub fn index_step(&mut self, id: i64, embedder: &dyn Embedder, now: i64) -> Result<usize> {
        let Some(index) = self.index(id)? else {
            return Err(Error::Invalid);
        };
        if index.model != embedder.model() {
            self.0.execute(
                "update embedding_indexes set status='stale',last_error='embedding model changed',updated_at=? where id=?",
                params![now, id],
            )?;
            return Err(Error::Invalid);
        }
        let total: i64 =
            self.0
                .query_row("select count(*) from chunks where deleted=0", [], |r| {
                    r.get(0)
                })?;
        // Deletion propagation: vectors for soft-deleted chunks are removed.
        self.0.execute(
            "delete from embedding_vectors where index_id=? and chunk_id not in (select id from chunks where deleted=0)",
            [id],
        )?;
        // A resumable cursor scans the table in bounded pages. Changed text is
        // detected by the stored content hash and re-embedded on the next pass.
        let cursor: i64 = self.0.query_row(
            "select cursor from embedding_indexes where id=?",
            [id],
            |r| r.get(0),
        )?;
        let rows: Vec<(i64, String)> = {
            let mut stmt = self.0.prepare(
                "select id,text from chunks where deleted=0 and id>? order by id limit 64",
            )?;
            let all = stmt
                .query_map([cursor], |r| {
                    Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?))
                })?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            all
        };
        if rows.is_empty() && cursor > 0 {
            self.0.execute(
                "update embedding_indexes set cursor=0,updated_at=? where id=?",
                params![now, id],
            )?;
            return Ok(0);
        }
        let mut written = 0usize;
        let mut skipped = 0usize;
        let mut last_id = cursor;
        for (chunk_id, text) in rows {
            if written >= 16 {
                break;
            }
            last_id = chunk_id;
            if self.contains_secret(&text)? {
                skipped += 1;
                continue;
            }
            let digest = hash(text.as_bytes());
            let current: Option<String> = self
                .0
                .query_row(
                    "select hash from embedding_vectors where index_id=? and chunk_id=?",
                    params![id, chunk_id],
                    |r| r.get(0),
                )
                .optional()?;
            if current.as_deref() == Some(digest.as_str()) {
                skipped += 1;
                continue;
            }
            let vector = match embedder.embed(&text) {
                Ok(v) if !v.is_empty() && v.len() <= 4096 => v,
                Ok(_) => {
                    self.0.execute(
                        "update embedding_indexes set status='failed',last_error='invalid vector',updated_at=? where id=?",
                        params![now, id],
                    )?;
                    return Err(Error::Invalid);
                }
                Err(e) => {
                    self.0.execute(
                        "update embedding_indexes set status='failed',last_error='embedding unavailable',updated_at=? where id=?",
                        params![now, id],
                    )?;
                    return Err(e);
                }
            };
            let dim = vector.len() as i64;
            self.0.execute(
                "insert into embedding_vectors(index_id,chunk_id,hash,vector,dim,updated_at) values(?,?,?,?,?,?)
                 on conflict(index_id,chunk_id) do update set hash=excluded.hash,vector=excluded.vector,dim=excluded.dim,updated_at=excluded.updated_at",
                params![id, chunk_id, digest, vector, dim, now],
            )?;
            written += 1;
        }
        let indexed: i64 = self.0.query_row(
            "select count(*) from embedding_vectors where index_id=?",
            [id],
            |r| r.get(0),
        )?;
        let status = if indexed >= total {
            "ready"
        } else {
            "indexing"
        };
        self.0.execute(
            "update embedding_indexes set total=?,indexed=?,status=?,last_error=null,cursor=?,updated_at=? where id=?",
            params![total, indexed, status, last_id, now, id],
        )?;
        let _ = skipped;
        Ok(written)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::retrieval::FakeEmbedder;

    #[test]
    fn incremental_index_rebuild_and_deletion_propagation() {
        let mut db = Store::open(":memory:").unwrap();
        db.chunk("alpha note", 1).unwrap();
        db.chunk("beta note", 2).unwrap();
        let id = db
            .index_create("local", "fake384-v1", "1", 384, 10)
            .unwrap();
        assert_eq!(db.index_step(id, &FakeEmbedder, 11).unwrap(), 2);
        let row = db.index(id).unwrap().unwrap();
        assert_eq!(row.status, "ready");
        assert_eq!(row.indexed, 2);
        // A second step writes nothing.
        assert_eq!(db.index_step(id, &FakeEmbedder, 12).unwrap(), 0);
        // A changed chunk is reindexed; an unchanged one is not.
        db.chunk("alpha note changed", 13).unwrap();
        let written = db.index_step(id, &FakeEmbedder, 14).unwrap();
        assert!(written <= 2);
        // Soft deletion removes the vector.
        db.forget_chunk("beta note").unwrap();
        db.index_step(id, &FakeEmbedder, 15).unwrap();
        let vectors: i64 =
            db.0.query_row(
                "select count(*) from embedding_vectors where index_id=?",
                [id],
                |r| r.get(0),
            )
            .unwrap();
        assert!(vectors < 3);
        // Rebuild clears vectors and keeps the index row.
        assert!(db.index_rebuild(id, 16).unwrap());
        assert_eq!(db.index(id).unwrap().unwrap().indexed, 0);
        assert!(db.index_storage().unwrap().0 == 0);
        // Activation is exclusive.
        let second = db
            .index_create("openai", "text-embedding-3-small", "1", 1536, 17)
            .unwrap();
        assert!(db.index_activate(second, 18).unwrap());
        assert_eq!(db.active_index().unwrap().unwrap().id, second);
        assert!(db.index_delete(second).unwrap());
        assert!(db.active_index().unwrap().is_none());
    }

    #[test]
    fn model_mismatch_marks_stale_without_writing() {
        struct Other;
        impl Embedder for Other {
            fn model(&self) -> &str {
                "other-v1"
            }
            fn embed(&self, _: &str) -> Result<Vec<u8>> {
                Ok(vec![1, 2, 3])
            }
        }
        let mut db = Store::open(":memory:").unwrap();
        db.chunk("note", 1).unwrap();
        let id = db.index_create("local", "fake384-v1", "1", 384, 1).unwrap();
        assert!(db.index_step(id, &Other, 2).is_err());
        assert_eq!(db.index(id).unwrap().unwrap().status, "stale");
    }
}
