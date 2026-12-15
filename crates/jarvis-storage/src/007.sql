-- Indexes for priority and retry scheduling. Columns themselves are added
-- conditionally by add_task_enhancements so re-running migration is safe.
CREATE INDEX IF NOT EXISTS tasks_priority ON tasks(priority);
CREATE INDEX IF NOT EXISTS tasks_next_retry ON tasks(next_retry_at);

PRAGMA user_version=7;