use super::*;
use jarvis_core::Net;
use serde_json::{json, Value};

pub trait Embedder {
    fn model(&self) -> &str;
    fn embed(&self, text: &str) -> Result<Vec<u8>>;
}
fn quantize(v: &[f64]) -> Result<Vec<u8>> {
    let length = v.iter().map(|x| x * x).sum::<f64>().sqrt();
    if !length.is_finite() || length == 0. || v.len() > 4096 {
        return Err(Error::Invalid);
    }
    Ok(v.iter()
        .map(|x| (127. * (x / length)).round() as i8 as u8)
        .collect())
}
pub struct FakeEmbedder;
impl Embedder for FakeEmbedder {
    fn model(&self) -> &str {
        "fake384-v1"
    }
    fn embed(&self, text: &str) -> Result<Vec<u8>> {
        let mut v = [0.; 384];
        for w in text
            .to_lowercase()
            .split(|c: char| !c.is_alphanumeric())
            .filter(|w| !w.is_empty())
        {
            let h = w
                .bytes()
                .fold(0u32, |h, b| h.wrapping_mul(16777619) ^ b as u32);
            v[(h % 384) as usize] += if h >> 31 == 0 { 1. } else { -1. };
        }
        quantize(&v)
    }
}
pub struct HttpEmbedder<'a> {
    pub net: &'a dyn Net,
    pub port: u16,
    pub model: &'a str,
}
impl Embedder for HttpEmbedder<'_> {
    fn model(&self) -> &str {
        self.model
    }
    fn embed(&self, text: &str) -> Result<Vec<u8>> {
        if text.len() > 65536 || self.model.len() > 256 {
            return Err(Error::TooLarge);
        }
        let body = json!({"model":self.model,"input":text}).to_string();
        let bytes = self
            .net
            .embeddings(self.port, body.as_bytes())
            .map_err(|_| Error::Unavailable)?;
        let response: Value = serde_json::from_slice(&bytes).map_err(|_| Error::Invalid)?;
        let v = response["data"][0]["embedding"]
            .as_array()
            .ok_or(Error::Invalid)?
            .iter()
            .map(|x| x.as_f64().ok_or(Error::Invalid))
            .collect::<Result<Vec<_>>>()?;
        quantize(&v)
    }
}

pub struct BatchEmbedder<'a>(pub &'a dyn Embedder);
impl BatchEmbedder<'_> {
    // Each completed row is a checkpoint. A model change invalidates label vectors together.
    pub fn step(&self, db: &Store) -> Result<usize> {
        let model = self.0.model();
        if model.is_empty() || model.len() > 256 {
            return Err(Error::Invalid);
        }
        let tx = db.0.unchecked_transaction()?;
        if !current_labels(db, model)? {
            tx.execute(
                "update vault set label_emb=null,label_emb_scale=null where label_emb is not null",
                [],
            )?;
            tx.execute(
                "insert or replace into meta values('label_model',?)",
                [model],
            )?;
        }
        tx.commit()?;
        let mut count = 0;
        let queries = [
            ("select id,text from chunks where deleted=0 and not exists(select 1 from vault v where instr(cast(chunks.text as blob),v.value)>0) and (emb_model is not ?1 or emb is null or coalesce(emb_provider,'')<>?2 or coalesce(emb_index_status,'')<>'indexed') limit 32",
             "update chunks set emb=?1,emb_dim=length(?1),emb_scale=1,emb_model=?2,emb_provider=?3,emb_revision=?4,emb_quant='int8-l2',emb_norm='l2',emb_hash=?5,emb_index_status='indexed',emb_privacy='local' where id=?6 and text=?7"),
            ("select id,label||' '||coalesce(aliases,'')||' '||coalesce(description,'') from vault
              where deleted=0 and label_emb is null and ?1=(select v from meta where k='label_model') limit 32",
             "update vault set label_emb=?1,label_emb_scale=1
              where ?2=(select v from meta where k='label_model') and id=?3
              and label||' '||coalesce(aliases,'')||' '||coalesce(description,'')=?4")
        ];
        let provider = model.split(':').next().unwrap_or("configured");
        for (idx, (sql, update)) in queries.into_iter().enumerate() {
            let mut stmt = db.0.prepare(sql)?;
            let rows = if idx == 0 {
                stmt.query_map(rusqlite::params![model, provider], |r| {
                    Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?))
                })?
                .collect::<rusqlite::Result<Vec<_>>>()?
            } else {
                stmt.query_map([model], |r| {
                    Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?))
                })?
                .collect::<rusqlite::Result<Vec<_>>>()?
            };
            for (id, text) in rows {
                if db.contains_secret(&text)? {
                    continue;
                }
                let vector = self.0.embed(&text)?;
                if vector.is_empty() || vector.len() > 4096 {
                    return Err(Error::Invalid);
                }
                let digest = hash(text.as_bytes());
                count += if idx == 0 {
                    db.0.execute(
                        update,
                        params![vector, model, provider, "1", digest, id, text],
                    )?
                } else {
                    db.0.execute(update, params![vector, model, id, text])?
                };
            }
        }
        Ok(count)
    }
}
pub(super) fn current_labels(db: &Store, model: &str) -> Result<bool> {
    Ok(db.0.query_row(
        "select exists(select 1 from meta where k='label_model' and v=?)",
        [model],
        |r| r.get(0),
    )?)
}
use super::dot::dot;
pub(super) fn cosine(a: &[u8], b: &[u8]) -> Result<f64> {
    if a.len() != b.len() || a.is_empty() || a.len() > 4096 {
        return Err(Error::Corrupt);
    }
    // i8 and u8 have identical alignment and all bit patterns are valid.
    fn signed(v: &[u8]) -> &[i8] {
        unsafe { std::slice::from_raw_parts(v.as_ptr().cast(), v.len()) }
    }
    Ok(dot(signed(a), signed(b)) as f64 / 16129.)
}
