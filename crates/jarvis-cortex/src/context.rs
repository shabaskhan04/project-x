//! Hybrid retrieval and context packets.
//!
//! The packet combines exact fact retrieval, SQLite FTS5/BM25, semantic
//! embeddings, temporal scoring and bounded graph expansion with reciprocal
//! rank fusion. Authorization is applied before retrieval and again before
//! the packet leaves the runtime. Vault values never enter a packet.

use jarvis_graph::Graph;
use jarvis_storage::{
    looks_secret,
    retrieval::{Answer, Channel, Config, Embedder},
    Store,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MemoryProposal {
    pub kind: String,
    pub value: String,
    pub reason: Option<String>,
    pub confidence: f64,
    pub evidence_excerpt: String,
    pub requires_confirmation: bool,
}

fn clean_sentence(s: &str) -> String {
    s.trim()
        .trim_matches(|c: char| c == '-' || c == '*' || c == '>' || c.is_whitespace())
        .trim_end_matches(['.', ';', ','])
        .to_string()
}
fn proposal(
    kind: &str,
    value: &str,
    reason: Option<String>,
    excerpt: &str,
) -> Option<MemoryProposal> {
    let value = value.trim().trim_matches(['"', '\'', ' ']).to_string();
    if value.is_empty()
        || value.len() > 200
        || value.chars().any(|c| c.is_control())
        || value.contains("password")
        || value.contains("passcode")
    {
        return None;
    }
    Some(MemoryProposal {
        kind: kind.into(),
        value,
        reason,
        confidence: 0.6,
        evidence_excerpt: excerpt.chars().take(200).collect(),
        requires_confirmation: kind == "decision" || kind == "commitment",
    })
}

/// Deterministic first-person extraction. This is sufficient for clear
/// statements and uses no model tokens. It only proposes memories; trusted
/// sync code controls what is persisted.
pub fn extract_from_text(text: &str) -> Vec<MemoryProposal> {
    let mut out = vec![];
    if text.len() > 65_536 {
        return out;
    }
    let mut sentences: Vec<String> = vec![];
    for part in text.split(['\n', '.', '!', '?', ';']) {
        let s = clean_sentence(part);
        if !s.is_empty() {
            sentences.push(s);
        }
        if sentences.len() >= 32 {
            break;
        }
    }
    for raw in sentences {
        let mut s = raw.as_str();
        for lead in [
            "remember that ",
            "remember ",
            "note that ",
            "note: ",
            "please ",
            "just so you know, ",
        ] {
            if let Some(rest) = s.strip_prefix(lead) {
                s = rest;
            }
        }
        let lower = s.to_lowercase();
        if let Some(rest) = lower
            .strip_prefix("i prefer ")
            .or_else(|| lower.strip_prefix("i like "))
            .or_else(|| lower.strip_prefix("i always "))
        {
            if let Some(p) = proposal("preference", &s[s.len() - rest.len()..], None, &raw) {
                out.push(p);
            }
        } else if let Some(rest) = lower
            .strip_prefix("i committed to ")
            .or_else(|| lower.strip_prefix("i promised to "))
            .or_else(|| lower.strip_prefix("i promised "))
            .or_else(|| lower.strip_prefix("i will "))
        {
            if let Some(p) = proposal("commitment", &s[s.len() - rest.len()..], None, &raw) {
                out.push(p);
            }
        } else if let Some(rest) = lower
            .strip_prefix("i am working on ")
            .or_else(|| lower.strip_prefix("i'm working on "))
            .or_else(|| lower.strip_prefix("i work on "))
        {
            if let Some(p) = proposal("project", &s[s.len() - rest.len()..], None, &raw) {
                out.push(p);
            }
        } else if let Some(rest) = lower
            .strip_prefix("i postponed ")
            .or_else(|| lower.strip_prefix("i delayed "))
        {
            if let Some(p) = proposal("postponed", &s[s.len() - rest.len()..], None, &raw) {
                out.push(p);
            }
        } else if let Some(rest) = lower.strip_prefix("i decided ") {
            let original = &s[s.len() - rest.len()..];
            let (choice, reason) = match original.to_lowercase().find(" because ") {
                Some(pos) => (
                    &original[..pos],
                    Some(original[pos + " because ".len()..].trim().to_string()),
                ),
                None => (original, None),
            };
            if let Some(p) = proposal("decision", choice, reason, &raw) {
                out.push(p);
            }
        }
        if out.len() >= 16 {
            break;
        }
    }
    out
}

/// Allowed privacy classes per provider. Cloud providers only receive
/// public/internal graph records; private and restricted stay local.
pub fn allowed_privacy(provider: &str) -> Option<&'static [&'static str]> {
    match provider {
        "local" => Some(&["public", "internal", "private", "restricted"]),
        "openai" | "anthropic" | "groq" | "xai" | "cerebras" => Some(&["public", "internal"]),
        _ => None,
    }
}

fn tokens(s: &str) -> BTreeSet<String> {
    s.split(|c: char| !c.is_alphanumeric())
        .map(|w| w.to_lowercase())
        .filter(|w| w.len() >= 3)
        .collect()
}

/// Fuse ranked lists with reciprocal rank fusion and return the ordered keys.
pub fn rrf(lists: &[BTreeMap<String, f64>], k: f64) -> Vec<(String, f64)> {
    let mut fused: BTreeMap<String, f64> = BTreeMap::new();
    for list in lists {
        let mut ranked: Vec<(&String, &f64)> = list.iter().collect();
        ranked.sort_by(|a, b| b.1.total_cmp(a.1).then_with(|| a.0.cmp(b.0)));
        for (i, (key, _)) in ranked.into_iter().enumerate() {
            *fused.entry(key.clone()).or_insert(0.0) += 1.0 / (k + (i + 1) as f64);
        }
    }
    let mut out: Vec<(String, f64)> = fused.into_iter().collect();
    out.sort_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    out
}

pub struct ContextPacket;

impl ContextPacket {
    /// Build a bounded context packet with graph expansion.
    #[allow(clippy::too_many_arguments)]
    pub fn build(
        store: &Store,
        graph: &Graph,
        query: &str,
        provider: &str,
        now: i64,
        embedder: &dyn Embedder,
        budget_chars: usize,
    ) -> Result<Value, String> {
        Self::build_with_policy(
            store,
            Some(graph),
            query,
            provider,
            now,
            embedder,
            budget_chars,
            false,
        )
    }

    /// Device A fallback: the same packet built from local storage only. Used
    /// automatically when Cortex (Device B) is unavailable.
    pub fn local_only(
        store: &Store,
        query: &str,
        provider: &str,
        now: i64,
        embedder: &dyn Embedder,
        budget_chars: usize,
    ) -> Result<Value, String> {
        Self::build_with_policy(
            store,
            None,
            query,
            provider,
            now,
            embedder,
            budget_chars,
            false,
        )
    }

    /// `cloud_authorized` is the explicit owner authorization required before
    /// private canonical memory may be placed in a cloud provider packet.
    #[allow(clippy::too_many_arguments)]
    pub fn build_with_policy(
        store: &Store,
        graph: Option<&Graph>,
        query: &str,
        provider: &str,
        now: i64,
        embedder: &dyn Embedder,
        budget_chars: usize,
        cloud_authorized: bool,
    ) -> Result<Value, String> {
        let query = query.trim();
        if query.is_empty() || query.len() > 1024 || query.chars().any(char::is_control) {
            return Err("invalid query".into());
        }
        let Some(privacy_allowed) = allowed_privacy(provider) else {
            return Err("unknown provider".into());
        };
        if store
            .cortex_contains_secret(query)
            .map_err(|e| format!("{e:?}"))?
            || looks_secret(query)
        {
            return Err("denied: vault-related query".into());
        }
        let cloud = provider != "local";
        let canonical_allowed = !cloud || cloud_authorized;
        let budget_chars = budget_chars.clamp(512, 16_000);

        let mut excluded: Vec<&str> = vec!["vault"];
        let config = Config {
            channel: Channel::Api,
            now,
            k: 6,
            personal_recall: true,
            ..Default::default()
        };
        let answer = store
            .retrieve(query, &config, embedder)
            .map_err(|_| "retrieval unavailable".to_string())?;
        let mut facts: Vec<Value> = vec![];
        let mut records: Vec<Value> = vec![];
        let mut exact_keys: BTreeMap<String, f64> = BTreeMap::new();
        let mut semantic_keys: BTreeMap<String, f64> = BTreeMap::new();
        let mut key_text: BTreeMap<String, (String, String, Option<i64>, Option<i64>)> =
            BTreeMap::new();
        if canonical_allowed {
            match answer {
                Answer::Fact(text) => {
                    if store
                        .cortex_contains_secret(&text)
                        .map_err(|e| format!("{e:?}"))?
                    {
                        return Err("denied: vault content".into());
                    }
                    facts
                        .push(json!({"text": text, "confirmed": true, "source": "canonical_fact"}));
                    exact_keys.insert("fact:0".into(), 1.0);
                    key_text.insert("fact:0".into(), (text, "fact".into(), None, None));
                }
                Answer::Chunks(hits) => {
                    for (i, hit) in hits.into_iter().enumerate() {
                        if store
                            .cortex_contains_secret(&hit.text)
                            .map_err(|e| format!("{e:?}"))?
                        {
                            return Err("denied: vault content".into());
                        }
                        let key = format!("chunk:{}", hit.id);
                        records.push(json!({
                            "id": hit.id,
                            "text": hit.text,
                            "source": hit.source,
                            "ts": hit.ts,
                            "confirmed": false,
                            "evidence": "untrusted_record",
                        }));
                        semantic_keys.insert(key.clone(), hit.score);
                        key_text
                            .insert(key, (hit.text.clone(), "record".into(), hit.ts, hit.source));
                        let _ = i;
                    }
                }
                Answer::Value(_) => return Err("denied: vault content".into()),
                Answer::Denied => return Err("denied by retrieval policy".into()),
                Answer::Missing | Answer::Labels(_) | Answer::Pack(_) => {}
            }
        } else {
            excluded.push("private_records_need_authorization");
        }

        // Graph retrieval and bounded expansion.
        let mut entities: Vec<Value> = vec![];
        let mut relationships: Vec<Value> = vec![];
        let mut decisions: Vec<Value> = vec![];
        let mut commitments: Vec<Value> = vec![];
        let mut projects: Vec<Value> = vec![];
        let mut conflicts: Vec<Value> = vec![];
        let mut notes: Vec<String> = vec![];
        let mut graph_keys: BTreeMap<String, f64> = BTreeMap::new();
        let mut sources: BTreeSet<String> = BTreeSet::new();
        if let Some(graph) = graph {
            let hits = graph
                .search(query, privacy_allowed, 8)
                .map_err(|e| format!("graph {e:?}"))?;
            for (i, e) in hits.iter().enumerate() {
                let aliases: Vec<Value> = e.aliases.iter().map(|a| json!(a)).collect();
                entities.push(json!({
                    "id": e.id, "stable_id": e.stable_id, "kind": e.kind, "name": e.name,
                    "summary": e.summary, "aliases": aliases, "privacy": e.privacy,
                    "confirmation": e.confirmation, "confidence": e.confidence,
                }));
                let key = format!("entity:{}", e.id);
                graph_keys.insert(key.clone(), 1.0 / (i as f64 + 1.0) + 1.0);
                key_text.insert(key, (e.name.clone(), "entity".into(), None, None));
            }
            // Expand the two best matching entities by one hop.
            let mut seen_rels = BTreeSet::new();
            for e in hits.iter().take(2) {
                let path = graph
                    .neighbors(e.id, 1, now)
                    .map_err(|x| format!("graph {x:?}"))?;
                for rel in path.edges {
                    if rel.privacy == "vault"
                        || !privacy_allowed.contains(&rel.privacy.as_str())
                        || !seen_rels.insert(rel.id)
                    {
                        continue;
                    }
                    let object = match (&rel.object_value, rel.object_id) {
                        (Some(v), _) => json!(v),
                        (None, Some(id)) => path
                            .entities
                            .iter()
                            .find(|x| x.id == id)
                            .map(|x| json!({"entity_id": x.id, "name": x.name}))
                            .unwrap_or(json!(id)),
                        _ => Value::Null,
                    };
                    if let Some(src) = &rel.source_record_id {
                        sources.insert(src.clone());
                    }
                    relationships.push(json!({
                        "relationship_id": rel.id,
                        "predicate": rel.predicate,
                        "object": object,
                        "confirmation": rel.confirmation,
                        "confirmed": rel.confirmation == "confirmed",
                        "confidence": rel.confidence,
                        "valid_from": rel.valid_from,
                        "valid_until": rel.valid_until,
                        "source_record_id": rel.source_record_id,
                        "privacy": rel.privacy,
                    }));
                }
            }
            let q_tokens = tokens(query);
            for d in graph
                .decisions(false, 50)
                .map_err(|e| format!("graph {e:?}"))?
            {
                if !privacy_allowed.contains(&d.privacy.as_str()) {
                    continue;
                }
                let hay = tokens(&format!(
                    "{} {} {}",
                    d.topic,
                    d.choice,
                    d.reason.clone().unwrap_or_default()
                ));
                let score = q_tokens.intersection(&hay).count();
                if score == 0 && !query.to_lowercase().starts_with("why") {
                    continue;
                }
                if let Some(src) = &d.source_record_id {
                    sources.insert(src.clone());
                }
                let key = format!("decision:{}", d.id);
                graph_keys.insert(key.clone(), score as f64 + 0.5);
                key_text.insert(
                    key,
                    (
                        d.choice.clone(),
                        "decision".into(),
                        Some(d.decided_at),
                        None,
                    ),
                );
                decisions.push(json!({
                    "topic": d.topic,
                    "choice": d.choice,
                    "reason": d.reason,
                    "reason_known": d.reason.is_some(),
                    "decided_at": d.decided_at,
                    "source_record_id": d.source_record_id,
                    "confirmation": d.confirmation,
                    "privacy": d.privacy,
                }));
                if d.reason.is_none() && query.to_lowercase().contains("why") {
                    notes.push(format!(
                        "No reason was recorded for the decision about {}. X will not invent one.",
                        d.topic
                    ));
                }
            }
            let user_id = match graph.resolve_entity("person", "user") {
                Ok(jarvis_graph::ResolveOutcome::Resolved(id)) => Some(id),
                _ => None,
            };
            for rel in graph
                .commitments(user_id, now)
                .map_err(|e| format!("graph {e:?}"))?
            {
                if !privacy_allowed.contains(&rel.privacy.as_str()) {
                    continue;
                }
                commitments.push(json!({
                    "predicate": rel.predicate,
                    "value": rel.object_value,
                    "valid_until": rel.valid_until,
                    "confirmation": rel.confirmation,
                    "source_record_id": rel.source_record_id,
                }));
            }
            for p in graph
                .active_projects(now)
                .map_err(|e| format!("graph {e:?}"))?
            {
                if privacy_allowed.contains(&p.privacy.as_str()) {
                    projects.push(json!({
                        "id": p.id, "name": p.name, "confirmed": p.confirmation == "confirmed"
                    }));
                }
            }
            for c in graph
                .open_conflicts(false)
                .map_err(|e| format!("graph {e:?}"))?
            {
                conflicts.push(json!({
                    "id": c.id, "kind": c.kind, "description": c.description, "status": c.status
                }));
            }
        }

        // Reciprocal rank fusion across exact, semantic and graph lists.
        let fused = rrf(&[exact_keys, semantic_keys, graph_keys], 60.0);
        // Assemble sections under a hard character budget.
        let mut used = 0usize;
        let mut trimmed_records: Vec<Value> = vec![];
        let mut trimmed_entities: Vec<Value> = vec![];
        let mut trimmed_relationships: Vec<Value> = vec![];
        let mut facts_out: Vec<Value> = vec![];
        let mut decisions_out: Vec<Value> = vec![];
        let take = |text: &str, used: &mut usize| -> Option<String> {
            let t: String = text.chars().take(600).collect();
            if *used + t.len() > budget_chars {
                return None;
            }
            *used += t.len();
            Some(t)
        };
        for (key, _score) in &fused {
            if let Some((text, kind, _, _)) = key_text.get(key) {
                match kind.as_str() {
                    "fact" => {
                        if let Some(t) = take(text, &mut used) {
                            facts_out.push(json!({"text": t, "confirmed": true}));
                        }
                    }
                    "record" => {
                        if let Some(r) = records
                            .iter()
                            .find(|r| key == &format!("chunk:{}", r["id"]))
                        {
                            let text = r["text"].as_str().unwrap_or("");
                            if let Some(t) = take(text, &mut used) {
                                let mut r = r.clone();
                                r["text"] = json!(t);
                                trimmed_records.push(r);
                            }
                        }
                    }
                    "entity" => {
                        if let Some(e) = entities
                            .iter()
                            .find(|e| key == &format!("entity:{}", e["id"]))
                        {
                            let text = e["name"].as_str().unwrap_or("");
                            if take(text, &mut used).is_some() {
                                trimmed_entities.push(e.clone());
                            }
                        }
                    }
                    "decision" => {
                        if let Some(d) = decisions
                            .iter()
                            .find(|d| d["choice"].as_str() == Some(text.as_str()))
                        {
                            let rendered = d.to_string();
                            if take(&rendered, &mut used).is_some() {
                                decisions_out.push(d.clone());
                            }
                        }
                    }
                    _ => {}
                }
            }
        }
        for rel in relationships {
            let rendered = rel.to_string();
            if take(&rendered, &mut used).is_some() {
                trimmed_relationships.push(rel);
            }
        }
        if !facts.is_empty() && facts_out.is_empty() {
            // Exact fact always keeps a slot when present and authorized.
            facts_out = facts;
        }

        let packet = json!({
            "schema": 2,
            "provider": provider,
            "query": query,
            "authorization": {
                "privacy_allowed": privacy_allowed,
                "cloud_authorized": cloud_authorized,
            },
            "confirmed_facts": facts_out,
            "unconfirmed_records": trimmed_records,
            "related_entities": trimmed_entities,
            "relationships": trimmed_relationships,
            "decisions": decisions_out,
            "commitments": commitments,
            "active_projects": projects,
            "unresolved_contradictions": conflicts,
            "temporal_context": {"now": now, "last_graph_change_seq": graph.map(|g| g.last_change_seq().unwrap_or(0)).unwrap_or(0)},
            "uncertainty_notes": notes,
            "sources": sources.into_iter().collect::<Vec<_>>(),
            "excluded": excluded,
        });
        // Final authorization and vault check before returning.
        let serialized = packet.to_string();
        if serialized.len() > 64_000 {
            return Err("packet too large".into());
        }
        if store
            .cortex_contains_secret(&serialized)
            .map_err(|e| format!("{e:?}"))?
        {
            return Err("denied: vault content in packet".into());
        }
        Ok(packet)
    }
}
