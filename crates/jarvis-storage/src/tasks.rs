use super::*;

/// The states a task can hold. They are stored as text so a person can read the
/// database without a lookup table.
pub const STATES: &[&str] = &[
    "queued",
    "waiting_approval",
    "running",
    "done",
    "failed",
    "cancelled",
    "unknown",
];

#[derive(Clone, Debug, PartialEq)]
pub struct Task {
    pub id: i64,
    pub kind: String,
    pub title: String,
    pub status: String,
    pub channel: String,
    pub result: Option<String>,
    pub next_action: Option<String>,
    pub approvals: i64,
    pub created_at: i64,
    pub updated_at: i64,
    pub payload: Option<String>,
    pub priority: i64,
    pub depends_on: Option<String>,
    pub retries: i64,
    pub max_retries: i64,
    pub next_retry_at: Option<i64>,
    pub checkpoint: Option<String>,
    pub approval_digest: Option<String>,
    pub cancel_requested: bool,
}

fn text(s: &str) -> Result<&str> {
    if s.trim().is_empty() || s.len() > 1024 || s.chars().any(char::is_control) {
        return Err(Error::Invalid);
    }
    Ok(s)
}

/// Runner payloads can hold longer text, such as a Gmail draft body.
fn payload_text(s: &str) -> Result<&str> {
    if s.trim().is_empty()
        || s.len() > 8192
        || s.chars()
            .any(|c| c.is_control() && !matches!(c, '\n' | '\r' | '\t'))
    {
        return Err(Error::Invalid);
    }
    Ok(s)
}

/// A status change is allowed only on these edges. Anything else is refused so a
/// late reply cannot reopen a finished task.
fn edge(from: &str, to: &str) -> bool {
    matches!(
        (from, to),
        (
            "queued",
            "waiting_approval" | "running" | "done" | "failed" | "cancelled"
        ) | ("waiting_approval", "running" | "failed" | "cancelled")
            | ("running", "done" | "failed" | "unknown" | "cancelled")
            | ("unknown", "queued" | "failed" | "cancelled")
            | ("failed", "queued" | "cancelled")
            | ("cancelled", "queued")
    )
}

fn row(r: &rusqlite::Row<'_>) -> rusqlite::Result<Task> {
    Ok(Task {
        id: r.get(0)?,
        kind: r.get(1)?,
        title: r.get(2)?,
        status: r.get(3)?,
        channel: r.get(4)?,
        result: r.get(5)?,
        next_action: r.get(6)?,
        approvals: r.get(7)?,
        created_at: r.get(8)?,
        updated_at: r.get(9)?,
        payload: r.get(10)?,
        priority: r.get(11)?,
        depends_on: r.get(12)?,
        retries: r.get(13)?,
        max_retries: r.get(14)?,
        next_retry_at: r.get(15)?,
        checkpoint: r.get(16)?,
        approval_digest: r.get(17)?,
        cancel_requested: r.get(18)?,
    })
}

const COLUMNS: &str =
    "id,kind,title,status,channel,result,next_action,approvals,created_at,updated_at,payload,priority,depends_on,retries,max_retries,next_retry_at,checkpoint,approval_digest,cancel_requested";

/// A stable digest of the exact arguments the owner approved.
fn approval_digest(kind: &str, title: &str, payload: Option<&str>) -> String {
    let mut v = Vec::new();
    for part in [kind, title, payload.unwrap_or("")] {
        v.extend_from_slice(part.as_bytes());
        v.push(0);
    }
    hash(&v)
}

impl Store {
    /// Create a task and its first event in one transaction.
    pub fn task_create(&mut self, kind: &str, title: &str, channel: &str, now: i64) -> Result<i64> {
        self.task_create_payload(kind, title, channel, None, now)
    }

    /// Create a task that also owns a bounded runner payload. The payload is
    /// checked for vault bytes exactly like the title.
    pub fn task_create_payload(
        &mut self,
        kind: &str,
        title: &str,
        channel: &str,
        payload: Option<&str>,
        now: i64,
    ) -> Result<i64> {
        text(kind)?;
        text(title)?;
        text(channel)?;
        if let Some(p) = payload {
            payload_text(p)?;
        }
        if self.contains_secret(title)? || self.contains_secret(kind)? {
            return Err(Error::Invalid);
        }
        if payload.is_some_and(|p| self.contains_secret(p).unwrap_or(true)) {
            return Err(Error::Invalid);
        }
        let tx = self
            .0
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        tx.execute(
            "insert into tasks(kind,title,channel,created_at,updated_at,payload) values(?,?,?,?,?,?)",
            params![kind, title, channel, now, now, payload],
        )?;
        let id = tx.last_insert_rowid();
        tx.execute(
            "insert into task_events(task_id,ts,status,note) values(?,?,?,?)",
            params![id, now, "queued", "created"],
        )?;
        tx.commit()?;
        Ok(id)
    }

    pub fn task(&self, id: i64) -> Result<Option<Task>> {
        if id <= 0 {
            return Err(Error::Invalid);
        }
        Ok(self
            .0
            .query_row(
                &format!("select {COLUMNS} from tasks where id=?"),
                [id],
                row,
            )
            .optional()?)
    }

    /// Newest tasks first, bounded like the other listings.
    pub fn tasks(&self, limit: i64) -> Result<Vec<Task>> {
        if !(1..=100).contains(&limit) {
            return Err(Error::Invalid);
        }
        let mut stmt = self.0.prepare(&format!(
            "select {COLUMNS} from tasks order by id desc limit ?"
        ))?;
        let out = stmt
            .query_map([limit], row)?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(out)
    }

    /// Move a task to a new state and record the change. Returns false when the
    /// edge is not allowed, so the caller can answer "conflict" instead of
    /// silently dropping the request.
    pub fn task_update(
        &mut self,
        id: i64,
        status: &str,
        result: Option<&str>,
        next_action: Option<&str>,
        now: i64,
    ) -> Result<bool> {
        if id <= 0 || !STATES.contains(&status) {
            return Err(Error::Invalid);
        }
        for s in [result, next_action].into_iter().flatten() {
            text(s)?;
            if self.contains_secret(s)? {
                return Err(Error::Invalid);
            }
        }
        let current = self.task(id)?.ok_or(Error::Invalid)?;
        if !edge(&current.status, status) {
            return Ok(false);
        }
        let tx = self
            .0
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        // The source status is part of the update so a concurrent transition
        // (for example a late result after the owner cancelled the task) can
        // never overwrite a newer state.
        let changed = tx.execute(
            "update tasks set status=?,result=coalesce(?,result),next_action=?,updated_at=? where id=? and status=?",
            params![status, result, next_action, now, id, current.status],
        )?;
        if changed == 0 {
            return Ok(false);
        }
        tx.execute(
            "insert into task_events(task_id,ts,status,note) values(?,?,?,?)",
            params![id, now, status, next_action],
        )?;
        tx.commit()?;
        Ok(true)
    }

    /// Approve a task that waits for the owner. One approval per call, and the
    /// task starts running.
    pub fn task_approve(&mut self, id: i64, now: i64) -> Result<bool> {
        let current = self.task(id)?.ok_or(Error::Invalid)?;
        if current.status != "waiting_approval" {
            return Ok(false);
        }
        let tx = self
            .0
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let digest = approval_digest(&current.kind, &current.title, current.payload.as_deref());
        tx.execute(
            "update tasks set status='running',approvals=approvals+1,next_action=null,updated_at=?,approval_digest=? where id=? and status='waiting_approval'",
            params![now, digest, id],
        )?;
        tx.execute(
            "insert into task_events(task_id,ts,status,note) values(?,?,'running','approved')",
            params![id, now],
        )?;
        tx.commit()?;
        Ok(true)
    }

    pub fn task_cancel(&mut self, id: i64, now: i64) -> Result<bool> {
        self.task_update(id, "cancelled", None, Some("cancelled by owner"), now)
    }

    /// Stop a task. Finished tasks are unchanged. Queued or waiting tasks are
    /// cancelled at once. A running task gets a cooperative cancel checkpoint
    /// and is stopped before its next step.
    pub fn task_request_cancel(&mut self, id: i64, now: i64) -> Result<bool> {
        let Some(current) = self.task(id)? else {
            return Ok(false);
        };
        if matches!(current.status.as_str(), "done" | "failed" | "cancelled") {
            return Ok(false);
        }
        if matches!(current.status.as_str(), "queued" | "waiting_approval") {
            return self.task_update(id, "cancelled", None, Some("cancelled by owner"), now);
        }
        let tx = self
            .0
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        tx.execute(
            "update tasks set cancel_requested=1,next_action='cancel requested',updated_at=? where id=?",
            params![now, id],
        )?;
        tx.execute(
            "insert into task_events(task_id,ts,status,note) values(?,?,?,?)",
            params![id, now, current.status, "cancel requested"],
        )?;
        tx.commit()?;
        Ok(true)
    }

    pub fn task_cancel_requested(&self, id: i64) -> Result<bool> {
        Ok(self
            .0
            .query_row("select cancel_requested from tasks where id=?", [id], |r| {
                r.get::<_, bool>(0)
            })
            .optional()?
            .unwrap_or(false))
    }

    /// Put a stopped task back in the queue after a restart or a failure.
    pub fn task_resume(&mut self, id: i64, now: i64) -> Result<bool> {
        self.task_update(id, "queued", None, Some("resumed"), now)
    }

    /// A process that dies while a task is running cannot know whether the
    /// work happened. Move every running row to `unknown` before any resume.
    pub fn task_recover(&mut self, now: i64) -> Result<usize> {
        let ids: Vec<i64> = self
            .0
            .prepare("select id from tasks where status='running' order by id")?
            .query_map([], |r| r.get(0))?
            .collect::<rusqlite::Result<_>>()?;
        let mut changed = 0;
        for id in ids {
            if self.task_update(id, "unknown", None, Some("restart: outcome unknown"), now)? {
                changed += 1;
            }
        }
        Ok(changed)
    }

    /// Configure priority, dependencies and retry budget for an existing task.
    pub fn task_configure(
        &mut self,
        id: i64,
        priority: Option<i64>,
        depends_on: Option<Option<&str>>,
        max_retries: Option<i64>,
        now: i64,
    ) -> Result<bool> {
        if id <= 0 {
            return Err(Error::Invalid);
        }
        if self.task(id)?.is_none() {
            return Ok(false);
        }
        if let Some(p) = priority {
            if !(0..=1000).contains(&p) {
                return Err(Error::Invalid);
            }
        }
        if let Some(Some(d)) = depends_on {
            if d.trim().is_empty()
                || d.len() > 256
                || d.split(',')
                    .any(|p| p.trim().parse::<i64>().map_or(true, |v| v <= 0))
            {
                return Err(Error::Invalid);
            }
        }
        if let Some(m) = max_retries {
            if !(0..=10).contains(&m) {
                return Err(Error::Invalid);
            }
        }
        // Apply each provided field with its own statement.
        if let Some(p) = priority {
            self.0.execute(
                "update tasks set priority=?, updated_at=? where id=?",
                params![p, now, id],
            )?;
        }
        if let Some(dep) = depends_on {
            self.0.execute(
                "update tasks set depends_on=?, updated_at=? where id=?",
                params![dep, now, id],
            )?;
        }
        if let Some(m) = max_retries {
            self.0.execute(
                "update tasks set max_retries=?, updated_at=? where id=?",
                params![m, now, id],
            )?;
        }
        Ok(true)
    }

    /// True when all dependency task ids are done (or there are none).
    pub fn task_dependencies_done(&self, task: &Task) -> bool {
        let Some(dep) = &task.depends_on else {
            return true;
        };
        if dep.trim().is_empty() {
            return true;
        }
        for part in dep.split(',') {
            let id: i64 = match part.trim().parse() {
                Ok(v) => v,
                Err(_) => return false,
            };
            match self.task(id) {
                Ok(Some(t)) if t.status == "done" => {}
                _ => return false,
            }
        }
        true
    }

    /// True when the task has no approval digest, or when its current kind,
    /// title and payload still match the exact arguments the owner approved.
    pub fn task_approved_exact(&self, task: &Task) -> bool {
        match &task.approval_digest {
            None => true,
            Some(d) => *d == approval_digest(&task.kind, &task.title, task.payload.as_deref()),
        }
    }

    /// Save a bounded progress checkpoint for a long-running task. Finished
    /// tasks cannot be changed. The checkpoint is checked for vault bytes.
    pub fn task_checkpoint(&mut self, id: i64, text_value: Option<&str>, now: i64) -> Result<bool> {
        if id <= 0 {
            return Err(Error::Invalid);
        }
        if let Some(t) = text_value {
            text(t)?;
            if self.contains_secret(t)? {
                return Err(Error::Invalid);
            }
        }
        let Some(current) = self.task(id)? else {
            return Ok(false);
        };
        if matches!(current.status.as_str(), "done" | "failed" | "cancelled") {
            return Ok(false);
        }
        let tx = self
            .0
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        // Only a task that is still in the state we checked accepts a new
        // checkpoint; a cancel or completion that raced this call wins.
        let changed = tx.execute(
            "update tasks set checkpoint=?, updated_at=? where id=? and status=?",
            params![text_value, now, id, current.status],
        )?;
        if changed == 0 {
            return Ok(false);
        }
        tx.execute(
            "insert into task_events(task_id,ts,status,note) values(?,?,?,?)",
            params![id, now, current.status.as_str(), "checkpoint saved"],
        )?;
        tx.commit()?;
        Ok(true)
    }

    /// Requeue a failed task when it still has retry budget. `next_retry_at`
    /// holds the backoff deadline; the scheduler skips it until then.
    pub fn task_retry(&mut self, id: i64, now: i64, next_retry_at: i64) -> Result<bool> {
        if id <= 0 {
            return Err(Error::Invalid);
        }
        let current = self.task(id)?.ok_or(Error::Invalid)?;
        if current.status != "failed" || current.retries >= current.max_retries {
            return Ok(false);
        }
        let tx = self
            .0
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let changed = tx.execute(
            "update tasks set status='queued', retries=retries+1, next_retry_at=?, next_action=?, updated_at=? where id=? and status='failed' and retries<max_retries",
            params![next_retry_at, "retry scheduled", now, id],
        )?;
        if changed == 1 {
            tx.execute(
                "insert into task_events(task_id,ts,status,note) values(?,?,?,?)",
                params![id, now, "queued", "retry scheduled"],
            )?;
        }
        tx.commit()?;
        Ok(changed == 1)
    }

    /// Like task_open but only retries that are due at `now`.
    pub fn task_open_ready(&self, now: i64, limit: i64) -> Result<Vec<Task>> {
        if !(1..=100).contains(&limit) {
            return Err(Error::Invalid);
        }
        let mut stmt = self.0.prepare(&format!(
            "select {COLUMNS} from tasks where status in ('queued','unknown','running') order by priority desc, id limit ?"
        ))?;
        let all = stmt
            .query_map([limit * 4], row)?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        let mut out = Vec::new();
        for t in all {
            if out.len() >= limit as usize {
                break;
            }
            if !self.task_dependencies_done(&t) {
                continue;
            }
            if let Some(due) = t.next_retry_at {
                if due > now {
                    continue;
                }
            }
            out.push(t);
        }
        Ok(out)
    }

    /// Backwards-compatible wrapper.
    pub fn task_open(&self, limit: i64) -> Result<Vec<Task>> {
        self.task_open_ready(i64::MAX, limit)
    }

    /// Bound the table on a small phone. Delete finished tasks older than
    /// `keep_days`, then keep only the newest `max_rows` finished tasks. Open
    /// work is never removed. Returns the number of rows deleted.
    pub fn task_prune(&mut self, now: i64, keep_days: i64, max_rows: i64) -> Result<usize> {
        if !(1..=3650).contains(&keep_days) || !(1..=100_000).contains(&max_rows) {
            return Err(Error::Invalid);
        }
        let cutoff = now.saturating_sub(keep_days.saturating_mul(86_400));
        let tx = self
            .0
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let old = tx.execute(
            "delete from tasks where status in ('done','failed','cancelled') and updated_at < ?",
            [cutoff],
        )?;
        let over = tx.execute(
            "delete from tasks where id in (select id from tasks where status in ('done','failed','cancelled') order by id desc limit -1 offset ?)",
            [max_rows],
        )?;
        tx.commit()?;
        Ok(old + over)
    }

    /// The recorded history of one task, oldest first.
    pub fn task_events(&self, id: i64) -> Result<Vec<String>> {
        if id <= 0 {
            return Err(Error::Invalid);
        }
        let mut stmt = self.0.prepare(
            "select ts||' '||status||coalesce(' '||note,'') from task_events where task_id=? order by id",
        )?;
        let out = stmt
            .query_map([id], |r| r.get::<_, String>(0))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(out)
    }
}
