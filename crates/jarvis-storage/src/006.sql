-- Contradiction tracking for typed facts. When a new fact for the same
-- subject and key differs from the live fact, a conflict row is kept so the
-- owner can be asked which statement is correct. Resolving a conflict keeps
-- the chosen fact live and supersedes the other.
CREATE TABLE IF NOT EXISTS fact_conflicts(
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  subject TEXT NOT NULL,
  key TEXT NOT NULL,
  old_fact INTEGER REFERENCES facts(id) ON DELETE SET NULL,
  new_fact INTEGER REFERENCES facts(id) ON DELETE SET NULL,
  status TEXT NOT NULL DEFAULT 'open',   -- open|resolved
  resolved_choice TEXT,                  -- 'old'|'new'
  created_at INTEGER NOT NULL,
  resolved_at INTEGER) STRICT;
CREATE INDEX IF NOT EXISTS fact_conflicts_status ON fact_conflicts(status);
CREATE INDEX IF NOT EXISTS fact_conflicts_subject_key ON fact_conflicts(subject,key);

CREATE TRIGGER IF NOT EXISTS log_fact_conflicts_insert AFTER INSERT ON fact_conflicts BEGIN
  INSERT INTO oplog(ts,tbl,pk,op) VALUES(unixepoch(),'fact_conflicts',new.id,'put');
END;
CREATE TRIGGER IF NOT EXISTS log_fact_conflicts_update AFTER UPDATE ON fact_conflicts BEGIN
  INSERT INTO oplog(ts,tbl,pk,op) VALUES(unixepoch(),'fact_conflicts',new.id,'put');
END;
CREATE TRIGGER IF NOT EXISTS log_fact_conflicts_delete AFTER DELETE ON fact_conflicts BEGIN
  INSERT INTO oplog(ts,tbl,pk,op) VALUES(unixepoch(),'fact_conflicts',old.id,'del');
END;

PRAGMA user_version=6;