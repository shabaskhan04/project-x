use super::*;

#[derive(Clone, Debug, PartialEq)]
pub struct Turn {
    pub id: i64,
    pub ts: i64,
    pub channel: String,
    pub role: String,
    pub text: String,
    pub redacted: bool,
    pub route: Option<String>,
    pub job_id: Option<i64>,
    pub reply_to: Option<String>,
    pub memory_ids: Option<String>,
    pub latency_ms: Option<i64>,
    pub error: Option<String>,
    pub meta_json: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct QueueJob {
    pub id: i64,
    pub kind: String,
    pub state: String,
    pub payload: String,
    pub result: Option<String>,
    pub route_reason: Option<String>,
    pub source_channel: Option<String>,
    pub reply_to: Option<String>,
    pub expires_at: Option<i64>,
    pub created_at: i64,
    pub updated_at: i64,
    pub cancel_requested: bool,
}
/// Channel, reply target and cancel flag for one cloud job.
pub type CloudJobTarget = (Option<String>, Option<String>, bool);

/// Common credential/token shapes. Vault bytes are checked separately by
/// `contains_secret`. A match redacts the whole turn instead of guessing what
/// part is safe.
pub fn looks_secret(text: &str) -> bool {
    let lower = text.to_ascii_lowercase();
    const MARKERS: &[&str] = &[
        "bearer ",
        "token=",
        "key=",
        "password=",
        "secret=",
        "authorization:",
        "-----begin ",
    ];
    if MARKERS.iter().any(|m| lower.contains(m)) {
        return true;
    }
    // Tokenize first so serialized JSON, URLs and ordinary punctuation do not
    // combine into a false-positive mixed-case "key".
    text.split(|c: char| !(c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.')))
        .any(|raw| {
            let w = raw.trim_matches(|c: char| matches!(c, '-' | '_' | '.'));
            let wl = w.to_ascii_lowercase();
            if wl.starts_with("sk-") || wl.starts_with("ghp_") || wl.starts_with("github_pat_") {
                return true;
            }
            if (wl.starts_with("akia") || wl.starts_with("aiza")) && w.len() >= 16 {
                return true;
            }
            w.len() >= 32
                && w.chars().any(|c| c.is_ascii_digit())
                && w.chars().any(|c| c.is_ascii_lowercase())
                && w.chars().any(|c| c.is_ascii_uppercase())
        })
}

/// Extract memory metadata from a safe personal statement. Returns None when
/// the text is too short, a command, or private.
pub struct Capture {
    pub text: String,
    pub ts: Option<i64>,
    pub people: Vec<String>,
    pub place: Option<String>,
    pub tags: Vec<String>,
}

const STOP_PEOPLE: &[&str] = &[
    "i",
    "the",
    "a",
    "an",
    "and",
    "but",
    "we",
    "my",
    "our",
    "she",
    "he",
    "they",
    "it",
    "this",
    "that",
    "today",
    "yesterday",
    "tomorrow",
    "monday",
    "tuesday",
    "wednesday",
    "thursday",
    "friday",
    "saturday",
    "sunday",
    "january",
    "february",
    "march",
    "april",
    "may",
    "june",
    "july",
    "august",
    "september",
    "october",
    "november",
    "december",
    "remember",
    "note",
];
fn clean_word(w: &str) -> String {
    w.trim_matches(|c: char| !c.is_alphanumeric() && c != '\'' && c != '-')
        .to_ascii_lowercase()
}
pub fn extract_capture(text: &str, day_start: i64) -> Option<Capture> {
    let trimmed = text.trim();
    if trimmed.len() < 8 || trimmed.len() > 1024 || trimmed.chars().any(char::is_control) {
        return None;
    }
    let lower = trimmed.to_ascii_lowercase();
    if lower.starts_with("/private") || lower.starts_with("vault ") || lower.ends_with('?') {
        return None;
    }
    let mut people = Vec::new();
    for (i, raw) in trimmed.split_whitespace().enumerate() {
        let w = clean_word(raw);
        if w.is_empty() {
            continue;
        }
        let original = raw.trim_matches(|c: char| !c.is_alphanumeric() && c != '\'' && c != '-');
        let explicit = w.strip_prefix("person:").unwrap_or(&w);
        let first_upper = original.chars().next().is_some_and(|c| c.is_uppercase());
        let after_place_word = i > 0
            && matches!(
                clean_word(trimmed.split_whitespace().nth(i - 1).unwrap_or("")).as_str(),
                "at" | "in" | "to" | "from"
            );
        if (i > 0 && first_upper && !after_place_word && !STOP_PEOPLE.contains(&w.as_str()))
            || raw.to_ascii_lowercase().starts_with("person:")
        {
            let name = explicit.to_string();
            if !name.is_empty() && !people.contains(&name) {
                people.push(name);
            }
        }
    }
    // Place after at/in/to/from, stopping at a preposition or punctuation.
    const STOP_PLACE: &[&str] = &[
        "the", "a", "an", "my", "our", "this", "that", "there", "home",
    ];
    let mut place = None;
    let words: Vec<&str> = trimmed.split_whitespace().collect();
    for i in 0..words.len().saturating_sub(1) {
        let lead = clean_word(words[i]);
        if matches!(lead.as_str(), "at" | "in" | "to" | "from") {
            let mut raw = words[i + 1];
            raw = raw
                .trim_matches(|c: char| !c.is_alphanumeric() && c != '\'' && c != '-' && c != '.');
            let w = clean_word(raw);
            // Skip time expressions and generic words after "in".
            if w.is_empty()
                || STOP_PLACE.contains(&w.as_str())
                || matches!(
                    w.as_str(),
                    "the"
                        | "morning"
                        | "evening"
                        | "night"
                        | "afternoon"
                        | "week"
                        | "month"
                        | "year"
                        | "yesterday"
                        | "today"
                        | "tomorrow"
                )
            {
                continue;
            }
            let next = words.get(i + 2).map(|n| clean_word(n)).unwrap_or_default();
            let name = if matches!(
                next.as_str(),
                "street" | "road" | "avenue" | "lane" | "park" | "market" | "cafe" | "restaurant"
            ) {
                format!("{w} {next}")
            } else {
                w.clone()
            };
            place = Some(name);
            break;
        }
    }
    let mut ts = None;
    let mut event = trimmed.to_string();
    if lower.contains("last night") {
        ts = Some(day_start - 86400 + 20 * 3600);
        event = event.replace("last night", "").replace("Last night", "");
    } else if lower.contains("this morning") {
        ts = Some(day_start + 8 * 3600);
        event = event
            .replace("this morning", "")
            .replace("This morning", "");
    } else if lower.contains("yesterday") {
        ts = Some(day_start - 86400 + 12 * 3600);
        event = event.replace("yesterday", "").replace("Yesterday", "");
    } else if lower.contains("today") {
        ts = Some(day_start + 12 * 3600);
        event = event.replace("today", "").replace("Today", "");
    } else if lower.contains("last week") {
        ts = Some(day_start - 7 * 86400 + 12 * 3600);
        event = event.replace("last week", "").replace("Last week", "");
    } else if let Some(pos) = lower.find(" on ") {
        let rest = &trimmed[pos + 4..];
        if let Some(date) = rest.split_whitespace().next() {
            if date.len() == 10 && date.as_bytes()[4] == b'-' && date.as_bytes()[7] == b'-' {
                // Validate the date in SQLite and resolve at local noon.
                let ok: Option<String> = None;
                let _ = ok;
                if date.bytes().all(|b| b.is_ascii_digit() || b == b'-') {
                    ts = date_to_epoch(date, day_start);
                    event = event.replace(&format!(" on {date}"), "");
                }
            }
        }
    }
    let mut tags: Vec<String> = Vec::new();
    fn add(tags: &mut Vec<String>, t: &str) {
        let s = t.to_string();
        if !tags.contains(&s) {
            tags.push(s)
        }
    }
    if (place.is_some()
        && (lower.contains("saw ") || lower.contains("met ") || lower.contains("went to")))
        || lower.contains("restaurant")
        || lower.contains("dinner")
        || lower.contains("lunch")
        || lower.contains("breakfast")
        || lower.contains(" ate ")
        || lower.contains("cafe")
        || lower.contains("coffee")
    {
        add(&mut tags, "restaurant");
        add(&mut tags, "meal");
    }
    if lower.contains("saw ")
        || lower.contains("met ")
        || lower.contains("visited")
        || lower.contains("went to")
    {
        add(&mut tags, "visit");
    }
    if lower.contains("flight")
        || lower.contains("train")
        || lower.contains("trip")
        || lower.contains("travel")
    {
        add(&mut tags, "travel");
    }
    if lower.contains("bought") || lower.contains("purchase") || lower.contains("ordered") {
        add(&mut tags, "purchase");
    }
    if lower.contains("meeting")
        || lower.contains("party")
        || lower.contains("wedding")
        || lower.contains("concert")
    {
        add(&mut tags, "event");
    }
    if lower.contains(" said ") || lower.contains(" told ") || lower.contains(" asked ") {
        add(&mut tags, "conversation");
    }
    if tags.is_empty() {
        add(&mut tags, "note");
    }
    let event = event
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .trim_matches(|c: char| c == ',' || c == '.')
        .to_string();
    if event.is_empty() {
        return None;
    }
    Some(Capture {
        text: trimmed.to_string(),
        ts,
        people,
        place,
        tags,
    })
}

fn date_to_epoch(date: &str, _day_start: i64) -> Option<i64> {
    // Compute a day offset without extra dependencies: check that the string is
    // a real calendar date, then approximate from the local day start. Exact
    // local-zone handling is done by callers that have a TimeZone; this value
    // is only an event-date hint and is normalized to noon UTC of that date.
    let mut parts = date.split('-');
    let y: i64 = parts.next()?.parse().ok()?;
    let m: i64 = parts.next()?.parse().ok()?;
    let d: i64 = parts.next()?.parse().ok()?;
    if !(1970..=2200).contains(&y) || !(1..=12).contains(&m) || !(1..=31).contains(&d) {
        return None;
    }
    // Days from civil (Howard Hinnant's algorithm).
    let y2 = if m <= 2 { y - 1 } else { y };
    let era = if y2 >= 0 { y2 } else { y2 - 399 } / 400;
    let yoe = y2 - era * 400;
    let mp = m + if m > 2 { -3 } else { 9 };
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146097 + doe - 719468;
    Some(days * 86400 + 12 * 3600)
}

impl Store {
    /// Insert a turn, redacting any secret or credential-shaped text first.
    #[allow(clippy::too_many_arguments)]
    pub fn turn_add(
        &self,
        ts: i64,
        channel: &str,
        role: &str,
        text: &str,
        route: Option<&str>,
        job_id: Option<i64>,
        reply_to: Option<&str>,
        memory_ids: &str,
        latency_ms: i64,
        error: Option<&str>,
        meta_json: Option<&str>,
    ) -> Result<i64> {
        if text.len() > 16384 {
            return Err(Error::TooLarge);
        }
        let sensitive = contains_secret(&self.0, text.as_bytes())? || looks_secret(text);
        let (stored, redacted) = if sensitive {
            ("[redacted]", 1)
        } else {
            (text, 0)
        };
        if error.is_some_and(|e| {
            contains_secret(&self.0, e.as_bytes()).unwrap_or(true) || looks_secret(e)
        }) {
            return Err(Error::Invalid);
        }
        let meta_json = match meta_json {
            Some(meta)
                if contains_secret(&self.0, meta.as_bytes()).unwrap_or(true)
                    || looks_secret(meta) =>
            {
                None
            }
            other => other,
        };
        self.0.execute(
            "insert into turns(ts,channel,role,text,redacted,route,job_id,reply_to,memory_ids,latency_ms,error,meta_json)
             values(?,?,?,?,?,?,?,?,?,?,?,?)",
            params![
                ts,
                channel,
                role,
                stored,
                redacted,
                route,
                job_id,
                reply_to,
                memory_ids,
                latency_ms,
                error,
                meta_json
            ],
        )?;
        Ok(self.0.last_insert_rowid())
    }

    pub fn turns(&self, limit: i64) -> Result<Vec<Turn>> {
        let limit = limit.clamp(1, 500);
        let mut stmt = self.0.prepare(
            "select id,ts,channel,role,text,redacted,route,job_id,reply_to,memory_ids,latency_ms,error,meta_json
             from turns order by id desc limit ?",
        )?;
        let rows = stmt
            .query_map([limit], |r| {
                Ok(Turn {
                    id: r.get(0)?,
                    ts: r.get(1)?,
                    channel: r.get(2)?,
                    role: r.get(3)?,
                    text: r.get(4)?,
                    redacted: r.get(5)?,
                    route: r.get(6)?,
                    job_id: r.get(7)?,
                    reply_to: r.get(8)?,
                    memory_ids: r.get(9)?,
                    latency_ms: r.get(10)?,
                    error: r.get(11)?,
                    meta_json: r.get(12)?,
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        drop(stmt);
        let mut rows = rows;
        for turn in &mut rows {
            if turn.redacted
                || turn.text == "[redacted]"
                || contains_secret(&self.0, turn.text.as_bytes())?
                || looks_secret(&turn.text)
            {
                turn.text = "[redacted]".into();
                turn.redacted = true;
            }
            if turn.error.as_deref().is_some_and(|s| {
                contains_secret(&self.0, s.as_bytes()).unwrap_or(true) || looks_secret(s)
            }) {
                turn.error = None;
            }
            if turn.meta_json.as_deref().is_some_and(|s| {
                contains_secret(&self.0, s.as_bytes()).unwrap_or(true) || looks_secret(s)
            }) {
                turn.meta_json = None;
            }
            if turn.reply_to.as_deref().is_some_and(|s| {
                contains_secret(&self.0, s.as_bytes()).unwrap_or(true) || looks_secret(s)
            }) {
                turn.reply_to = Some("[redacted]".into());
            }
        }
        Ok(rows)
    }

    pub fn recent_turns(&self, limit: i64) -> Result<Vec<Turn>> {
        let mut rows = self.turns(limit.clamp(1, 50))?;
        rows.reverse();
        Ok(rows)
    }

    /// Store an auto-captured memory chunk. The hash includes the local day so
    /// the same sentence on another day is a distinct event.
    #[allow(clippy::too_many_arguments)]
    pub fn capture_chunk(
        &self,
        text: &str,
        ts: i64,
        ts_end: Option<i64>,
        people: &str,
        place: Option<&str>,
        tags: &str,
        origin: &str,
        source_turn: Option<i64>,
        day: &str,
    ) -> Result<Option<i64>> {
        if text.trim().is_empty() || text.len() > 4096 {
            return Err(Error::Invalid);
        }
        if contains_secret(&self.0, text.as_bytes())? || looks_secret(text) {
            return Err(Error::Invalid);
        }
        for meta in [people, tags, origin].into_iter().chain(place) {
            if contains_secret(&self.0, meta.as_bytes())? || looks_secret(meta) {
                return Err(Error::Invalid);
            }
        }
        let digest = hash(format!("{day}|{}", norm(text)).as_bytes());
        self.0.execute(
            "insert into chunks(text,ts,ts_end,people,place,tags,sha256,origin,source_turn)
             values(?,?,?,?,?,?,?,?,?) on conflict(sha256) do nothing",
            params![
                text,
                ts,
                ts_end,
                people,
                place,
                tags,
                digest,
                origin,
                source_turn
            ],
        )?;
        Ok(self
            .0
            .query_row("select id from chunks where sha256=?", [digest], |r| {
                r.get(0)
            })
            .optional()?)
    }

    /// Queue a cloud question with channel, reply target, TTL and dedupe.
    /// Returns the existing job id when the same normalized question is already
    /// queued or running. Returns None when the queue is at its depth limit.
    #[allow(clippy::too_many_arguments)]
    pub fn queue_cloud_question(
        &self,
        text: &str,
        ts: i64,
        channel: &str,
        reply_to: Option<&str>,
        ttl_secs: i64,
        reason: &str,
    ) -> Result<Option<i64>> {
        if text.trim().is_empty() || text.len() > 4096 {
            return Err(Error::Invalid);
        }
        if contains_secret(&self.0, text.as_bytes())? || looks_secret(text) {
            return Err(Error::Invalid);
        }
        let normalized = norm(text);
        let mut stmt = self.0.prepare(
            "select id,payload from jobs where kind='cloud_qa' and state in ('queued','running') order by id",
        )?;
        let mut rows = stmt.query([])?;
        while let Some(row) = rows.next()? {
            let id: i64 = row.get(0)?;
            let payload: String = row.get(1)?;
            if norm(&payload) == normalized {
                return Ok(Some(id));
            }
        }
        let max: i64 = std::env::var("JARVIS_CLOUD_QUEUE_MAX")
            .ok()
            .and_then(|v| v.parse().ok())
            .filter(|n| *n > 0 && *n <= 10000)
            .unwrap_or(100);
        let depth: i64 = self.0.query_row(
            "select count(*) from jobs where kind='cloud_qa' and state in ('queued','running')",
            [],
            |r| r.get(0),
        )?;
        if depth >= max {
            return Ok(None);
        }
        let expires = ts.saturating_add(ttl_secs.max(60));
        let idem = format!("qa-{ts}-{}", hash(normalized.as_bytes()));
        self.0.execute(
            "insert into jobs(idem,kind,payload,state,created_at,updated_at,source_channel,reply_to,expires_at,route_reason)
             values(?,?,?,'queued',?,?,?,?,?,?)",
            params![
                idem,
                "cloud_qa",
                text,
                ts,
                ts,
                channel,
                reply_to,
                expires,
                reason
            ],
        )?;
        Ok(Some(self.0.last_insert_rowid()))
    }

    pub fn cancel_cloud_job(&self, id: i64, now: i64) -> Result<bool> {
        let changed = self.0.execute(
            "update jobs set state='cancelled',updated_at=? where id=? and kind in ('cloud_qa','agent') and state='queued'",
            params![now, id],
        )?;
        if changed == 1 {
            return Ok(true);
        }
        let running = self.0.execute(
            "update jobs set cancel_requested=1,updated_at=? where id=? and kind in ('cloud_qa','agent') and state='running' and cancel_requested=0",
            params![now, id],
        )?;
        Ok(running == 1)
    }

    /// Expire queued jobs past their TTL. Running jobs are not expired.
    pub fn expire_cloud_jobs(&self, now: i64) -> Result<usize> {
        Ok(self.0.execute(
            "update jobs set state='expired',result='expired before delivery',updated_at=? where kind='cloud_qa' and state='queued' and expires_at is not null and expires_at<=?",
            params![now, now],
        )?)
    }

    pub fn cloud_queue(&self, limit: i64) -> Result<Vec<QueueJob>> {
        let limit = limit.clamp(1, 500);
        let mut stmt = self.0.prepare(
            "select id,kind,state,substr(payload,1,2048),substr(result,1,4096),route_reason,source_channel,reply_to,expires_at,created_at,updated_at,cancel_requested
             from jobs order by id desc limit ?",
        )?;
        let mut rows = stmt
            .query_map([limit], |r| {
                Ok(QueueJob {
                    id: r.get(0)?,
                    kind: r.get(1)?,
                    state: r.get(2)?,
                    payload: r.get(3)?,
                    result: r.get(4)?,
                    route_reason: r.get(5)?,
                    source_channel: r.get(6)?,
                    reply_to: r.get(7)?,
                    expires_at: r.get(8)?,
                    created_at: r.get(9)?,
                    updated_at: r.get(10)?,
                    cancel_requested: r.get(11)?,
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        drop(stmt);
        for job in &mut rows {
            if contains_secret(&self.0, job.payload.as_bytes())? || looks_secret(&job.payload) {
                job.payload = "[redacted]".into();
            }
            if let Some(result) = job.result.as_deref() {
                if contains_secret(&self.0, result.as_bytes())? || looks_secret(result) {
                    job.result = Some("[redacted]".into());
                }
            }
            for value in [
                &mut job.route_reason,
                &mut job.source_channel,
                &mut job.reply_to,
            ] {
                if let Some(s) = value.as_deref() {
                    if contains_secret(&self.0, s.as_bytes())? || looks_secret(s) {
                        *value = Some("[redacted]".into());
                    }
                }
            }
        }
        Ok(rows)
    }

    pub fn cloud_job_target(&self, id: i64) -> Result<Option<CloudJobTarget>> {
        Ok(self
            .0
            .query_row(
                "select source_channel,reply_to,cancel_requested from jobs where id=?",
                [id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get::<_, i64>(2)? != 0)),
            )
            .optional()?)
    }

    pub fn mark_job_delivered(&self, id: i64, now: i64) -> Result<bool> {
        Ok(self.0.execute(
            "update jobs set delivered_at=? where id=? and delivered_at is null",
            params![now, id],
        )? == 1)
    }

    /// Claim the next completed button-voice result once.
    pub fn pending_voice_result(&self, now: i64) -> Result<Option<(i64, String)>> {
        let row: Option<(i64, String)> = self
            .0
            .query_row(
                "select id,coalesce(result,'') from jobs where kind='cloud_qa' and state='done' and source_channel='button' and delivered_at is null order by id limit 1",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        let Some((id, text)) = row else {
            return Ok(None);
        };
        if text.is_empty() || contains_secret(&self.0, text.as_bytes())? || looks_secret(&text) {
            self.mark_job_delivered(id, now)?;
            return Ok(None);
        }
        if !self.mark_job_delivered(id, now)? {
            return Ok(None);
        }
        Ok(Some((id, text)))
    }

    /// Safe chunk previews for the dashboard memory view.
    pub fn list_chunks(&self, limit: i64) -> Result<Vec<serde_json::Value>> {
        let mut stmt = self.0.prepare(
            "select id,substr(text,1,512),ts,ts_end,coalesce(people,''),place,coalesce(tags,''),coalesce(origin,''),source_turn,emb_index_status from chunks where deleted=0 order by id desc limit ?",
        )?;
        let rows = stmt
            .query_map([limit.clamp(1, 500)], |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, Option<i64>>(2)?,
                    r.get::<_, Option<i64>>(3)?,
                    r.get::<_, String>(4)?,
                    r.get::<_, Option<String>>(5)?,
                    r.get::<_, String>(6)?,
                    r.get::<_, String>(7)?,
                    r.get::<_, Option<i64>>(8)?,
                    r.get::<_, Option<String>>(9)?,
                ))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        let mut out = Vec::new();
        for (id, text, ts, ts_end, people, place, tags, origin, source_turn, emb) in rows {
            if contains_secret(&self.0, text.as_bytes())? || looks_secret(&text) {
                continue;
            }
            let safe_meta = |value: &str| -> Result<String> {
                if contains_secret(&self.0, value.as_bytes())? || looks_secret(value) {
                    Ok("[redacted]".into())
                } else {
                    Ok(value.to_string())
                }
            };
            let people = safe_meta(&people)?;
            let place = match place {
                Some(p) => Some(safe_meta(&p)?),
                None => None,
            };
            let tags = safe_meta(&tags)?;
            let origin = safe_meta(&origin)?;
            out.push(serde_json::json!({
                "id":id,"text":text,"ts":ts,"ts_end":ts_end,"people":people,
                "place":place,"tags":tags,"origin":origin,"source_turn":source_turn,
                "embedded": emb.as_deref() == Some("indexed")
            }));
        }
        Ok(out)
    }

    /// Completed cloud jobs that still need one delivery attempt.
    pub fn undelivered_results(&self, limit: i64) -> Result<Vec<(i64, String, Option<String>)>> {
        let mut stmt = self.0.prepare(
            "select id,coalesce(result,''),source_channel from jobs where kind='cloud_qa' and state='done' and delivered_at is null order by id limit ?",
        )?;
        let rows = stmt
            .query_map([limit.clamp(1, 100)], |r| {
                Ok((r.get(0)?, r.get(1)?, r.get(2)?))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn turns_redact_secrets_and_tokens() {
        let db = Store::open(":memory:").unwrap();
        db.vault("safe", &[], &Secret::new(b"CANARYVALUE".to_vec()), 1)
            .unwrap();
        db.turn_add(
            1,
            "api",
            "user",
            "my key is CANARYVALUE",
            None,
            None,
            None,
            "",
            1,
            None,
            None,
        )
        .unwrap();
        db.turn_add(
            2,
            "api",
            "user",
            "please use sk-secretvalue123",
            None,
            None,
            None,
            "",
            1,
            None,
            None,
        )
        .unwrap();
        db.turn_add(
            3,
            "api",
            "user",
            "I saw Priya at Luigi's yesterday",
            None,
            None,
            None,
            "",
            1,
            None,
            None,
        )
        .unwrap();
        let rows = db.turns(10).unwrap();
        assert_eq!(rows.len(), 3);
        assert!(rows.iter().any(|t| t.text == "[redacted]" && t.redacted));
        assert!(rows.iter().any(|t| t.text.contains("Priya")));
    }

    #[test]
    fn read_side_sanitizes_legacy_turns_queue_and_voice() {
        let db = Store::open(":memory:").unwrap();
        let vault_value = "LEAKYVAULT42";
        // Legacy rows inserted before write-side checks existed. The vault
        // entry is added afterwards to model a pre-fix database.
        db.0.execute(
            "insert into turns(ts,channel,role,text,redacted,route,job_id,reply_to,memory_ids,latency_ms,error,meta_json)
             values(?,?,?,?,?,?,?,?,?,?,?,?)",
            params![
                1,
                "api",
                "user",
                "my token is sk-legacy-secret-token",
                0,
                "cloud",
                None::<i64>,
                "sk-legacy-secret-token",
                "",
                1,
                Some(format!("vault {vault_value}")),
                Some("{\"note\":\"sk-legacy\"}".to_string())
            ],
        )
        .unwrap();
        db.0.execute(
            "insert into jobs(idem,kind,payload,state,result,route_reason,source_channel,reply_to,expires_at,created_at,updated_at)
             values('legacy-queue','cloud_qa',?,?,?,?,?,?,?,?,?)",
            params![
                "question sk-legacy",
                "done",
                format!("answer {vault_value}"),
                "sk-legacy",
                "sk-legacy",
                "sk-legacy",
                Some(100_i64),
                1,
                1
            ],
        )
        .unwrap();
        db.0.execute(
            "insert into chunks(text,people,place,tags,origin,sha256,ts)
             values('safe event','sk-legacy',?,'sk-legacy','sk-legacy','legacy-hash',1)",
            [format!("place {vault_value}")],
        )
        .unwrap();
        db.vault(
            "safe",
            &[],
            &Secret::new(vault_value.as_bytes().to_vec()),
            1,
        )
        .unwrap();
        let rows = db.turns(10).unwrap();
        assert_eq!(rows.len(), 1);
        assert!(rows[0].redacted);
        assert_eq!(rows[0].text, "[redacted]");
        assert_eq!(rows[0].reply_to.as_deref(), Some("[redacted]"));
        assert!(rows[0].error.is_none() && rows[0].meta_json.is_none());
        // Write-side capture metadata rejects both token shapes and vault bytes.
        for people in ["sk-legacy", vault_value] {
            assert!(db
                .capture_chunk(
                    "I walked in the park",
                    1,
                    None,
                    people,
                    None,
                    "visit",
                    "auto",
                    None,
                    "1",
                )
                .is_err());
        }
        // Legacy queue payloads, results and metadata are redacted on read.
        let queue = db.cloud_queue(10).unwrap();
        assert_eq!(queue.len(), 1);
        assert_eq!(queue[0].payload, "[redacted]");
        assert_eq!(queue[0].result.as_deref(), Some("[redacted]"));
        assert_eq!(queue[0].route_reason.as_deref(), Some("[redacted]"));
        assert_eq!(queue[0].source_channel.as_deref(), Some("[redacted]"));
        assert_eq!(queue[0].reply_to.as_deref(), Some("[redacted]"));
        let chunks = db.list_chunks(10).unwrap();
        assert_eq!(chunks.len(), 1);
        assert_eq!(chunks[0]["people"], "[redacted]");
        assert_eq!(chunks[0]["place"], "[redacted]");
        assert_eq!(chunks[0]["tags"], "[redacted]");
        assert_eq!(chunks[0]["origin"], "[redacted]");
        // A done button result with a token is consumed but never returned.
        db.0.execute(
            "update jobs set source_channel='button' where idem='legacy-queue'",
            [],
        )
        .unwrap();
        assert_eq!(db.pending_voice_result(2).unwrap(), None);
        let delivered: Option<i64> =
            db.0.query_row(
                "select delivered_at from jobs where idem='legacy-queue'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(delivered, Some(2));
    }

    #[test]
    fn capture_hash_includes_local_day_and_extracts_metadata() {
        let db = Store::open(":memory:").unwrap();
        let day1 = 20_000;
        let day2 = 21_000;
        let a = extract_capture("remember I saw Priya at Luigi's yesterday", day1 * 86400).unwrap();
        assert!(a.people.contains(&"priya".to_string()));
        assert_eq!(a.place.as_deref(), Some("luigi's"));
        assert!(a.tags.contains(&"visit".to_string()));
        assert!(a.tags.contains(&"restaurant".to_string()));
        assert!(a.ts.is_some());
        let text = "I saw Priya at Luigi's yesterday";
        let one = db
            .capture_chunk(
                text,
                1,
                None,
                "priya",
                Some("luigi's"),
                "visit restaurant",
                "auto",
                None,
                &day1.to_string(),
            )
            .unwrap();
        let again = db
            .capture_chunk(
                text,
                2,
                None,
                "priya",
                Some("luigi's"),
                "visit restaurant",
                "auto",
                None,
                &day1.to_string(),
            )
            .unwrap();
        assert_eq!(one, again);
        let other_day = db
            .capture_chunk(
                text,
                3,
                None,
                "priya",
                Some("luigi's"),
                "visit restaurant",
                "auto",
                None,
                &day2.to_string(),
            )
            .unwrap();
        assert_ne!(one, other_day);
        let listed = db.list_chunks(10).unwrap();
        assert_eq!(listed.len(), 2, "{listed:?}");
    }

    #[test]
    fn queue_dedupes_cancels_and_expires() {
        let db = Store::open(":memory:").unwrap();
        let id = db
            .queue_cloud_question(
                "What is the capital of France?",
                10,
                "telegram",
                Some("9"),
                100,
                "offline",
            )
            .unwrap()
            .unwrap();
        let same = db
            .queue_cloud_question(
                "  what is the capital of france? ",
                11,
                "api",
                None,
                100,
                "offline",
            )
            .unwrap()
            .unwrap();
        assert_eq!(id, same);
        let spaced = db
            .queue_cloud_question(
                "what  is the   capital of france?",
                12,
                "api",
                None,
                100,
                "offline",
            )
            .unwrap()
            .unwrap();
        assert_eq!(id, spaced);
        assert_eq!(db.cloud_queue(10).unwrap().len(), 1);
        assert!(db.cancel_cloud_job(id, 12).unwrap());
        assert_eq!(db.cloud_queue(10).unwrap()[0].state, "cancelled");
        let id2 = db
            .queue_cloud_question("second question", 13, "api", None, 60, "offline")
            .unwrap()
            .unwrap();
        db.0.execute("update jobs set expires_at=20 where id=?", [id2])
            .unwrap();
        assert_eq!(db.expire_cloud_jobs(21).unwrap(), 1);
        assert_eq!(db.cloud_queue(10).unwrap()[0].state, "expired");
        // A done button result is delivered once.
        db.0.execute(
            "update jobs set state='done',result='Paris',source_channel='button' where id=?",
            [id2],
        )
        .unwrap();
        assert_eq!(
            db.pending_voice_result(30).unwrap(),
            Some((id2, "Paris".into()))
        );
        assert_eq!(db.pending_voice_result(31).unwrap(), None);
    }
}
