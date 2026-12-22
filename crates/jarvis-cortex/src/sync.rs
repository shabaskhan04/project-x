use crate::context::extract_from_text;
use crate::{CortexDb, ResourceState};
use jarvis_graph::{Graph, NewRelationship, ResolveOutcome};
use jarvis_storage::{CanonicalRecord, Store};
use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct SyncReport {
    pub applied: usize,
    pub tombstones: usize,
    pub skipped_duplicates: usize,
    pub skipped_ambiguous: usize,
    pub cursor: i64,
    pub max_seq: i64,
    pub fingerprint: String,
    pub entities: i64,
    pub relationships: i64,
    pub decisions: i64,
    pub complete: bool,
}

fn fact_subject(payload: &Value) -> Option<String> {
    payload["subject"].as_str().map(|s| s.to_string())
}
fn predicate(key: &str) -> String {
    let p: String = key
        .trim()
        .to_lowercase()
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect();
    let p = p.trim_matches('_').to_string();
    if p.is_empty() {
        "fact".into()
    } else {
        p.chars().take(64).collect()
    }
}

fn subject_entity(
    graph: &mut Graph,
    subject: &str,
    now: i64,
) -> Result<Option<i64>, jarvis_graph::Error> {
    // Both the owner and people are person entities; entity resolution never
    // merges names that do not match exactly.
    match graph.upsert_entity("person", subject, None, "private", "confirmed", 1.0, now)? {
        ResolveOutcome::Created(id) | ResolveOutcome::Resolved(id) => Ok(Some(id)),
        // Ambiguous entities are never merged; the record is skipped and
        // reported so the owner can resolve the entity first.
        ResolveOutcome::Ambiguous(_) => Ok(None),
    }
}

/// Apply one canonical change to the derived graph. Idempotent by
/// `(source_record_id, revision)`.
fn apply_record(
    graph: &mut Graph,
    record: &CanonicalRecord,
    now: i64,
    report: &mut SyncReport,
) -> Result<(), jarvis_graph::Error> {
    if graph.was_applied(&record.source_id, record.revision)? {
        report.skipped_duplicates += 1;
        return Ok(());
    }
    let event_time = record.ts;
    if record.op == "del" || record.payload["tombstone"].as_bool() == Some(true) {
        graph.forget_source(&record.source_id, now)?;
        graph.mark_applied(&record.source_id, record.revision, now)?;
        report.tombstones += 1;
        return Ok(());
    }
    match record.kind.as_str() {
        "fact" => {
            let p = &record.payload;
            if p["deleted"].as_bool() == Some(true) {
                graph.forget_source(&record.source_id, now)?;
                graph.mark_applied(&record.source_id, record.revision, now)?;
                report.tombstones += 1;
                return Ok(());
            }
            let Some(subject) = fact_subject(p) else {
                graph.mark_applied(&record.source_id, record.revision, now)?;
                return Ok(());
            };
            if p["superseded"].as_bool() == Some(true) {
                // Historical version: keep it only if the graph never saw it
                // (first build), otherwise just close the supersede conflict.
                let existing: Vec<i64> = graph.edges_of_history_source(&record.source_id)?;
                if existing.is_empty() {
                    if let Some(subject_id) = subject_entity(graph, &subject, now)? {
                        let key = predicate(p["key"].as_str().unwrap_or("fact"));
                        let value = p["value"].as_str().unwrap_or_default();
                        let learned = p["learned_at"].as_i64().unwrap_or(event_time);
                        graph.add_historical_relationship(
                            NewRelationship {
                                subject_id,
                                predicate: &key,
                                object_id: None,
                                object_value: Some(value),
                                source_record_id: Some(&record.source_id),
                                source_revision: record.revision,
                                confidence: p["confidence"].as_f64().unwrap_or(1.0),
                                confirmation: "confirmed",
                                valid_from: Some(learned),
                                valid_until: None,
                                privacy: "private",
                            },
                            learned.max(1),
                            now,
                        )?;
                    }
                } else {
                    graph.resolve_conflicts_from_source(
                        &record.source_id,
                        "canonical_supersede",
                        now,
                    )?;
                }
                graph.mark_source_superseded(&record.source_id, now)?;
                graph.mark_applied(&record.source_id, record.revision, now)?;
                return Ok(());
            }
            let Some(subject_id) = subject_entity(graph, &subject, now)? else {
                report.skipped_ambiguous += 1;
                graph.mark_applied(&record.source_id, record.revision, now)?;
                return Ok(());
            };
            let key = predicate(p["key"].as_str().unwrap_or("fact"));
            let value = p["value"].as_str().unwrap_or_default().to_string();
            if value.trim().is_empty() || value.len() > 2048 {
                graph.mark_applied(&record.source_id, record.revision, now)?;
                return Ok(());
            }
            let add_outcome = graph.add_relationship(
                NewRelationship {
                    subject_id,
                    predicate: &key,
                    object_id: None,
                    object_value: Some(&value),
                    source_record_id: Some(&record.source_id),
                    source_revision: record.revision,
                    confidence: p["confidence"].as_f64().unwrap_or(1.0).clamp(0.0, 1.0),
                    confirmation: "confirmed",
                    valid_from: Some(p["learned_at"].as_i64().unwrap_or(event_time)),
                    valid_until: None,
                    privacy: "private",
                },
                now,
            )?;
            if add_outcome.conflict_id.is_some() {
                graph.resolve_conflicts_against_superseded(now)?;
            }
            report.applied += 1;
        }
        "decision" => {
            let p = &record.payload;
            if p["deleted"].as_bool() == Some(true) {
                graph.forget_source(&record.source_id, now)?;
                graph.mark_applied(&record.source_id, record.revision, now)?;
                report.tombstones += 1;
                return Ok(());
            }
            if p["superseded"].as_bool() == Some(true) {
                graph.resolve_conflicts_from_source(
                    &record.source_id,
                    "canonical_supersede",
                    now,
                )?;
                graph.mark_source_superseded(&record.source_id, now)?;
                graph.mark_applied(&record.source_id, record.revision, now)?;
                return Ok(());
            }
            let subject = p["subject"].as_str().unwrap_or("user");
            // Make sure the subject entity exists for later queries.
            let _ = subject_entity(graph, subject, now)?;
            graph.record_decision(
                subject,
                p["key"].as_str().unwrap_or("decision"),
                p["choice"].as_str().unwrap_or_default(),
                p["reason"].as_str(),
                None,
                p["decided_at"].as_i64().unwrap_or(event_time),
                Some(&record.source_id),
                record.revision,
                "confirmed",
                "private",
                now,
            )?;
            report.applied += 1;
        }
        "chunk" => {
            let p = &record.payload;
            if p["deleted"].as_bool() == Some(true) {
                graph.forget_source(&record.source_id, now)?;
                graph.mark_applied(&record.source_id, record.revision, now)?;
                report.tombstones += 1;
                return Ok(());
            }
            let text = p["text"].as_str().unwrap_or("");
            let proposals = extract_from_text(text);
            if !proposals.is_empty() {
                let Some(user) = subject_entity(graph, "user", now)? else {
                    report.skipped_ambiguous += 1;
                    graph.mark_applied(&record.source_id, record.revision, now)?;
                    return Ok(());
                };
                for proposal in proposals.iter().take(16) {
                    let predicate = match proposal.kind.as_str() {
                        "preference" => "prefers",
                        "commitment" => "committed_to",
                        "project" => "works_on",
                        "postponed" => "postponed",
                        _ => "mentioned",
                    };
                    if proposal.kind == "postponed" {
                        graph.record_event(
                            "postponed",
                            &proposal.value,
                            None,
                            Some(user),
                            Some(&record.source_id),
                            "private",
                            now,
                        )?;
                        continue;
                    }
                    if proposal.kind == "decision" {
                        graph.record_decision(
                            "user",
                            &proposal
                                .value
                                .to_lowercase()
                                .chars()
                                .take(64)
                                .collect::<String>(),
                            &proposal.value,
                            proposal.reason.as_deref(),
                            None,
                            p["ts"].as_i64().unwrap_or(event_time),
                            Some(&record.source_id),
                            record.revision,
                            "reported",
                            "private",
                            now,
                        )?;
                        continue;
                    }
                    let object_id = if proposal.kind == "project" {
                        match graph.upsert_entity(
                            "project",
                            &proposal.value,
                            None,
                            "private",
                            "reported",
                            proposal.confidence,
                            now,
                        )? {
                            ResolveOutcome::Created(id) | ResolveOutcome::Resolved(id) => Some(id),
                            ResolveOutcome::Ambiguous(_) => {
                                report.skipped_ambiguous += 1;
                                None
                            }
                        }
                    } else {
                        None
                    };
                    graph.add_relationship(
                        NewRelationship {
                            subject_id: user,
                            predicate,
                            object_id,
                            object_value: if object_id.is_none() {
                                Some(proposal.value.as_str())
                            } else {
                                None
                            },
                            source_record_id: Some(&record.source_id),
                            source_revision: record.revision,
                            confidence: proposal.confidence,
                            // Extracted from text is reported/inferred, never
                            // silently marked as a confirmed owner fact.
                            confirmation: "reported",
                            valid_from: Some(p["ts"].as_i64().unwrap_or(event_time)),
                            valid_until: None,
                            privacy: "private",
                        },
                        now,
                    )?;
                }
                report.applied += 1;
            }
        }
        _ => {}
    }
    graph.mark_applied(&record.source_id, record.revision, now)?;
    Ok(())
}

/// Apply one bounded batch of canonical changes. The checkpoint advances only
/// after each record is applied, so a crash resumes without gaps.
pub fn sync_once(
    store: &Store,
    graph: &mut Graph,
    db: &CortexDb,
    now: i64,
    batch: usize,
) -> Result<SyncReport, String> {
    let batch = batch.clamp(1, 500);
    let mut cursor = db.meta_i64("sync.cursor", 0);
    let max_seq = store.cortex_max_seq().map_err(|e| format!("{e:?}"))?;
    let records = store
        .cortex_changes(cursor, batch)
        .map_err(|e| format!("{e:?}"))?;
    let mut report = SyncReport::default();
    for record in records {
        apply_record(graph, &record, now, &mut report).map_err(|e| format!("graph {e:?}"))?;
        cursor = record.seq;
        db.set_meta("sync.cursor", &cursor.to_string())?;
    }
    let fingerprint = store.cortex_fingerprint().map_err(|e| format!("{e:?}"))?;
    db.set_meta("sync.fingerprint", &fingerprint)?;
    db.set_meta("sync.last_at", &now.to_string())?;
    let stats = graph.stats().map_err(|e| format!("{e:?}"))?;
    report.cursor = cursor;
    report.max_seq = max_seq;
    report.fingerprint = fingerprint;
    report.entities = stats.entities;
    report.relationships = stats.relationships;
    report.decisions = stats.decisions;
    report.complete = cursor >= max_seq;
    db.set_meta("sync.cursor", &cursor.to_string())?;
    Ok(report)
}

/// Safety cap for one continuous catch-up run. The durable cursor makes any
/// interrupted run resumable from the last applied record.
pub const SYNC_MAX_BATCHES: usize = 20_000;

/// Apply canonical changes until the checkpoint reaches the current tail or a
/// bound is reached. Every batch commits its own cursor, so a stopped run is
/// resumed from the exact last applied record without duplicates.
///
/// `max_batches` bounds one run; `deadline` bounds wall-clock time for
/// background catch-up. Between batches the loop yields briefly so foreground
/// requests keep their fair share of the CPU and SQLite writer.
pub fn sync_bounded(
    store: &Store,
    graph: &mut Graph,
    db: &CortexDb,
    now: i64,
    batch: usize,
    max_batches: usize,
    deadline: Option<std::time::Instant>,
) -> Result<SyncReport, String> {
    let batch = batch.clamp(1, 500);
    let mut total = SyncReport::default();
    for i in 0..max_batches.max(1) {
        let r = sync_once(store, graph, db, now, batch)?;
        total.applied += r.applied;
        total.tombstones += r.tombstones;
        total.skipped_duplicates += r.skipped_duplicates;
        total.skipped_ambiguous += r.skipped_ambiguous;
        total.cursor = r.cursor;
        total.max_seq = r.max_seq;
        total.fingerprint = r.fingerprint;
        total.entities = r.entities;
        total.relationships = r.relationships;
        total.decisions = r.decisions;
        total.complete = r.complete;
        if r.complete {
            break;
        }
        if deadline.is_some_and(|d| std::time::Instant::now() >= d) {
            total.complete = false;
            break;
        }
        if i % 4 == 3 {
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
    }
    Ok(total)
}

/// Apply canonical changes until the checkpoint reaches the current tail.
/// Bounded by the safety cap only; the durable cursor makes the run resumable.
pub fn sync_all(
    store: &Store,
    graph: &mut Graph,
    db: &CortexDb,
    now: i64,
    batch: usize,
) -> Result<SyncReport, String> {
    sync_bounded(store, graph, db, now, batch, SYNC_MAX_BATCHES, None)
}

/// Apply a batch of canonical records pushed by the primary device. The
/// primary sends records from its own change feed over the authenticated
/// channel; this device never reads the primary database. Idempotent by
/// `(source_record_id, revision)` and checkpointed after each record.
pub fn apply_records(
    graph: &mut Graph,
    db: &CortexDb,
    records: &[CanonicalRecord],
    fingerprint: Option<&str>,
    now: i64,
) -> Result<SyncReport, String> {
    if records.len() > 500 {
        return Err("batch exceeds 500 records".into());
    }
    let mut cursor = db.meta_i64("sync.cursor", 0);
    let mut report = SyncReport::default();
    for record in records {
        if record.source_id.is_empty() || record.source_id.len() > 128 || record.seq < 0 {
            return Err("invalid canonical record".into());
        }
        apply_record(graph, record, now, &mut report).map_err(|e| format!("graph {e:?}"))?;
        if record.seq > cursor {
            cursor = record.seq;
            db.set_meta("sync.cursor", &cursor.to_string())?;
        }
    }
    if let Some(fp) = fingerprint {
        if fp.len() <= 128 {
            db.set_meta("sync.fingerprint", fp)?;
        }
    }
    db.set_meta("sync.last_at", &now.to_string())?;
    let stats = graph.stats().map_err(|e| format!("graph {e:?}"))?;
    report.cursor = cursor;
    report.max_seq = cursor;
    report.fingerprint = fingerprint.unwrap_or_default().to_string();
    report.entities = stats.entities;
    report.relationships = stats.relationships;
    report.decisions = stats.decisions;
    report.complete = true;
    Ok(report)
}

/// Destroy the derived graph and rebuild it from authorized canonical records.
/// Used when sync state is invalid or after an upgrade.
pub fn rebuild(
    store: &Store,
    graph: &mut Graph,
    db: &CortexDb,
    now: i64,
    batch: usize,
) -> Result<SyncReport, String> {
    graph.clear().map_err(|e| format!("{e:?}"))?;
    db.set_meta("sync.cursor", "0")?;
    db.set_meta("sync.rebuilt_at", &now.to_string())?;
    sync_all(store, graph, db, now, batch)
}

/// Resource-aware helper: skip background sync when the governor says stop.
pub fn background_sync(
    state: &ResourceState,
    store: &Store,
    graph: &mut Graph,
    db: &CortexDb,
    now: i64,
) -> Result<Option<SyncReport>, String> {
    if !state.allow_background() {
        return Ok(None);
    }
    sync_once(store, graph, db, now, 32).map(Some)
}
