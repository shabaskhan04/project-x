use super::*;
use serde_json::Value;
fn string<'a>(item: &'a Value, key: &str) -> Result<&'a str> {
    item[key].as_str().ok_or(Error::Invalid)
}
fn array(item: &Value) -> Result<&[Value]> {
    item.as_array().map(Vec::as_slice).ok_or(Error::Invalid)
}

pub fn locomo(input: &[u8]) -> Result<[[f64; 2]; 4]> {
    if input.len() > MAX_ARCHIVE {
        return Err(Error::TooLarge);
    }
    let data: Value = serde_json::from_slice(input).map_err(|_| Error::Invalid)?;
    let mut scores = [[0., 0.]; 4];
    let c = Config::default();
    for sample in array(&data)? {
        let db = Store::open(":memory:")?;
        let mut map = BTreeMap::new();
        for (key, session) in sample["conversation"].as_object().ok_or(Error::Invalid)? {
            if !key.starts_with("session_") || !session.is_array() {
                continue;
            }
            for turn in array(session)? {
                let id = string(turn, "dia_id")?;
                db.chunk(
                    &format!(
                        "{}: {} [{id}]",
                        string(turn, "speaker")?,
                        string(turn, "text")?
                    ),
                    0,
                )?;
                map.insert(id, db.0.last_insert_rowid());
            }
        }
        while BatchEmbedder(&FakeEmbedder).step(&db)? > 0 {}
        for qa in array(&sample["qa"])? {
            let index = match qa["category"].as_u64() {
                Some(i @ 1..=4) => i as usize - 1,
                Some(5) => continue,
                _ => return Err(Error::Invalid),
            };
            let evidence = array(&qa["evidence"])?;
            if evidence.is_empty() {
                continue;
            }
            let p = db.analyze(string(qa, "question")?, &c)?;
            let hits = if p.wants_secret {
                vec![]
            } else {
                db.rank(&p, &c, &FakeEmbedder)?
            };
            let found = evidence
                .iter()
                .filter_map(Value::as_str)
                .filter_map(|id| map.get(id))
                .filter(|&&id| hits.iter().any(|h| h.id == id))
                .count();
            scores[index][0] += found as f64 / evidence.len() as f64;
            scores[index][1] += 1.;
        }
    }
    Ok(scores)
}
impl Store {
    pub fn thresholds(&self, c: &mut Config) -> Result<()> {
        for (key, field) in [("dense", &mut c.dense), ("bm25", &mut c.bm25)] {
            if let Some(value) = self
                .0
                .query_row("select v from meta where k=?", [key], |r| {
                    r.get::<_, String>(0)
                })
                .optional()?
            {
                *field = value.parse().map_err(|_| Error::Corrupt)?;
            }
        }
        Ok(())
    }
    pub fn tune(&self, input: &[u8], e: &dyn Embedder) -> Result<(f64, f64, f64)> {
        if input.len() > MAX_ARCHIVE {
            return Err(Error::TooLarge);
        }
        let mut cases = vec![];
        let c = Config::default();
        for line in std::str::from_utf8(input)
            .map_err(|_| Error::Invalid)?
            .lines()
        {
            if cases.len() >= 10000 {
                return Err(Error::TooLarge);
            }
            let v: Value = serde_json::from_str(line).map_err(|_| Error::Invalid)?;
            let p = self.analyze(string(&v, "query")?, &c)?;
            if p.wants_secret {
                return Err(Error::Invalid);
            }
            let mut h = self.rank(&p, &c, e)?.into_iter().next();
            if let Some(hit) = h.as_mut() {
                hit.text = String::new();
            }
            cases.push((h, v["answerable"].as_bool().ok_or(Error::Invalid)?));
        }
        let positives = cases.iter().filter(|x| x.1).count();
        if positives == 0 || positives == cases.len() {
            return Err(Error::Invalid);
        }
        let mut best = (-1., 0., 0.);
        for i in (0..=101).rev() {
            for j in (0..=101).rev() {
                let (d, b) = (i as f64 / 100., j as f64 / 100.);
                let (mut tp, mut accepted) = (0, 0);
                for (hit, yes) in &cases {
                    if hit.as_ref().is_some_and(|h| h.passes(d, b)) {
                        accepted += 1;
                        tp += usize::from(*yes);
                    }
                }
                let f = 5. * tp as f64 / (positives + 4 * accepted) as f64;
                if f > best.0 {
                    best = (f, d, b);
                }
            }
        }
        self.0.execute(
            "insert or replace into meta(k,v) values('dense',?),('bm25',?)",
            [best.1.to_string(), best.2.to_string()],
        )?;
        Ok(best)
    }
}
