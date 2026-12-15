-- Durable task and workflow records. One row per request or job. The row keeps
-- the channel, the next action and the result, so a restart can resume the work.
CREATE TABLE IF NOT EXISTS tasks(
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  kind TEXT NOT NULL,
  title TEXT NOT NULL,
  status TEXT NOT NULL DEFAULT 'queued',
  channel TEXT NOT NULL,
  result TEXT,
  next_action TEXT,
  approvals INTEGER NOT NULL DEFAULT 0,
  created_at INTEGER NOT NULL,
  updated_at INTEGER NOT NULL) STRICT;
CREATE INDEX IF NOT EXISTS tasks_status ON tasks(status);
CREATE INDEX IF NOT EXISTS tasks_created ON tasks(created_at);

-- Append-only trail of every state change. Kept after the task row changes.
CREATE TABLE IF NOT EXISTS task_events(
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  task_id INTEGER NOT NULL REFERENCES tasks(id) ON DELETE CASCADE,
  ts INTEGER NOT NULL,
  status TEXT NOT NULL,
  note TEXT) STRICT;
CREATE INDEX IF NOT EXISTS task_events_task ON task_events(task_id);

CREATE TRIGGER IF NOT EXISTS log_tasks_insert AFTER INSERT ON tasks BEGIN
  INSERT INTO oplog(ts,tbl,pk,op) VALUES(unixepoch(),'tasks',new.id,'put');
END;
CREATE TRIGGER IF NOT EXISTS log_tasks_update AFTER UPDATE ON tasks BEGIN
  INSERT INTO oplog(ts,tbl,pk,op) VALUES(unixepoch(),'tasks',new.id,'put');
END;
CREATE TRIGGER IF NOT EXISTS log_tasks_delete AFTER DELETE ON tasks BEGIN
  INSERT INTO oplog(ts,tbl,pk,op) VALUES(unixepoch(),'tasks',old.id,'del');
END;
PRAGMA user_version=3;
