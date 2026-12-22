-- 016: canonical change feed for the Cortex memory sync.
--
-- The feed records monotonic sequence numbers, the source table and row, and
-- whether the row was put or deleted (a tombstone). Vault rows are never
-- tracked. The feed is device-local bookkeeping: it is derived from the
-- authoritative tables and can be rebuilt from them.
create table if not exists cortex_changes(
  seq integer primary key autoincrement,
  table_name text not null,
  row_id integer not null,
  op text not null,
  revision integer not null default 1,
  ts integer not null
);
create index if not exists cortex_changes_table on cortex_changes(table_name,row_id);

create trigger if not exists cortex_facts_ai after insert on facts begin
  insert into cortex_changes(table_name,row_id,op,revision,ts) values('facts',new.id,'put',1,unixepoch());
end;
create trigger if not exists cortex_facts_au after update on facts begin
  insert into cortex_changes(table_name,row_id,op,revision,ts) values('facts',new.id,'put',1,unixepoch());
end;
create trigger if not exists cortex_facts_ad after delete on facts begin
  insert into cortex_changes(table_name,row_id,op,revision,ts) values('facts',old.id,'del',1,unixepoch());
end;

create trigger if not exists cortex_decisions_ai after insert on decisions begin
  insert into cortex_changes(table_name,row_id,op,revision,ts) values('decisions',new.id,'put',1,unixepoch());
end;
create trigger if not exists cortex_decisions_au after update on decisions begin
  insert into cortex_changes(table_name,row_id,op,revision,ts) values('decisions',new.id,'put',1,unixepoch());
end;
create trigger if not exists cortex_decisions_ad after delete on decisions begin
  insert into cortex_changes(table_name,row_id,op,revision,ts) values('decisions',old.id,'del',1,unixepoch());
end;

create trigger if not exists cortex_chunks_ai after insert on chunks begin
  insert into cortex_changes(table_name,row_id,op,revision,ts) values('chunks',new.id,'put',1,unixepoch());
end;
create trigger if not exists cortex_chunks_au after update on chunks begin
  insert into cortex_changes(table_name,row_id,op,revision,ts) values('chunks',new.id,'put',1,unixepoch());
end;
create trigger if not exists cortex_chunks_ad after delete on chunks begin
  insert into cortex_changes(table_name,row_id,op,revision,ts) values('chunks',old.id,'del',1,unixepoch());
end;
