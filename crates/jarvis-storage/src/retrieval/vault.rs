use super::*;
use rank::{expr, fuse, grams, top};
impl Config {
    pub fn reveal(&self) -> bool {
        match self.channel {
            Channel::Local => true,
            Channel::Speech => self.confirmed,
            Channel::Telegram => self.pin_verified && matches!(self.delete_seconds, Some(1..=60)),
            Channel::Api | Channel::Mcp => self.vault_read,
        }
    }
}
impl Store {
    pub(super) fn vault_answer(
        &self,
        p: &QueryPlan,
        c: &Config,
        e: &dyn Embedder,
    ) -> Result<Answer> {
        if !c.reveal() {
            return Ok(Answer::Denied);
        }
        if !p.exact_names.is_empty() {
            let mut labels = BTreeMap::new();
            for n in &p.exact_names {
                if let Some(label)=self.0.query_row("select label from vault join vault_names on owner=id where name=? and deleted=0",[n],|r|r.get::<_,String>(0)).optional()?{labels.insert(label,n);}
            }
            if labels.len() > 1 {
                return Ok(Answer::Labels(labels.into_keys().take(3).collect()));
            }
            if let Some(n) = labels.values().next() {
                return Ok(self.lookup(n)?.map_or(Answer::Missing, Answer::Value));
            }
        }
        let words: Vec<_> = p
            .words
            .iter()
            .filter(|s| {
                !VAULT.contains(&s.as_str())
                    && !matches!(s.as_str(), "starting" | "starts" | "with" | "containing")
            })
            .cloned()
            .collect();
        let q = words.join(" ");
        if c.index_values {
            let mut found = vec![];
            for s in p.code_tokens.iter().chain(&p.quoted) {
                let fragment = s.expose();
                let query = expr(&grams(fragment)).replace("\" OR \"", "\" AND \"");
                if query.is_empty() {
                    continue;
                }
                let mut stmt=self.0.prepare("select label from vault_value_tri join vault on id=vault_value_tri.rowid where vault_value_tri match ? and deleted=0 and instr(lower(cast(vault.value as text)),?)>0 order by id limit 3")?;
                for row in stmt.query_map([&query, fragment], |r| r.get::<_, String>(0))? {
                    let label = row?;
                    if !found.contains(&label) {
                        found.push(label)
                    }
                    if found.len() == 3 {
                        return Ok(Answer::Labels(found));
                    }
                }
            }
            if !found.is_empty() {
                return Ok(Answer::Labels(found));
            }
        }
        let content: Vec<_> = words
            .iter()
            .filter(|w| w.chars().any(char::is_alphabetic))
            .cloned()
            .collect();
        let mut terms = grams(&content.join(" "));
        terms.extend(p.code_tokens.iter().map(|s| s.expose().clone()));
        let lexical = |index: &str, query: String| -> Result<Vec<(i64, f64)>> {
            if query.is_empty() {
                return Ok(vec![]);
            }
            let mut stmt=self.0.prepare(&format!("select id,rank from {index} join vault on id={index}.rowid where {index} match ? and deleted=0 order by rank,id limit 50"))?;
            let rows = stmt.query_map([query], |r| Ok((r.get(0)?, r.get(1)?)))?;
            Ok(rows.collect::<rusqlite::Result<_>>()?)
        };
        let bm = lexical("vault_fts", expr(&content))?;
        let tri = lexical("vault_tri", expr(&terms))?;
        let mut dense = vec![];
        if !q.is_empty()
            && p.code_tokens.is_empty()
            && p.quoted.is_empty()
            && current_labels(self, e.model())?
        {
            if self.contains_secret(&q)? {
                return Ok(Answer::Missing);
            }
            if let Ok(v) = e.embed(&q) {
                let mut stmt = self.0.prepare(
                    "select id,label_emb from vault where deleted=0 and label_emb is not null",
                )?;
                let mut rows = stmt.query([])?;
                while let Some(r) = rows.next()? {
                    let score = cosine(&v, &r.get::<_, Vec<u8>>(1)?)?;
                    if score >= c.dense {
                        top(&mut dense, r.get(0)?, score)
                    }
                }
            }
        }
        let max_score = [&bm, &dense, &tri]
            .iter()
            .zip(c.weights)
            .filter(|(list, _)| !list.is_empty())
            .map(|(_, w)| w)
            .sum::<f64>()
            / 61.;
        let mut ranked: Vec<_> = fuse([bm, dense, tri], c)
            .into_values()
            .map(|mut h| {
                h.score /= max_score;
                h
            })
            .collect();
        ranked.sort_by(|a, b| b.score.total_cmp(&a.score));
        let Some(first) = ranked.first() else {
            return Ok(Answer::Missing);
        };
        if first.score < c.vault_min {
            return Ok(Answer::Missing);
        }
        let limit = if ranked
            .get(1)
            .is_some_and(|h| first.score - h.score < c.margin)
        {
            3
        } else {
            1
        };
        let mut labels = vec![];
        for h in ranked.iter().take(limit) {
            labels.push(
                self.0
                    .query_row("select label from vault where id=?", [h.id], |r| r.get(0))?,
            );
        }
        Ok(Answer::Labels(labels))
    }
}
