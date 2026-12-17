use super::*;

pub struct CloudJob {
    pub id: i64,
    pub agent: bool,
    pub payload: String,
}

pub struct ProviderHealth {
    pub provider: String,
    pub state: String,
    pub reason: String,
    pub updated_at: i64,
    pub retry_at: Option<i64>,
    pub quota_hits: i64,
}

pub struct CloudBudget {
    pub day: i64,
    pub tokens: i64,
    pub micros: i64,
}

impl Store {
    /// Last recorded provider health and quota state, if a cloud worker has run.
    pub fn provider_health(&self) -> Result<Option<ProviderHealth>> {
        let raw: Option<String> = self
            .0
            .query_row("select v from meta where k='provider_health'", [], |r| {
                r.get(0)
            })
            .optional()?;
        let Some(raw) = raw else {
            return Ok(None);
        };
        let v: serde_json::Value = serde_json::from_str(&raw).map_err(|_| Error::Invalid)?;
        Ok(Some(ProviderHealth {
            provider: v["provider"].as_str().unwrap_or("cloud").into(),
            state: v["state"].as_str().unwrap_or("unknown").into(),
            reason: v["reason"].as_str().unwrap_or("").into(),
            updated_at: v["updated_at"].as_i64().unwrap_or(0),
            retry_at: v["retry_at"].as_i64(),
            quota_hits: v["quota_hits"].as_i64().unwrap_or(0),
        }))
    }
    /// Persist a provider health or quota change. A quota hit increments the count.
    pub fn record_provider_health(
        &self,
        provider: &str,
        state: &str,
        reason: &str,
        now: i64,
        retry_at: Option<i64>,
        quota_hit: bool,
    ) -> Result<()> {
        if provider.is_empty()
            || provider.len() > 64
            || !provider
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"_.-".contains(&b))
            || !matches!(state, "ok" | "error" | "degraded" | "quota" | "budget")
        {
            return Err(Error::Invalid);
        }
        let hits = self
            .provider_health()?
            .map_or(0, |h| h.quota_hits)
            .saturating_add(i64::from(quota_hit));
        let value = serde_json::json!({
            "provider": provider,
            "state": state,
            "reason": reason.chars().take(120).collect::<String>(),
            "updated_at": now,
            "retry_at": retry_at,
            "quota_hits": hits,
        });
        self.0.execute(
            "insert into meta(k,v) values('provider_health',?) on conflict(k) do update set v=excluded.v",
            [value.to_string()],
        )?;
        Ok(())
    }
    /// Tokens and cost reserved for the current cloud budget day.
    pub fn cloud_budget(&self) -> Result<Option<CloudBudget>> {
        Ok(self
            .0
            .query_row(
                "select day,tokens,micros from cloud_budget where singleton=1",
                [],
                |r| {
                    Ok(CloudBudget {
                        day: r.get(0)?,
                        tokens: r.get(1)?,
                        micros: r.get(2)?,
                    })
                },
            )
            .optional()?)
    }
    pub fn cloud_control(&self) -> Result<(bool, Option<i64>)> {
        Ok(self
            .0
            .query_row("select enabled,approved from cloud_control", [], |r| {
                Ok((r.get(0)?, r.get(1)?))
            })?)
    }
    pub fn set_cloud(&self, enabled: bool) -> Result<()> {
        self.0.execute(
            "update cloud_control set enabled=?,approved=null",
            [enabled],
        )?;
        Ok(())
    }
    pub fn approve_cloud(&self, id: i64) -> Result<()> {
        if self.0.execute("update cloud_control set approved=?1 where enabled and exists(select 1 from jobs where id=?1 and kind in ('cloud_qa','agent') and state='queued')",[id])?!=1{return Err(Error::Invalid)}
        Ok(())
    }

    /// Reject clock rollback. A single row serializes reservations across workers.
    pub fn reserve_cloud(
        &self,
        day: i64,
        tokens: i64,
        micros: i64,
        token_cap: i64,
        cost_cap: i64,
    ) -> Result<bool> {
        if tokens <= 0 || micros <= 0 || tokens > token_cap || micros > cost_cap {
            return Ok(false);
        }
        Ok(self.0.execute(
            "insert into cloud_budget values(1,?1,?2,?3)
 on conflict(singleton) do update set day=?1,
 tokens=iif(day=?1,tokens,0)+?2,micros=iif(day=?1,micros,0)+?3
 where day<?1 or (day=?1 and tokens<=?4 and micros<=?5)",
            params![day, tokens, micros, token_cap - tokens, cost_cap - micros],
        )? == 1)
    }
    pub fn claim_cloud(&self, now: i64, id: Option<i64>) -> Result<Option<CloudJob>> {
        Ok(self.0.query_row("update jobs set state='running',updated_at=?1,attempts=attempts+1
 where id=(select id from jobs where kind in ('agent','cloud_qa') and state='queued' and cancel_requested=0 and (?2 is null or id=?2) order by id limit 1)
 returning id,kind='agent',substr(cast(payload as blob),1,4097)",params![now,id],|r|Ok(CloudJob{id:r.get(0)?,agent:r.get(1)?,payload:String::from_utf8(r.get(2)?).unwrap_or_default()})).optional()?)
    }
    pub fn cloud_result(&self, id: i64) -> Result<Option<String>> {
        let value:Option<String>=self.0.query_row("select result from jobs where id=? and state='done' and kind in ('agent','cloud_qa')",[id],|r|r.get(0)).optional()?;
        if let Some(s) = &value {
            if self.contains_secret(s)? || looks_secret(s) {
                return Err(Error::Invalid);
            }
        }
        Ok(value)
    }
    pub fn finish_cloud(&self, id: i64, now: i64, state: &str, body: &str) -> Result<()> {
        if !matches!(
            state,
            "done" | "failed" | "unknown" | "queued" | "cancelled"
        ) || body.len() > 16384
            || self.contains_secret(body)?
            || looks_secret(body)
        {
            return Err(Error::Invalid);
        }
        let tx = self.0.unchecked_transaction()?;
        if tx.execute("update jobs set state=?,result=nullif(?,''),updated_at=? where id=? and state='running' and kind in ('agent','cloud_qa')",params![state,body,now,id])?==1&&state!="queued"{
 self.enqueue(&format!("cloud-{id}"),"notification",body)?;
 }
        if state != "queued" {
            tx.execute(
                "update cloud_control set approved=null where approved=?",
                [id],
            )?;
        }
        tx.commit()?;
        Ok(())
    }
    /// Single dispatcher startup only. Never replay interrupted remote work.
    pub fn recover_cloud(&self, now: i64) -> Result<()> {
        let tx = self.0.unchecked_transaction()?;
        tx.execute("insert into outbox(idem,channel,body) select 'cloud-'||id,'notification','Cloud job '||id||' unknown' from jobs where state='running' and kind in ('cloud_qa','agent')",[])?;
        tx.execute("update jobs set state='unknown',updated_at=? where state='running' and kind in ('cloud_qa','agent')",[now])?;
        tx.commit()?;
        Ok(())
    }
}
#[test]
fn atomic_delivery() -> Result<()> {
    let db = Store::open(":memory:")?;
    db.queue_question("q", 1)?;
    db.queue_question("q", 1)?;
    let job = db.claim_cloud(1, None)?.unwrap();
    assert!(db.claim_cloud(1, None)?.is_none());
    for _ in 0..2 {
        db.finish_cloud(job.id, 1, "done", "ok")?
    }
    db.queue_question("q2", 2)?;
    db.claim_cloud(2, None)?;
    db.recover_cloud(3)?;
    db.recover_cloud(3)?;
    assert_eq!(
        db.0.query_row("select count(*) from outbox", [], |r| r.get::<_, i64>(0))?,
        2
    );
    assert!(db.claim_cloud(3, None)?.is_none());
    Ok(())
}

impl Store {
    pub fn cloud_snapshot(&self, id: i64) -> Result<String> {
        let text:String=self.0.query_row("select text from chunks where id=? and deleted=0 and length(cast(text as blob))<=2048 and instr(lower(coalesce(tags,'')),'private')=0",[id],|r|r.get(0))?;
        if self.contains_secret(&text)? || looks_secret(&text) {
            return Err(Error::Invalid);
        }
        Ok(text)
    }
    pub fn cloud_notice(&self) -> Result<Option<(String, String)>> {
        let notice:Option<(String,String)>=self.0.query_row("select idem,body from outbox where channel='notification' and state='queued' and idem glob 'cloud-[0-9]*' order by id limit 1",[],|r|Ok((r.get(0)?,r.get(1)?))).optional()?;
        if let Some((key, text)) = &notice {
            if self.contains_secret(text)? || looks_secret(text) {
                self.0.execute(
                    "update outbox set state='failed',body='' where idem=?",
                    [key],
                )?;
                return Ok(None);
            }
        }
        Ok(notice)
    }
    pub fn cloud_notified(&self, key: &str) -> Result<()> {
        self.0.execute("update outbox set state='sent' where idem=? and channel='notification' and idem glob 'cloud-[0-9]*'",[key])?;
        Ok(())
    }
}

#[test]
fn secret_results_and_notices_are_blocked() -> Result<()> {
    let db = Store::open(":memory:")?;
    db.queue_question("q", 1)?;
    db.claim_cloud(1, None)?;
    assert!(db
        .finish_cloud(1, 2, "done", "sk-legacy-secret-token")
        .is_err());
    db.finish_cloud(1, 2, "done", "safe answer")?;
    db.0.execute(
        "update jobs set result='vault secret=sk-legacy-secret-token' where id=1",
        [],
    )?;
    assert!(db.cloud_result(1).is_err());
    db.0.execute(
        "insert into outbox(idem,channel,body) values('cloud-99','notification','sk-legacy-secret-token')",
        [],
    )?;
    db.0.execute("update outbox set state='sent' where idem='cloud-1'", [])?;
    assert!(db.cloud_notice()?.is_none());
    let (state, body): (String, String) = db.0.query_row(
        "select state,body from outbox where idem='cloud-99'",
        [],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?;
    assert_eq!(state, "failed");
    assert!(body.is_empty());
    db.chunk("snapshot sk-legacy-secret-token", 1)?;
    assert!(db.cloud_snapshot(1).is_err());
    Ok(())
}

#[test]
fn upgrade_and_snapshot() -> Result<()> {
    let mut db = Store::open(":memory:")?;
    db.queue_question("before", 1)?;
    db.0.execute_batch("drop table cloud_control; drop table cloud_budget; pragma user_version=1")?;
    migrate(&mut db.0)?;
    assert_eq!(db.cloud_control()?, (false, None));
    assert!(db.claim_cloud(1, None)?.is_some());
    db.chunk("public", 1)?;
    assert!(db.cloud_snapshot(1)? == "public");
    db.0.execute("update chunks set tags='private'", [])?;
    assert!(db.cloud_snapshot(1).is_err());
    Ok(())
}
