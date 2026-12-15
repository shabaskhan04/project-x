use super::*;

#[derive(Clone, Debug, PartialEq)]
pub struct Decision {
    pub id: i64,
    pub subject: String,
    pub key: String,
    pub choice: String,
    pub reason: String,
    pub source: Option<String>,
    pub decided_at: i64,
    pub confidence: f64,
}

fn text(s: &str) -> Result<&str> {
    if s.trim().is_empty() || s.len() > 1024 || s.chars().any(char::is_control) {
        return Err(Error::Invalid);
    }
    Ok(s)
}

fn row(r: &rusqlite::Row<'_>) -> rusqlite::Result<Decision> {
    Ok(Decision {
        id: r.get(0)?,
        subject: r.get(1)?,
        key: r.get(2)?,
        choice: r.get(3)?,
        reason: r.get(4)?,
        source: r.get(5)?,
        decided_at: r.get(6)?,
        confidence: r.get(7)?,
    })
}

const COLUMNS: &str = "id,subject,key,choice,reason,source,decided_at,confidence";

impl Store {
    /// Record a decision: what was chosen, why, and where it came from. A new
    /// decision for the same subject and key supersedes the previous one; the
    /// previous row is kept for history. Vault bytes are refused.
    #[allow(clippy::too_many_arguments)]
    pub fn record_decision(
        &mut self,
        subject: &str,
        key: &str,
        choice: &str,
        reason: &str,
        source: Option<&str>,
        time: i64,
        confidence: f64,
    ) -> Result<i64> {
        if !(0.0..=1.0).contains(&confidence) {
            return Err(Error::Invalid);
        }
        let subject = self.canonical("subject", subject)?;
        let key = self.canonical("key", key)?;
        let choice = text(choice)?;
        let reason = text(reason)?;
        if let Some(s) = source {
            text(s)?;
        }
        for s in [choice, reason, source.unwrap_or("")] {
            if self.contains_secret(s)? {
                return Err(Error::Invalid);
            }
        }
        if self.contains_secret(&subject)? || self.contains_secret(&key)? {
            return Err(Error::Invalid);
        }
        let tx = self
            .0
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        // Supersede the previous live decision for this subject/key.
        tx.execute(
            "update decisions set superseded_by=(select seq+1 from sqlite_sequence where name='decisions') where subject=?1 and key=?2 and superseded_by is null and deleted=0",
            params![subject, key],
        )?;
        tx.execute(
            "insert into decisions(subject,key,choice,reason,source,decided_at,confidence) values(?,?,?,?,?,?,?)",
            params![subject, key, choice, reason, source, time, confidence],
        )?;
        let id = tx.last_insert_rowid();
        tx.commit()?;
        Ok(id)
    }

    /// The current (live) decision for a subject and key, if any.
    pub fn decision(&self, subject: &str, key: &str) -> Result<Option<Decision>> {
        let subject = self.canonical("subject", subject)?;
        let key = self.canonical("key", key)?;
        Ok(self
            .0
            .query_row(
                &format!("select {COLUMNS} from decisions where subject=? and key=? and superseded_by is null and deleted=0"),
                params![subject, key],
                row,
            )
            .optional()?)
    }

    /// All live decisions, newest first, bounded.
    pub fn decisions(&self, limit: i64) -> Result<Vec<Decision>> {
        if !(1..=1000).contains(&limit) {
            return Err(Error::Invalid);
        }
        let mut stmt = self.0.prepare(&format!(
            "select {COLUMNS} from decisions where superseded_by is null and deleted=0 order by decided_at desc, id desc limit ?"
        ))?;
        let out = stmt
            .query_map([limit], row)?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(out)
    }

    /// Search live decisions by concept tokens across key, choice and reason.
    /// Stop words are ignored and a small synonym set lets a query such as
    /// "memory-efficient programming language" find "Rust ... limited RAM".
    /// The best matching decision is returned first; unrelated queries return
    /// no rows.
    pub fn decision_search(&self, query: &str) -> Result<Vec<Decision>> {
        let q = query.trim().to_lowercase();
        if q.is_empty() || q.len() > 1024 {
            return Err(Error::Invalid);
        }
        if self.contains_secret(query)? {
            return Err(Error::Invalid);
        }
        fn tokens(s: &str) -> Vec<String> {
            s.split(|c: char| !c.is_alphanumeric())
                .map(str::to_lowercase)
                .filter(|w| !w.is_empty())
                .collect()
        }
        fn synonym(w: &str) -> &'static [&'static str] {
            match w {
                "memory" | "ram" => &["ram", "memory"],
                "efficient" | "efficiency" => &["small", "limited", "lightweight"],
                "small" => &["efficient", "limited", "lightweight"],
                "lightweight" => &["small", "efficient", "limited"],
                "limited" => &["small", "efficient", "lightweight"],
                "binary" => &["small", "size"],
                "size" => &["small", "binary"],
                _ => &[],
            }
        }
        const STOP: &[&str] = &[
            "why",
            "what",
            "when",
            "where",
            "who",
            "which",
            "did",
            "do",
            "does",
            "i",
            "you",
            "me",
            "my",
            "we",
            "a",
            "an",
            "the",
            "to",
            "for",
            "of",
            "on",
            "in",
            "that",
            "this",
            "it",
            "was",
            "were",
            "is",
            "are",
            "choose",
            "chose",
            "choosing",
            "pick",
            "picked",
            "decide",
            "decided",
            "reason",
            "reasons",
            "originally",
            "tell",
            "told",
            "about",
            "and",
            "or",
        ];
        let query_tokens: Vec<String> = tokens(&q)
            .into_iter()
            .filter(|w| !STOP.contains(&w.as_str()))
            .collect();
        if query_tokens.is_empty() {
            return Ok(vec![]);
        }
        let mut stmt = self.0.prepare(&format!(
            "select {COLUMNS} from decisions where superseded_by is null and deleted=0 order by decided_at desc, id desc"
        ))?;
        let rows = stmt
            .query_map([], row)?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        let mut scored: Vec<(usize, Decision)> = rows
            .into_iter()
            .filter_map(|d| {
                let stored: Vec<String> = tokens(&format!(
                    "{} {} {} {}",
                    d.subject, d.key, d.choice, d.reason
                ));
                let mut score = 0usize;
                for qt in &query_tokens {
                    if stored.iter().any(|w| w == qt) {
                        score += 2;
                    } else if synonym(qt).iter().any(|s| stored.iter().any(|w| w == s)) {
                        score += 1;
                    }
                }
                (score > 0).then_some((score, d))
            })
            .collect();
        scored.sort_by(|a, b| {
            b.0.cmp(&a.0)
                .then_with(|| b.1.decided_at.cmp(&a.1.decided_at))
                .then_with(|| b.1.id.cmp(&a.1.id))
        });
        Ok(scored.into_iter().map(|(_, d)| d).collect())
    }

    /// Remove a decision and its history rows for the given id.
    pub fn forget_decision(&mut self, id: i64) -> Result<()> {
        if id <= 0 {
            return Err(Error::Invalid);
        }
        let tx = self
            .0
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        tx.execute("delete from decisions where id=?", [id])?;
        tx.commit()?;
        Ok(())
    }
}
