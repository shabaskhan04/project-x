use super::*;
use rusqlite::types::Value;
pub(super) fn expr(words: &[String]) -> String {
    words
        .iter()
        .filter(|s| !s.is_empty())
        .map(|s| format!("\"{}\"", s.replace('"', "\"\"")))
        .collect::<Vec<_>>()
        .join(" OR ")
}
pub(super) fn grams(text: &str) -> Vec<String> {
    text.chars()
        .take(130)
        .collect::<Vec<_>>()
        .windows(3)
        .map(|w| w.iter().collect())
        .collect()
}
impl QueryPlan {
    fn filters(&self) -> (String, Vec<Value>) {
        let mut sql = "deleted=0".to_string();
        let mut args = vec![];
        if let Some((lo, hi)) = self.date_range {
            sql.push_str(" and ts<=? and coalesce(ts_end,ts)>=?");
            args.extend([Value::Integer(hi), Value::Integer(lo)]);
        }
        for (field, values) in [("people", &self.people), ("tags", &self.tags)] {
            for v in values {
                sql.push_str(&format!(
                    " and instr(' '||chunks.{field}||' ',' '||?||' ')>0"
                ));
                args.push(Value::Text(v.clone()));
            }
        }
        if let Some(place) = &self.place {
            sql.push_str(" and place=?");
            args.push(Value::Text(place.clone()));
        }
        (sql, args)
    }
}
type List = Vec<(i64, f64)>;
pub(super) fn top(list: &mut List, id: i64, score: f64) {
    let pos = list.partition_point(|&(i, s)| s > score || (s == score && i < id));
    if pos < 50 {
        list.insert(pos, (id, score));
        list.truncate(50);
    }
}
pub(super) fn fuse(lists: [List; 3], c: &Config) -> BTreeMap<i64, Hit> {
    let mut hits = BTreeMap::new();
    for (r, list) in lists.into_iter().enumerate() {
        for (i, (id, s)) in list.into_iter().take(50).enumerate() {
            let h = hits.entry(id).or_insert_with(|| Hit {
                id,
                ..Hit::default()
            });
            h.score += c.weights[r] / (61 + i) as f64;
            h.ranks[r] = Some(i + 1);
            if r == 0 {
                h.bm25 = Some(s)
            } else if r == 1 {
                h.cosine = Some(s)
            }
        }
    }
    hits
}
impl Hit {
    pub fn normalized(&self) -> f64 {
        self.bm25.map_or(0., |x| -x / (1. - x))
    }
    pub fn passes(&self, dense: f64, bm25: f64) -> bool {
        self.exact
            || self.cosine.is_some_and(|s| s >= dense)
            || (self.bm25.is_some() && self.normalized() >= bm25)
    }
}
impl Store {
    fn lexical(&self, p: &QueryPlan, index: &str, q: String, limit: usize) -> Result<List> {
        if q.is_empty() {
            return Ok(vec![]);
        }
        let (filter, mut args) = p.filters();
        args.push(q.into());
        let mut stmt=self.0.prepare(&format!("select id,rank from {index} join chunks on id={index}.rowid where {filter} and {index} match ? order by rank,id limit {limit}"))?;
        let rows = stmt.query_map(rusqlite::params_from_iter(args), |r| {
            Ok((r.get(0)?, r.get(1)?))
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }
    pub(super) fn dense(
        &self,
        p: &QueryPlan,
        e: &dyn Embedder,
        q: &str,
        subset: Option<&List>,
    ) -> Result<List> {
        if self.contains_secret(q)? {
            return Ok(Vec::new());
        }
        let vector = e.embed(q)?;
        let (mut filter, mut args) = p.filters();
        if let Some(ids) = subset {
            filter.push_str(&format!(
                " and chunks.id in ({})",
                ids.iter()
                    .map(|(id, _)| id.to_string())
                    .collect::<Vec<_>>()
                    .join(",")
            ));
        }
        // Prefer the active versioned index when its model matches the
        // configured embedder. A chat-model change never affects this choice.
        let active = self.active_index().ok().flatten();
        if let Some(index) = active.filter(|i| i.model == e.model()) {
            let mut stmt = self.0.prepare(&format!(
                "select chunks.id,v.vector from embedding_vectors v join chunks on chunks.id=v.chunk_id where v.index_id=? and {filter}"
            ))?;
            let mut all = vec![Value::Integer(index.id)];
            all.append(&mut args);
            let mut rows = stmt.query(rusqlite::params_from_iter(all))?;
            let mut list = vec![];
            while let Some(r) = rows.next()? {
                let v = r.get_ref(1)?.as_blob().map_err(|_| Error::Corrupt)?;
                top(&mut list, r.get(0)?, cosine(&vector, v)?);
            }
            return Ok(list);
        }
        args.push(e.model().to_owned().into());
        filter.push_str(" and emb_model=? and emb is not null");
        let mut stmt = self
            .0
            .prepare(&format!("select id,emb from chunks where {filter}"))?;
        let mut rows = stmt.query(rusqlite::params_from_iter(args))?;
        let mut list = vec![];
        while let Some(r) = rows.next()? {
            let v = r.get_ref(1)?.as_blob().map_err(|_| Error::Corrupt)?;
            top(&mut list, r.get(0)?, cosine(&vector, v)?);
        }
        Ok(list)
    }
    pub(super) fn rank(&self, p: &QueryPlan, c: &Config, e: &dyn Embedder) -> Result<Vec<Hit>> {
        let codes = !p.code_tokens.is_empty();
        let q = p.words.join(" ");
        let bm = self.lexical(p, "chunks_fts", expr(&p.words), 500)?;
        let mut strings: Vec<_> = p
            .code_tokens
            .iter()
            .chain(&p.quoted)
            .map(|x| x.expose().clone())
            .collect();
        if !codes && !q.is_empty() {
            strings.push(q.clone());
        }
        let tri = if codes || !p.quoted.is_empty() || p.words.len() <= 3 || bm.len() < 5 {
            let mut terms = strings.clone();
            if !codes {
                terms.extend(grams(&q));
            }
            self.lexical(p, "chunks_tri", expr(&terms), 50)?
        } else {
            vec![]
        };
        let dense = if codes || q.is_empty() {
            vec![]
        } else {
            let huge: bool = self.0.query_row(
                "select exists(select 1 from chunks limit 1 offset 100000)",
                [],
                |r| r.get(0),
            )?;
            let subset = if huge {
                let mut ids = bm.clone();
                ids.extend(&tri);
                Some(ids)
            } else {
                None
            };
            match self.dense(p, e, &q, subset.as_ref()) {
                Err(Error::Unavailable) => vec![],
                r => r?,
            }
        };
        let mut hits = vec![];
        let mut stmt=self.0.prepare("select text,ts,source_id,exists(select 1 from facts where source_chunk=chunks.id and superseded_by is not null),coalesce(people,''),place,coalesce(tags,'') from chunks where id=? and deleted=0")?;
        for mut h in fuse([bm, dense, tri], c).into_values() {
            let old: bool = stmt.query_row([h.id], |r| {
                h.text = r.get(0)?;
                h.ts = r.get(1)?;
                h.source = r.get(2)?;
                h.people = r.get(4)?;
                h.place = r.get(5)?;
                h.tags = r.get(6)?;
                r.get(3)
            })?;
            let text = h.text.to_lowercase();
            if !p.code_tokens.iter().all(|s| text.contains(s.expose())) {
                continue;
            }
            let quoted = p.quoted.iter().any(|s| text.contains(s.expose()));
            h.exact =
                codes || quoted || (h.ranks[2].is_some() && !q.is_empty() && text.contains(&q));
            if let Some(ts) = h.ts {
                h.score += 0.001
                    * 2f64.powf(
                        -(c.now.saturating_sub(ts).max(0) as f64)
                            / (86400. * c.half_life_days.max(1.)),
                    );
            }
            if quoted {
                h.score += 0.003
            }
            if !p.people.is_empty() {
                h.score += 0.001
            }
            if old {
                h.score -= 0.004
            }
            hits.push(h);
        }
        hits.sort_by(|a, b| b.score.total_cmp(&a.score));
        hits.truncate(c.k.min(50));
        Ok(hits)
    }
}
