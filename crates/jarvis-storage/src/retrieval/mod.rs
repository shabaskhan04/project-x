use super::*;
use std::collections::BTreeMap;
mod dot;
mod embed;
pub use embed::*;
mod eval;
mod rank;
mod vault;
pub use eval::*;
#[cfg(test)]
mod tests;

#[derive(Default)]
pub enum Channel {
    #[default]
    Local,
    Speech,
    Telegram,
    Api,
    Mcp,
}
pub struct Config {
    pub channel: Channel,
    pub confirmed: bool,
    pub pin_verified: bool,
    pub delete_seconds: Option<u32>,
    pub vault_read: bool,
    pub index_values: bool,
    pub now: i64,
    pub known_people: Vec<String>,
    pub emergency: Vec<String>,
    pub force_emergency: bool,
    pub weights: [f64; 3],
    pub half_life_days: f64,
    pub k: usize,
    pub dense: f64,
    pub bm25: f64,
    pub vault_min: f64,
    pub margin: f64,
    pub personal_recall: bool,
}
impl Default for Config {
    fn default() -> Self {
        Self {
            channel: Channel::Local,
            confirmed: false,
            pin_verified: false,
            delete_seconds: None,
            vault_read: false,
            index_values: true,
            now: 0,
            known_people: vec![],
            emergency: vec!["emergency".into()],
            force_emergency: false,
            weights: [1., 1., 0.7],
            half_life_days: 365.,
            k: 6,
            dense: 0.45,
            bm25: 0.30,
            vault_min: 0.80,
            margin: 0.10,
            personal_recall: false,
        }
    }
}
pub enum Answer {
    Missing,
    Denied,
    Value(Secret<Vec<u8>>),
    Labels(Vec<String>),
    Fact(String),
    Pack(String),
    Chunks(Vec<Hit>),
}
#[derive(Default)]
pub struct Hit {
    pub id: i64,
    pub score: f64,
    pub ranks: [Option<usize>; 3],
    pub cosine: Option<f64>,
    pub bm25: Option<f64>,
    pub exact: bool,
    pub text: String,
    pub ts: Option<i64>,
    pub source: Option<i64>,
    pub people: String,
    pub place: Option<String>,
    pub tags: Option<String>,
}
#[derive(Default)]
pub struct QueryPlan {
    pub text: Option<Secret<String>>,
    pub date_range: Option<(i64, i64)>,
    pub people: Vec<String>,
    pub quoted: Vec<Secret<String>>,
    pub code_tokens: Vec<Secret<String>>,
    pub wants_secret: bool,
    pub place: Option<String>,
    pub tags: Vec<String>,
    words: Vec<String>,
    exact_names: Vec<String>,
}
fn clean(s: &str) -> String {
    norm(
        &s.chars()
            .filter(|c| c.is_alphanumeric() || c.is_whitespace())
            .collect::<String>(),
    )
}
fn code(s: &str) -> bool {
    let mut classes = [false; 3];
    let mut freq = BTreeMap::new();
    for c in s.chars() {
        classes[0] |= c.is_alphabetic();
        classes[1] |= c.is_numeric();
        classes[2] |= "-_.:/+=@#".contains(c);
        *freq.entry(c).or_insert(0) += 1;
    }
    let n = s.chars().count() as f64;
    n >= 4.
        && (classes.iter().filter(|&&x| x).count() >= 2
            || freq
                .values()
                .map(|&f| {
                    let p = f as f64 / n;
                    -p * p.log2()
                })
                .sum::<f64>()
                >= 3.5)
}
const VAULT: &[&str] = &[
    "vault", "password", "passcode", "pin", "code", "key", "phrase", "token", "wifi", "login",
    "otp", "seed",
];
fn filler(s: &str) -> bool {
    matches!(
        s,
        "what"
            | "whats"
            | "is"
            | "the"
            | "my"
            | "for"
            | "show"
            | "me"
            | "get"
            | "please"
            | "tell"
            | "of"
            | "where"
            | "do"
            | "i"
            | "when"
            | "did"
            | "on"
            | "in"
            | "a"
            | "to"
            | "and"
            | "was"
            | "from"
            | "between"
    )
}
impl Store {
    pub fn analyze(&self, input: &str, c: &Config) -> Result<QueryPlan> {
        let mut raw = name(input)?;
        if raw.split_whitespace().count() > 64 {
            return Err(Error::TooLarge);
        }
        let lower_raw = raw.to_ascii_lowercase();
        let day = c.now.div_euclid(86400) * 86400;
        let period = if lower_raw.contains("last night") {
            Some((day - 86400, day - 1))
        } else if lower_raw.contains("this morning") {
            Some((day, day + 86399))
        } else if lower_raw.contains("last week") {
            Some((day - 7 * 86400, day - 86400 + 86399))
        } else if lower_raw.contains("next week") {
            Some((day + 86400, day + 7 * 86400 + 86399))
        } else if lower_raw.contains("this week") {
            Some((day - 6 * 86400, day + 86399))
        } else {
            None
        };
        if period.is_some() {
            raw = raw
                .split_whitespace()
                .filter(|w| {
                    !matches!(
                        w.to_ascii_lowercase().as_str(),
                        "last" | "this" | "next" | "week" | "night" | "morning"
                    )
                })
                .collect::<Vec<_>>()
                .join(" ");
        }
        let mut p = QueryPlan {
            text: Some(Secret::new(input.into())),
            ..Default::default()
        };
        let mut dates = vec![];
        for (i, s) in raw.split('"').enumerate() {
            if i % 2 == 1 && !s.trim().is_empty() {
                p.quoted.push(Secret::new(s.into()));
            }
            for token in s.split_whitespace() {
                let t = token
                    .trim_matches(['?', ',', '!', ';', '(', ')'])
                    .trim_end_matches('.');
                if t.is_empty() {
                    continue;
                }
                if let Some(place) = t.strip_prefix("place:") {
                    p.place = Some(place.into());
                    continue;
                }
                if let Some(tag) = t.strip_prefix("tag:") {
                    p.tags.push(tag.into());
                    continue;
                }
                if let Some(person) = t.strip_prefix("person:") {
                    p.people.push(person.into());
                    continue;
                }
                let day = c.now.div_euclid(86400).saturating_mul(86400);
                let date = match t {
                    "today" => Some(day),
                    "yesterday" => Some(day.saturating_sub(86400)),
                    "tomorrow" => Some(day.saturating_add(86400)),
                    _ if t.len() == 10 && t.as_bytes()[4] == b'-' && t.as_bytes()[7] == b'-' => {
                        Some(
                            self.0
                                .query_row(
                                    "select unixepoch(?1) where date(?1,'+0 days')=?1",
                                    [t],
                                    |r| r.get(0),
                                )
                                .optional()?
                                .ok_or(Error::Invalid)?,
                        )
                    }
                    _ => None,
                };
                if let Some(d) = date {
                    dates.push(d);
                    continue;
                }
                if VAULT.contains(&clean(t).as_str()) {
                    p.wants_secret = true;
                }
                if code(t) {
                    p.code_tokens.push(Secret::new(t.into()));
                } else if !filler(t) {
                    p.words.push(t.into());
                }
            }
        }
        if let Some(&start) = dates.first() {
            let end = dates[dates.len() - 1];
            if dates.len() > 2 || end < start {
                return Err(Error::Invalid);
            }
            p.date_range = Some((start, end.saturating_add(86399)));
        } else if let Some(range) = period {
            p.date_range = Some(range);
        }
        let full = clean(&raw);
        for person in &c.known_people {
            let n = clean(person);
            if format!(" {full} ").contains(&format!(" {n} ")) {
                p.people.push(n)
            }
        }
        let stripped = full
            .split_whitespace()
            .filter(|w| !filler(w) && !VAULT.contains(w))
            .collect::<Vec<_>>()
            .join(" ");
        let mut stmt = self.0.prepare("select name from vault_names")?;
        let padded = format!(" {full} ");
        for row in stmt.query_map([], |r| r.get::<_, String>(0))? {
            let n = row?;
            let key = clean(&n);
            if !key.is_empty() && padded.contains(&format!(" {key} ")) {
                p.wants_secret = true;
                if key == full || key == stripped {
                    p.exact_names.push(n);
                    if p.exact_names.len() > 50 {
                        return Err(Error::TooLarge);
                    }
                }
            }
        }
        Ok(p)
    }
    pub fn retrieve(&self, input: &str, c: &Config, e: &dyn Embedder) -> Result<Answer> {
        let mut p = self.analyze(input, c)?;
        if self.contains_secret(input)? {
            return Ok(Answer::Denied);
        }
        if p.wants_secret {
            return self.vault_answer(&p, c, e);
        }
        let mut terms = p.words.clone();
        if terms.len() == 2 && matches!(terms[0].as_str(), "birthday" | "city" | "dob") {
            terms.reverse();
        }
        if let Some(k) = terms.pop() {
            let subject = if terms.is_empty() {
                "user".into()
            } else {
                self.canonical("subject", &terms.join(" "))?
            };
            let key = self.canonical(
                "key",
                match k.as_str() {
                    "dob" => "birthday",
                    "live" => "city",
                    _ => &k,
                },
            )?;
            let alt = match key.as_str() {
                "birthday" => "dob",
                "city" => "live",
                _ => &key,
            };
            let mut stmt=self.0.prepare("select value from facts where subject=? and key in (?,?) and deleted=0 and superseded_by is null limit 2")?;
            let vals = stmt
                .query_map([&subject, &key, alt], |r| r.get::<_, String>(0))?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            if vals.len() == 1 && p.code_tokens.is_empty() && p.date_range.is_none() {
                return Ok(Answer::Fact(format!("{subject} {key}: {}", vals[0])));
            }
        }
        if c.force_emergency
            || c.emergency
                .iter()
                .any(|w| format!(" {} ", clean(input)).contains(&format!(" {} ", clean(w))))
        {
            let expr = rank::expr(&p.words);
            if expr.is_empty() {
                return Ok(Answer::Missing);
            }
            let hit=self.0.query_row("select pack_entries.body from pack_fts join pack_entries on id=pack_fts.rowid where pack_fts match ? order by rank limit 1",[expr],|r|r.get(0)).optional()?;
            return Ok(hit.map_or(Answer::Missing, Answer::Pack));
        }
        // Expand common personal-recall synonyms for ranking, after fact lookup.
        let mut expanded = p.words.clone();
        for w in &p.words {
            let extra: &[&str] = match w.as_str() {
                "restaurant" => &["dinner", "lunch", "meal", "ate", "cafe"],
                "saw" => &["met", "visited"],
                "ate" => &["dinner", "lunch", "meal"],
                _ => &[],
            };
            for word in extra {
                if !expanded.iter().any(|x| x == word) {
                    expanded.push((*word).to_string());
                }
            }
        }
        p.words = expanded;
        let hits = self.rank(&p, c, e)?;
        let strong = hits.first().is_some_and(|h| h.passes(c.dense, c.bm25));
        // Personal recall can rely on a direct lexical/metadata match even when
        // BM25 is small (short queries against a tiny local corpus).
        let direct = c.personal_recall
            && hits.first().is_some_and(|h| {
                let hay = format!(
                    "{} {} {} {}",
                    h.text,
                    h.people,
                    h.place.clone().unwrap_or_default(),
                    h.tags.clone().unwrap_or_default()
                )
                .to_lowercase();
                p.words
                    .iter()
                    .any(|w| w.len() >= 4 && hay.contains(&w.to_lowercase()))
            });
        if strong || direct {
            Ok(Answer::Chunks(hits))
        } else {
            Ok(Answer::Missing)
        }
    }
}
