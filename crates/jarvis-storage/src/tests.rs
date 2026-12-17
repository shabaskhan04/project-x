use super::*;
use std::{env, fs, process::Command, time::Duration};

fn memory() -> Store {
    Store::open(":memory:").unwrap()
}
fn count(s: &Store, sql: &str) -> i64 {
    s.0.query_row(sql, [], |r| r.get(0)).unwrap()
}

#[test]
fn sequences() -> Result<()> {
    let mut s = memory();
    let mut x = 739u32;
    let mut history = Vec::new();
    for t in 1..501 {
        x = x.wrapping_mul(1664525).wrapping_add(1013904223);
        let v = format!("item{}", x % 5);
        if x % 13 == 1 {
            s.message(t, "api", "user", Message::Plain("I said MY   brother here"))?;
            s.forget_fact("my brother", "colour")?;
            history.clear();
            assert_eq!(count(&s, "select count(*) from messages"), 0);
        } else {
            s.fact("My Brother", "colour", &v, t, 0.9)?;
            if history.last() != Some(&v) {
                history.push(v);
            }
        }
        assert_eq!(s.history("brother", "color")?, history);
        assert_eq!(
            count(&s, "select count(*) from facts where superseded_by is null"),
            i64::from(!history.is_empty())
        );
        assert_eq!(
            count(
                &s,
                "select count(*) from facts where superseded_by is not null and superseded_by<=id"
            ),
            0
        );
    }
    assert!(count(&s, "select count(*) from oplog where op='del'") > 0);
    s.0.execute_batch("insert into facts_fts(facts_fts,rank) values('integrity-check',1)")?;
    Ok(())
}
#[test]
fn canary() -> Result<()> {
    let s = memory();
    let secret = Secret::new(b"JARVIS_CANARY_SECRET_7f3a91".to_vec());
    s.vault(" Front  Door ", &["Main Door"], &secret, 1)?;
    assert!(s.vault("front door", &[], &secret, 2).is_err());
    assert!(s.vault("main door", &[], &secret, 2).is_err());
    let got = s.lookup(" MAIN   door ")?.unwrap();
    assert!(got.expose() == secret.expose());
    assert!(s.lookup("main")?.is_none());
    s.message(1, "api", "user", Message::Sensitive)?;
    assert!(format!("{got:?} {got}") == "*** ***");
    assert!(!s
        .export()?
        .windows(secret.expose().len())
        .any(|w| w == secret.expose()));
    assert_eq!(count(&s, "select count(payload) from oplog"), 0);
    s.0.execute("update vault set value=x'00'", [])?;
    assert!(s.lookup("front door").is_err());
    Ok(())
}
#[test]
fn round_trip() -> Result<()> {
    let mut s = memory();
    s.message(1, "btn", "user", Message::Plain("A   NOTE here"))?;
    s.chunk("a note", 1)?;
    s.forget_chunk("a note")?;
    assert_eq!(
        count(
            &s,
            "select count(*) from chunks_tri where chunks_tri match 'note'"
        ),
        0
    );
    assert_eq!(count(&s, "select count(*) from messages"), 0);
    s.chunk("keep", 2)?;
    s.fact("user", "home", "a", 1, 1.)?;
    s.fact("user", "home", "b", 2, 1.)?;
    s.reminder("wake", 3)?;
    s.schedule("wake", "0 8 * * *", "UTC", 4)?;
    for _ in 0..2 {
        s.enqueue("i", "btn", "ok")?;
        s.job("i", "tts", "{}", 5)?;
    }
    assert_eq!(count(&s, "select count(*) from jobs"), 1);
    s.pack("sample", "title", "body", "note", "1")?;
    let bytes = s.export()?;
    s.purge()?;
    assert_eq!(count(&s, "select count(*) from facts"), 0);
    s.import(&bytes)?;
    assert!(bytes == s.export()?);
    Ok(())
}

#[test]
fn crash_recovery() -> Result<()> {
    if let Ok(path) = env::var("JARVIS_CRASH_CHILD") {
        let mut s = Store::open(&path)?;
        s.0.create_scalar_function("pause_write", 0, Flags::SQLITE_UTF8, move |_| {
            fs::write(format!("{path}.ready"), b"").unwrap();
            std::thread::sleep(Duration::from_secs(15));
            Ok(0)
        })?;
        s.0.execute_batch(
            "create temp trigger pause after update on facts begin select pause_write(); end",
        )?;
        return s.fact("user", "key", "new", 2, 1.);
    }
    let dir = env::temp_dir().join(format!("jarvis-test-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    let path = dir.join("db");
    let db = path.to_str().unwrap();
    let mut s = Store::open(db)?;
    s.fact("user", "key", "old", 1, 1.)?;
    s.snapshot(dir.join("backup").to_str().unwrap())?;
    assert!(Store::open(dir.join("backup").to_str().unwrap())?.export()? == s.export()?);
    drop(s);
    let mut child = Command::new(env::current_exe().unwrap())
        .args(["--exact", "tests::crash_recovery"])
        .env("JARVIS_CRASH_CHILD", db)
        .spawn()
        .unwrap();
    for _ in 0..500 {
        if dir.join("db.ready").exists() {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    child.kill().unwrap();
    child.wait().unwrap();
    assert!(dir.join("db.ready").exists());
    let s = Store::open(db)?;
    assert_eq!(s.history("user", "key")?, ["old"]);
    assert_eq!(count(&s, "select count(*) from oplog"), 1);
    assert_eq!(
        count(
            &s,
            "select count(*) from pragma_integrity_check where integrity_check!='ok'"
        ),
        0
    );
    drop(s);
    fs::remove_dir_all(dir).unwrap();
    Ok(())
}

#[test]
fn forget_indexes_and_audit() -> Result<()> {
    let mut s = memory();
    s.vault("locker", &["Side  Gate"], &Secret::new(vec![1, 2, 3]), 1)?;
    s.message(1, "api", "user", Message::Plain("open SIDE gate"))?;
    s.message(2, "api", "user", Message::Plain("other"))?;
    s.forget_vault("side gate")?;
    assert!(s.lookup("locker")?.is_none());
    assert_eq!(
        count(
            &s,
            "select count(*) from vault_fts where vault_fts match 'locker'"
        ),
        0
    );
    assert_eq!(
        count(&s, "select count(*) from messages where text='other'"),
        1
    );
    assert_eq!(count(&s, "select count(*) from oplog where op='del'"), 2);
    assert!(s.forget_chunk(" ").is_ok());
    assert_eq!(count(&s, "select count(*) from messages"), 1);
    Ok(())
}

#[test]
fn malformed_archive_rolls_back() -> Result<()> {
    let mut s = memory();
    s.chunk("keep", 1)?;
    s.fact("user", "city", "A", 1, 0.7)?;
    let mut doc: serde_json::Value = serde_json::from_slice(&s.export()?).unwrap();
    doc["facts"][0][10] = 1.into();
    s.purge()?;
    let before = s.export()?;
    let ops = count(&s, "select count(*) from oplog");
    assert!(s.import(&serde_json::to_vec(&doc).unwrap()).is_err());
    assert!(s.export()? == before);
    assert_eq!(count(&s, "select count(*) from oplog"), ops);
    Ok(())
}

#[test]
fn migration_and_private_snapshot() -> Result<()> {
    let dir = env::temp_dir().join(format!("jarvis-copy-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    let path = dir.join("copy.db");
    let dest = path.to_str().unwrap();
    let mut db = memory();
    let schema = count(&db, "pragma schema_version");
    migrate(&mut db.0)?;
    assert_eq!(count(&db, "pragma user_version"), 15);
    assert_eq!(count(&db, "pragma schema_version"), schema);
    assert_eq!(count(&db, "pragma foreign_keys"), 1);
    assert_eq!(count(&db, "pragma cache_size"), -4096);
    let secret = Secret::new(vec![0, 255, 0, 18]);
    db.vault("entry", &["other"], &secret, 1)?;
    db.snapshot(dest)?;
    assert!(db.snapshot(dest).is_err());
    db.purge()?;
    assert!(db.lookup("entry")?.is_none());
    let copy = Store::open(dest)?;
    assert_eq!(
        count(
            &copy,
            "select count(*) from pragma_journal_mode where journal_mode='wal'"
        ),
        1
    );
    assert!(copy.lookup("other")?.unwrap().expose() == secret.expose());
    assert_eq!(
        fs::metadata(dest).unwrap().permissions().mode() & 0o777,
        0o600
    );
    drop(copy);
    fs::remove_dir_all(dir).unwrap();
    Ok(())
}

#[test]
fn security_public_writes_and_restore() -> Result<()> {
    let source = Store::open(":memory:")?;
    let value = "private-needle";
    source.message(0, value, value, Message::Plain(value))?;
    source.chunk(value, 0)?;
    let archive = source.export()?;
    let mut db = Store::open(":memory:")?;
    let secret = Secret::new(value.as_bytes().to_vec());
    db.vault("locker", &[], &secret, 0)?;
    assert!(db
        .message(0, "local", "user", Message::Plain(value))
        .is_err());
    assert!(db.reminder(value, 1).is_err());
    assert!(db.job("id", "cloud_qa", value, 0).is_err());
    assert!(db.chunk(value, 0).is_err());
    assert!(db.import(&archive).is_err());
    assert!(db.vault("other", &[value], &secret, 0).is_err());
    source.vault("locker", &[], &secret, 0)?;
    assert!(count(&source, "select count(*) from messages where redacted=1") == 1);
    assert!(source.export().is_err());
    Ok(())
}

#[test]
fn security_sqlite_wal_memory_disclosure() {
    // RUSTSEC-2026-0459 affects SQLite versions before 3.54.0.
    assert!(rusqlite::version_number() >= 3_054_000);
}

#[test]
fn tasks_survive_restart() -> Result<()> {
    let dir = std::env::temp_dir().join(format!("jarvis-tasks-{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    let path = dir.join("jarvis.db");
    let p = path.to_str().unwrap();
    let _ = fs::remove_file(p);
    let mut s = Store::open(p)?;
    let id = s.task_create("review", "client site review", "api", 10)?;
    assert_eq!(s.task(id)?.unwrap().status, "queued");
    assert!(s.task_update(id, "waiting_approval", None, Some("owner approval"), 11)?);
    assert!(s.task_approve(id, 12)?);
    assert_eq!(s.task(id)?.unwrap().approvals, 1);
    // A running task cannot go back to the queue without a resume edge.
    assert!(!s.task_update(id, "queued", None, None, 13)?);
    assert!(s.task_update(id, "done", Some("one event created"), None, 14)?);
    assert!(!s.task_update(id, "done", None, None, 15)?);
    let events = s.task_events(id)?;
    assert_eq!(events.len(), 4);
    assert!(events[2].ends_with("approved"));
    drop(s);

    // Reopen the file: the task and its result must still be there.
    let s = Store::open(p)?;
    let t = s.task(id)?.unwrap();
    assert_eq!(
        (t.status.as_str(), t.result.as_deref()),
        ("done", Some("one event created"))
    );
    assert_eq!(s.tasks(20)?.len(), 1);
    let _ = fs::remove_dir_all(&dir);
    Ok(())
}

#[test]
fn tasks_never_store_vault_bytes() -> Result<()> {
    let mut s = memory();
    let secret = Secret::new(b"JARVIS_CANARY_SECRET_7f3a91".to_vec());
    s.vault("door code", &[], &secret, 1)?;
    assert!(s
        .task_create(
            "chat",
            "the door code is JARVIS_CANARY_SECRET_7f3a91",
            "api",
            1
        )
        .is_err());
    let id = s.task_create("chat", "review the build", "api", 1)?;
    assert!(s
        .task_update(id, "done", Some("JARVIS_CANARY_SECRET_7f3a91"), None, 2)
        .is_err());
    assert!(s.task_cancel(id, 3)?);
    assert!(s.task_resume(id, 4)?);
    Ok(())
}

#[test]
fn task_retention_is_bounded() -> Result<()> {
    let mut s = memory();
    let now = 1_000_000i64;
    let day = 86_400;
    let old = s.task_create("chat", "old", "api", now - 10 * day)?;
    s.task_update(old, "done", Some("old result"), None, now - 10 * day)?;
    let recent = s.task_create("chat", "recent", "api", now - day)?;
    s.task_update(recent, "done", Some("recent result"), None, now - day)?;
    let open = s.task_create("chat", "open", "api", now - 10 * day)?;

    // Older than the window: removed. Open work and recent work: kept.
    assert_eq!(s.task_prune(now, 7, 100)?, 1);
    assert!(s.task(old)?.is_none());
    assert!(s.task(recent)?.is_some());
    assert!(s.task(open)?.is_some());

    // The row cap keeps only the newest finished task.
    assert_eq!(s.task_prune(now, 3650, 1)?, 0);
    let more = s.task_create("chat", "more", "api", now)?;
    s.task_update(more, "done", None, None, now)?;
    assert_eq!(s.task_prune(now, 3650, 1)?, 1);
    assert!(s.task(recent)?.is_none());
    assert!(s.task(more)?.is_some());
    assert!(s.task(open)?.is_some());

    // Bad limits are refused, not silently clamped.
    assert!(s.task_prune(now, 0, 1).is_err());
    assert!(s.task_prune(now, 7, 0).is_err());
    Ok(())
}

#[test]
fn task_payload_migrates_from_version_three() -> Result<()> {
    let dir = std::env::temp_dir().join(format!("jarvis-migrate4-{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    let path = dir.join("jarvis.db");
    let p = path.to_str().unwrap();
    let _ = fs::remove_file(p);
    {
        let mut s = Store::open(p)?;
        let id = s.task_create("chat", "old task", "api", 1)?;
        s.task_update(id, "done", Some("old result"), None, 2)?;
        s.0.execute_batch("alter table tasks drop column payload; pragma user_version=3;")?;
    }
    let s = Store::open(p)?;
    assert_eq!(count(&s, "pragma user_version"), 15);
    let t = s.task(1)?.unwrap();
    assert_eq!(
        (t.title.as_str(), t.result.as_deref(), t.payload),
        ("old task", Some("old result"), None)
    );
    let mut s = s;
    let id = s.task_create_payload(
        "calendar",
        "Dentist",
        "api",
        Some(r#"{"server":"calendar","when":"in 1 hour","duration":30}"#),
        3,
    )?;
    assert!(s.task(id)?.unwrap().payload.is_some());
    drop(s);
    let _ = fs::remove_dir_all(&dir);
    Ok(())
}

#[test]
fn interrupted_tasks_recover_before_resume() -> Result<()> {
    let mut s = memory();
    let running = s.task_create("chat", "calculate 2 / 2", "api", 10)?;
    assert!(s.task_update(running, "running", None, None, 11)?);
    let queued = s.task_create("chat", "calculate 3 / 3", "api", 12)?;
    let approved = s.task_create("chat", "calculate 4 / 2", "api", 13)?;
    assert!(s.task_update(approved, "waiting_approval", None, None, 14)?);
    assert!(s.task_approve(approved, 15)?);

    assert_eq!(s.task_recover(20)?, 2);
    assert_eq!(s.task(running)?.unwrap().status, "unknown");
    assert_eq!(s.task(approved)?.unwrap().status, "unknown");
    assert!(s
        .task_events(running)?
        .last()
        .is_some_and(|e| e.contains("outcome unknown")));
    let open = s.task_open(10)?;
    assert_eq!(
        open.iter().map(|t| t.id).collect::<Vec<_>>(),
        vec![running, queued, approved]
    );
    assert!(s.task_open(0).is_err());
    // A second recovery is a no-op once nothing is running.
    assert_eq!(s.task_recover(21)?, 0);
    Ok(())
}

#[test]
fn task_dependencies_priority_and_retry_backoff() -> Result<()> {
    let mut s = memory();
    let dep = s.task_create("chat", "first", "api", 1)?;
    let child = s.task_create("chat", "second", "api", 2)?;
    let high = s.task_create("chat", "urgent", "api", 3)?;
    s.task_configure(high, Some(10), None, None, 4)?;
    let dep_s = dep.to_string();
    s.task_configure(child, Some(0), Some(Some(dep_s.as_str())), Some(1), 4)?;
    // The high-priority task comes first and the child waits for its dependency.
    let open = s.task_open_ready(100, 10)?;
    assert_eq!(open.first().map(|t| t.id), Some(high));
    assert!(open.iter().all(|t| t.id != child));
    // Once the dependency is done, the child becomes ready.
    s.task_update(dep, "running", None, None, 5)?;
    s.task_update(dep, "done", Some("ok"), None, 6)?;
    assert!(s.task_open_ready(100, 10)?.iter().any(|t| t.id == child));
    // A failure with retry budget requeues with a backoff deadline.
    s.task_update(child, "running", None, None, 7)?;
    s.task_update(child, "failed", None, Some("retry"), 8)?;
    assert!(s.task_retry(child, 9, 69)?);
    let t = s.task(child)?.unwrap();
    assert_eq!(t.status, "queued");
    assert_eq!(t.retries, 1);
    assert_eq!(t.next_retry_at, Some(69));
    assert!(s.task_open_ready(68, 10)?.iter().all(|x| x.id != child));
    assert!(s.task_open_ready(69, 10)?.iter().any(|x| x.id == child));
    // Retrying again beyond the budget is refused.
    s.task_update(child, "running", None, None, 70)?;
    s.task_update(child, "failed", None, None, 71)?;
    assert!(!s.task_retry(child, 72, 500)?);
    Ok(())
}

#[test]
fn worker_lease_heartbeat_failover_and_complete() -> Result<()> {
    let mut s = memory();
    let wid = s.worker_register("w1", 10)?;
    assert!(wid > 0);
    assert!(s.worker_heartbeat("w1", 11)?);
    assert!(!s.worker_heartbeat("nobody", 11)?);
    let task = s.task_create("coding", "fix bug", "api", 1)?;
    let leased = s.worker_lease("w1", 12, 30)?.unwrap();
    assert_eq!(leased.id, task);
    assert_eq!(leased.status, "running");
    // A busy worker cannot take a second task.
    assert!(s.worker_lease("w1", 13, 30)?.is_none());
    assert!(s.worker_complete(
        "w1",
        task,
        "done",
        Some("patched"),
        Some("diff --git a/x b/x"),
        14
    )?);
    let patches = s.patches(10)?;
    assert_eq!(patches.len(), 1);
    assert_eq!(patches[0].status, "pending");
    assert!(s.patch_decide(patches[0].id, true, 15)?);
    assert_eq!(s.patches(10)?[0].status, "approved");
    assert!(!s.patch_decide(patches[0].id, false, 16)?);
    assert_eq!(s.task(task)?.unwrap().status, "done");
    // An expired lease is requeued and can be taken by another worker.
    let task2 = s.task_create("coding", "fix two", "api", 2)?;
    s.worker_register("w2", 15)?;
    assert_eq!(s.worker_lease("w1", 20, 10)?.unwrap().id, task2);
    let l2 = s.worker_lease("w2", 31, 30)?.unwrap();
    assert_eq!(l2.id, task2);
    assert!(!s.worker_complete("w1", task2, "done", None, None, 32)?);
    assert_eq!(s.worker_expire(100, 10)?, 1);
    Ok(())
}

#[test]
fn approval_digest_binds_exact_arguments() -> Result<()> {
    let mut s = memory();
    let id = s.task_create_payload(
        "calendar",
        "Dentist",
        "api",
        Some("{\"when\":\"in 1 hour\"}"),
        1,
    )?;
    s.task_update(id, "waiting_approval", None, None, 2)?;
    assert!(s.task_approve(id, 3)?);
    let t = s.task(id)?.unwrap();
    assert!(t.approval_digest.is_some());
    assert!(s.task_approved_exact(&t));
    // Changed arguments after approval no longer match the digest.
    s.0.execute(
        "update tasks set payload=? where id=?",
        params!["{\"when\":\"in 2 hours\"}", id],
    )?;
    let t = s.task(id)?.unwrap();
    assert!(!s.task_approved_exact(&t));
    Ok(())
}

#[test]
fn worker_renew_progress_cancel_and_fencing() -> Result<()> {
    let mut s = memory();
    s.worker_register("w1", 200)?;
    let task = s.task_create("coding", "fenced job", "api", 200)?;
    let leased = s.worker_lease("w1", 201, 30)?.unwrap();
    assert_eq!(leased.id, task);
    let (attempt, fence, _) = s.worker_lease_info(task)?.unwrap();
    assert!(!attempt.is_empty() && fence > 0);
    let renewed = s.worker_renew("w1", task, 60, 210)?.unwrap();
    assert_eq!(renewed.0, attempt);
    assert_eq!(renewed.1, fence);
    assert!(s.worker_progress("w1", task, "half done", 211)?);
    assert!(!s.worker_cancel_requested("w1", task, 212)?);
    assert!(s.task_request_cancel(task, 213)?);
    assert!(s.worker_cancel_requested("w1", task, 214)?);
    // A stale attempt or fence cannot complete the task.
    assert!(!s.worker_complete_fenced(
        "w1",
        task,
        "failed",
        Some("cancelled"),
        None,
        215,
        Some("wrong"),
        Some(fence)
    )?);
    assert!(!s.worker_complete_fenced(
        "w1",
        task,
        "failed",
        Some("cancelled"),
        None,
        215,
        Some(&attempt),
        Some(fence + 1)
    )?);
    assert!(s.worker_complete_fenced(
        "w1",
        task,
        "failed",
        Some("cancelled by owner"),
        None,
        216,
        Some(&attempt),
        Some(fence)
    )?);
    // Graceful release requeues the task for another worker.
    let task2 = s.task_create("coding", "release job", "api", 220)?;
    s.worker_lease("w1", 221, 30)?.unwrap();
    assert!(s.worker_release("w1", task2, 222)?);
    assert_eq!(s.task(task2)?.unwrap().status, "queued");
    assert!(s.worker_lease_info(task2)?.is_none());
    Ok(())
}
