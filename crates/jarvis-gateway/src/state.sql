pragma secure_delete=on;
-- Owner-controlled authorization for inference and embedding requests from a
-- paired Cortex node. Both are off until the owner enables them explicitly.
create table if not exists cortex_peer(
  id integer primary key check(id=1),
  inference integer not null default 0,
  embedding integer not null default 0,
  max_tokens_per_day integer not null default 50000,
  day text not null default '',
  used_tokens integer not null default 0,
  requests integer not null default 0);
insert or ignore into cortex_peer(id) values(1);

-- Tasks that a live runner in this or another session is executing right now.
-- Cleared at process start, where orphaned running rows become unknown.
create table if not exists task_exec(id integer primary key, started integer not null);
create table if not exists tokens(hash blob primary key, scopes text not null,window integer default -1,hits integer default 0);
create table if not exists audit(id integer primary key,ts integer,code integer);
create trigger if not exists trim_audit after insert on audit begin delete from audit where id<=new.id-4096; end;
create table if not exists bot(id integer primary key check(id=1), owner integer, code blob, expires integer,pin text,offset integer default 0, failures integer default 0, locked integer default 0, alert integer, grant blob, until integer);
insert or ignore into bot(id) values(1);
create table if not exists outbox(id integer primary key, body text, message integer,due integer, temporary integer,tries integer default 0);
create table if not exists mcp_audit(id integer primary key,ts integer,tool text,code integer);
create trigger if not exists trim_mcp after insert on mcp_audit begin delete from mcp_audit where id<=new.id-4096; end;
create table if not exists brief_control(
  id integer primary key check(id=1),
  paused integer not null default 1,
  enabled integer not null default 0,
  hour integer not null default 8,
  minute integer not null default 0,
  timezone text not null default '',
  quiet_start integer not null default 1320,
  quiet_end integer not null default 420,
  last_run text not null default '',
  last_status text not null default ''
);
insert or ignore into brief_control(id,paused) values(1,1);
create table if not exists brief_seen(key text primary key, seen_at integer not null);

-- Durable proactive/workflow notification inbox. Suggestions accepted by the
-- Cortex policy are recorded once per dedupe key, queued to Telegram when the
-- owner is paired, and read or acknowledged by the Android client/dashboard.
create table if not exists notifications(
  id integer primary key autoincrement,
  dedupe_key text not null unique,
  category text not null,
  text text not null,
  evidence text not null default '[]',
  inferred integer not null default 0,
  created_at integer not null,
  telegram integer not null default 0,
  acknowledged_at integer
);
create index if not exists notifications_pending on notifications(acknowledged_at, created_at);

-- Automatic encrypted backup health. No credential or snapshot content is
-- stored here; only the last attempt, success and a safe error label.
create table if not exists sync_status(
  id integer primary key check(id=1),
  last_attempt integer not null default 0,
  last_success integer not null default 0,
  ok integer not null default 0,
  error text,
  attempts integer not null default 0
);
insert or ignore into sync_status(id) values(1);

-- Bring-your-own-key model providers. Keys live only in provider_keys and are
-- never returned by any route, log or dashboard response.
create table if not exists providers(
  id integer primary key autoincrement,
  name text not null unique,
  kind text not null,
  endpoint text not null,
  model text not null,
  api text not null default 'openai',
  enabled integer not null default 0,
  cost text not null default 'unknown',
  daily_tokens integer not null default 50000,
  daily_micros integer not null default 2000000,
  max_call_micros integer not null default 250000,
  timeout_ms integer not null default 20000,
  created_at integer not null default 0,
  updated_at integer not null default 0
);
create table if not exists provider_keys(name text primary key, key blob not null);
-- Owner-editable device registry names and background workload state.
create table if not exists device_meta(k text primary key, v text not null);
-- Outbound Cortex sync cursor (same table cortex.rs creates lazily).
create table if not exists cortex_client(id integer primary key check(id=1), cursor integer not null default 0, updated_at integer not null default 0);
create table if not exists routing(
  id integer primary key check(id=1),
  mode text not null default 'automatic',
  roles text not null default '{}'
);
insert or ignore into routing(id,mode,roles) values(1,'automatic','{}');

-- Optional local llama.cpp-compatible model. One heavy process at a time.
create table if not exists local_models(
  name text primary key,
  path text not null,
  sha256 text,
  endpoint text not null default 'http://127.0.0.1:8080/v1/chat/completions',
  context integer not null default 2048,
  threads integer not null default 2,
  startup_ms integer not null default 15000,
  generation_ms integer not null default 30000,
  idle_seconds integer not null default 60,
  required_mb integer not null default 0,
  command text,
  args text not null default '[]',
  enabled integer not null default 0,
  verified_at integer
);
create table if not exists embedding_config(
  id integer primary key check(id=1),
  provider text not null default 'disabled',
  endpoint text not null default '',
  model text not null default '',
  dimensions integer not null default 0,
  enabled integer not null default 0
);
insert or ignore into embedding_config(id) values(1);

-- Shared Google account connections with isolated credentials per account.
create table if not exists google_accounts(
  id integer primary key autoincrement,
  email text not null,
  scopes text not null default '',
  refresh_token blob,
  access_token blob,
  access_audience text,
  access_expires integer not null default 0,
  revoked integer not null default 0,
  created_at integer not null default 0,
  updated_at integer not null default 0
);
create table if not exists google_pending(
  state text primary key,
  verifier blob not null,
  scopes text not null,
  redirect_uri text not null,
  created_at integer not null
);
