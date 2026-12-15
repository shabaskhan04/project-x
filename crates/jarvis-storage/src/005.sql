-- Decision memory. Each row records one decision: the choice made, the reason,
-- and where it came from. A later decision for the same subject and key
-- supersedes the earlier one; the earlier row is kept for history.
CREATE TABLE IF NOT EXISTS decisions(
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  subject TEXT NOT NULL DEFAULT 'user',
  key TEXT NOT NULL,
  choice TEXT NOT NULL,
  reason TEXT NOT NULL,
  source TEXT,
  decided_at INTEGER NOT NULL,
  confidence REAL NOT NULL DEFAULT 1.0 CHECK(confidence BETWEEN 0 AND 1),
  superseded_by INTEGER REFERENCES decisions(id) DEFERRABLE INITIALLY DEFERRED,
  deleted INTEGER NOT NULL DEFAULT 0) STRICT;
CREATE UNIQUE INDEX IF NOT EXISTS decisions_live ON decisions(subject, key)
  WHERE superseded_by IS NULL AND deleted = 0;
CREATE VIRTUAL TABLE IF NOT EXISTS decisions_fts USING fts5(
  subject, key, choice, reason, content='decisions', content_rowid='id');
CREATE INDEX IF NOT EXISTS decisions_subject ON decisions(subject);
CREATE INDEX IF NOT EXISTS decisions_key ON decisions(key);

CREATE TRIGGER IF NOT EXISTS log_decisions_insert AFTER INSERT ON decisions BEGIN
  INSERT INTO oplog(ts,tbl,pk,op) VALUES(unixepoch(),'decisions',new.id,'put');
END;
CREATE TRIGGER IF NOT EXISTS log_decisions_update AFTER UPDATE ON decisions BEGIN
  INSERT INTO oplog(ts,tbl,pk,op) VALUES(unixepoch(),'decisions',new.id,'put');
END;
CREATE TRIGGER IF NOT EXISTS log_decisions_delete AFTER DELETE ON decisions BEGIN
  INSERT INTO oplog(ts,tbl,pk,op) VALUES(unixepoch(),'decisions',old.id,'del');
END;

-- FTS sync triggers.
CREATE TRIGGER IF NOT EXISTS sync_decisions_fts_insert AFTER INSERT ON decisions BEGIN
  INSERT INTO decisions_fts(rowid,subject,key,choice,reason)
  VALUES(new.id,new.subject,new.key,new.choice,new.reason);
END;
CREATE TRIGGER IF NOT EXISTS sync_decisions_fts_delete AFTER DELETE ON decisions BEGIN
  INSERT INTO decisions_fts(decisions_fts,rowid,subject,key,choice,reason)
  VALUES('delete',old.id,old.subject,old.key,old.choice,old.reason);
END;
CREATE TRIGGER IF NOT EXISTS sync_decisions_fts_update AFTER UPDATE ON decisions BEGIN
  INSERT INTO decisions_fts(decisions_fts,rowid,subject,key,choice,reason)
  VALUES('delete',old.id,old.subject,old.key,old.choice,old.reason);
  INSERT INTO decisions_fts(rowid,subject,key,choice,reason)
  VALUES(new.id,new.subject,new.key,new.choice,new.reason);
END;

PRAGMA user_version=5;