-- Durable per-channel conversation turns and cloud queue metadata.
CREATE TABLE IF NOT EXISTS turns(
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  ts INTEGER NOT NULL,
  channel TEXT NOT NULL,
  role TEXT NOT NULL,
  text TEXT NOT NULL,
  redacted INTEGER NOT NULL DEFAULT 0 CHECK(redacted=0 OR (redacted=1 AND text='[redacted]')),
  route TEXT,
  job_id INTEGER,
  reply_to TEXT,
  memory_ids TEXT,
  latency_ms INTEGER,
  error TEXT,
  meta_json TEXT
) STRICT;
CREATE INDEX IF NOT EXISTS turns_ts ON turns(ts);
CREATE INDEX IF NOT EXISTS turns_channel ON turns(channel, ts);

ALTER TABLE jobs ADD COLUMN source_channel TEXT;
ALTER TABLE jobs ADD COLUMN reply_to TEXT;
ALTER TABLE jobs ADD COLUMN expires_at INTEGER;
ALTER TABLE jobs ADD COLUMN route_reason TEXT;
ALTER TABLE jobs ADD COLUMN cancel_requested INTEGER NOT NULL DEFAULT 0;
ALTER TABLE jobs ADD COLUMN delivered_at INTEGER;

ALTER TABLE chunks ADD COLUMN origin TEXT;
ALTER TABLE chunks ADD COLUMN source_turn INTEGER;

PRAGMA user_version=15;
