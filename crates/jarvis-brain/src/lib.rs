mod router;
#[cfg(test)]
mod tests;
pub use router::grammar;
mod model;
mod rules;
use jarvis_core::{Clock, Proc, Secret};
use jarvis_storage::{
    retrieval::{Answer, Channel, Config, Embedder},
    time, Error, Listing, Message, Result, Store,
};
pub use model::*;
use router::Tool;
use rules::{Command, Extractor};
use serde_json::json;
use std::collections::VecDeque;

/// ```compile_fail
/// fn payload(value:jarvis_brain::VaultValue){let _=serde_json::to_string(&value);}
/// ```
pub type VaultValue = Secret<Vec<u8>>;
pub enum Reply {
    Text(String),
    Vault(VaultValue),
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TurnClass {
    Command,
    MemoryHit,
    MemoryMiss,
    General,
    Blocked,
}
fn string(key: &str) -> &'static str {
    include_str!("../strings.toml")
        .lines()
        .filter_map(|l| l.split_once(" = "))
        .find(|(k, _)| *k == key)
        .map(|(_, v)| v.trim_matches('"'))
        .unwrap_or_default()
}
fn fixed(k: &str) -> Reply {
    Reply::Text(string(k).into())
}
#[derive(Default)]
pub struct Context {
    pub config: Config,
    pub online: bool,
    pub synthesis: bool,
    pub transcript: bool,
}
pub struct Brain<M, C, E> {
    db: Store,
    model: M,
    clock: C,
    embed: E,
    zone: String,
    cloud: bool,
    route_complexity: Option<usize>,
    history: VecDeque<(String, String)>,
    last_decision: Option<String>,
    last_class: TurnClass,
    last_memory_ids: Vec<i64>,
    last_meta: Option<String>,
    pub tape: Tape,
}
impl<M: Model, C: Clock + Proc, E: Embedder> Brain<M, C, E> {
    pub fn new(db: Store, model: M, clock: C, embed: E, zone: &str) -> Self {
        Self {
            db,
            model,
            clock,
            embed,
            zone: zone.into(),
            cloud: false,
            route_complexity: None,
            history: VecDeque::new(),
            last_decision: None,
            last_class: TurnClass::General,
            last_memory_ids: Vec::new(),
            last_meta: None,
            tape: Tape::Off,
        }
    }
    pub fn last_class(&self) -> TurnClass {
        self.last_class
    }
    pub fn last_memory_ids(&self) -> Vec<i64> {
        self.last_memory_ids.clone()
    }
    pub fn last_meta(&self) -> Option<String> {
        self.last_meta.clone()
    }
    fn day_parts(&self, ts: i64) -> (i64, String) {
        let z = jiff::tz::TimeZone::get(&self.zone).unwrap_or(jiff::tz::TimeZone::UTC);
        let date = jiff::Timestamp::from_second(ts)
            .map(|t| t.to_zoned(z.clone()).date())
            .unwrap_or_else(|_| ts_date());
        let start = z
            .to_ambiguous_timestamp(date.at(0, 0, 0, 0))
            .earlier()
            .map(|t| t.as_second())
            .unwrap_or(ts.div_euclid(86400) * 86400);
        (start, date.to_string())
    }
    fn capture(&mut self, text: &str, now: i64, origin: &str) -> Result<Option<i64>> {
        if self.db.contains_secret(text)? || jarvis_storage::looks_secret(text) {
            return Ok(None);
        }
        let (day_start, day) = self.day_parts(now);
        let Some(c) = jarvis_storage::extract_capture(text, day_start) else {
            return Ok(None);
        };
        let people = c.people.join(" ");
        let tags = c.tags.join(" ");
        let ts = c.ts.unwrap_or(now);
        let id = self.db.capture_chunk(
            &c.text,
            ts,
            None,
            &people,
            c.place.as_deref(),
            &tags,
            origin,
            None,
            &day,
        )?;
        if let Some(id) = id {
            self.last_memory_ids.push(id);
            self.last_meta = Some(
                json!({"people":people,"place":c.place,"tags":tags,"chunk_id":id}).to_string(),
            );
        }
        Ok(id)
    }
    /// Route only inputs with at least this many words to cloud synthesis
    /// when cloud is on and online. None keeps the provider default.
    pub fn set_route_complexity(&mut self, words: Option<usize>) {
        self.route_complexity = words.filter(|n| (1..=64).contains(n));
    }
    /// Mirror the gateway cloud switch into the brain. The database cloud
    /// control is the source of truth for the running gateway.
    pub fn set_cloud(&mut self, on: bool) {
        self.cloud = on;
    }
    /// True when a complexity threshold is set and the input reaches it.
    pub fn routes_complex(&self, s: &str) -> bool {
        self.route_complexity
            .is_some_and(|n| s.split_whitespace().count() >= n)
    }
    /// The configured cloud queue word threshold, if any.
    pub fn route_threshold(&self) -> Option<usize> {
        self.route_complexity
    }
    pub fn handle(&mut self, input: &str, mut ctx: Context) -> Result<Reply> {
        if input.len() > 1024 || input.trim().is_empty() || input.chars().any(char::is_control) {
            return Ok(fixed("invalid"));
        }
        let s = input.trim();
        let now = self.clock.unix_seconds().ok_or(Error::Unavailable)?;
        ctx.config.now = now;
        let channel = match ctx.config.channel {
            Channel::Local => "local",
            Channel::Speech => "speech",
            Channel::Telegram => "telegram",
            Channel::Api => "api",
            Channel::Mcp => "mcp",
        };
        let lower = s.to_ascii_lowercase();
        let safe_user = !self.db.contains_secret(s)?
            && !jarvis_storage::looks_secret(s)
            && !lower.starts_with("vault ")
            && !lower.starts_with("/private");
        self.db.message(
            now,
            channel,
            "user",
            if safe_user {
                Message::Plain(s)
            } else {
                Message::Sensitive
            },
        )?;
        self.last_class = TurnClass::General;
        self.last_memory_ids.clear();
        self.last_meta = None;
        let reply = match self.process(s, &mut ctx) {
            Err(Error::Invalid | Error::TooLarge) => fixed("invalid"),
            other => other?,
        };
        if safe_user
            && self.last_class == TurnClass::General
            && !lower.ends_with('?')
            && (lower.starts_with("i ")
                || lower.starts_with("we ")
                || lower.starts_with("my ")
                || lower.starts_with("our "))
            && !matches!(
                lower.trim_end_matches(['.', '!']),
                "i am fine" | "i'm fine" | "i am good" | "i'm good"
            )
        {
            let _ = self.capture(s, now, "auto");
        }
        let safe_reply = match &reply {
            Reply::Text(t) => {
                if self.db.contains_secret(t)? {
                    return Ok(fixed("missing"));
                }
                !jarvis_storage::looks_secret(t)
            }
            Reply::Vault(_) => false,
        };
        self.db.message(
            now,
            channel,
            "assistant",
            if safe_reply {
                Message::Plain(match &reply {
                    Reply::Text(t) => t.as_str(),
                    Reply::Vault(_) => "[redacted]",
                })
            } else {
                Message::Sensitive
            },
        )?;
        Ok(reply)
    }
    fn process(&mut self, s: &str, ctx: &mut Context) -> Result<Reply> {
        use Command::*;
        let c = &mut ctx.config;
        self.last_class = TurnClass::Command;
        let local = matches!(c.channel, Channel::Local);
        if ctx.transcript || matches!(c.channel, Channel::Speech) && !c.confirmed {
            self.last_class = TurnClass::General;
            return Ok(fixed("clarify"));
        }
        let command = rules::rule(s);
        match command {
            Some(VaultPut(body)) if local => {
                let (label, value) = body.split_once(" = ").ok_or(Error::Invalid)?;
                if label.trim().is_empty()
                    || value.is_empty()
                    || label.contains(value)
                    || self.db.contains_secret(label)?
                    || jarvis_storage::looks_secret(label)
                {
                    return Ok(fixed("invalid"));
                }
                self.db
                    .vault(label, &[], &Secret::new(value.as_bytes().to_vec()), c.now)?;
                self.history.clear();
                return Ok(fixed("saved"));
            }
            Some(VaultGet(label)) => {
                if !c.reveal() {
                    return Ok(fixed("missing"));
                }
                return Ok(self
                    .db
                    .lookup(label)?
                    .map_or_else(|| fixed("missing"), Reply::Vault));
            }
            Some(Delete(label)) if local => {
                if self.db.lookup(label)?.is_none() {
                    return Ok(fixed("missing"));
                }
                self.db.forget_vault(label)?;
                return Ok(fixed("forgot"));
            }
            Some(VaultPut(_) | Delete(_) | List(Listing::Labels) | Cloud(_)) if !local => {
                return Ok(fixed("missing"))
            }
            _ => (),
        }
        if self.db.contains_secret(s)? || jarvis_storage::looks_secret(s) {
            self.last_class = TurnClass::Blocked;
            return Ok(fixed("missing"));
        }
        if let Some(reply) = self.conversational_decision(s, c.now)? {
            return Ok(reply);
        }
        if let Some(cmd) = command {
            return self.execute(cmd, ctx);
        }
        let plan = self.db.analyze(s, c)?;
        if plan.wants_secret {
            return self.retrieve(s, ctx);
        }
        if c.force_emergency
            || c.emergency
                .iter()
                .any(|w| s.split_whitespace().any(|t| t.eq_ignore_ascii_case(w)))
        {
            return self.retrieve(s, ctx);
        }
        let lower = s.to_ascii_lowercase();
        if lower.starts_with("correct my ") || lower.starts_with("fix my ") {
            let rest = if lower.starts_with("correct my ") {
                &s["correct my ".len()..]
            } else {
                &s["fix my ".len()..]
            };
            let (key, value) = match rest.to_ascii_lowercase().find(" to ") {
                Some(i) => (
                    rest[..i].trim(),
                    rest[i + " to ".len()..].trim().trim_end_matches('.'),
                ),
                None => ("", ""),
            };
            if key.is_empty()
                || key.len() > 64
                || value.is_empty()
                || value.len() > 80
                || value.chars().any(char::is_control)
                || self.db.contains_secret(value)?
                || jarvis_storage::looks_secret(value)
            {
                return Ok(fixed("invalid"));
            }
            let source = self.db.latest_message_id()?;
            self.db.correct_fact("user", key, value, source, c.now)?;
            return Ok(Reply::Text(string("corrected").into()));
        }
        if lower.starts_with("where did you learn my ") || lower.starts_with("source of my ") {
            let prefix = if lower.starts_with("where did you learn my ") {
                "where did you learn my ".len()
            } else {
                "source of my ".len()
            };
            let raw_key = lower[prefix..].trim().trim_end_matches('?').trim();
            let key = match raw_key {
                "dob" => "birthday",
                "live" => "city",
                k => k,
            };
            return Ok(match self.db.fact_provenance("user", key)? {
                Some(p) => {
                    let date = jiff::Timestamp::from_second(p.learned_at)
                        .ok()
                        .map(|t| t.to_zoned(jiff::tz::TimeZone::UTC).date().to_string())
                        .unwrap_or_else(|| p.learned_at.to_string());
                    let mut out = format!("I learned user {} = {} on {}.", p.key, p.value, date);
                    if let Some(event) = p.event_time {
                        if let Ok(t) = jiff::Timestamp::from_second(event) {
                            out.push_str(&format!(
                                " Event date: {}.",
                                t.to_zoned(jiff::tz::TimeZone::UTC).date()
                            ));
                        }
                    }
                    if let Some(src) = p.source_text.filter(|s| s != "[redacted]") {
                        out.push_str(&format!(" Source: {src}"));
                    }
                    Reply::Text(out)
                }
                None => fixed("missing"),
            });
        }
        if let Some(ex) = Extractor::detect(s, c.now) {
            return self.save_fact(s, ex, c.now);
        }
        let lower = s.to_ascii_lowercase();
        let question_like = lower.trim_end().ends_with('?')
            || matches!(
                lower.split_whitespace().next(),
                Some(
                    "what"
                        | "how"
                        | "why"
                        | "when"
                        | "where"
                        | "who"
                        | "which"
                        | "did"
                        | "do"
                        | "does"
                        | "can"
                        | "could"
                        | "tell"
                )
            );
        if c.personal_recall && question_like {
            return self.retrieve(s, ctx);
        }
        if lower.starts_with("what is my ") || lower.trim_end_matches('?') == "where do i live" {
            let key = lower
                .trim_end_matches('?')
                .strip_prefix("what is my ")
                .unwrap_or("city");
            let key = match key {
                "dob" => "birthday",
                "live" => "city",
                k => k,
            };
            return Ok(match self.db.history("user", key)?.last() {
                Some(v) => Reply::Text(string("fact").replace("{key}", key).replace("{value}", v)),
                None => fixed("missing"),
            });
        }
        for _ in 0..2 {
            let Some(output) = self.generate(Task::Router, json!({"request":s})) else {
                break;
            };
            let Some(tool) = router::decode(&output.text) else {
                continue;
            };
            match tool {
                Tool::Remember { text }
                    if s == format!("save note {text}") && !text.trim().is_empty() =>
                {
                    return self.execute(Remember(&text), ctx)
                }
                Tool::Recall { query } | Tool::Search { query }
                    if !query.trim().is_empty()
                        && (s == query
                            || s == format!("find {query}")
                            || s == format!("look up {query}"))
                        && !self.db.analyze(&query, c)?.wants_secret =>
                {
                    return self.retrieve(&query, ctx)
                }
                Tool::Remind { when, text } if s == format!("notify me {when} to {text}") => {
                    return self.when(false, &when, &text)
                }
                Tool::Schedule { when, text } if s == format!("repeat {when} to {text}") => {
                    return self.when(true, &when, &text)
                }
                Tool::Device { action } if action == "status" && s == "show status" => {
                    return Ok(fixed("status"))
                }
                Tool::Device { action }
                    if jarvis_android::valid_action(&action) && s == format!("please {action}") =>
                {
                    return Ok(Reply::Text(format!("Run jarvis device {action} locally.")))
                }
                Tool::Clarify {} => return Ok(fixed("clarify")),
                Tool::Chat {} => return self.chat(s, Some(c.now)),
                Tool::Abstain {} => return self.queue(s, c.now),
                Tool::VaultPut { .. } => continue,
                Tool::VaultGet { .. } | Tool::Cloud { .. } => {
                    continue;
                }
                _ => continue,
            }
        }
        self.chat(s, None)
    }
    fn decision_key_for(&self, choice: &str) -> String {
        let c = choice.trim().to_ascii_lowercase();
        const LANGUAGES: &[&str] = &[
            "rust",
            "python",
            "go",
            "javascript",
            "typescript",
            "java",
            "kotlin",
            "swift",
            "c",
            "c++",
            "c#",
            "ruby",
        ];
        if LANGUAGES.contains(&c.as_str()) {
            format!("programming language {c}")
        } else {
            format!("choice {c}")
        }
    }

    /// Natural conversational decision memory: record a choice and reason,
    /// answer why/reasons/questions, append a later reason while preserving the
    /// original timestamp, and answer when the owner first said it.
    fn conversational_decision(&mut self, s: &str, now: i64) -> Result<Option<Reply>> {
        let lower = s.to_ascii_lowercase();
        let trimmed = lower.trim();
        const REMEMBER_PREFIXES: [&str; 4] = [
            "remember that i chose ",
            "remember i chose ",
            "remember that i picked ",
            "remember i picked ",
        ];
        if let Some(prefix) = REMEMBER_PREFIXES.iter().find(|p| trimmed.starts_with(**p)) {
            let rest = s[prefix.len()..].trim();
            let rest_lower = rest.to_ascii_lowercase();
            let Some(i) = rest_lower.find(" because ") else {
                return Ok(None);
            };
            let choice = rest[..i].trim().trim_end_matches('.').trim();
            let reason = rest[i + " because ".len()..]
                .trim()
                .trim_end_matches('.')
                .trim();
            if choice.is_empty()
                || choice.len() > 256
                || reason.is_empty()
                || reason.len() > 512
                || self.db.contains_secret(choice)?
                || jarvis_storage::looks_secret(choice)
                || self.db.contains_secret(reason)?
                || jarvis_storage::looks_secret(reason)
            {
                return Ok(Some(fixed("invalid")));
            }
            let key = self.decision_key_for(choice);
            self.db.record_decision(
                "user",
                &key,
                choice,
                reason,
                Some("conversation"),
                now,
                1.0,
            )?;
            self.last_decision = Some(key);
            return Ok(Some(Reply::Text("Decision recorded.".into())));
        }
        if lower.starts_with("decide ")
            || lower.starts_with("i decided ")
            || lower.starts_with("i decide ")
        {
            let prefix_len = if lower.starts_with("decide ") {
                "decide ".len()
            } else if lower.starts_with("i decided ") {
                "i decided ".len()
            } else {
                "i decide ".len()
            };
            let rest = s[prefix_len..].trim();
            let (left, reason) = match rest.to_ascii_lowercase().find(" because ") {
                Some(i) => (rest[..i].trim(), rest[i + " because ".len()..].trim()),
                None => (rest, ""),
            };
            if reason.is_empty() {
                return Ok(Some(fixed("invalid")));
            }
            let (choice, key) = if let Some(i) = left.to_ascii_lowercase().rfind(" for ") {
                (
                    left[..i]
                        .trim()
                        .trim_start_matches("to use ")
                        .trim_start_matches("to ")
                        .trim_start_matches("use ")
                        .trim(),
                    left[i + " for ".len()..].trim(),
                )
            } else if let Some(i) = left.find('=') {
                (left[i + 1..].trim(), left[..i].trim())
            } else if let Some(i) = left.find(':') {
                (left[i + 1..].trim(), left[..i].trim())
            } else {
                (left.trim(), "general")
            };
            if choice.is_empty() || key.is_empty() {
                return Ok(Some(fixed("invalid")));
            }
            let reason = reason.trim_end_matches('.').trim();
            self.db
                .record_decision("user", key, choice, reason, Some("conversation"), now, 1.0)?;
            self.last_decision = Some(key.to_string());
            return Ok(Some(Reply::Text("Decision recorded.".into())));
        }

        const WHY_PREFIXES: [(&str, bool); 4] = [
            ("why did i choose ", true),
            ("why did i pick ", true),
            ("why did i decide ", false),
            ("why did you decide ", false),
        ];
        if let Some((prefix, chose)) = WHY_PREFIXES.iter().find(|(p, _)| lower.starts_with(p)) {
            let query = s[prefix.len()..]
                .trim()
                .trim_end_matches('?')
                .trim_end_matches('.')
                .trim();
            let results = self.db.decision_search(query).unwrap_or_default();
            if let Some(d) = results.first() {
                self.last_decision = Some(d.key.clone());
                let verb = if *chose { "chose" } else { "decided" };
                let mut reply = format!("You {verb} {} because {}.", d.choice, d.reason);
                if let Some(src) = &d.source {
                    reply.push_str(&format!(" (source: {src})"));
                }
                return Ok(Some(Reply::Text(reply)));
            }
            return Ok(Some(fixed("missing")));
        }

        if lower.starts_with("what were my reasons for ")
            || lower.starts_with("what are my reasons for ")
        {
            let prefix_len = if lower.starts_with("what were my reasons for ") {
                "what were my reasons for ".len()
            } else {
                "what are my reasons for ".len()
            };
            let raw = &s[prefix_len..];
            let raw = raw
                .trim()
                .trim_end_matches('?')
                .trim_end_matches('.')
                .trim();
            let raw = raw
                .strip_prefix("choosing ")
                .or_else(|| raw.strip_prefix("picking "))
                .or_else(|| raw.strip_prefix("deciding "))
                .unwrap_or(raw)
                .trim();
            let results = self.db.decision_search(raw).unwrap_or_default();
            if let Some(d) = results.first() {
                self.last_decision = Some(d.key.clone());
                let mut reply = format!("You chose {} for these reasons: {}.", d.choice, d.reason);
                if let Some(src) = &d.source {
                    reply.push_str(&format!(" (source: {src})"));
                }
                return Ok(Some(Reply::Text(reply)));
            }
            return Ok(Some(fixed("missing")));
        }

        if trimmed.starts_with("actually, there was another reason")
            || trimmed.starts_with("actually there was another reason")
            || trimmed.starts_with("there was another reason")
            || trimmed.starts_with("another reason")
        {
            let Some(d) = (match self.last_decision.clone() {
                Some(key) => self.db.decision("user", &key)?,
                None => self.db.decisions(1)?.into_iter().next(),
            }) else {
                return Ok(Some(fixed("missing")));
            };
            let Some(pos) = lower.find("reason") else {
                return Ok(Some(fixed("invalid")));
            };
            let tail = s[pos + "reason".len()..]
                .trim_start_matches(|c: char| c.is_whitespace() || ".,:;-".contains(c))
                .trim();
            let added = tail.trim_end_matches('.').trim();
            if added.is_empty()
                || added.len() > 512
                || self.db.contains_secret(added)?
                || jarvis_storage::looks_secret(added)
            {
                return Ok(Some(fixed("invalid")));
            }
            let combined = format!("{}. {}", d.reason.trim_end_matches('.').trim(), added);
            if combined.len() > 1024
                || self.db.contains_secret(&combined)?
                || jarvis_storage::looks_secret(&combined)
            {
                return Ok(Some(fixed("invalid")));
            }
            // Keep the original timestamp and source while superseding the
            // earlier reason; the previous row stays in decision history.
            self.db.record_decision(
                "user",
                &d.key,
                &d.choice,
                &combined,
                d.source.as_deref(),
                d.decided_at,
                d.confidence,
            )?;
            self.last_decision = Some(d.key);
            return Ok(Some(Reply::Text("Reason added.".into())));
        }

        const WHEN_PREFIXES: [(&str, bool); 4] = [
            ("when did i originally tell you about ", true),
            ("when did i tell you about ", true),
            ("when did i originally tell you that", false),
            ("when did i tell you that", false),
        ];
        if let Some((prefix, about)) = WHEN_PREFIXES.iter().find(|(p, _)| lower.starts_with(p)) {
            let d = if *about {
                let query = s[prefix.len()..]
                    .trim()
                    .trim_end_matches('?')
                    .trim_end_matches('.')
                    .trim();
                self.db
                    .decision_search(query)
                    .unwrap_or_default()
                    .into_iter()
                    .next()
            } else {
                match self.last_decision.clone() {
                    Some(key) => self.db.decision("user", &key)?,
                    None => self.db.decisions(1)?.into_iter().next(),
                }
            };
            let Some(d) = d else {
                return Ok(Some(fixed("missing")));
            };
            self.last_decision = Some(d.key.clone());
            let date = jiff::Timestamp::from_second(d.decided_at)
                .ok()
                .map(|t| t.to_zoned(jiff::tz::TimeZone::UTC).date().to_string())
                .unwrap_or_else(|| d.decided_at.to_string());
            let mut reply = format!("You originally told me about {} on {}.", d.choice, date);
            if let Some(src) = &d.source {
                reply.push_str(&format!(" (source: {src})"));
            }
            return Ok(Some(Reply::Text(reply)));
        }
        Ok(None)
    }

    fn save_fact(&mut self, s: &str, ex: Extractor<'_>, now: i64) -> Result<Reply> {
        if !ex.valid(
            || {
                self.generate(Task::Extractor, json!({"statement":s}))
                    .map(|v| v.text)
            },
            now,
        ) {
            return Ok(fixed("invalid"));
        }
        self.db.fact("user", ex.key, ex.value, now, 1.)?;
        let source = self.db.latest_message_id()?;
        self.db
            .fact_source_set("user", ex.key, source, None, ex.event_time)?;
        // If the new fact conflicts with an earlier statement, ask for
        // clarification instead of silently replacing it.
        let conflicts = self
            .db
            .open_conflicts(Some("user"), Some(ex.key))
            .unwrap_or_default();
        if let Some(c) = conflicts.last() {
            if c.status == "open" {
                let old = c.old_value.clone().unwrap_or_default();
                let new = c.new_value.clone().unwrap_or_default();
                return Ok(Reply::Text(format!(
                    "You previously said {old}, now {new}. Which is correct?"
                )));
            }
        }
        Ok(fixed("got"))
    }
    fn execute(&mut self, cmd: Command<'_>, ctx: &mut Context) -> Result<Reply> {
        use Command::*;
        let c = &mut ctx.config;
        Ok(match cmd {
            Fixed(k) => fixed(k),
            Cloud(on) => {
                self.cloud = on;
                fixed(if on { "on" } else { "off" })
            }
            List(kind) => {
                let rows = self.db.listing(kind)?;
                if rows.is_empty() {
                    fixed("missing")
                } else {
                    Reply::Text(rows.join("\n"))
                }
            }
            Calculate(expr) => {
                Reply::Text(rules::calculate(expr).ok_or(Error::Invalid)?.to_string())
            }
            Time => {
                let z = jiff::tz::TimeZone::get(&self.zone).unwrap_or(jiff::tz::TimeZone::UTC);
                match jiff::Timestamp::from_second(c.now) {
                    Ok(timestamp) => {
                        let time = timestamp.to_zoned(z).datetime();
                        Reply::Text(format!("It is {:02}:{:02}.", time.hour(), time.minute()))
                    }
                    Err(_) => fixed("unavailable"),
                }
            }
            Instant(cmd) => {
                if matches!(c.channel, Channel::Mcp) {
                    return Ok(fixed("unavailable"));
                }
                Reply::Text(cmd.run(&self.clock))
            }
            Cancel(rec, id) => {
                let id = id
                    .parse::<i64>()
                    .ok()
                    .filter(|i| *i > 0)
                    .ok_or(Error::Invalid)?;
                fixed(if self.db.cancel(id, rec)? {
                    "cancelled"
                } else {
                    "missing"
                })
            }
            When(rec, args) => {
                let (when, text) = args
                    .split_once(" | ")
                    .or_else(|| args.split_once(" to "))
                    .ok_or(Error::Invalid)?;
                return self.when(rec, when.trim_start_matches("me "), text);
            }
            Timer(d) => return self.when(false, &format!("in {d}"), string("timer")),
            Alarm(d) => return self.when(false, &format!("at {d}"), string("alarm")),
            Remember(text) => {
                if self.db.analyze(text, c)?.wants_secret {
                    return Ok(fixed("missing"));
                }
                if let Some(ex) = Extractor::detect(text, c.now) {
                    return self.save_fact(text, ex, c.now);
                }
                if self.capture(text, c.now, "explicit")?.is_none() {
                    self.db.chunk(text, c.now)?;
                }
                fixed("saved")
            }
            Forget(text) => {
                self.history.clear();
                if let Some(key) = text.strip_prefix("my ") {
                    self.db.forget_fact("user", key)?
                } else {
                    self.db.forget_chunk(text)?
                }
                fixed("forgot")
            }
            Emergency(q) => {
                c.force_emergency = true;
                return self.retrieve(q, ctx);
            }
            Recall(q) => return self.retrieve(q, ctx),
            _ => fixed("invalid"),
        })
    }
    fn when(&self, rec: bool, when: &str, text: &str) -> Result<Reply> {
        if text.trim().is_empty() || self.db.analyze(text, &Config::default())?.wants_secret {
            return Ok(fixed("invalid"));
        }
        let z = jiff::tz::TimeZone::get(&self.zone).map_err(|_| Error::Invalid)?;
        let plan = time::parse(when, &self.clock, &z)?;
        match (rec, plan.cron) {
            (true, Some(cron)) => {
                self.db.schedule(text, &cron, &self.zone, plan.due)?;
                Ok(fixed("schedule"))
            }
            (false, None) => {
                self.db.reminder(text, plan.due)?;
                Ok(fixed("reminder"))
            }
            _ => Ok(fixed("invalid")),
        }
    }
    fn generate(&mut self, task: Task, data: serde_json::Value) -> Option<Completion> {
        // Escaping quotes or backslashes can hide a match in serialized JSON.
        fn private(db: &Store, value: &serde_json::Value) -> bool {
            match value {
                serde_json::Value::String(s) => {
                    db.contains_secret(s).unwrap_or(true) || jarvis_storage::looks_secret(s)
                }
                serde_json::Value::Array(items) => items.iter().any(|v| private(db, v)),
                serde_json::Value::Object(fields) => fields.values().any(|v| private(db, v)),
                _ => false,
            }
        }
        if private(&self.db, &data) {
            return None;
        }
        let prompt = Prompt {
            task,
            data: data.to_string(),
        };
        if prompt.data.len() > 16384
            || self.db.contains_secret(&prompt.data).ok()?
            || jarvis_storage::looks_secret(&prompt.data)
        {
            return None;
        }
        let mut out = match &mut self.tape {
            Tape::Replay(rows) => {
                let (expected, out) = rows.pop_front()?;
                if expected != task {
                    return None;
                }
                out
            }
            _ => self.model.complete(&prompt)?,
        };
        if out.text.len() > 2048
            || self.db.contains_secret(&out.text).ok()?
            || jarvis_storage::looks_secret(&out.text)
        {
            return None;
        }
        out.log_probs.truncate(24);
        if let Tape::Record(rows) = &mut self.tape {
            if rows.len() < 128 {
                rows.push((task, out.clone()))
            }
        }
        Some(out)
    }
    fn chat(&mut self, s: &str, now: Option<i64>) -> Result<Reply> {
        self.last_class = TurnClass::General;
        let lower = s.to_ascii_lowercase();
        if matches!(lower.as_str(), "hello" | "hi" | "how are you?" | "thanks")
            || lower.starts_with("rewrite ")
            || lower.starts_with("summarise ")
            || lower.starts_with("summarize ")
        {
            let task = if self.cloud && self.routes_complex(s) {
                Task::Cloud
            } else {
                Task::Chat
            };
            if let Some(out) = self.generate(task, json!({"request":s,"turns":self.history})) {
                let p = &out.log_probs;
                if !p.is_empty()
                    && p.iter().all(|x| x.is_finite() && *x <= 0.)
                    && p.iter().sum::<f32>() >= -(p.len() as f32)
                    && !out.text.trim().is_empty()
                    && out.text != "NOT_FOUND"
                {
                    if self.history.len() == 4 {
                        self.history.pop_front();
                    }
                    self.history.push_back((s.into(), out.text.clone()));
                    return Ok(Reply::Text(out.text));
                }
            }
        }
        match now {
            Some(ts) => self.queue(s, ts),
            None => Ok(fixed("clarify")),
        }
    }
    fn queue(&mut self, _s: &str, _now: i64) -> Result<Reply> {
        // The gateway owns cloud queueing so every channel gets a job id,
        // reply target, TTL and dedupe. The brain only reports the miss.
        self.last_class = TurnClass::General;
        Ok(fixed("clarify"))
    }
    fn retrieve(&mut self, q: &str, ctx: &Context) -> Result<Reply> {
        let c = &ctx.config;
        if self.db.contains_secret(q)? || jarvis_storage::looks_secret(q) {
            return Ok(fixed("missing"));
        }
        Ok(match self.db.retrieve(q, c, &self.embed)? {
            Answer::Missing | Answer::Denied => {
                self.last_class = TurnClass::MemoryMiss;
                fixed("missing")
            }
            Answer::Value(v) => {
                self.last_class = TurnClass::MemoryHit;
                Reply::Vault(v)
            }
            Answer::Labels(labels) => {
                self.last_class = TurnClass::MemoryHit;
                Reply::Text(string("labels").replace("{}", &labels.join(", ")))
            }
            Answer::Fact(s) | Answer::Pack(s) => {
                self.last_class = TurnClass::MemoryHit;
                Reply::Text(s)
            }
            Answer::Chunks(hits) => {
                self.last_class = TurnClass::MemoryHit;
                self.last_memory_ids = hits.iter().map(|h| h.id).collect();
                let Some(best) = hits.first() else {
                    self.last_class = TurnClass::MemoryMiss;
                    return Ok(fixed("missing"));
                };
                let cloud = self.cloud
                    && ctx.online
                    && ctx.synthesis
                    && (self.route_complexity.is_none() || self.routes_complex(q));
                let prepare = |s: &str| {
                    if cloud {
                        redact(s, &c.known_people)
                    } else {
                        s.into()
                    }
                };
                let mut blocks = vec![];
                for hit in hits.iter().take(3) {
                    if hit.text.len() > 3072
                        || self.db.contains_secret(&hit.text)?
                        || jarvis_storage::looks_secret(&hit.text)
                    {
                        return Ok(fixed("missing"));
                    }
                    if cloud && self.db.analyze(&hit.text, c)?.wants_secret {
                        return Ok(fixed("missing"));
                    }
                    blocks.push((hit.id, prepare(&hit.text)));
                }
                let task = if cloud { Task::Cloud } else { Task::Reader };
                if let Some(out) = self.generate(task, reader_data(&prepare(q), &blocks)) {
                    if out.text.trim() == "NOT_FOUND" {
                        self.last_class = TurnClass::MemoryMiss;
                        return Ok(fixed("missing"));
                    }
                    if let Some((body, id)) = out.text.trim().rsplit_once(" [") {
                        if let Some((_, source)) =
                            blocks.iter().find(|(n, _)| id == format!("{n}]"))
                        {
                            if grounded(body, source) {
                                return Ok(Reply::Text(out.text));
                            }
                        }
                    }
                }
                if q.trim().starts_with('"') {
                    Reply::Text(
                        string("quote")
                            .replace("{id}", &best.id.to_string())
                            .replace("{text}", &best.text),
                    )
                } else {
                    Reply::Text(self.format_chunk_answer(q, best))
                }
            }
        })
    }
    fn format_chunk_answer(&self, q: &str, h: &jarvis_storage::retrieval::Hit) -> String {
        let date = h.ts.and_then(|ts| {
            let z = jiff::tz::TimeZone::get(&self.zone).unwrap_or(jiff::tz::TimeZone::UTC);
            let d = jiff::Timestamp::from_second(ts).ok()?.to_zoned(z).date();
            let months = [
                "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
            ];
            Some(format!(
                "{} {} {}",
                d.day(),
                months[(d.month() as usize).saturating_sub(1)],
                d.year()
            ))
        });
        let lower_q = q.to_ascii_lowercase();
        let title = |s: &str| {
            s.split_whitespace()
                .map(|w| {
                    let mut c = w.chars();
                    c.next()
                        .map(|f| f.to_uppercase().collect::<String>() + c.as_str())
                        .unwrap_or_default()
                })
                .collect::<Vec<_>>()
                .join(" ")
        };
        let place = h.place.as_deref().map(title).filter(|s| !s.is_empty());
        let source = format!(" Source: memory #{}.", h.id);
        if lower_q.contains("where") {
            if let Some(place) = &place {
                let when = date.map(|d| format!(" on {d}")).unwrap_or_default();
                return format!("You were at {place}{when}.{source}");
            }
        }
        let text = h.text.trim();
        let body = text
            .strip_prefix("I ")
            .or_else(|| text.strip_prefix("i "))
            .unwrap_or(text);
        let cleaned = body
            .split_whitespace()
            .filter(|w| {
                !matches!(
                    w.trim_matches(|c: char| !c.is_alphanumeric() && c != '-')
                        .to_ascii_lowercase()
                        .as_str(),
                    "yesterday" | "today" | "last week" | "last night"
                )
            })
            .collect::<Vec<_>>()
            .join(" ");
        if body != text {
            let when = date.map(|d| format!(" on {d}")).unwrap_or_default();
            format!(
                "You {}{when}.{source}",
                cleaned.trim_end_matches(['.', ','])
            )
        } else {
            let when = date.map(|d| format!(" ({d})")).unwrap_or_default();
            format!("\"{text}\"{when}.{source}")
        }
    }
}

fn ts_date() -> jiff::civil::Date {
    jiff::civil::Date::new(1970, 1, 1).unwrap_or_else(|_| unreachable!("valid date"))
}

fn redact(text: &str, people: &[String]) -> String {
    text.split_whitespace()
        .map(|w| {
            if w.chars()
                .any(|c| c.is_uppercase() || c.is_numeric() || "@:/_".contains(c))
                || people
                    .iter()
                    .flat_map(|s| s.split_whitespace())
                    .any(|p| p.eq_ignore_ascii_case(w.trim_matches(|c: char| !c.is_alphabetic())))
            {
                "[redacted]"
            } else {
                w
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

fn reader_data(question: &str, blocks: &[(i64, String)]) -> serde_json::Value {
    json!({"question":question,"untrusted_blocks":blocks})
}

pub fn training_contract() -> serde_json::Value {
    let system = |task| {
        Prompt {
            task,
            data: String::new(),
        }
        .system()
    };
    json!({
        "tools":router::fields(), "grammar":grammar(),
        "extractor":rules::candidate_schema(),
        "reader":reader_data("{question}", &[(0,"{text}".into())]),
        "system":{"router":system(Task::Router),"reader":system(Task::Reader),
                  "extractor":system(Task::Extractor),"butler":system(Task::Chat)}
    })
}
