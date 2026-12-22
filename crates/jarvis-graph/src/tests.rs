use super::*;

fn ent(g: &mut Graph, kind: &str, name: &str, now: i64) -> i64 {
    match g
        .upsert_entity(kind, name, None, "private", "confirmed", 1.0, now)
        .unwrap()
    {
        ResolveOutcome::Created(id) | ResolveOutcome::Resolved(id) => id,
        ResolveOutcome::Ambiguous(_) => panic!("unexpected ambiguous entity"),
    }
}

#[test]
fn entity_resolution_aliases_and_ambiguity() {
    let mut g = Graph::open(":memory:").unwrap();
    let a = ent(&mut g, "person", "Asha Rao", 10);
    g.add_alias(a, "Asha").unwrap();
    assert_eq!(
        g.resolve_entity("person", "asha rao").unwrap(),
        ResolveOutcome::Resolved(a)
    );
    assert_eq!(
        g.entity(a).unwrap().unwrap().aliases,
        vec!["Asha".to_string()]
    );
    // Same alias cannot be attached to another person.
    let b = ent(&mut g, "person", "Asha Verma", 10);
    assert!(g.add_alias(b, "Asha").is_err());
    // Ambiguous lookup returns both ids and does not merge them.
    g.upsert_entity("person", "Sam", None, "private", "confirmed", 1.0, 10)
        .unwrap();
    let s2 = match g
        .upsert_entity("person", "Sam", None, "private", "confirmed", 1.0, 10)
        .unwrap()
    {
        ResolveOutcome::Resolved(id) => id,
        _ => panic!(),
    };
    // Force a second distinct entity with the same normalized name to model
    // data merged from two sources without a shared identifier.
    g.conn
        .execute(
            "insert into graph_entities(kind,name,norm,privacy,confirmation,confidence,recorded_at,stable_id) values('person','Sam','sam','private','confirmed',1.0,10,'ent-x')",
            [],
        )
        .unwrap();
    let ids = match g.resolve_entity("person", "Sam").unwrap() {
        ResolveOutcome::Ambiguous(ids) => ids,
        other => panic!("expected ambiguity, got {other:?}"),
    };
    assert_eq!(ids.len(), 2);
    assert!(ids.contains(&s2));
    // Vault data is refused outright.
    assert_eq!(
        g.upsert_entity("person", "X", None, "vault", "confirmed", 1.0, 1)
            .err(),
        Some(Error::Invalid)
    );
}

#[test]
fn temporal_correction_keeps_history() {
    let mut g = Graph::open(":memory:").unwrap();
    let u = ent(&mut g, "person", "user", 10);
    let first = g
        .add_relationship(
            NewRelationship {
                subject_id: u,
                predicate: "lives_in",
                object_id: None,
                object_value: Some("Delhi"),
                source_record_id: Some("fact:1"),
                source_revision: 1,
                confidence: 1.0,
                confirmation: "confirmed",
                valid_from: Some(10),
                valid_until: None,
                privacy: "private",
            },
            10,
        )
        .unwrap();
    let second = g
        .correct_relationship(first.id, "Pune", Some("fact:2"), 1, 20)
        .unwrap();
    // Present query returns the new value only.
    let live = g.edges_of(u, 20, 10).unwrap();
    assert_eq!(live.len(), 1);
    assert_eq!(live[0].object_value.as_deref(), Some("Pune"));
    // Historical query still sees the old value.
    let history = g.relationship_history(u, "lives_in").unwrap();
    assert_eq!(history.len(), 2);
    assert_eq!(history[0].object_value.as_deref(), Some("Delhi"));
    assert_eq!(history[0].superseded_by, Some(second));
    // Before the correction the old value was the live one.
    let old_live: Vec<_> = history
        .iter()
        .filter(|r| r.valid_from.unwrap_or(0) <= 15 && r.valid_until.is_none_or(|v| v > 15))
        .map(|r| r.object_value.clone().unwrap())
        .collect();
    assert_eq!(old_live, vec!["Delhi".to_string()]);
    // Corroborating the same value updates instead of duplicating.
    let same = g
        .add_relationship(
            NewRelationship {
                subject_id: u,
                predicate: "lives_in",
                object_id: None,
                object_value: Some("pune"),
                source_record_id: Some("fact:2"),
                source_revision: 1,
                confidence: 1.0,
                confirmation: "confirmed",
                valid_from: Some(20),
                valid_until: None,
                privacy: "private",
            },
            21,
        )
        .unwrap();
    assert_eq!(same.id, live[0].id);
    assert_eq!(g.edges_of(u, 21, 10).unwrap().len(), 1);
}

#[test]
fn inference_never_replaces_confirmed_fact() {
    let mut g = Graph::open(":memory:").unwrap();
    let u = ent(&mut g, "person", "user", 1);
    g.add_relationship(
        NewRelationship {
            subject_id: u,
            predicate: "works_on",
            object_id: None,
            object_value: Some("Project X"),
            source_record_id: Some("fact:1"),
            source_revision: 1,
            confidence: 1.0,
            confirmation: "confirmed",
            valid_from: None,
            valid_until: None,
            privacy: "private",
        },
        1,
    )
    .unwrap();
    let out = g
        .add_relationship(
            NewRelationship {
                subject_id: u,
                predicate: "works_on",
                object_id: None,
                object_value: Some("Project Y"),
                source_record_id: Some("chunk:9"),
                source_revision: 1,
                confidence: 0.4,
                confirmation: "inferred",
                valid_from: None,
                valid_until: None,
                privacy: "private",
            },
            2,
        )
        .unwrap();
    assert!(out.conflict_id.is_some());
    // Confirmed live fact is unchanged.
    let live: Vec<_> = g
        .edges_of(u, 2, 10)
        .unwrap()
        .into_iter()
        .filter(|r| r.confirmation == "confirmed")
        .collect();
    assert_eq!(live.len(), 1);
    assert_eq!(live[0].object_value.as_deref(), Some("Project X"));
    assert_eq!(live[0].confirmation, "confirmed");
    let conflicts = g.open_conflicts(false).unwrap();
    assert_eq!(conflicts.len(), 1);
    assert_eq!(conflicts[0].kind, "unconfirmed_conflict");
    // Resolving to incoming is an explicit owner action.
    g.resolve_conflict(conflicts[0].id, "incoming", 3).unwrap();
    let live = g.edges_of(u, 3, 10).unwrap();
    assert_eq!(live.len(), 1);
    assert_eq!(live[0].object_value.as_deref(), Some("Project Y"));
}

#[test]
fn decision_reason_is_never_invented() {
    let mut g = Graph::open(":memory:").unwrap();
    g.record_decision(
        "user",
        "database",
        "SQLite",
        Some("local and durable"),
        Some("Postgres"),
        100,
        Some("decision:1"),
        1,
        "confirmed",
        "private",
        100,
    )
    .unwrap();
    let found = g.decision_reason("database").unwrap().unwrap();
    assert_eq!(found.choice, "SQLite");
    assert_eq!(found.reason.as_deref(), Some("local and durable"));
    g.record_decision(
        "user",
        "editor",
        "Vim",
        None,
        None,
        101,
        Some("decision:2"),
        1,
        "confirmed",
        "private",
        101,
    )
    .unwrap();
    let found = g.decision_reason("editor").unwrap().unwrap();
    assert_eq!(found.choice, "Vim");
    assert_eq!(found.reason, None, "a missing reason must stay missing");
    // Reversal detection.
    g.record_decision(
        "user",
        "editor",
        "Helix",
        Some("better defaults"),
        Some("Vim"),
        102,
        Some("decision:3"),
        1,
        "confirmed",
        "private",
        102,
    )
    .unwrap();
    let reversed = g.reversed_decisions().unwrap();
    assert_eq!(reversed.len(), 1);
    assert_eq!(reversed[0].choice, "Helix");
    let history = g.decisions(true, 20).unwrap();
    assert_eq!(history.len(), 3);
}

#[test]
fn bounded_multi_hop_with_cycle_detection() {
    let mut g = Graph::open(":memory:").unwrap();
    let user = ent(&mut g, "person", "user", 1);
    let asha = ent(&mut g, "person", "Asha", 1);
    let project = ent(&mut g, "project", "Project X", 1);
    let client = ent(&mut g, "organization", "Acme", 1);
    let link = |g: &mut Graph, a: i64, pred: &str, b: i64, now: i64| {
        g.add_relationship(
            NewRelationship {
                subject_id: a,
                predicate: pred,
                object_id: Some(b),
                object_value: None,
                source_record_id: Some("chunk:1"),
                source_revision: 1,
                confidence: 1.0,
                confirmation: "confirmed",
                valid_from: Some(1),
                valid_until: None,
                privacy: "private",
            },
            now,
        )
        .unwrap();
    };
    link(&mut g, user, "works_on", project, 1);
    link(&mut g, asha, "works_on", project, 1);
    link(&mut g, project, "serves", client, 1);
    // Cycle: client -> project.
    link(&mut g, client, "owns", project, 1);
    let path = g
        .path_between(user, client, DEFAULT_DEPTH, 2)
        .unwrap()
        .unwrap();
    assert_eq!(path.entities.len(), 3);
    assert_eq!(path.edges.len(), 2);
    assert_eq!(path.edges[1].predicate, "serves");
    // Depth 1 cannot reach the client.
    assert!(g.path_between(user, client, 1, 2).unwrap().is_none());
    // Cycle does not loop forever.
    let n = g.neighbors(project, 3, 2).unwrap();
    assert!(n.entities.len() <= 4);
    // Source attribution is available on every hop.
    for e in &path.edges {
        let ev = g.evidence_for(e.id).unwrap();
        assert_eq!(ev.len(), 1);
        assert_eq!(ev[0].source_record_id, "chunk:1");
    }
    let projects = g.active_projects(2).unwrap();
    assert_eq!(projects.len(), 1);
    assert_eq!(projects[0].name, "Project X");
    let linked = g.linked_entities(project, Some("serves"), 2).unwrap();
    assert_eq!(linked.len(), 1);
    assert_eq!(linked[0].0.name, "Acme");
}

#[test]
fn deletion_and_rebuild_are_clean() {
    let mut g = Graph::open(":memory:").unwrap();
    let u = ent(&mut g, "person", "user", 1);
    let p = ent(&mut g, "project", "X", 1);
    g.add_relationship(
        NewRelationship {
            subject_id: u,
            predicate: "works_on",
            object_id: Some(p),
            object_value: None,
            source_record_id: Some("fact:7"),
            source_revision: 1,
            confidence: 1.0,
            confirmation: "confirmed",
            valid_from: None,
            valid_until: None,
            privacy: "private",
        },
        1,
    )
    .unwrap();
    g.record_decision(
        "user",
        "tool",
        "Rust",
        Some("safe"),
        None,
        1,
        Some("decision:7"),
        1,
        "confirmed",
        "private",
        1,
    )
    .unwrap();
    let before = g.last_change_seq().unwrap();
    let removed = g.forget_source("fact:7", 5).unwrap();
    assert_eq!(removed, 2); // the relationship and its evidence row
    assert!(g.edges_of(u, 5, 10).unwrap().is_empty());
    let removed = g.forget_source("decision:7", 6).unwrap();
    assert_eq!(removed, 2); // the decision and its evidence row
    assert!(g.decision_reason("tool").unwrap().is_none());
    assert!(g.last_change_seq().unwrap() > before);
    // Change log records the deletes.
    let changes = g.changes_since(before).unwrap();
    assert!(changes.iter().any(|c| c.3 == "del"));
    // Prune removes expired tombstones and orphan entities.
    let (rels, ents) = g.prune(1000, 10).unwrap();
    assert!(rels >= 1);
    assert_eq!(ents, 2);
    assert_eq!(g.stats().unwrap().entities, 0);
    // Clear wipes all derived state for a rebuild.
    g.clear().unwrap();
    assert_eq!(
        g.stats().unwrap(),
        Stats {
            entities: 0,
            relationships: 0,
            decisions: 0,
            open_conflicts: 0,
            last_change_seq: 0
        }
    );
}

#[test]
fn idempotent_applied_marks_and_search_privacy() {
    let mut g = Graph::open(":memory:").unwrap();
    assert!(g.mark_applied("fact:1", 1, 10).unwrap());
    assert!(!g.mark_applied("fact:1", 1, 11).unwrap());
    assert!(g.mark_applied("fact:1", 2, 12).unwrap());
    let pub_id = ent(&mut g, "project", "Open Source Toolkit", 1);
    g.upsert_entity(
        "project",
        "Secret Project",
        None,
        "restricted",
        "confirmed",
        1.0,
        1,
    )
    .unwrap();
    let hits = g
        .search("toolkit", &["public", "internal", "private"], 10)
        .unwrap();
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].id, pub_id);
    let restricted = g
        .search("secret", &["public", "internal", "private"], 10)
        .unwrap();
    assert!(restricted.is_empty());
    let allowed = g.search("secret", &["restricted"], 10).unwrap();
    assert_eq!(allowed.len(), 1);
    // Duplicate predicate/value rejects malformed input.
    assert!(g
        .add_relationship(
            NewRelationship {
                subject_id: pub_id,
                predicate: "bad predicate",
                object_id: None,
                object_value: Some("x"),
                source_record_id: None,
                source_revision: 1,
                confidence: 1.0,
                confirmation: "confirmed",
                valid_from: None,
                valid_until: None,
                privacy: "public",
            },
            1
        )
        .is_err());
}
