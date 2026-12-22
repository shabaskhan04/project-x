//! Opt-in proactive assistance. Suggestions are evidence-based and
//! deterministic; no external writes, messages, purchases or account changes
//! are ever performed here.

use crate::CortexDb;
use jarvis_graph::Graph;
use jarvis_storage::Store;
use rusqlite::params;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::BTreeMap;

pub const CATEGORIES: &[&str] = &[
    "deadline",
    "commitment",
    "postponed",
    "project_inactivity",
    "contradiction",
];

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ProactiveSettings {
    /// Off until the owner opts in.
    pub enabled: bool,
    /// Per-category opt-in. Missing categories are disabled.
    pub categories: BTreeMap<String, bool>,
    pub quiet_start_utc: u32,
    pub quiet_end_utc: u32,
    pub max_per_day: u32,
    pub snooze_until: i64,
    pub duplicate_days: i64,
}
impl Default for ProactiveSettings {
    fn default() -> Self {
        Self {
            enabled: false,
            categories: BTreeMap::new(),
            quiet_start_utc: 22,
            quiet_end_utc: 7,
            max_per_day: 3,
            snooze_until: 0,
            duplicate_days: 7,
        }
    }
}
impl ProactiveSettings {
    pub fn validate(&self) -> Result<(), String> {
        if self.quiet_start_utc > 23 || self.quiet_end_utc > 23 {
            return Err("quiet hours must be 0..=23".into());
        }
        if self.max_per_day > 20 {
            return Err("max_per_day must be 0..=20".into());
        }
        if !(1..=60).contains(&self.duplicate_days) {
            return Err("duplicate_days must be 1..=60".into());
        }
        for k in self.categories.keys() {
            if !CATEGORIES.contains(&k.as_str()) {
                return Err(format!("unknown category {k}"));
            }
        }
        Ok(())
    }
    pub fn load(db: &CortexDb) -> Self {
        db.meta("proactive.settings")
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default()
    }
    pub fn save(&self, db: &CortexDb) -> Result<(), String> {
        self.validate()?;
        db.set_meta(
            "proactive.settings",
            &serde_json::to_string(self).map_err(|e| e.to_string())?,
        )
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Suggestion {
    pub category: String,
    pub dedupe_key: String,
    pub text: String,
    pub evidence: Vec<String>,
    /// True when the text contains an inference or suggestion, not only fact.
    pub inferred: bool,
    pub created_at: i64,
}

fn quiet_hours(start: u32, end: u32, hour: u32) -> bool {
    if start == end {
        return false;
    }
    if start < end {
        hour >= start && hour < end
    } else {
        hour >= start || hour < end
    }
}

fn redact(_db: &CortexDb, text: &str) -> String {
    // Proactive text is built from already-safe records, never vault values.
    text.chars().take(400).collect()
}

/// Generate candidate suggestions from graph state. Deterministic only.
pub fn candidates(graph: &Graph, now: i64) -> Vec<Suggestion> {
    let mut out = vec![];
    if let Ok(commitments) = graph.commitments(None, now) {
        for rel in commitments {
            let value = rel.object_value.clone().unwrap_or_default();
            let source = rel
                .source_record_id
                .clone()
                .unwrap_or_else(|| "graph".into());
            if let Some(due) = rel.valid_until {
                if due >= now && due - now <= 48 * 3600 {
                    out.push(Suggestion {
                        category: "deadline".into(),
                        dedupe_key: format!("deadline:{}:{}", rel.id, due),
                        text: format!(
                            "Commitment \"{value}\" is due in {} hours.",
                            (due - now) / 3600
                        ),
                        evidence: vec![format!("relationship:{}", rel.id), source],
                        inferred: false,
                        created_at: now,
                    });
                }
            }
        }
    }
    if let Ok(commitments) = graph.commitments(None, now) {
        for rel in commitments {
            if let Some(due) = rel.valid_until {
                if due < now {
                    let value = rel.object_value.clone().unwrap_or_default();
                    out.push(Suggestion {
                        category: "commitment".into(),
                        dedupe_key: format!("overdue:{}-{}", rel.id, due / 86400),
                        text: format!("Commitment \"{value}\" passed its due time."),
                        evidence: vec![format!("relationship:{}", rel.id)],
                        inferred: false,
                        created_at: now,
                    });
                }
            }
        }
    }
    if let Ok(postponed) = graph.repeatedly_postponed(2) {
        for (title, count, _last) in postponed {
            out.push(Suggestion {
                category: "postponed".into(),
                dedupe_key: format!("postponed:{}:{count}", title.to_lowercase()),
                text: format!("\"{title}\" was postponed {count} times."),
                evidence: vec!["graph_events:postponed".into()],
                inferred: false,
                created_at: now,
            });
        }
    }
    if let Ok(projects) = graph.active_projects(now) {
        for p in projects {
            let last = graph.last_entity_activity(p.id).unwrap_or(0);
            if last > 0 && now - last > 7 * 86400 {
                out.push(Suggestion {
                    category: "project_inactivity".into(),
                    dedupe_key: format!("inactive:{}:{}", p.id, (now - last) / (7 * 86400)),
                    text: format!(
                        "Observation: no recorded activity for project \"{}\" for {} days. Suggestion: check the next open step from project records.",
                        p.name,
                        (now - last) / 86400
                    ),
                    evidence: vec![format!("entity:{}", p.stable_id), "graph_change_log".into()],
                    inferred: true,
                    created_at: now,
                });
            }
        }
    }
    if let Ok(conflicts) = graph.open_conflicts(false) {
        if !conflicts.is_empty() {
            out.push(Suggestion {
                category: "contradiction".into(),
                dedupe_key: format!("conflicts:{}", conflicts.len()),
                text: format!(
                    "{} unresolved contradiction(s) need an owner decision.",
                    conflicts.len()
                ),
                evidence: conflicts
                    .iter()
                    .map(|c| format!("conflict:{}", c.id))
                    .collect(),
                inferred: false,
                created_at: now,
            });
        }
    }
    out.retain(|s| !s.text.trim().is_empty());
    out
}

/// Evaluate proactive rules and record the suggestions that pass the policy.
/// The caller decides how to deliver them through its own notification path.
pub fn evaluate(
    graph: &Graph,
    _store: &Store,
    db: &CortexDb,
    settings: &ProactiveSettings,
    now: i64,
) -> Result<Vec<Suggestion>, String> {
    settings.validate()?;
    if !settings.enabled || settings.snooze_until > now {
        return Ok(vec![]);
    }
    let hour = now.rem_euclid(86400) as u32 / 3600;
    if quiet_hours(settings.quiet_start_utc, settings.quiet_end_utc, hour) {
        return Ok(vec![]);
    }
    let day_start = now.div_euclid(86400) * 86400;
    let sent_today: i64 = db
        .conn
        .query_row(
            "select count(*) from proactive_events where created_at>=? and status='sent'",
            [day_start],
            |r| r.get(0),
        )
        .map_err(|e| e.to_string())?;
    let mut remaining = (settings.max_per_day as i64 - sent_today).max(0) as usize;
    if remaining == 0 {
        return Ok(vec![]);
    }
    let since = now - settings.duplicate_days * 86400;
    let mut accepted = vec![];
    for candidate in candidates(graph, now) {
        if remaining == 0 {
            break;
        }
        if settings.categories.get(&candidate.category).copied() != Some(true) {
            continue;
        }
        let seen: bool = db
            .conn
            .query_row(
                "select exists(select 1 from proactive_events where dedupe_key=? and created_at>? and status!='dismissed')",
                params![candidate.dedupe_key, since],
                |r| r.get(0),
            )
            .map_err(|e| e.to_string())?;
        if seen {
            continue;
        }
        let text = redact(db, &candidate.text);
        db.conn
            .execute(
                "insert into proactive_events(category,dedupe_key,text,evidence,inferred,created_at,status) values(?,?,?,?,?,?,'sent')",
                params![
                    candidate.category,
                    candidate.dedupe_key,
                    text,
                    json!(candidate.evidence).to_string(),
                    if candidate.inferred { 1 } else { 0 },
                    now
                ],
            )
            .map_err(|e| e.to_string())?;
        accepted.push(Suggestion { text, ..candidate });
        remaining -= 1;
    }
    Ok(accepted)
}

pub fn history(db: &CortexDb, limit: i64) -> Result<Vec<Value>, String> {
    let mut stmt = db
        .conn
        .prepare("select id,category,dedupe_key,text,evidence,inferred,created_at,status from proactive_events order by id desc limit ?")
        .map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map([limit.clamp(1, 200)], |r| {
            Ok(json!({
                "id": r.get::<_, i64>(0)?,
                "category": r.get::<_, String>(1)?,
                "dedupe_key": r.get::<_, String>(2)?,
                "text": r.get::<_, String>(3)?,
                "evidence": serde_json::from_str::<Value>(&r.get::<_, String>(4)?).unwrap_or(Value::Null),
                "inferred": r.get::<_, i64>(5)? != 0,
                "created_at": r.get::<_, i64>(6)?,
                "status": r.get::<_, String>(7)?,
            }))
        })
        .map_err(|e| e.to_string())?
        .collect::<rusqlite::Result<Vec<_>>>()
        .map_err(|e| e.to_string())?;
    Ok(rows)
}

pub fn dismiss(db: &CortexDb, id: i64, now: i64) -> Result<bool, String> {
    let n = db
        .conn
        .execute(
            "update proactive_events set status='dismissed' where id=? and status='sent'",
            params![id],
        )
        .map_err(|e| e.to_string())?;
    let _ = now;
    Ok(n > 0)
}

pub fn snooze(db: &CortexDb, settings: &mut ProactiveSettings, until: i64) -> Result<(), String> {
    if until <= 0 {
        return Err("snooze time must be positive".into());
    }
    settings.snooze_until = until;
    settings.save(db)
}
