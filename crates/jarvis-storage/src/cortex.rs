use super::*;
use serde_json::{json, Value};

/// One canonical record from the incremental change feed. `source_id` is stable
/// across changes to the same row; `revision` is the monotonic feed sequence.
#[derive(Clone, Debug, PartialEq)]
pub struct CanonicalRecord {
    pub seq: i64,
    pub revision: i64,
    pub source_table: String,
    pub source_id: String,
    pub row_id: i64,
    pub op: String,
    pub ts: i64,
    pub kind: String,
    pub payload: Value,
}

impl Store {
    /// Feed rows after a checkpoint, in sequence order, bounded by `limit`.
    /// Vault rows are never present. Any payload that would carry a vault
    /// secret is replaced by a tombstone so Cortex can remove derived data.
    pub fn cortex_changes(&self, after_seq: i64, limit: usize) -> Result<Vec<CanonicalRecord>> {
        let limit = limit.clamp(1, 500) as i64;
        let mut stmt = self.0.prepare(
            "select seq,table_name,row_id,op,revision,ts from cortex_changes
             where seq>?1 order by seq limit ?2",
        )?;
        let rows = stmt
            .query_map(params![after_seq, limit], |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, i64>(2)?,
                    r.get::<_, String>(3)?,
                    r.get::<_, i64>(4)?,
                    r.get::<_, i64>(5)?,
                ))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        let mut out = Vec::with_capacity(rows.len());
        for (seq, table, row_id, op, revision, ts) in rows {
            let kind = match table.as_str() {
                "facts" => "fact",
                "decisions" => "decision",
                "chunks" => "chunk",
                _ => continue,
            };
            let _ = revision;
            let mut record = CanonicalRecord {
                seq,
                revision: seq,
                source_table: table.clone(),
                source_id: format!("{table}:{row_id}"),
                row_id,
                op: op.clone(),
                ts,
                kind: kind.into(),
                payload: Value::Null,
            };
            if op == "del" {
                record.payload = json!({"tombstone": true});
                out.push(record);
                continue;
            }
            let payload = match table.as_str() {
                "facts" => self
                    .0
                    .query_row(
                        "select subject,key,value,learned_at,confidence,deleted,superseded_by is not null,source_chunk,source_msg
                         from facts where id=?",
                        [row_id],
                        |r| {
                            Ok(json!({
                                "subject": r.get::<_, String>(0)?,
                                "key": r.get::<_, String>(1)?,
                                "value": r.get::<_, String>(2)?,
                                "learned_at": r.get::<_, i64>(3)?,
                                "confidence": r.get::<_, f64>(4)?,
                                "deleted": r.get::<_, i64>(5)? != 0,
                                "superseded": r.get::<_, i64>(6)? != 0,
                                "source_chunk": r.get::<_, Option<i64>>(7)?,
                                "source_msg": r.get::<_, Option<i64>>(8)?,
                            }))
                        },
                    )
                    .optional()?,
                "decisions" => self
                    .0
                    .query_row(
                        "select subject,key,choice,reason,source,decided_at,confidence,superseded_by is not null,deleted
                         from decisions where id=?",
                        [row_id],
                        |r| {
                            Ok(json!({
                                "subject": r.get::<_, String>(0)?,
                                "key": r.get::<_, String>(1)?,
                                "choice": r.get::<_, String>(2)?,
                                "reason": r.get::<_, Option<String>>(3)?,
                                "source": r.get::<_, Option<String>>(4)?,
                                "decided_at": r.get::<_, i64>(5)?,
                                "confidence": r.get::<_, f64>(6)?,
                                "superseded": r.get::<_, i64>(7)? != 0,
                                "deleted": r.get::<_, i64>(8)? != 0,
                            }))
                        },
                    )
                    .optional()?,
                "chunks" => self
                    .0
                    .query_row(
                        "select text,ts,people,place,tags,deleted from chunks where id=?",
                        [row_id],
                        |r| {
                            Ok(json!({
                                "text": r.get::<_, String>(0)?,
                                "ts": r.get::<_, i64>(1)?,
                                "people": r.get::<_, Option<String>>(2)?,
                                "place": r.get::<_, Option<String>>(3)?,
                                "tags": r.get::<_, Option<String>>(4)?,
                                "deleted": r.get::<_, i64>(5)? != 0,
                            }))
                        },
                    )
                    .optional()?,
                _ => None,
            };
            match payload {
                None => {
                    // The row vanished between the trigger and the read: tombstone.
                    record.op = "del".into();
                    record.payload = json!({"tombstone": true});
                }
                Some(v) => {
                    let text = v.to_string();
                    if contains_secret(&self.0, text.as_bytes())? {
                        // Never transmit a record that contains vault bytes.
                        record.op = "del".into();
                        record.payload = json!({"tombstone": true, "redacted": true});
                    } else {
                        record.payload = v;
                    }
                }
            }
            out.push(record);
        }
        Ok(out)
    }

    pub fn cortex_max_seq(&self) -> Result<i64> {
        Ok(self
            .0
            .query_row("select coalesce(max(seq),0) from cortex_changes", [], |r| {
                r.get(0)
            })?)
    }

    /// Integrity fingerprint over the authoritative records visible to Cortex
    /// (facts, decisions, chunks). Used to verify a derived graph rebuild.
    pub fn cortex_fingerprint(&self) -> Result<String> {
        let mut sum = Sha256::new();
        for (sql, sep) in [
            (
                "select id||'|'||subject||'|'||key||'|'||value||'|'||deleted||'|'||coalesce(superseded_by,'') from facts order by id",
                '\n',
            ),
            (
                "select id||'|'||subject||'|'||key||'|'||choice||'|'||coalesce(reason,'')||'|'||deleted||'|'||coalesce(superseded_by,'') from decisions order by id",
                '\n',
            ),
            (
                "select id||'|'||sha256||'|'||deleted from chunks order by id",
                '\n',
            ),
        ] {
            let mut stmt = self.0.prepare(sql)?;
            let mut rows = stmt.query([])?;
            while let Some(r) = rows.next()? {
                let line: String = r.get(0)?;
                sum.update(line.as_bytes());
                sum.update([sep as u8]);
            }
        }
        Ok(format!("{:x}", sum.finalize()))
    }

    /// True when the text contains any vault value. Cortex must never receive
    /// or persist such text.
    pub fn cortex_contains_secret(&self, text: &str) -> Result<bool> {
        contains_secret(&self.0, text.as_bytes())
    }

    /// Verified live facts for deterministic extraction or context fallback.
    pub fn cortex_live_facts(&self, limit: usize) -> Result<Vec<FactProvenance>> {
        let limit = limit.clamp(1, 500) as i64;
        let mut stmt = self.0.prepare(
            "select f.subject,f.key,f.value,f.learned_at,f.event_time,f.source_msg,f.source_chunk,
                    (select text from messages where id=f.source_msg) from facts f
             where f.deleted=0 and f.superseded_by is null order by f.id limit ?",
        )?;
        let rows = stmt
            .query_map([limit], |r| {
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
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows)
    }

    /// Recent conversation text (safe, redacted messages only), newest first.
    pub fn cortex_recent_text(&self, limit: usize) -> Result<Vec<(i64, String)>> {
        let limit = limit.clamp(1, 200) as i64;
        let mut stmt = self
            .0
            .prepare("select id,text from messages where redacted=0 order by id desc limit ?")?;
        let rows = stmt
            .query_map([limit], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn change_feed_is_monotonic_idempotent_and_vault_free() {
        let mut db = Store::open(":memory:").unwrap();
        assert_eq!(db.cortex_max_seq().unwrap(), 0);
        db.fact("user", "city", "Delhi", 10, 1.0).unwrap();
        let feed = db.cortex_changes(0, 10).unwrap();
        assert_eq!(feed.len(), 1);
        assert_eq!(feed[0].kind, "fact");
        assert_eq!(feed[0].op, "put");
        assert_eq!(feed[0].source_id, "facts:1");
        let seq1 = feed[0].seq;
        // A correction bumps the sequence and produces a later revision for
        // the same stable source id plus a record for the new fact.
        db.correct_fact("user", "city", "Pune", None, 20).unwrap();
        let feed = db.cortex_changes(seq1, 20).unwrap();
        assert!(feed.len() >= 2);
        assert!(feed.iter().all(|r| r.seq > seq1));
        assert!(feed
            .iter()
            .any(|r| r.source_id == "facts:1" && r.payload["superseded"] == true));
        assert!(feed
            .iter()
            .any(|r| r.source_id == "facts:2" && r.payload["value"] == "Pune"));
        // Deletion becomes a tombstone with the same stable source id.
        db.forget_fact("user", "city").unwrap();
        let seq2 = db.cortex_max_seq().unwrap();
        let feed = db.cortex_changes(seq1 + 1, 50).unwrap();
        let dels: Vec<_> = feed.iter().filter(|r| r.op == "del").collect();
        assert!(!dels.is_empty());
        assert!(dels.iter().any(|r| r.source_id == "facts:1"));
        assert!(dels.iter().all(|r| r.payload["tombstone"] == true));
        assert!(db.cortex_max_seq().unwrap() >= seq2);
        // The feed never contains vault rows or vault bytes.
        let canary = b"JARVIS_CANARY_SECRET_7f3a91";
        db.vault("door", &[], &Secret::new(canary.to_vec()), 30)
            .unwrap();
        for r in db.cortex_changes(0, 500).unwrap() {
            let text = serde_json::to_string(&r.source_table).unwrap() + &r.payload.to_string();
            assert!(!text.contains("JARVIS_CANARY"));
            assert_ne!(r.source_table, "vault");
        }
        // Fingerprint changes when canonical memory changes.
        let a = db.cortex_fingerprint().unwrap();
        db.fact("user", "editor", "Helix", 40, 1.0).unwrap();
        let b = db.cortex_fingerprint().unwrap();
        assert_ne!(a, b);
    }
}
