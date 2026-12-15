-- Registration, health and leases for optional Linux coding workers.
CREATE TABLE IF NOT EXISTS workers (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  name TEXT NOT NULL UNIQUE,
  status TEXT NOT NULL DEFAULT 'idle',
  last_seen INTEGER NOT NULL,
  lease_task INTEGER,
  lease_expires INTEGER
);
CREATE TABLE IF NOT EXISTS worker_leases (
  task_id INTEGER PRIMARY KEY,
  worker_id INTEGER NOT NULL,
  leased_at INTEGER NOT NULL,
  expires_at INTEGER NOT NULL
);

PRAGMA user_version=9;
