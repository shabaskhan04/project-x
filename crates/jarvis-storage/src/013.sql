-- Independent, versioned embedding indexes. A chat-model change never touches
-- these rows. Each index keeps its own provider, model and revision, so two
-- embedding backends can coexist and be rebuilt or deleted separately.
CREATE TABLE embedding_indexes(
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  provider TEXT NOT NULL,
  model TEXT NOT NULL,
  revision TEXT NOT NULL DEFAULT '1',
  dimensions INTEGER NOT NULL DEFAULT 0,
  quant TEXT NOT NULL DEFAULT 'int8-l2',
  status TEXT NOT NULL DEFAULT 'idle',
  total INTEGER NOT NULL DEFAULT 0,
  indexed INTEGER NOT NULL DEFAULT 0,
  last_error TEXT,
  cursor INTEGER NOT NULL DEFAULT 0,
  active INTEGER NOT NULL DEFAULT 0,
  created_at INTEGER NOT NULL,
  updated_at INTEGER NOT NULL,
  UNIQUE(provider, model, revision)
) STRICT;
CREATE TABLE embedding_vectors(
  index_id INTEGER NOT NULL REFERENCES embedding_indexes(id) ON DELETE CASCADE,
  chunk_id INTEGER NOT NULL REFERENCES chunks(id) ON DELETE CASCADE,
  hash TEXT NOT NULL,
  vector BLOB NOT NULL,
  dim INTEGER NOT NULL,
  updated_at INTEGER NOT NULL,
  PRIMARY KEY(index_id, chunk_id)
) STRICT;
CREATE INDEX embedding_vectors_hash ON embedding_vectors(index_id, hash);
PRAGMA user_version=13;
