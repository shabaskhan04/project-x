use super::*;

/// A proposed worker patch that waits for owner review.
#[derive(Clone, Debug, PartialEq)]
pub struct Patch {
    pub id: i64,
    pub task_id: i64,
    pub patch: String,
    pub status: String,
    pub created_at: i64,
    pub decided_at: Option<i64>,
}

/// One registered worker row for status views.
#[derive(Clone, Debug, PartialEq)]
pub struct Worker {
    pub id: i64,
    pub name: String,
    pub status: String,
    pub last_seen: i64,
    pub lease_task: Option<i64>,
}

fn worker_name(name: &str) -> Result<String> {
    if name.is_empty()
        || name.len() > 64
        || !name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"@._-".contains(&b))
    {
        return Err(Error::Invalid);
    }
    Ok(name.to_string())
}

impl Store {
    /// Register a worker or refresh its heartbeat. Returns the worker id.
    pub fn worker_register(&mut self, name: &str, now: i64) -> Result<i64> {
        let name = worker_name(name)?;
        self.0.execute(
            "insert into workers(name,status,last_seen) values(?,'idle',?) on conflict(name) do update set last_seen=?2",
            params![name, now],
        )?;
        Ok(self
            .0
            .query_row("select id from workers where name=?", [name], |r| r.get(0))?)
    }

    /// Refresh a worker heartbeat. Returns false for an unknown worker.
    pub fn worker_heartbeat(&mut self, name: &str, now: i64) -> Result<bool> {
        let name = worker_name(name)?;
        Ok(self.0.execute(
            "update workers set last_seen=? where name=?",
            params![now, name],
        )? == 1)
    }

    /// Requeue coding tasks whose worker lease expired. This is safe failover:
    /// workers never push or deploy, so another worker can run the job again.
    pub fn worker_release_expired(&mut self, now: i64) -> Result<usize> {
        let expired: Vec<(i64, i64)> = self
            .0
            .prepare(
                "select task_id,worker_id from worker_leases where expires_at<=? order by task_id",
            )?
            .query_map([now], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<rusqlite::Result<_>>()?;
        let mut released = 0;
        for (task_id, worker_id) in expired {
            let tx = self
                .0
                .transaction_with_behavior(TransactionBehavior::Immediate)?;
            let changed = tx.execute(
                "update tasks set status='queued', next_action='lease expired; requeued', updated_at=? where id=? and status='running' and kind='coding'",
                params![now, task_id],
            )?;
            if changed == 1 {
                tx.execute(
                    "insert into task_events(task_id,ts,status,note) values(?,?,?,?)",
                    params![task_id, now, "queued", "lease expired; requeued"],
                )?;
                released += 1;
            }
            tx.execute("delete from worker_leases where task_id=?", [task_id])?;
            tx.execute(
                "update workers set status='idle', lease_task=null, lease_expires=null where id=?",
                [worker_id],
            )?;
            tx.commit()?;
        }
        Ok(released)
    }

    /// Lease one ready coding task to a registered worker. A worker holds at
    /// most one lease at a time; a new lease replaces its expired one.
    pub fn worker_lease(
        &mut self,
        name: &str,
        now: i64,
        lease_seconds: i64,
    ) -> Result<Option<Task>> {
        if !(5..=600).contains(&lease_seconds) {
            return Err(Error::Invalid);
        }
        let name = worker_name(name)?;
        self.worker_release_expired(now)?;
        let Some((worker_id,)) = self
            .0
            .query_row("select id from workers where name=?", [&name], |r| {
                Ok((r.get::<_, i64>(0)?,))
            })
            .optional()?
        else {
            return Err(Error::Invalid);
        };
        // A busy worker must not take a second task.
        let busy: bool = self.0.query_row(
            "select exists(select 1 from worker_leases where worker_id=? and expires_at>?)",
            params![worker_id, now],
            |r| r.get(0),
        )?;
        if busy {
            return Ok(None);
        }
        let ids: Vec<i64> = self
            .0
            .prepare(
                "select id from tasks where kind='coding' and status in ('queued','running') order by priority desc, id limit 50",
            )?
            .query_map([], |r| r.get(0))?
            .collect::<rusqlite::Result<_>>()?;
        let mut chosen = None;
        for id in ids {
            if self.0.query_row(
                "select exists(select 1 from worker_leases where task_id=? and expires_at>?)",
                params![id, now],
                |r| r.get::<_, bool>(0),
            )? {
                continue;
            }
            if let Some(t) = self.task(id)? {
                if self.task_dependencies_done(&t) && self.task_approved_exact(&t) {
                    chosen = Some(t);
                    break;
                }
            }
        }
        let Some(task) = chosen else {
            return Ok(None);
        };
        let expires = now.saturating_add(lease_seconds);
        let mut attempt = [0u8; 16];
        getrandom::fill(&mut attempt).map_err(|_| Error::Unavailable)?;
        let attempt_id = hash(&attempt);
        let tx = self
            .0
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let fence: i64 = tx.query_row(
            "select worker_fence+1 from tasks where id=?",
            [task.id],
            |r| r.get(0),
        )?;
        let changed = tx.execute(
            "update tasks set status='running', next_action='leased to worker', worker_fence=?, updated_at=? where id=? and status in ('queued','running')",
            params![fence, now, task.id],
        )?;
        if changed != 1 {
            tx.commit()?;
            return Ok(None);
        }
        tx.execute(
            "insert into task_events(task_id,ts,status,note) values(?,?,?,?)",
            params![task.id, now, "running", "leased to worker"],
        )?;
        tx.execute(
            "insert or replace into worker_leases(task_id,worker_id,leased_at,expires_at,attempt_id,fence) values(?,?,?,?,?,?)",
            params![task.id, worker_id, now, expires, attempt_id, fence],
        )?;
        tx.execute(
            "update workers set status='busy', last_seen=?, lease_task=?, lease_expires=? where id=?",
            params![now, task.id, expires, worker_id],
        )?;
        tx.commit()?;
        Ok(Some(self.task(task.id)?.ok_or(Error::Invalid)?))
    }

    /// Lease metadata for the worker that currently owns a task.
    pub fn worker_lease_info(&self, task_id: i64) -> Result<Option<(String, i64, i64)>> {
        Ok(self
            .0
            .query_row(
                "select coalesce(attempt_id,''),fence,expires_at from worker_leases where task_id=?",
                [task_id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .optional()?)
    }

    /// Extend a live lease and refresh the worker heartbeat. Returns the
    /// attempt id and fence when the caller still owns the lease.
    pub fn worker_renew(
        &mut self,
        name: &str,
        task_id: i64,
        lease_seconds: i64,
        now: i64,
    ) -> Result<Option<(String, i64, i64)>> {
        if !(5..=600).contains(&lease_seconds) {
            return Err(Error::Invalid);
        }
        let name = worker_name(name)?;
        let expires = now.saturating_add(lease_seconds);
        let tx = self
            .0
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let changed = tx.execute(
            "update worker_leases set expires_at=? where task_id=? and expires_at>? and worker_id=(select id from workers where name=?)",
            params![expires, task_id, now, name],
        )?;
        if changed != 1 {
            tx.commit()?;
            return Ok(None);
        }
        tx.execute(
            "update workers set last_seen=?,lease_expires=? where name=?",
            params![now, expires, name],
        )?;
        let info: (String, i64) = tx.query_row(
            "select coalesce(attempt_id,''),fence from worker_leases where task_id=?",
            [task_id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?;
        tx.commit()?;
        Ok(Some((info.0, info.1, expires)))
    }

    /// Record bounded progress from the worker that owns the lease.
    pub fn worker_progress(
        &mut self,
        name: &str,
        task_id: i64,
        note: &str,
        now: i64,
    ) -> Result<bool> {
        let name = worker_name(name)?;
        if note.trim().is_empty() || note.len() > 512 || note.chars().any(char::is_control) {
            return Err(Error::Invalid);
        }
        if self.contains_secret(note)? {
            return Err(Error::Invalid);
        }
        let owned: bool = self.0.query_row(
            "select exists(select 1 from worker_leases l join workers w on w.id=l.worker_id where l.task_id=? and w.name=? and l.expires_at>?)",
            params![task_id, name, now],
            |r| r.get(0),
        )?;
        if !owned {
            return Ok(false);
        }
        let tx = self
            .0
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        tx.execute(
            "update tasks set checkpoint=?,next_action='worker progress',updated_at=? where id=? and status='running'",
            params![note, now, task_id],
        )?;
        tx.execute(
            "insert into task_events(task_id,ts,status,note) values(?,?,?,?)",
            params![task_id, now, "running", note],
        )?;
        tx.commit()?;
        Ok(true)
    }

    /// True when the owner asked to cancel the leased task.
    pub fn worker_cancel_requested(&self, name: &str, task_id: i64, now: i64) -> Result<bool> {
        let name = worker_name(name)?;
        Ok(self.0.query_row(
            "select exists(select 1 from worker_leases l join workers w on w.id=l.worker_id join tasks t on t.id=l.task_id where l.task_id=? and w.name=? and l.expires_at>? and t.cancel_requested=1)",
            params![task_id, name, now],
            |r| r.get(0),
        )?)
    }

    /// Graceful release: requeue the task and free the worker.
    pub fn worker_release(&mut self, name: &str, task_id: i64, now: i64) -> Result<bool> {
        let name = worker_name(name)?;
        let tx = self
            .0
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let changed = tx.execute(
            "delete from worker_leases where task_id=? and worker_id=(select id from workers where name=?)",
            params![task_id, name],
        )?;
        if changed == 1 {
            tx.execute(
                "update tasks set status='queued',next_action='released by worker',updated_at=? where id=? and status='running'",
                params![now, task_id],
            )?;
            tx.execute(
                "update workers set status='idle',lease_task=null,lease_expires=null,last_seen=? where name=?",
                params![now, name],
            )?;
        }
        tx.commit()?;
        Ok(changed == 1)
    }

    /// Complete a leased coding task. Returns false when the lease is missing,
    /// expired or owned by another worker.
    pub fn worker_complete(
        &mut self,
        name: &str,
        task_id: i64,
        status: &str,
        result: Option<&str>,
        patch: Option<&str>,
        now: i64,
    ) -> Result<bool> {
        self.worker_complete_fenced(name, task_id, status, result, patch, now, None, None)
    }

    /// Fenced completion. A stale attempt id or an older fence is rejected, so
    /// a worker that lost its lease cannot overwrite newer work.
    #[allow(clippy::too_many_arguments)]
    pub fn worker_complete_fenced(
        &mut self,
        name: &str,
        task_id: i64,
        status: &str,
        result: Option<&str>,
        patch: Option<&str>,
        now: i64,
        attempt_id: Option<&str>,
        fence: Option<i64>,
    ) -> Result<bool> {
        if task_id <= 0 || !matches!(status, "done" | "failed") {
            return Err(Error::Invalid);
        }
        let name = worker_name(name)?;
        if let Some(r) = result {
            if r.trim().is_empty() || r.len() > 1024 || r.chars().any(char::is_control) {
                return Err(Error::Invalid);
            }
            if self.contains_secret(r)? {
                return Err(Error::Invalid);
            }
        }
        if let Some(p) = patch {
            if p.len() > 512 * 1024 {
                return Err(Error::TooLarge);
            }
            if self.contains_secret(p)? {
                return Err(Error::Invalid);
            }
        }
        let lease: Option<(i64, i64, String, i64)> = self
            .0
            .query_row(
                "select w.id, l.expires_at, coalesce(l.attempt_id,''), l.fence from worker_leases l join workers w on w.id=l.worker_id where l.task_id=? and w.name=?",
                params![task_id, name],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
            )
            .optional()?;
        let Some((worker_id, expires_at, lease_attempt, lease_fence)) = lease else {
            return Ok(false);
        };
        if expires_at <= now {
            self.worker_release_expired(now)?;
            return Ok(false);
        }
        if attempt_id.is_some_and(|a| a != lease_attempt) || fence.is_some_and(|f| f != lease_fence)
        {
            return Ok(false);
        }
        if !self.task_update(
            task_id,
            status,
            result,
            Some(if status == "done" {
                "worker finished"
            } else {
                "worker failed"
            }),
            now,
        )? {
            return Ok(false);
        }
        self.0
            .execute("delete from worker_leases where task_id=?", [task_id])?;
        self.0.execute(
            "update workers set status='idle', lease_task=null, lease_expires=null, last_seen=? where id=?",
            params![now, worker_id],
        )?;
        if status == "done" {
            if let Some(p) = patch {
                self.0.execute(
                    "insert into patches(task_id,patch,status,created_at) values(?,?,'pending',?)",
                    params![task_id, p, now],
                )?;
            }
        }
        Ok(true)
    }

    /// Bounded list of proposed patches, newest first.
    pub fn patches(&self, limit: i64) -> Result<Vec<Patch>> {
        if !(1..=100).contains(&limit) {
            return Err(Error::Invalid);
        }
        let mut stmt = self.0.prepare(
            "select id,task_id,patch,status,created_at,decided_at from patches order by id desc limit ?",
        )?;
        let rows = stmt
            .query_map([limit], |r| {
                Ok(Patch {
                    id: r.get(0)?,
                    task_id: r.get(1)?,
                    patch: r.get(2)?,
                    status: r.get(3)?,
                    created_at: r.get(4)?,
                    decided_at: r.get(5)?,
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows)
    }

    /// Approve or reject a pending patch. This records the owner decision only;
    /// the gateway never applies, pushes or deploys a patch.
    pub fn patch_decide(&mut self, id: i64, approve: bool, now: i64) -> Result<bool> {
        if id <= 0 {
            return Err(Error::Invalid);
        }
        let status = if approve { "approved" } else { "rejected" };
        Ok(self.0.execute(
            "update patches set status=?, decided_at=? where id=? and status='pending'",
            params![status, now, id],
        )? == 1)
    }

    /// Mark workers offline when their heartbeat is older than `max_age`.
    pub fn worker_expire(&mut self, now: i64, max_age: i64) -> Result<usize> {
        if !(10..=3600).contains(&max_age) {
            return Err(Error::Invalid);
        }
        let cutoff = now.saturating_sub(max_age);
        Ok(self.0.execute(
            "update workers set status='offline' where status!='offline' and last_seen<? and lease_task is null",
            [cutoff],
        )?)
    }

    /// Bounded worker list for status and the dashboard.
    pub fn workers(&self) -> Result<Vec<Worker>> {
        let mut stmt = self.0.prepare(
            "select id,name,status,last_seen,lease_task from workers order by id limit 50",
        )?;
        let rows = stmt
            .query_map([], |r| {
                Ok(Worker {
                    id: r.get(0)?,
                    name: r.get(1)?,
                    status: r.get(2)?,
                    last_seen: r.get(3)?,
                    lease_task: r.get(4)?,
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows)
    }
}
