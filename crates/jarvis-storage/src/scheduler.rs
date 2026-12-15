use super::{time::next_run, Error, Result, Store};
use jarvis_core::Clock;
use jiff::tz::TimeZone;
use rusqlite::{params, OptionalExtension, TransactionBehavior};

/// Single dispatcher. Sinks must bound I/O and deduplicate keys even after lost acknowledgements.
pub trait Delivery {
    fn online(&self) -> bool;
    fn send(&mut self, key: &str, channel: &str, body: &str) -> bool;
}

const NEXT: &str = "select id,due,0 as recurring from reminders where state='pending'
union all select id,next_due,1 from schedules where enabled=1
order by due,recurring,id limit 1";

fn wall(clock: &impl Clock) -> Result<i64> {
    clock.unix_seconds().ok_or(Error::Unavailable)
}

impl Store {
    fn fire(&mut self, now: i64, boot: i64, online: bool, tts: bool) -> Result<bool> {
        let tx = self
            .0
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let Some((id, due, recurring)) = tx
            .query_row(NEXT, [], |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, i64>(1)?,
                    r.get::<_, bool>(2)?,
                ))
            })
            .optional()?
        else {
            return Ok(false);
        };
        if due > now {
            return Ok(false);
        }
        let mut body: String = if recurring {
            let (text, cron, tz): (String, String, String) =
                tx.query_row("select text,cron,tz from schedules where id=?", [id], |r| {
                    Ok((r.get(0)?, r.get(1)?, r.get(2)?))
                })?;
            let next = TimeZone::get(&tz)
                .ok()
                .and_then(|z| next_run(&cron, due, &z).ok());
            let Some(next) = next else {
                // Quarantine invalid persisted rules without blocking other reminders.
                tx.execute("update schedules set enabled=0 where id=?", [id])?;
                tx.commit()?;
                return Ok(true);
            };
            tx.execute(
                "update schedules set next_due=?,last_fired=? where id=?",
                params![next, due, id],
            )?;
            text
        } else {
            tx.query_row(
                "update reminders set state='fired',fired_at=? where id=? returning text",
                [now, id],
                |r| r.get(0),
            )?
        };
        if due < boot {
            body.insert_str(0, "[missed] ")
        }
        if super::contains_secret(&tx, body.as_bytes())? {
            tx.commit()?;
            return Ok(true);
        }
        for (channel, enabled) in [("notification", true), ("telegram", online), ("tts", tts)] {
            if enabled {
                let kind = if recurring { "schedule" } else { "reminder" };
                let key = format!("{kind}:{id}:{due}:{channel}");
                tx.execute(
                    "insert into outbox(idem,channel,body) values(?,?,?)",
                    params![key, channel, body],
                )?;
            }
        }
        tx.commit()?;
        Ok(true)
    }

    pub fn tick(
        &mut self,
        clock: &impl Clock,
        sink: &mut impl Delivery,
        boot: bool,
        tts: bool,
    ) -> Result<()> {
        let now = wall(clock)?;
        self.dispatch(now, if boot { now } else { i64::MIN }, sink, tts)
    }

    fn dispatch(&mut self, now: i64, boot: i64, sink: &mut impl Delivery, tts: bool) -> Result<()> {
        let online = sink.online();
        for _ in 0..16 {
            if !self.fire(now, boot, online, tts)? {
                break;
            }
        }
        for _ in 0..48 {
            let pending = self
                .0
                .query_row(
                    "select id,idem,channel,body,attempts from outbox
                 where state='queued' and next_try<=? order by id limit 1",
                    [now],
                    |r| {
                        Ok((
                            r.get::<_, i64>(0)?,
                            r.get::<_, String>(1)?,
                            r.get::<_, String>(2)?,
                            r.get::<_, String>(3)?,
                            r.get::<_, i64>(4)?,
                        ))
                    },
                )
                .optional()?;
            let Some((id, key, channel, body, attempts)) = pending else {
                break;
            };
            if self.contains_secret(&body)?
                || self.contains_secret(&key)?
                || self.contains_secret(&channel)?
            {
                self.0
                    .execute("update outbox set state='blocked' where id=?", [id])?;
                continue;
            }
            let sent = (channel != "telegram" || online) && sink.send(&key, &channel, &body);
            let delay = (5i64 << attempts.clamp(0, 10)).min(3600);
            self.0.execute(
                "update outbox set attempts=attempts+1,state=?,next_try=? where id=?",
                params![
                    if sent { "sent" } else { "queued" },
                    now.saturating_add(delay),
                    id
                ],
            )?;
        }
        Ok(())
    }

    pub fn run_scheduler(
        &mut self,
        clock: &impl Clock,
        sink: &mut impl Delivery,
        tts: bool,
        mut running: impl FnMut() -> bool,
    ) -> Result<()> {
        let boot = wall(clock)?;
        while running() {
            self.dispatch(wall(clock)?, boot, sink, tts)?;
            let due: Option<i64> = self.0.query_row(NEXT, [], |r| r.get(1)).optional()?;
            let retry: Option<i64> = self.0.query_row(
                "select min(next_try) from outbox where state='queued'",
                [],
                |r| r.get(0),
            )?;
            let now = wall(clock)?;
            let seconds = due
                .into_iter()
                .chain(retry)
                .min()
                .map_or(30, |t| t.saturating_sub(now).clamp(0, 30));
            if seconds > 0 {
                clock.sleep_ms(seconds as u64 * 1000)
            }
        }
        Ok(())
    }
}
