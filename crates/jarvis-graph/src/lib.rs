//! XGraph: an embedded temporal knowledge graph on SQLite.
//!
//! Device A is canonical. Device B (Cortex) holds a derived, rebuildable graph.
//! The graph never loads itself into memory for ordinary queries: every lookup
//! uses indexed SQL with bounded limits. Traversal defaults to two hops and is
//! hard-capped. Inferred relationships are never promoted to confirmed facts,
//! and ambiguous entities are never merged silently.

use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, VecDeque};

pub const MAX_DEPTH: usize = 4;
pub const DEFAULT_DEPTH: usize = 2;
pub const MAX_NEIGHBORS: usize = 200;
pub const MAX_TEXT: usize = 2048;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Error {
    Database,
    Invalid,
    TooLarge,
}
pub type Result<T> = std::result::Result<T, Error>;
impl From<rusqlite::Error> for Error {
    fn from(_: rusqlite::Error) -> Self {
        Error::Database
    }
}

fn norm(s: &str) -> String {
    s.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}
fn clean(s: &str) -> Result<String> {
    if s.trim().is_empty() || s.len() > MAX_TEXT || s.contains('\0') {
        return Err(Error::Invalid);
    }
    if s.chars()
        .any(|c| c.is_control() && !matches!(c, '\n' | '\r' | '\t'))
    {
        return Err(Error::Invalid);
    }
    Ok(s.trim().to_string())
}
fn privacy(p: &str) -> Result<&str> {
    match p {
        "public" | "internal" | "private" | "restricted" => Ok(p),
        // Vault data never enters the graph or crosses to Cortex.
        _ => Err(Error::Invalid),
    }
}
fn confirmation(c: &str) -> Result<&str> {
    match c {
        "confirmed" | "inferred" | "reported" | "uncertain" => Ok(c),
        _ => Err(Error::Invalid),
    }
}
fn confidence(c: f64) -> Result<f64> {
    if c.is_finite() && (0.0..=1.0).contains(&c) {
        Ok(c)
    } else {
        Err(Error::Invalid)
    }
}

const SCHEMA: &str = "
create table if not exists graph_entities(
  id integer primary key autoincrement,
  stable_id text unique,
  kind text not null,
  name text not null,
  norm text not null,
  summary text,
  privacy text not null default 'private',
  confirmation text not null default 'confirmed',
  confidence real not null default 1.0,
  valid_from integer,
  valid_until integer,
  recorded_at integer not null,
  deleted integer not null default 0
);
create index if not exists graph_entities_norm on graph_entities(norm);
create index if not exists graph_entities_kind on graph_entities(kind);
create table if not exists graph_aliases(
  entity_id integer not null references graph_entities(id) on delete cascade,
  alias text not null,
  norm text not null,
  primary key(entity_id, norm)
);
create index if not exists graph_alias_norm on graph_aliases(norm);
create table if not exists graph_relationships(
  id integer primary key autoincrement,
  stable_id text unique,
  subject_id integer not null references graph_entities(id),
  predicate text not null,
  object_id integer references graph_entities(id),
  object_value text,
  source_record_id text,
  source_revision integer not null default 0,
  confidence real not null default 1.0,
  confirmation text not null default 'inferred',
  valid_from integer,
  valid_until integer,
  recorded_at integer not null,
  superseded_by integer,
  privacy text not null default 'private',
  deleted integer not null default 0,
  check ((object_id is not null) <> (object_value is not null))
);
create index if not exists graph_rel_subject on graph_relationships(subject_id, predicate);
create index if not exists graph_rel_object on graph_relationships(object_id, predicate);
create index if not exists graph_rel_source on graph_relationships(source_record_id);
create table if not exists graph_events(
  id integer primary key autoincrement,
  kind text not null,
  title text not null,
  at integer,
  entity_id integer references graph_entities(id),
  source_record_id text,
  privacy text not null default 'private',
  recorded_at integer not null,
  deleted integer not null default 0
);
create index if not exists graph_events_entity on graph_events(entity_id);
create table if not exists graph_evidence(
  id integer primary key autoincrement,
  relationship_id integer references graph_relationships(id) on delete cascade,
  decision_id integer,
  source_record_id text not null,
  source_revision integer not null default 0,
  excerpt text,
  recorded_at integer not null
);
create index if not exists graph_evidence_rel on graph_evidence(relationship_id);
create table if not exists graph_decisions(
  id integer primary key autoincrement,
  stable_id text unique,
  subject_entity_id integer references graph_entities(id),
  subject_text text,
  topic text not null,
  choice text not null,
  reason text,
  alternatives text,
  decided_at integer not null,
  recorded_at integer not null,
  superseded_by integer,
  source_record_id text,
  source_revision integer not null default 1,
  confirmation text not null default 'confirmed',
  privacy text not null default 'private',
  deleted integer not null default 0
);
create index if not exists graph_decisions_topic on graph_decisions(topic);
create table if not exists graph_conflicts(
  id integer primary key autoincrement,
  kind text not null,
  existing_id integer,
  incoming_id integer,
  description text not null,
  status text not null default 'open',
  detected_at integer not null,
  resolved_at integer,
  resolution text
);
create table if not exists graph_change_log(
  seq integer primary key autoincrement,
  table_name text not null,
  row_id integer not null,
  op text not null,
  recorded_at integer not null
);
create table if not exists graph_sync_state(
  k text primary key,
  v text not null
);
create table if not exists graph_applied(
  source_record_id text not null,
  source_revision integer not null,
  applied_at integer not null,
  primary key(source_record_id, source_revision)
);
create table if not exists graph_superseded_sources(
  source_record_id text primary key,
  marked_at integer not null
);
create virtual table if not exists graph_entities_fts using fts5(name, summary, content='graph_entities', content_rowid='id');
create trigger if not exists graph_entities_ai after insert on graph_entities begin
  insert into graph_entities_fts(rowid, name, summary) values(new.id, new.name, coalesce(new.summary,''));
end;
create trigger if not exists graph_entities_ad after delete on graph_entities begin
  insert into graph_entities_fts(graph_entities_fts, rowid, name, summary) values('delete', old.id, old.name, coalesce(old.summary,''));
end;
create trigger if not exists graph_entities_au after update on graph_entities begin
  insert into graph_entities_fts(graph_entities_fts, rowid, name, summary) values('delete', old.id, old.name, coalesce(old.summary,''));
  insert into graph_entities_fts(rowid, name, summary) values(new.id, new.name, coalesce(new.summary,''));
end;
";

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Entity {
    pub id: i64,
    pub stable_id: String,
    pub kind: String,
    pub name: String,
    pub summary: Option<String>,
    pub privacy: String,
    pub confirmation: String,
    pub confidence: f64,
    pub valid_from: Option<i64>,
    pub valid_until: Option<i64>,
    pub recorded_at: i64,
    pub aliases: Vec<String>,
}

#[derive(Debug, PartialEq, Eq)]
pub enum ResolveOutcome {
    Resolved(i64),
    /// More than one candidate: the caller must ask the owner. Never merge.
    Ambiguous(Vec<i64>),
    Created(i64),
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Relationship {
    pub id: i64,
    pub stable_id: String,
    pub subject_id: i64,
    pub predicate: String,
    pub object_id: Option<i64>,
    pub object_value: Option<String>,
    pub source_record_id: Option<String>,
    pub source_revision: i64,
    pub confidence: f64,
    pub confirmation: String,
    pub valid_from: Option<i64>,
    pub valid_until: Option<i64>,
    pub recorded_at: i64,
    pub superseded_by: Option<i64>,
    pub privacy: String,
}

pub struct NewRelationship<'a> {
    pub subject_id: i64,
    pub predicate: &'a str,
    pub object_id: Option<i64>,
    pub object_value: Option<&'a str>,
    pub source_record_id: Option<&'a str>,
    pub source_revision: i64,
    pub confidence: f64,
    pub confirmation: &'a str,
    pub valid_from: Option<i64>,
    pub valid_until: Option<i64>,
    pub privacy: &'a str,
}

#[derive(Debug, PartialEq, Eq)]
pub struct AddOutcome {
    pub id: i64,
    pub conflict_id: Option<i64>,
    pub superseded: Option<i64>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Decision {
    pub id: i64,
    pub stable_id: String,
    pub subject_entity_id: Option<i64>,
    pub topic: String,
    pub choice: String,
    /// `None` means no reason was recorded. The caller must say it is unknown.
    pub reason: Option<String>,
    pub alternatives: Option<String>,
    pub decided_at: i64,
    pub superseded_by: Option<i64>,
    pub source_record_id: Option<String>,
    pub confirmation: String,
    pub privacy: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Evidence {
    pub id: i64,
    pub relationship_id: Option<i64>,
    pub decision_id: Option<i64>,
    pub source_record_id: String,
    pub source_revision: i64,
    pub excerpt: Option<String>,
    pub recorded_at: i64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Conflict {
    pub id: i64,
    pub kind: String,
    pub existing_id: Option<i64>,
    pub incoming_id: Option<i64>,
    pub description: String,
    pub status: String,
    pub detected_at: i64,
    pub resolved_at: Option<i64>,
    pub resolution: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Path {
    pub entities: Vec<Entity>,
    pub edges: Vec<Relationship>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Op {
    Insert,
    Update,
    Delete,
}

fn logged(tx: &Connection, table: &str, row: i64, op: Op, now: i64) -> Result<()> {
    let op = match op {
        Op::Insert => "put",
        Op::Update => "put",
        Op::Delete => "del",
    };
    tx.execute(
        "insert into graph_change_log(table_name,row_id,op,recorded_at) values(?,?,?,?)",
        params![table, row, op, now],
    )?;
    Ok(())
}

fn entity_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<Entity> {
    Ok(Entity {
        id: r.get(0)?,
        stable_id: r.get(1)?,
        kind: r.get(2)?,
        name: r.get(3)?,
        summary: r.get(4)?,
        privacy: r.get(5)?,
        confirmation: r.get(6)?,
        confidence: r.get(7)?,
        valid_from: r.get(8)?,
        valid_until: r.get(9)?,
        recorded_at: r.get(10)?,
        aliases: vec![],
    })
}
const ENTITY_COLS: &str = "id,stable_id,kind,name,summary,privacy,confirmation,confidence,valid_from,valid_until,recorded_at";

fn rel_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<Relationship> {
    Ok(Relationship {
        id: r.get(0)?,
        stable_id: r.get(1)?,
        subject_id: r.get(2)?,
        predicate: r.get(3)?,
        object_id: r.get(4)?,
        object_value: r.get(5)?,
        source_record_id: r.get(6)?,
        source_revision: r.get(7)?,
        confidence: r.get(8)?,
        confirmation: r.get(9)?,
        valid_from: r.get(10)?,
        valid_until: r.get(11)?,
        recorded_at: r.get(12)?,
        superseded_by: r.get(13)?,
        privacy: r.get(14)?,
    })
}
const REL_COLS: &str = "id,stable_id,subject_id,predicate,object_id,object_value,source_record_id,source_revision,confidence,confirmation,valid_from,valid_until,recorded_at,superseded_by,privacy";

fn decision_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<Decision> {
    Ok(Decision {
        id: r.get(0)?,
        stable_id: r.get(1)?,
        subject_entity_id: r.get(2)?,
        topic: r.get(3)?,
        choice: r.get(4)?,
        reason: r.get(5)?,
        alternatives: r.get(6)?,
        decided_at: r.get(7)?,
        superseded_by: r.get(8)?,
        source_record_id: r.get(9)?,
        confirmation: r.get(10)?,
        privacy: r.get(11)?,
    })
}
const DECISION_COLS: &str = "id,stable_id,subject_entity_id,topic,choice,reason,alternatives,decided_at,superseded_by,source_record_id,confirmation,privacy";

/// (seq, table, row id, op, recorded at) from the graph change log.
pub type ChangeRow = (i64, String, i64, String, i64);

pub struct Graph {
    conn: Connection,
}

impl Graph {
    pub fn open(path: &str) -> Result<Self> {
        let conn = if path == ":memory:" {
            Connection::open(path)?
        } else {
            Connection::open_with_flags(
                path,
                rusqlite::OpenFlags::SQLITE_OPEN_READ_WRITE
                    | rusqlite::OpenFlags::SQLITE_OPEN_CREATE
                    | rusqlite::OpenFlags::SQLITE_OPEN_NOFOLLOW,
            )?
        };
        conn.busy_timeout(std::time::Duration::from_secs(3))?;
        conn.set_limit(rusqlite::limits::Limit::SQLITE_LIMIT_LENGTH, 1024 * 1024)?;
        conn.execute_batch(
            "pragma journal_mode=WAL;pragma synchronous=NORMAL;pragma foreign_keys=ON;\
             pragma temp_store=MEMORY;pragma cache_size=-4096;pragma secure_delete=ON;",
        )?;
        conn.execute_batch(SCHEMA)?;
        Ok(Self { conn })
    }

    /// Check whether a canonical record revision was already applied. Returns
    /// `true` when this call marked it (first time), `false` for a duplicate.
    pub fn mark_applied(
        &self,
        source_record_id: &str,
        source_revision: i64,
        now: i64,
    ) -> Result<bool> {
        let changed = self.conn.execute(
            "insert or ignore into graph_applied(source_record_id,source_revision,applied_at) values(?,?,?)",
            params![source_record_id, source_revision, now],
        )?;
        Ok(changed == 1)
    }

    pub fn was_applied(&self, source_record_id: &str, source_revision: i64) -> Result<bool> {
        Ok(self.conn.query_row(
            "select exists(select 1 from graph_applied where source_record_id=? and source_revision=?)",
            params![source_record_id, source_revision],
            |r| r.get(0),
        )?)
    }

    /// Remember that a canonical source record was marked superseded by the
    /// owner. A later canonical correction can then close its conflict.
    pub fn mark_source_superseded(&self, source_record_id: &str, now: i64) -> Result<()> {
        self.conn.execute(
            "insert or ignore into graph_superseded_sources(source_record_id,marked_at) values(?,?)",
            params![source_record_id, now],
        )?;
        Ok(())
    }

    /// Close open conflicts whose existing relationship came from a source
    /// that canonical storage has since marked superseded.
    pub fn resolve_conflicts_against_superseded(&self, now: i64) -> Result<usize> {
        let changed = self.conn.execute(
            "update graph_conflicts set status='resolved', resolution='canonical_supersede', resolved_at=?1
             where status='open' and existing_id in (
               select r.id from graph_relationships r
               join graph_superseded_sources s on s.source_record_id=r.source_record_id
             )",
            params![now],
        )?;
        Ok(changed)
    }

    /// Resolve open conflicts whose existing side came from a canonical record
    /// that the owner superseded or corrected.
    pub fn resolve_conflicts_from_source(
        &mut self,
        source_record_id: &str,
        resolution: &str,
        now: i64,
    ) -> Result<usize> {
        let tx = self.conn.transaction()?;
        let ids: Vec<i64> = {
            let mut stmt = tx.prepare(
                "select id from graph_conflicts where status='open' and existing_id in
                 (select id from graph_relationships where source_record_id=?)",
            )?;
            let rows = stmt
                .query_map([source_record_id], |r| r.get::<_, i64>(0))?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            rows
        };
        for id in &ids {
            tx.execute(
                "update graph_conflicts set status='resolved', resolution=?1, resolved_at=?2 where id=?3",
                params![resolution, now, id],
            )?;
        }
        tx.commit()?;
        Ok(ids.len())
    }

    /// Add a historical (already superseded) relationship without touching the
    /// live edge. Used when replaying canonical fact history during a rebuild.
    pub fn add_historical_relationship(
        &mut self,
        new: NewRelationship<'_>,
        valid_until: i64,
        now: i64,
    ) -> Result<i64> {
        let predicate = clean(new.predicate)?;
        let confirmation_state = confirmation(new.confirmation)?;
        privacy(new.privacy)?;
        let value = new.object_value.map(clean).transpose()?;
        let tx = self.conn.transaction()?;
        tx.execute(
            "insert into graph_relationships(subject_id,predicate,object_id,object_value,source_record_id,source_revision,confidence,confirmation,valid_from,valid_until,recorded_at,privacy)
             values(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12)",
            params![new.subject_id, predicate, new.object_id, value, new.source_record_id, new.source_revision, new.confidence, confirmation_state, new.valid_from, valid_until.max(new.valid_from.unwrap_or(i64::MIN)), now, new.privacy],
        )?;
        let id = tx.last_insert_rowid();
        tx.execute(
            "update graph_relationships set stable_id=? where id=?",
            params![format!("rel-{id}"), id],
        )?;
        if let Some(sid) = new.source_record_id {
            tx.execute(
                "insert into graph_evidence(relationship_id,source_record_id,source_revision,recorded_at) values(?,?,?,?)",
                params![id, sid, new.source_revision, now],
            )?;
        }
        logged(&tx, "relationship", id, Op::Insert, now)?;
        tx.commit()?;
        Ok(id)
    }

    /// Record a graph event such as a postponed task.
    #[allow(clippy::too_many_arguments)]
    pub fn record_event(
        &mut self,
        kind: &str,
        title: &str,
        at: Option<i64>,
        entity_id: Option<i64>,
        source_record_id: Option<&str>,
        privacy_class: &str,
        now: i64,
    ) -> Result<i64> {
        let kind = clean(kind)?;
        let title = clean(title)?;
        privacy(privacy_class)?;
        let source = source_record_id.map(clean).transpose()?;
        let tx = self.conn.transaction()?;
        // Idempotent for the same source record and kind.
        if let Some(sid) = &source {
            let existing: Option<i64> = tx
                .query_row(
                    "select id from graph_events where source_record_id=? and kind=? order by id limit 1",
                    params![sid, kind],
                    |r| r.get(0),
                )
                .optional()?;
            if let Some(id) = existing {
                return Ok(id);
            }
        }
        tx.execute(
            "insert into graph_events(kind,title,at,entity_id,source_record_id,privacy,recorded_at)
             values(?1,?2,?3,?4,?5,?6,?7)",
            params![kind, title, at, entity_id, source, privacy_class, now],
        )?;
        let id = tx.last_insert_rowid();
        if let Some(sid) = &source {
            tx.execute(
                "insert into graph_evidence(decision_id,source_record_id,source_revision,recorded_at) values(null,?,1,?)",
                params![sid, now],
            )?;
        }
        logged(&tx, "event", id, Op::Insert, now)?;
        tx.commit()?;
        Ok(id)
    }

    pub fn get_state(&self, k: &str) -> Result<Option<String>> {
        Ok(self
            .conn
            .query_row("select v from graph_sync_state where k=?", [k], |r| {
                r.get(0)
            })
            .optional()?)
    }
    pub fn set_state(&self, k: &str, v: &str) -> Result<()> {
        self.conn.execute(
            "insert into graph_sync_state(k,v) values(?,?) on conflict(k) do update set v=excluded.v",
            params![k, v],
        )?;
        Ok(())
    }

    /// Resolve an entity by exact alias or name match. Two or more live matches
    /// return `Ambiguous`; they are never merged automatically.
    pub fn resolve_entity(&self, kind: &str, name: &str) -> Result<ResolveOutcome> {
        let kind = clean(kind)?;
        let n = norm(&clean(name)?);
        let mut stmt = self.conn.prepare(
            "select distinct e.id from graph_entities e left join graph_aliases a on a.entity_id=e.id
             where e.deleted=0 and e.kind=?1 and (e.norm=?2 or a.norm=?2) order by e.id limit 8",
        )?;
        let ids = stmt
            .query_map(params![kind, n], |r| r.get::<_, i64>(0))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(match ids.len() {
            0 => ResolveOutcome::Created(-1),
            1 => ResolveOutcome::Resolved(ids[0]),
            _ => ResolveOutcome::Ambiguous(ids),
        })
    }

    /// Find or create an entity. New entities are always created for a first
    /// use; ambiguity is returned without a write.
    #[allow(clippy::too_many_arguments)]
    pub fn upsert_entity(
        &mut self,
        kind: &str,
        name: &str,
        summary: Option<&str>,
        privacy_class: &str,
        confirmation_state: &str,
        conf: f64,
        now: i64,
    ) -> Result<ResolveOutcome> {
        let kind = clean(kind)?;
        let name = clean(name)?;
        privacy(privacy_class)?;
        confirmation(confirmation_state)?;
        let conf = confidence(conf)?;
        let summary = summary.map(clean).transpose()?;
        match self.resolve_entity(&kind, &name)? {
            ResolveOutcome::Resolved(id) => {
                if let Some(s) = summary {
                    self.conn.execute(
                        "update graph_entities set summary=?1 where id=?2 and (summary is null or summary='')",
                        params![s, id],
                    )?;
                }
                Ok(ResolveOutcome::Resolved(id))
            }
            ResolveOutcome::Ambiguous(ids) => Ok(ResolveOutcome::Ambiguous(ids)),
            ResolveOutcome::Created(_) => {
                let tx = self.conn.transaction()?;
                tx.execute(
                    "insert into graph_entities(kind,name,norm,summary,privacy,confirmation,confidence,valid_from,recorded_at)
                     values(?1,?2,?3,?4,?5,?6,?7,?8,?8)",
                    params![kind, name, norm(&name), summary, privacy_class, confirmation_state, conf, now],
                )?;
                let id = tx.last_insert_rowid();
                tx.execute(
                    "update graph_entities set stable_id=? where id=?",
                    params![format!("ent-{id}"), id],
                )?;
                logged(&tx, "entity", id, Op::Insert, now)?;
                tx.commit()?;
                Ok(ResolveOutcome::Created(id))
            }
        }
    }

    /// Add an alias. Fails when another live entity of the same kind already
    /// owns the alias, so resolution never silently becomes ambiguous.
    pub fn add_alias(&self, entity_id: i64, alias: &str) -> Result<()> {
        let alias = clean(alias)?;
        let n = norm(&alias);
        let kind: String = self
            .conn
            .query_row(
                "select kind from graph_entities where id=? and deleted=0",
                [entity_id],
                |r| r.get(0),
            )
            .optional()?
            .ok_or(Error::Invalid)?;
        let owner: Option<i64> = self
            .conn
            .query_row(
                "select e.id from graph_entities e left join graph_aliases a on a.entity_id=e.id
                 where e.deleted=0 and e.kind=?1 and e.id<>?2 and (e.norm=?3 or a.norm=?3) limit 1",
                params![kind, entity_id, n],
                |r| r.get(0),
            )
            .optional()?;
        if owner.is_some() {
            return Err(Error::Invalid);
        }
        self.conn.execute(
            "insert or ignore into graph_aliases(entity_id,alias,norm) values(?,?,?)",
            params![entity_id, alias, n],
        )?;
        Ok(())
    }

    pub fn entity(&self, id: i64) -> Result<Option<Entity>> {
        let mut e = self
            .conn
            .query_row(
                &format!("select {ENTITY_COLS} from graph_entities where id=? and deleted=0"),
                [id],
                entity_row,
            )
            .optional()?;
        if let Some(e) = &mut e {
            let mut stmt = self.conn.prepare(
                "select alias from graph_aliases where entity_id=? order by alias limit 64",
            )?;
            e.aliases = stmt
                .query_map([id], |r| r.get::<_, String>(0))?
                .collect::<rusqlite::Result<Vec<_>>>()?;
        }
        Ok(e)
    }

    /// Live relationships are valid now, not superseded and not deleted.
    /// The caller supplies the SQL placeholder used for `now`.
    fn live_rel_clause(param: &str) -> String {
        format!("deleted=0 and superseded_by is null and (valid_from is null or valid_from<={param}) and (valid_until is null or valid_until>{param})")
    }

    #[allow(clippy::too_many_arguments)]
    pub fn add_relationship(&mut self, new: NewRelationship<'_>, now: i64) -> Result<AddOutcome> {
        let predicate = clean(new.predicate)?;
        if predicate.contains(' ') {
            return Err(Error::Invalid);
        }
        if new.subject_id <= 0 || new.confidence.is_nan() || !(0.0..=1.0).contains(&new.confidence)
        {
            return Err(Error::Invalid);
        }
        let confirmation_state = confirmation(new.confirmation)?;
        privacy(new.privacy)?;
        let value = new.object_value.map(clean).transpose()?;
        if (new.object_id.is_some()) == (value.is_some()) {
            return Err(Error::Invalid);
        }
        if new.object_id.is_some_and(|id| id <= 0) {
            return Err(Error::Invalid);
        }
        if let Some(id) = new.source_record_id {
            clean(id)?;
        }

        let tx = self.conn.transaction()?;
        // The subject must exist and be live.
        let exists: bool = tx.query_row(
            "select exists(select 1 from graph_entities where id=? and deleted=0)",
            [new.subject_id],
            |r| r.get(0),
        )?;
        if !exists {
            return Err(Error::Invalid);
        }
        if let Some(id) = new.object_id {
            let ok: bool = tx.query_row(
                "select exists(select 1 from graph_entities where id=? and deleted=0)",
                [id],
                |r| r.get(0),
            )?;
            if !ok {
                return Err(Error::Invalid);
            }
        }

        // Find a live relationship with the same subject and predicate.
        let existing: Option<Relationship> = tx
            .query_row(
                &format!(
                    "select {REL_COLS} from graph_relationships where subject_id=?1 and predicate=?2 and {} order by id desc limit 1",
                    Self::live_rel_clause("?3")
                ),
                params![new.subject_id, predicate, now],
                rel_row,
            )
            .optional()?;

        let mut conflict_id = None;
        let mut superseded = None;
        // Some predicates are naturally multi-valued (a person can work on
        // several projects). A new object adds a row instead of superseding.
        let multivalued = matches!(predicate.as_str(), "works_on" | "member_of" | "involved_in");
        if multivalued && existing.is_some() {
            let dup: Option<i64> = if new.object_id.is_some() {
                tx.query_row(
                    &format!(
                        "select id from graph_relationships where subject_id=?1 and predicate=?2 and object_id=?3 and {} order by id limit 1",
                        Self::live_rel_clause("?4")
                    ),
                    params![new.subject_id, predicate, new.object_id, now],
                    |r| r.get(0),
                )
                .optional()?
            } else {
                None
            };
            if let Some(id) = dup {
                tx.execute(
                    "update graph_relationships set confidence=?1, source_record_id=coalesce(?2,source_record_id), source_revision=coalesce(?3,source_revision), recorded_at=?4 where id=?5",
                    params![new.confidence, new.source_record_id, new.source_revision, now, id],
                )?;
                logged(&tx, "relationship", id, Op::Update, now)?;
                tx.commit()?;
                return Ok(AddOutcome {
                    id,
                    conflict_id: None,
                    superseded: None,
                });
            }
            let mut conflict_id = None;
            if confirmation_state != "confirmed" {
                // An inferred extra value must never look like a confirmed
                // fact: record the ambiguity for the owner and keep both.
                let confirmed: Option<Relationship> = tx
                    .query_row(
                        &format!(
                            "select {REL_COLS} from graph_relationships where subject_id=?1 and predicate=?2 and confirmation='confirmed' and {} order by id desc limit 1",
                            Self::live_rel_clause("?3")
                        ),
                        params![new.subject_id, predicate, now],
                        rel_row,
                    )
                    .optional()?;
                if let Some(old) = confirmed {
                    conflict_id = Some(Self::record_conflict(
                        &tx,
                        "unconfirmed_conflict",
                        Some(old.id),
                        None,
                        &format!(
                            "{predicate}: {} is confirmed, new value is only {confirmation_state}",
                            Self::describe_object(&tx, &old)?
                        ),
                        now,
                    )?);
                }
            }
            tx.execute(
                "insert into graph_relationships(subject_id,predicate,object_id,object_value,source_record_id,source_revision,confidence,confirmation,valid_from,valid_until,recorded_at,privacy)
                 values(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12)",
                params![new.subject_id, predicate, new.object_id, value, new.source_record_id, new.source_revision, new.confidence, confirmation_state, new.valid_from, new.valid_until, now, new.privacy],
            )?;
            let id = tx.last_insert_rowid();
            tx.execute(
                "update graph_relationships set stable_id=? where id=?",
                params![format!("rel-{id}"), id],
            )?;
            if let Some(sid) = new.source_record_id {
                tx.execute(
                    "insert into graph_evidence(relationship_id,source_record_id,source_revision,recorded_at) values(?,?,?,?)",
                    params![id, sid, new.source_revision, now],
                )?;
            }
            if let Some(cid) = conflict_id {
                tx.execute(
                    "update graph_conflicts set incoming_id=? where id=?",
                    params![id, cid],
                )?;
            }
            logged(&tx, "relationship", id, Op::Insert, now)?;
            tx.commit()?;
            return Ok(AddOutcome {
                id,
                conflict_id,
                superseded: None,
            });
        }
        if let Some(old) = &existing {
            let same_object = old.object_id == new.object_id
                && old
                    .object_value
                    .as_deref()
                    .zip(value.as_deref())
                    .is_none_or(|(a, b)| norm(a) == norm(b))
                && old.object_id.is_some() == new.object_id.is_some();
            if same_object {
                // Same fact: refresh source and confidence, do not duplicate.
                tx.execute(
                    "update graph_relationships set confidence=?1, source_record_id=coalesce(?2,source_record_id),
                     source_revision=coalesce(?3,source_revision), recorded_at=?4
                     where id=?5",
                    params![
                        new.confidence,
                        new.source_record_id,
                        new.source_revision,
                        now,
                        old.id
                    ],
                )?;
                logged(&tx, "relationship", old.id, Op::Update, now)?;
                tx.commit()?;
                return Ok(AddOutcome {
                    id: old.id,
                    conflict_id: None,
                    superseded: None,
                });
            }
            let old_confirmed = old.confirmation == "confirmed";
            let new_confirmed = confirmation_state == "confirmed";
            if old_confirmed && !new_confirmed {
                // An inference never replaces a confirmed fact. Record the
                // contradiction for the owner and keep both rows.
                tx.execute(
                    "insert into graph_relationships(subject_id,predicate,object_id,object_value,source_record_id,source_revision,confidence,confirmation,valid_from,valid_until,recorded_at,privacy)
                     values(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12)",
                    params![new.subject_id, predicate, new.object_id, value, new.source_record_id, new.source_revision, new.confidence, confirmation_state, new.valid_from, new.valid_until, now, new.privacy],
                )?;
                let id = tx.last_insert_rowid();
                tx.execute(
                    "update graph_relationships set stable_id=? where id=?",
                    params![format!("rel-{id}"), id],
                )?;
                let cid = Self::record_conflict(
                    &tx,
                    "unconfirmed_conflict",
                    Some(old.id),
                    Some(id),
                    &format!(
                        "{predicate}: {} is confirmed, new value is only {confirmation_state}",
                        Self::describe_object(&tx, old)?
                    ),
                    now,
                )?;
                if let Some(sid) = new.source_record_id {
                    tx.execute(
                        "insert into graph_evidence(relationship_id,source_record_id,source_revision,recorded_at) values(?,?,?,?)",
                        params![id, sid, new.source_revision, now],
                    )?;
                }
                logged(&tx, "relationship", id, Op::Insert, now)?;
                tx.commit()?;
                return Ok(AddOutcome {
                    id,
                    conflict_id: Some(cid),
                    superseded: None,
                });
            }
            // New value is confirmed, or both are unconfirmed: supersede old
            // and preserve it for temporal history.
            tx.execute(
                "update graph_relationships set valid_until=?1, superseded_by=(select seq+1 from sqlite_sequence where name='graph_relationships') where id=?2",
                params![now, old.id],
            )?;
            superseded = Some(old.id);
            logged(&tx, "relationship", old.id, Op::Update, now)?;
        }

        tx.execute(
            "insert into graph_relationships(subject_id,predicate,object_id,object_value,source_record_id,source_revision,confidence,confirmation,valid_from,valid_until,recorded_at,privacy)
             values(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12)",
            params![new.subject_id, predicate, new.object_id, value, new.source_record_id, new.source_revision, new.confidence, confirmation_state, new.valid_from, new.valid_until, now, new.privacy],
        )?;
        let id = tx.last_insert_rowid();
        tx.execute(
            "update graph_relationships set stable_id=? where id=?",
            params![format!("rel-{id}"), id],
        )?;
        if let Some(old_id) = superseded {
            tx.execute(
                "update graph_relationships set superseded_by=? where id=? and superseded_by is null",
                params![id, old_id],
            )?;
        }
        if let (Some(old), true) = (existing.as_ref(), superseded.is_some()) {
            if old.confirmation == "confirmed" || confirmation_state == "confirmed" {
                conflict_id = Some(Self::record_conflict(
                    &tx,
                    "contradiction",
                    Some(old.id),
                    Some(id),
                    &format!(
                        "{predicate} changed to {}",
                        value.as_deref().unwrap_or("a new entity")
                    ),
                    now,
                )?);
            }
        }
        if let Some(sid) = new.source_record_id {
            tx.execute(
                "insert into graph_evidence(relationship_id,source_record_id,source_revision,recorded_at) values(?,?,?,?)",
                params![id, sid, new.source_revision, now],
            )?;
        }
        logged(&tx, "relationship", id, Op::Insert, now)?;
        tx.commit()?;
        Ok(AddOutcome {
            id,
            conflict_id,
            superseded,
        })
    }

    fn describe_object(tx: &Connection, rel: &Relationship) -> Result<String> {
        if let Some(v) = &rel.object_value {
            return Ok(v.clone());
        }
        let name: Option<String> = tx
            .query_row(
                "select name from graph_entities where id=?",
                [rel.object_id],
                |r| r.get(0),
            )
            .optional()?;
        Ok(name.unwrap_or_else(|| "unknown".into()))
    }

    fn record_conflict(
        tx: &Connection,
        kind: &str,
        existing: Option<i64>,
        incoming: Option<i64>,
        description: &str,
        now: i64,
    ) -> Result<i64> {
        tx.execute(
            "insert into graph_conflicts(kind,existing_id,incoming_id,description,status,detected_at)
             values(?1,?2,?3,?4,'open',?5)",
            params![kind, existing, incoming, description, now],
        )?;
        Ok(tx.last_insert_rowid())
    }

    /// Correct an existing live relationship by superseding it with a new
    /// confirmed value. The old row stays for history.
    pub fn correct_relationship(
        &mut self,
        old_id: i64,
        new_value: &str,
        source_record_id: Option<&str>,
        source_revision: i64,
        now: i64,
    ) -> Result<i64> {
        let old = self
            .conn
            .query_row(
                &format!("select {REL_COLS} from graph_relationships where id=? and deleted=0 and superseded_by is null"),
                [old_id],
                rel_row,
            )
            .optional()?
            .ok_or(Error::Invalid)?;
        let sc = source_record_id.map(clean).transpose()?;
        let out = self.add_relationship(
            NewRelationship {
                subject_id: old.subject_id,
                predicate: &old.predicate,
                object_id: None,
                object_value: Some(new_value),
                source_record_id: sc.as_deref(),
                source_revision,
                confidence: 1.0,
                confirmation: "confirmed",
                valid_from: Some(now),
                valid_until: None,
                privacy: &old.privacy,
            },
            now,
        )?;
        // Any open conflict between these two is now resolved by the owner's correction.
        self.conn.execute(
            "update graph_conflicts set status='resolved', resolution='corrected', resolved_at=?1
             where status='open' and ((existing_id=?2 and incoming_id=?3) or (existing_id=?3 and incoming_id=?2))",
            params![now, old_id, out.id],
        )?;
        Ok(out.id)
    }

    pub fn relationship(&self, id: i64) -> Result<Option<Relationship>> {
        Ok(self
            .conn
            .query_row(
                &format!("select {REL_COLS} from graph_relationships where id=? and deleted=0"),
                [id],
                rel_row,
            )
            .optional()?)
    }

    /// Full relationship history for a subject and predicate, oldest first.
    pub fn relationship_history(
        &self,
        subject_id: i64,
        predicate: &str,
    ) -> Result<Vec<Relationship>> {
        let predicate = clean(predicate)?;
        let mut stmt = self.conn.prepare(&format!(
            "select {REL_COLS} from graph_relationships where subject_id=? and predicate=? and deleted=0 order by id"
        ))?;
        let rows = stmt
            .query_map(params![subject_id, predicate], rel_row)?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows)
    }

    /// Relationship ids that cite a canonical record, including historical or
    /// tombstoned rows. Used for conflict resolution during sync.
    pub fn edges_of_history_source(&self, source_record_id: &str) -> Result<Vec<i64>> {
        let mut stmt = self
            .conn
            .prepare("select id from graph_relationships where source_record_id=? order by id")?;
        let rows = stmt
            .query_map([source_record_id], |r| r.get::<_, i64>(0))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows)
    }

    pub fn evidence_for(&self, relationship_id: i64) -> Result<Vec<Evidence>> {
        let mut stmt = self.conn.prepare(
            "select id,relationship_id,decision_id,source_record_id,source_revision,excerpt,recorded_at
             from graph_evidence where relationship_id=? order by id limit 32",
        )?;
        let rows = stmt
            .query_map([relationship_id], |r| {
                Ok(Evidence {
                    id: r.get(0)?,
                    relationship_id: r.get(1)?,
                    decision_id: r.get(2)?,
                    source_record_id: r.get(3)?,
                    source_revision: r.get(4)?,
                    excerpt: r.get(5)?,
                    recorded_at: r.get(6)?,
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows)
    }

    /// All live relationships that touch an entity, capped.
    pub fn edges_of(&self, entity_id: i64, now: i64, limit: usize) -> Result<Vec<Relationship>> {
        let limit = limit.min(MAX_NEIGHBORS) as i64;
        let mut stmt = self.conn.prepare(&format!(
            "select {REL_COLS} from graph_relationships
             where (subject_id=?1 or object_id=?1) and {}
             order by confidence desc, id limit ?3",
            Self::live_rel_clause("?2")
        ))?;
        let rows = stmt
            .query_map(params![entity_id, now, limit], rel_row)?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows)
    }

    /// Bounded multi-hop traversal from an entity. Depth is capped and the
    /// visited set prevents cycles. Returns entities and the edges that
    /// connected them, in breadth-first order.
    pub fn neighbors(&self, entity_id: i64, depth: usize, now: i64) -> Result<Path> {
        let depth = depth.min(MAX_DEPTH);
        if self.entity(entity_id)?.is_none() {
            return Err(Error::Invalid);
        }
        let mut seen = BTreeSet::new();
        let mut order = vec![];
        let mut edges = vec![];
        let mut edge_seen = BTreeSet::new();
        let mut queue = VecDeque::new();
        seen.insert(entity_id);
        order.push(entity_id);
        queue.push_back((entity_id, 0usize));
        while let Some((current, d)) = queue.pop_front() {
            if d >= depth || order.len() >= MAX_NEIGHBORS {
                continue;
            }
            let remaining = MAX_NEIGHBORS.saturating_sub(order.len());
            for rel in self.edges_of(current, now, remaining)? {
                if edge_seen.insert(rel.id) {
                    edges.push(rel.clone());
                }
                let other = if rel.subject_id == current {
                    rel.object_id
                } else {
                    Some(rel.subject_id)
                };
                if let Some(other) = other {
                    if seen.insert(other) {
                        order.push(other);
                        queue.push_back((other, d + 1));
                    }
                }
            }
        }
        let mut entities = vec![];
        for id in order {
            if let Some(e) = self.entity(id)? {
                entities.push(e);
            }
        }
        Ok(Path { entities, edges })
    }

    /// Shortest path between two entities within `max_depth` hops (default 2,
    /// hard cap 4). Returns `None` when no path exists inside the bound.
    pub fn path_between(
        &self,
        from: i64,
        to: i64,
        max_depth: usize,
        now: i64,
    ) -> Result<Option<Path>> {
        let max_depth = max_depth.min(MAX_DEPTH);
        if self.entity(from)?.is_none() || self.entity(to)?.is_none() {
            return Err(Error::Invalid);
        }
        if from == to {
            return Ok(Some(Path {
                entities: vec![self.entity(from)?.ok_or(Error::Invalid)?],
                edges: vec![],
            }));
        }
        // BFS with parent pointers for reconstruction.
        let mut parent: BTreeMap<i64, (Option<i64>, Option<Relationship>)> = BTreeMap::new();
        let mut depth_of: BTreeMap<i64, usize> = BTreeMap::new();
        let mut queue = VecDeque::new();
        depth_of.insert(from, 0);
        queue.push_back(from);
        let mut explored = 0usize;
        while let Some(current) = queue.pop_front() {
            explored += 1;
            if explored > 2000 {
                break;
            }
            let d = depth_of[&current];
            if d >= max_depth {
                continue;
            }
            for rel in self.edges_of(current, now, MAX_NEIGHBORS)? {
                let other = if rel.subject_id == current {
                    rel.object_id
                } else if rel.object_id == Some(current) {
                    Some(rel.subject_id)
                } else {
                    None
                };
                let Some(other) = other else { continue };
                if depth_of.contains_key(&other) {
                    continue;
                }
                depth_of.insert(other, d + 1);
                parent.insert(other, (Some(current), Some(rel)));
                if other == to {
                    // Reconstruct.
                    let mut ids = vec![to];
                    let mut edges = vec![];
                    let mut cur = to;
                    while let Some((p, e)) = parent.get(&cur) {
                        if let Some(e) = e {
                            edges.push(e.clone());
                        }
                        if let Some(p) = p {
                            ids.push(*p);
                            cur = *p;
                        } else {
                            break;
                        }
                    }
                    ids.reverse();
                    edges.reverse();
                    let mut entities = vec![];
                    for id in ids {
                        if let Some(e) = self.entity(id)? {
                            entities.push(e);
                        }
                    }
                    return Ok(Some(Path { entities, edges }));
                }
                queue.push_back(other);
            }
        }
        Ok(None)
    }

    /// Record a confirmed decision. `reason` is `None` when no reason was
    /// recorded: the graph never fills it in later. A newer decision for the
    /// same subject and topic supersedes the previous one.
    #[allow(clippy::too_many_arguments)]
    pub fn record_decision(
        &mut self,
        subject_text: &str,
        topic: &str,
        choice: &str,
        reason: Option<&str>,
        alternatives: Option<&str>,
        decided_at: i64,
        source_record_id: Option<&str>,
        source_revision: i64,
        confirmation_state: &str,
        privacy_class: &str,
        now: i64,
    ) -> Result<i64> {
        let subject_text = clean(subject_text)?;
        let topic = clean(topic)?;
        let choice = clean(choice)?;
        let reason = reason.map(clean).transpose()?;
        if reason.as_deref().is_some_and(|r| r.trim().is_empty()) {
            return Err(Error::Invalid);
        }
        let alternatives = alternatives.map(clean).transpose()?;
        confirmation(confirmation_state)?;
        privacy(privacy_class)?;
        let source = source_record_id.map(clean).transpose()?;
        let tx = self.conn.transaction()?;
        let subject_norm = norm(&subject_text);
        // Idempotent replay: an identical live decision is returned unchanged.
        let identical: Option<i64> = tx
            .query_row(
                "select id from graph_decisions
                 where superseded_by is null and deleted=0 and topic=?1 and choice=?2
                   and reason is ?3 and coalesce(source_record_id,'')=?4 limit 1",
                params![topic, choice, reason, source.as_deref().unwrap_or("")],
                |r| r.get(0),
            )
            .optional()?;
        if let Some(id) = identical {
            return Ok(id);
        }
        let subject_entity_id: Option<i64> = tx
            .query_row(
                "select id from graph_entities where norm=?1 and deleted=0 order by id limit 1",
                [&subject_norm],
                |r| r.get(0),
            )
            .optional()?;
        tx.execute(
            "insert into graph_decisions(subject_entity_id,subject_text,topic,choice,reason,alternatives,decided_at,recorded_at,source_record_id,source_revision,confirmation,privacy)
             values(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12)",
            params![subject_entity_id, subject_text, topic, choice, reason, alternatives, decided_at, now, source, source_revision, confirmation_state, privacy_class],
        )?;
        let id = tx.last_insert_rowid();
        tx.execute(
            "update graph_decisions set stable_id=? where id=?",
            params![format!("dec-{id}"), id],
        )?;
        // Supersede earlier live decisions for the same subject and topic.
        tx.execute(
            "update graph_decisions set superseded_by=?1
             where superseded_by is null and deleted=0 and id<>?1 and topic=?2
               and (subject_text=?3 or subject_entity_id in
                 (select id from graph_entities where norm=?4 and deleted=0))",
            params![id, topic, subject_text, subject_norm],
        )?;
        if let Some(sid) = &source {
            tx.execute(
                "insert into graph_evidence(decision_id,source_record_id,source_revision,recorded_at) values(?,?,?,?)",
                params![id, sid, source_revision, now],
            )?;
        }
        logged(&tx, "decision", id, Op::Insert, now)?;
        tx.commit()?;
        Ok(id)
    }

    pub fn decision_reason(&self, topic_query: &str) -> Result<Option<Decision>> {
        let q = format!("%{}%", norm(&clean(topic_query)?));
        Ok(self
            .conn
            .query_row(
                &format!(
                    "select {DECISION_COLS} from graph_decisions
                     where superseded_by is null and deleted=0 and (lower(topic) like ?1 or lower(choice) like ?1 or lower(coalesce(subject_text,'')) like ?1)
                     order by decided_at desc, id desc limit 1"
                ),
                [q],
                decision_row,
            )
            .optional()?)
    }

    pub fn decisions(&self, include_history: bool, limit: usize) -> Result<Vec<Decision>> {
        let limit = limit.min(500) as i64;
        let sql = if include_history {
            format!("select {DECISION_COLS} from graph_decisions where deleted=0 order by decided_at desc, id desc limit ?")
        } else {
            format!("select {DECISION_COLS} from graph_decisions where deleted=0 and superseded_by is null order by decided_at desc, id desc limit ?")
        };
        let mut stmt = self.conn.prepare(&sql)?;
        let rows = stmt
            .query_map([limit], decision_row)?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows)
    }

    /// Decisions that replaced an earlier decision for the same topic.
    pub fn reversed_decisions(&self) -> Result<Vec<Decision>> {
        let mut stmt = self.conn.prepare(&format!(
            "select {DECISION_COLS} from graph_decisions d
             where d.deleted=0 and d.superseded_by is null and exists(
               select 1 from graph_decisions old where old.superseded_by=d.id and old.deleted=0 and old.topic=d.topic)
             order by d.decided_at desc limit 100"
        ))?;
        let rows = stmt
            .query_map([], decision_row)?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows)
    }

    /// Entities linked to a named entity by a predicate (default: any).
    pub fn linked_entities(
        &self,
        entity_id: i64,
        predicate: Option<&str>,
        now: i64,
    ) -> Result<Vec<(Entity, Relationship)>> {
        let pred = predicate.map(clean).transpose()?;
        let mut out = vec![];
        for rel in self.edges_of(entity_id, now, 100)? {
            if let Some(p) = &pred {
                if &rel.predicate != p {
                    continue;
                }
            }
            let other = if rel.subject_id == entity_id {
                rel.object_id
            } else {
                Some(rel.subject_id)
            };
            if let Some(other) = other {
                if let Some(e) = self.entity(other)? {
                    out.push((e, rel));
                }
            }
        }
        Ok(out)
    }

    /// Projects the owner is currently working on: live `project` entities
    /// linked from any `person` by `works_on` or from the graph root `user`.
    pub fn active_projects(&self, now: i64) -> Result<Vec<Entity>> {
        let mut stmt = self.conn.prepare(
            "select distinct p.id,p.stable_id,p.kind,p.name,p.summary,p.privacy,p.confirmation,p.confidence,p.valid_from,p.valid_until,p.recorded_at from graph_entities p
             join graph_relationships r on (r.object_id=p.id or r.subject_id=p.id)
             where p.kind='project' and p.deleted=0 and r.deleted=0 and r.superseded_by is null
               and (r.valid_until is null or r.valid_until > ?1)
               and r.predicate in ('works_on','member_of','active_project','involved_in')
             order by p.id limit 50",
        )?;
        let rows = stmt
            .query_map([now], entity_row)?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows)
    }

    /// Live commitments, optionally narrowed to one entity.
    pub fn commitments(&self, entity_id: Option<i64>, now: i64) -> Result<Vec<Relationship>> {
        let limit = 100i64;
        let sql = format!(
            "select {REL_COLS} from graph_relationships
             where predicate in ('committed_to','promised','owes','deadline') and {}
               and (?2 is null or subject_id=?2)
             order by valid_until is null, valid_until, id limit ?3",
            Self::live_rel_clause("?1")
        );
        let mut stmt = self.conn.prepare(&sql)?;
        let rows = stmt
            .query_map(params![now, entity_id, limit], rel_row)?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows)
    }

    /// Changes written to the graph between two timestamps (inclusive start).
    pub fn changes_between(&self, from: i64, to: i64) -> Result<Vec<ChangeRow>> {
        if to < from {
            return Err(Error::Invalid);
        }
        let mut stmt = self.conn.prepare(
            "select seq,table_name,row_id,op,recorded_at from graph_change_log
             where recorded_at>=?1 and recorded_at<=?2 order by seq limit 1000",
        )?;
        let rows = stmt
            .query_map([from, to], |r| {
                Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows)
    }

    pub fn changes_since(&self, seq: i64) -> Result<Vec<ChangeRow>> {
        let mut stmt = self.conn.prepare(
            "select seq,table_name,row_id,op,recorded_at from graph_change_log
             where seq>?1 order by seq limit 500",
        )?;
        let rows = stmt
            .query_map([seq], |r| {
                Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows)
    }
    pub fn last_change_seq(&self) -> Result<i64> {
        Ok(self.conn.query_row(
            "select coalesce(max(seq),0) from graph_change_log",
            [],
            |r| r.get(0),
        )?)
    }

    /// Things postponed more than once, from recorded events.
    pub fn repeatedly_postponed(&self, min_count: i64) -> Result<Vec<(String, i64, i64)>> {
        if min_count < 2 {
            return Err(Error::Invalid);
        }
        let mut stmt = self.conn.prepare(
            "select title,count(*),max(coalesce(at,recorded_at)) from graph_events
             where kind='postponed' and deleted=0 group by lower(title) having count(*)>=? order by count(*) desc limit 50",
        )?;
        let rows = stmt
            .query_map([min_count], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows)
    }

    /// Entities matching a text query with FTS5, falling back to alias/name
    /// prefix matching. Bounded and privacy-filtered.
    pub fn search(&self, query: &str, allow: &[&str], limit: usize) -> Result<Vec<Entity>> {
        let q = clean(query)?;
        if q.len() > 256 {
            return Err(Error::TooLarge);
        }
        let limit = limit.min(100) as i64;
        let tokens: Vec<String> = q
            .split(|c: char| !c.is_alphanumeric())
            .filter(|w| !w.is_empty())
            .map(|w| format!("\"{}\"", w.replace('"', "\"\"")))
            .collect();
        let mut out: Vec<Entity> = vec![];
        let mut seen = BTreeSet::new();
        if !tokens.is_empty() {
            let expr = tokens.join(" OR ");
            let limit_ph = allow.len() + 2;
            let mut stmt = self.conn.prepare(&format!(
                "select {ENTITY_COLS} from graph_entities
                 where id in (select rowid from graph_entities_fts where graph_entities_fts match ?1)
                   and deleted=0 and privacy in ({}) order by id limit ?{limit_ph}",
                placeholders(allow.len(), 2)
            ))?;
            let mut args: Vec<rusqlite::types::Value> = vec![expr.into()];
            for a in allow {
                args.push((*a).to_string().into());
            }
            args.push(limit.into());
            let rows = stmt.query_map(rusqlite::params_from_iter(args), entity_row)?;
            for e in rows {
                let e = e?;
                seen.insert(e.id);
                out.push(e);
            }
        }
        let like = format!("%{}%", norm(&q));
        let limit_ph = allow.len() + 2;
        let mut stmt = self.conn.prepare(&format!(
            "select distinct e.id,e.stable_id,e.kind,e.name,e.summary,e.privacy,e.confirmation,e.confidence,e.valid_from,e.valid_until,e.recorded_at from graph_entities e left join graph_aliases a on a.entity_id=e.id
             where e.deleted=0 and (e.norm like ?1 or a.norm like ?1) and e.privacy in ({}) order by e.id limit ?{limit_ph}",
            placeholders(allow.len(), 2)
        ))?;
        let mut args: Vec<rusqlite::types::Value> = vec![like.into()];
        for a in allow {
            args.push((*a).to_string().into());
        }
        args.push(limit.into());
        let rows = stmt.query_map(rusqlite::params_from_iter(args), entity_row)?;
        for e in rows {
            let e = e?;
            if seen.insert(e.id) {
                out.push(e);
            }
        }
        out.truncate(limit as usize);
        for e in &mut out {
            let mut stmt = self.conn.prepare(
                "select alias from graph_aliases where entity_id=? order by alias limit 64",
            )?;
            e.aliases = stmt
                .query_map([e.id], |r| r.get::<_, String>(0))?
                .collect::<rusqlite::Result<Vec<_>>>()?;
        }
        Ok(out)
    }

    pub fn open_conflicts(&self, include_resolved: bool) -> Result<Vec<Conflict>> {
        let sql = if include_resolved {
            "select id,kind,existing_id,incoming_id,description,status,detected_at,resolved_at,resolution from graph_conflicts order by id desc limit 200"
        } else {
            "select id,kind,existing_id,incoming_id,description,status,detected_at,resolved_at,resolution from graph_conflicts where status='open' order by id limit 200"
        };
        let mut stmt = self.conn.prepare(sql)?;
        let rows = stmt
            .query_map([], |r| {
                Ok(Conflict {
                    id: r.get(0)?,
                    kind: r.get(1)?,
                    existing_id: r.get(2)?,
                    incoming_id: r.get(3)?,
                    description: r.get(4)?,
                    status: r.get(5)?,
                    detected_at: r.get(6)?,
                    resolved_at: r.get(7)?,
                    resolution: r.get(8)?,
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows)
    }

    /// Resolve a contradiction by choosing `existing` or `incoming`.
    pub fn resolve_conflict(&mut self, id: i64, choice: &str, now: i64) -> Result<()> {
        if !matches!(choice, "existing" | "incoming") {
            return Err(Error::Invalid);
        }
        let c = self
            .conn
            .query_row(
                "select existing_id,incoming_id,status from graph_conflicts where id=?",
                [id],
                |r| {
                    Ok((
                        r.get::<_, Option<i64>>(0)?,
                        r.get::<_, Option<i64>>(1)?,
                        r.get::<_, String>(2)?,
                    ))
                },
            )
            .optional()?
            .ok_or(Error::Invalid)?;
        if c.2 != "open" {
            return Err(Error::Invalid);
        }
        let tx = self.conn.transaction()?;
        let (keep, drop) = if choice == "existing" {
            (c.0, c.1)
        } else {
            (c.1, c.0)
        };
        if let Some(drop_id) = drop {
            tx.execute(
                "update graph_relationships set superseded_by=?1, valid_until=coalesce(valid_until,?2) where id=?3 and superseded_by is null",
                params![keep, now, drop_id],
            )?;
            logged(&tx, "relationship", drop_id, Op::Update, now)?;
        }
        tx.execute(
            "update graph_conflicts set status='resolved', resolution=?1, resolved_at=?2 where id=?3",
            params![choice, now, id],
        )?;
        tx.commit()?;
        Ok(())
    }

    /// Most recent recorded activity that touches an entity.
    pub fn last_entity_activity(&self, entity_id: i64) -> Result<i64> {
        let a: Option<i64> = self
            .conn
            .query_row(
                "select max(recorded_at) from graph_relationships where subject_id=?1 or object_id=?1",
                [entity_id],
                |r| r.get(0),
            )
            .optional()?
            .flatten();
        let b: Option<i64> = self
            .conn
            .query_row(
                "select max(recorded_at) from graph_events where entity_id=?",
                [entity_id],
                |r| r.get(0),
            )
            .optional()?
            .flatten();
        let c: Option<i64> = self
            .conn
            .query_row(
                "select max(recorded_at) from graph_decisions where subject_entity_id=?",
                [entity_id],
                |r| r.get(0),
            )
            .optional()?
            .flatten();
        Ok([a, b, c].into_iter().flatten().max().unwrap_or(0))
    }

    /// Tombstone everything derived from a deleted or corrected canonical
    /// record. Returns the number of graph rows affected.
    pub fn forget_source(&mut self, source_record_id: &str, now: i64) -> Result<usize> {
        let source_record_id = clean(source_record_id)?;
        let tx = self.conn.transaction()?;
        let mut affected = 0usize;
        let rels: Vec<i64> = {
            let mut stmt = tx.prepare(
                "select distinct id from graph_relationships
                 where source_record_id=?1 or id in (select relationship_id from graph_evidence where source_record_id=?1)",
            )?;
            let rows = stmt
                .query_map([&source_record_id], |r| r.get::<_, i64>(0))?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            rows
        };
        for id in rels {
            affected += tx.execute(
                "update graph_relationships set deleted=1, superseded_by=coalesce(superseded_by,-1), valid_until=coalesce(valid_until,?1) where id=?2",
                params![now, id],
            )?;
            logged(&tx, "relationship", id, Op::Delete, now)?;
        }
        let decs: Vec<i64> = {
            let mut stmt = tx.prepare(
                "select distinct id from graph_decisions
                 where source_record_id=?1 or id in (select decision_id from graph_evidence where source_record_id=?1)",
            )?;
            let rows = stmt
                .query_map([&source_record_id], |r| r.get::<_, i64>(0))?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            rows
        };
        for id in decs {
            affected += tx.execute(
                "update graph_decisions set deleted=1 where id=?",
                params![id],
            )?;
            logged(&tx, "decision", id, Op::Delete, now)?;
        }
        affected += tx.execute(
            "update graph_events set deleted=1 where source_record_id=? and deleted=0",
            [&source_record_id],
        )?;
        affected += tx.execute(
            "delete from graph_evidence where source_record_id=?",
            [&source_record_id],
        )?;
        tx.commit()?;
        Ok(affected)
    }

    /// Hard-delete tombstones older than the retention window and orphan
    /// entities with no remaining edges or evidence. Bounded per call.
    pub fn prune(&mut self, now: i64, retention_secs: i64) -> Result<(usize, usize)> {
        if retention_secs < 0 {
            return Err(Error::Invalid);
        }
        let cutoff = now.saturating_sub(retention_secs);
        let tx = self.conn.transaction()?;
        let mut rels = 0usize;
        let ids: Vec<i64> = {
            let mut stmt = tx.prepare(
                "select id from graph_relationships where deleted=1 and coalesce(valid_until,recorded_at)<=? limit 200",
            )?;
            let rows = stmt
                .query_map([cutoff], |r| r.get::<_, i64>(0))?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            rows
        };
        for id in ids {
            rels += tx.execute(
                "delete from graph_relationships where id=? and deleted=1",
                [id],
            )?;
        }
        // Old tombstones of decisions and evidence are pruned with their
        // retention window before orphan entities are checked.
        tx.execute(
            "delete from graph_evidence where decision_id in (select id from graph_decisions where deleted=1 and recorded_at<=?1)",
            [cutoff],
        )?;
        tx.execute(
            "delete from graph_decisions where deleted=1 and recorded_at<=?1",
            [cutoff],
        )?;
        tx.execute(
            "delete from graph_events where deleted=1 and recorded_at<=?1",
            [cutoff],
        )?;
        let mut ents = 0usize;
        let orphans: Vec<i64> = {
            let mut stmt = tx.prepare(
                "select e.id from graph_entities e where e.deleted=0
                 and not exists(select 1 from graph_relationships r where r.subject_id=e.id or r.object_id=e.id)
                 and not exists(select 1 from graph_events v where v.entity_id=e.id)
                 and not exists(select 1 from graph_decisions d where d.subject_entity_id=e.id)
                 limit 200",
            )?;
            let rows = stmt
                .query_map([], |r| r.get::<_, i64>(0))?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            rows
        };
        for id in orphans {
            ents += tx.execute("delete from graph_entities where id=?", [id])?;
        }
        tx.commit()?;
        Ok((rels, ents))
    }

    /// Remove the entire derived graph so it can be rebuilt from canonical
    /// records. Sync bookkeeping (applied marks) is cleared too.
    pub fn clear(&mut self) -> Result<()> {
        self.conn.execute_batch(
            "delete from graph_evidence; delete from graph_conflicts; delete from graph_relationships;
             delete from graph_decisions; delete from graph_events; delete from graph_entities;
             delete from graph_change_log; delete from graph_applied; delete from graph_superseded_sources; delete from graph_sync_state;",
        )?;
        self.conn
            .execute_batch("delete from graph_change_log_fts")
            .ok();
        Ok(())
    }

    pub fn stats(&self) -> Result<Stats> {
        let count = |sql: &str| -> Result<i64> { Ok(self.conn.query_row(sql, [], |r| r.get(0))?) };
        Ok(Stats {
            entities: count("select count(*) from graph_entities where deleted=0")?,
            relationships: count("select count(*) from graph_relationships where deleted=0")?,
            decisions: count("select count(*) from graph_decisions where deleted=0")?,
            open_conflicts: count("select count(*) from graph_conflicts where status='open'")?,
            last_change_seq: self.last_change_seq()?,
        })
    }
}

fn placeholders(n: usize, start: usize) -> String {
    (0..n)
        .map(|i| format!("?{}", start + i))
        .collect::<Vec<_>>()
        .join(",")
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Stats {
    pub entities: i64,
    pub relationships: i64,
    pub decisions: i64,
    pub open_conflicts: i64,
    pub last_change_seq: i64,
}

#[cfg(test)]
mod tests;
