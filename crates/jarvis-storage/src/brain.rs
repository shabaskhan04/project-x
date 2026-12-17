use super::*;
pub enum Listing {
    Facts,
    Labels,
    Reminders,
    Schedules,
    Jobs,
    Questions,
    Nodes,
    Tasks,
}
impl Store {
    /// Keep the comparison inside SQLite. Never materialize vault bytes in prompt code.
    pub fn contains_secret(&self, text: &str) -> Result<bool> {
        super::contains_secret(&self.0, text.as_bytes())
    }
    pub fn listing(&self, kind: Listing) -> Result<Vec<String>> {
        let query=match kind{
            Listing::Facts=>"select subject||' '||key||': '||value from facts where deleted=0 and superseded_by is null",
            Listing::Labels=>"select label from vault where deleted=0",
            Listing::Reminders=>"select id||' '||text from reminders where state='pending'",
            Listing::Schedules=>"select id||' '||text from schedules where enabled=1",
            Listing::Questions=>"select id||' '||substr(payload,1,160) from jobs where kind='cloud_qa' and state='queued'",
            Listing::Jobs=>"select id||' '||kind||' '||state from jobs",
            Listing::Nodes=>"select coalesce(name,id) from nodes",
            Listing::Tasks=>"select id||' '||status||' '||kind||' '||title from tasks",
        };
        let mut stmt = self.0.prepare(&format!("{query} order by id limit 20"))?;
        let mut out = vec![];
        let mut bytes = 0;
        for row in stmt.query_map([], |r| r.get::<_, String>(0))? {
            let s = row?;
            bytes += s.len();
            if bytes > 8192 {
                return Err(Error::TooLarge);
            }
            out.push(s);
        }
        Ok(out)
    }
    pub fn cancel(&self, id: i64, recurring: bool) -> Result<bool> {
        let sql = if recurring {
            "update schedules set enabled=0 where id=? and enabled=1"
        } else {
            "update reminders set state='cancelled' where id=? and state='pending'"
        };
        Ok(self.0.execute(sql, [id])? == 1)
    }
    pub fn queue_question(&self, text: &str, ts: i64) -> Result<()> {
        if self
            .queue_cloud_question(text, ts, "api", None, 7 * 86400, "legacy")
            .is_err()
        {
            return Err(Error::Invalid);
        }
        Ok(())
    }
}

impl Store {
    pub fn recent_memory(&self) -> Result<Vec<String>> {
        let mut stmt = self.0.prepare(
            "SELECT substr(text,1,512) FROM chunks WHERE deleted=0 ORDER BY id DESC LIMIT 10",
        )?;
        let rows = stmt
            .query_map([], |r| r.get(0))?
            .collect::<rusqlite::Result<_>>()?;
        Ok(rows)
    }
}
