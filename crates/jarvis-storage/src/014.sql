-- Unique attempt IDs and fencing tokens for worker leases. A stale worker
-- cannot complete a task after another worker has been assigned a newer fence.
ALTER TABLE worker_leases ADD COLUMN attempt_id TEXT;
ALTER TABLE worker_leases ADD COLUMN fence INTEGER NOT NULL DEFAULT 0;
ALTER TABLE tasks ADD COLUMN worker_fence INTEGER NOT NULL DEFAULT 0;
PRAGMA user_version=14;
