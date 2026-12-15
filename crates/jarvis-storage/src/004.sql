-- A task can carry a small private payload for its runner, such as calendar
-- event details. The payload is validated like the title and never holds vault
-- bytes. Existing rows keep a null payload.
ALTER TABLE tasks ADD COLUMN payload TEXT;
PRAGMA user_version=4;
