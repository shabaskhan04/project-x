CREATE TABLE meta(k TEXT PRIMARY KEY, v TEXT) STRICT;

-- raw conversation log (forget/vault commands are stored redacted, never raw)
CREATE TABLE messages(
  id INTEGER PRIMARY KEY AUTOINCREMENT, ts INTEGER NOT NULL, channel TEXT NOT NULL,   -- 'btn','telegram','api','mcp','dash'
  role TEXT NOT NULL, text TEXT NOT NULL, redacted INTEGER NOT NULL DEFAULT 0 CHECK(redacted=0 OR (redacted=1 AND text='[redacted]'))) STRICT;

-- provenance of imported material (Stage 15)
CREATE TABLE sources(
  id INTEGER PRIMARY KEY AUTOINCREMENT, kind TEXT NOT NULL, uri TEXT, sha256 TEXT UNIQUE,
  imported_at INTEGER NOT NULL, meta_json TEXT) STRICT;

-- raw memory text, chunked; the main retrieval corpus
CREATE TABLE chunks(
  id INTEGER PRIMARY KEY AUTOINCREMENT, source_id INTEGER REFERENCES sources(id),
  text TEXT NOT NULL, ts INTEGER, ts_end INTEGER,        -- absolute UTC epoch seconds, resolved at ingest
  people TEXT, place TEXT, tags TEXT,                    -- space-separated, lower-case
  sha256 TEXT UNIQUE NOT NULL,                           -- dedupe
  emb_model TEXT, emb_dim INTEGER, emb BLOB, emb_scale REAL,              -- int8 unit vector (see Section 8)
  deleted INTEGER NOT NULL DEFAULT 0) STRICT;
CREATE VIRTUAL TABLE chunks_fts USING fts5(text, people, tags, content='chunks', content_rowid='id',
  tokenize='unicode61 remove_diacritics 2');
CREATE VIRTUAL TABLE chunks_tri USING fts5(text, content='chunks', content_rowid='id', tokenize='trigram');

-- typed facts (exact answers)
CREATE TABLE facts(
  id INTEGER PRIMARY KEY AUTOINCREMENT, subject TEXT NOT NULL DEFAULT 'user',   -- 'user' or a relation/name: 'brother','Rahul'
  key TEXT NOT NULL, value TEXT NOT NULL,
  ftype TEXT NOT NULL DEFAULT 'attribute',     -- attribute|preference|decision|directive|event|relationship
  source_chunk INTEGER REFERENCES chunks(id) ON DELETE SET NULL, source_msg INTEGER REFERENCES messages(id) ON DELETE SET NULL,
  learned_at INTEGER NOT NULL, event_time INTEGER, confidence REAL NOT NULL DEFAULT 1.0 CHECK(confidence BETWEEN 0 AND 1),
  superseded_by INTEGER REFERENCES facts(id) DEFERRABLE INITIALLY DEFERRED, deleted INTEGER NOT NULL DEFAULT 0) STRICT;
CREATE UNIQUE INDEX facts_live ON facts(subject, key) WHERE superseded_by IS NULL AND deleted = 0;
CREATE VIRTUAL TABLE facts_fts USING fts5(subject, key, value, content='facts', content_rowid='id');

-- the vault: atomic secrets (access codes, passwords, key phrases)
CREATE TABLE vault(
  id INTEGER PRIMARY KEY AUTOINCREMENT, label TEXT NOT NULL, aliases TEXT, description TEXT,
  kind TEXT,                                   -- password|code|phrase|pin|note
  value BLOB NOT NULL, value_sha256 TEXT NOT NULL,   -- sha256 of the exact stored bytes
  label_emb BLOB, label_emb_scale REAL,        -- embedding of label+aliases+description ONLY
  created_at INTEGER NOT NULL, updated_at INTEGER NOT NULL, deleted INTEGER NOT NULL DEFAULT 0) STRICT;
CREATE VIRTUAL TABLE vault_fts USING fts5(label, aliases, description, content='vault', content_rowid='id');
CREATE VIRTUAL TABLE vault_tri USING fts5(label, aliases, content='vault', content_rowid='id', tokenize='trigram');
-- optional reverse lookup ("what is the code starting K7-q for?"); config vault.index_values, default true
CREATE VIRTUAL TABLE vault_value_tri USING fts5(value, content='', tokenize='trigram', detail='none');

-- time
CREATE TABLE reminders(id INTEGER PRIMARY KEY AUTOINCREMENT, text TEXT NOT NULL, due INTEGER NOT NULL,
  state TEXT NOT NULL DEFAULT 'pending', fired_at INTEGER, channel TEXT) STRICT;
CREATE TABLE schedules(id INTEGER PRIMARY KEY AUTOINCREMENT, text TEXT NOT NULL, cron TEXT NOT NULL, tz TEXT NOT NULL,
  next_due INTEGER NOT NULL, enabled INTEGER NOT NULL DEFAULT 1, last_fired INTEGER) STRICT;

-- durable queues (exactly-once semantics via idempotency keys)
CREATE TABLE outbox(id INTEGER PRIMARY KEY AUTOINCREMENT, idem TEXT UNIQUE NOT NULL, channel TEXT NOT NULL, to_ref TEXT,
  body TEXT NOT NULL, state TEXT NOT NULL DEFAULT 'queued', attempts INTEGER NOT NULL DEFAULT 0,
  next_try INTEGER NOT NULL DEFAULT 0, last_error TEXT) STRICT;
CREATE TABLE jobs(id INTEGER PRIMARY KEY AUTOINCREMENT, idem TEXT UNIQUE NOT NULL, kind TEXT NOT NULL,   -- 'cloud_qa','agent','stt','tts'
  payload TEXT NOT NULL, state TEXT NOT NULL DEFAULT 'queued',  -- queued|running|done|failed|unknown
  attempts INTEGER NOT NULL DEFAULT 0, result TEXT, created_at INTEGER NOT NULL, updated_at INTEGER NOT NULL) STRICT;

-- read-only offline emergency / reference pack
CREATE TABLE pack_entries(id INTEGER PRIMARY KEY AUTOINCREMENT, pack TEXT NOT NULL, title TEXT NOT NULL, body TEXT NOT NULL,
  keywords TEXT, source_note TEXT NOT NULL, version TEXT NOT NULL, emb BLOB, emb_scale REAL) STRICT;
CREATE VIRTUAL TABLE pack_fts USING fts5(title, body, keywords, content='pack_entries', content_rowid='id');

-- cluster and sync
CREATE TABLE nodes(id TEXT PRIMARY KEY, name TEXT, addr TEXT, cert_sha256 TEXT, role TEXT, last_seen INTEGER, caps_json TEXT) STRICT;
CREATE TABLE oplog(seq INTEGER PRIMARY KEY AUTOINCREMENT, ts INTEGER NOT NULL, tbl TEXT NOT NULL, pk TEXT NOT NULL,
  op TEXT NOT NULL,                 -- 'put' | 'del'
  payload BLOB, synced INTEGER NOT NULL DEFAULT 0) STRICT;

CREATE TABLE synonyms(domain TEXT NOT NULL, alias TEXT NOT NULL, canonical TEXT NOT NULL,
 PRIMARY KEY(domain,alias)) STRICT;
INSERT INTO synonyms VALUES ('subject','my brother','brother'),('key','colour','color');
CREATE UNIQUE INDEX vault_label ON vault(label);
CREATE TABLE vault_names(name TEXT PRIMARY KEY, owner INTEGER NOT NULL REFERENCES vault(id) ON DELETE CASCADE) STRICT;
CREATE INDEX names_owner ON vault_names(owner);
