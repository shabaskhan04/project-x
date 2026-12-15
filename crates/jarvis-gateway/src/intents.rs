//! Deterministic natural-language intent routing for the unified gateway.
//!
//! Ordinary chat requests select the same durable task pipeline as the
//! explicit API routes. The user never names internal tools or JSON. Writes
//! always wait for owner approval and keep the exact argument binding. Only
//! deterministic, bounded rules are used here; unmatched requests fall through
//! to the normal brain.
use super::*;

pub(crate) enum Intent {
    CalendarFree {
        title: String,
        date: String,
        duration: i64,
    },
    Google {
        action: &'static str,
        args: Value,
        title: String,
        write: bool,
    },
    Workflow {
        name: &'static str,
        args: Value,
        title: String,
        write: bool,
    },
    Coding {
        repo: String,
        task: String,
        title: String,
    },
    Clarify(String),
}

fn clean_phrase(s: &str, max: usize) -> String {
    s.trim()
        .trim_end_matches(['.', '?', '!'])
        .chars()
        .take(max)
        .collect()
}

fn has_word(lower: &str, word: &str) -> bool {
    lower
        .split(|c: char| !c.is_ascii_alphanumeric())
        .any(|w| w == word)
}

fn between_after<'a>(text: &'a str, lower: &str, marker: &str) -> Option<&'a str> {
    let idx = lower.find(marker)? + marker.len();
    Some(&text[idx..])
}

fn repo_from_text(text: &str) -> Option<String> {
    for token in text.split(|c: char| c.is_whitespace() || c == ',' || c == ';') {
        let token = token.trim_matches(|c: char| {
            !c.is_ascii_alphanumeric() && c != '/' && c != '-' && c != '_' && c != '.'
        });
        if let Some((owner, name)) = token.split_once('/') {
            let name = name.trim_end_matches(['.', ',', ';']);
            if !owner.is_empty()
                && !name.is_empty()
                && owner.len() + name.len() <= 120
                && owner
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))
                && name
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))
            {
                return Some(format!("{owner}/{name}"));
            }
        }
    }
    std::env::var("JARVIS_GITHUB_REPO").ok().filter(|s| {
        let mut parts = s.splitn(2, '/');
        let a = parts.next().unwrap_or_default();
        let b = parts.next().unwrap_or_default();
        !a.is_empty()
            && !b.is_empty()
            && s.len() <= 120
            && s.bytes()
                .all(|c| c.is_ascii_alphanumeric() || b"-_./".contains(&c))
    })
}

/// Parse a natural-language request into one gateway task. Returns `None` when
/// no rule applies so the ordinary brain handles the message.
pub(crate) fn parse(text: &str, ts: i64) -> Result<Option<Intent>> {
    let lower = text.to_ascii_lowercase();
    if lower.trim().is_empty() || lower.len() > 1024 || lower.starts_with("remind ") {
        return Ok(None);
    }
    // Calendar: find a free slot and prepare an approval-bound absolute block.
    if (has_word(&lower, "free") && (has_word(&lower, "hour") || has_word(&lower, "slot")))
        || lower.contains("find a free")
    {
        let when = if has_word(&lower, "tomorrow") {
            "tomorrow"
        } else if has_word(&lower, "today") {
            "today"
        } else {
            return Ok(Some(Intent::Clarify(
                "Which day should I look for a free hour? Say today or tomorrow.".into(),
            )));
        };
        let date = resolve_date(when, ts)?;
        let title = lower
            .rfind(" for ")
            .map(|i| clean_phrase(&text[i + " for ".len()..], 128))
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "Meeting".into());
        let duration = if has_word(&lower, "half") && has_word(&lower, "hour") {
            30
        } else {
            60
        };
        return Ok(Some(Intent::CalendarFree {
            title,
            date,
            duration,
        }));
    }
    // Spreadsheet update requires exact cell values; never invent them.
    if (has_word(&lower, "spreadsheet") || has_word(&lower, "sheet"))
        && (has_word(&lower, "update") || has_word(&lower, "append"))
        && !has_word(&lower, "contact")
    {
        let id = extract_field(text, &lower, "spreadsheet").or_else(|| {
            std::env::var("JARVIS_SHEETS_EXPENSES_ID")
                .ok()
                .filter(|s| !s.is_empty())
        });
        let range = extract_field(text, &lower, "range").or_else(|| {
            std::env::var("JARVIS_SHEETS_EXPENSES_RANGE")
                .ok()
                .filter(|s| !s.is_empty())
        });
        let values = lower
            .find(" values ")
            .and_then(|i| serde_json::from_str::<Value>(text[i + " values ".len()..].trim()).ok());
        let (Some(id), Some(range), Some(values)) = (id, range, values) else {
            return Ok(Some(Intent::Clarify(
                "I need the spreadsheet id, range and exact JSON values before I can prepare that update."
                    .into(),
            )));
        };
        if !id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-_".contains(&b))
        {
            return Ok(Some(Intent::Clarify(
                "That spreadsheet id is not valid.".into(),
            )));
        }
        let write = has_word(&lower, "update");
        let action = if write {
            "sheets.update"
        } else {
            "sheets.append"
        };
        return Ok(Some(Intent::Google {
            action,
            args: json!({"spreadsheet_id":id,"range":range,"values":values}),
            title: format!("Google {action}: {range}"),
            write,
        }));
    }
    // Gmail: find the latest invoice or draft a reply to the latest client email.
    if (has_word(&lower, "gmail") || has_word(&lower, "email") || has_word(&lower, "mail"))
        && has_word(&lower, "draft")
        && (has_word(&lower, "reply") || has_word(&lower, "respond"))
    {
        let query = if has_word(&lower, "client") {
            "client"
        } else {
            "in:inbox"
        };
        return Ok(Some(Intent::Google {
            action: "gmail.reply",
            args: json!({"query":query}),
            title: "Draft reply to latest email".into(),
            write: true,
        }));
    }
    if has_word(&lower, "invoice")
        && (has_word(&lower, "gmail") || has_word(&lower, "email") || has_word(&lower, "mail"))
    {
        let query = "invoice";
        return Ok(Some(Intent::Google {
            action: "gmail.search",
            args: json!({"query":query,"max_results":10}),
            title: "Find latest invoice in Gmail".into(),
            write: false,
        }));
    }
    // Google Drive: find a named document.
    if has_word(&lower, "drive") && (has_word(&lower, "find") || has_word(&lower, "search")) {
        let mut rest = between_after(text, &lower, "find ")
            .or_else(|| between_after(text, &lower, "search "))
            .unwrap_or("")
            .trim();
        let rest_lower = rest.to_ascii_lowercase();
        if let Some(i) = rest_lower.find(" in google drive") {
            rest = rest[..i].trim();
        } else if let Some(i) = rest_lower.find(" in drive") {
            rest = rest[..i].trim();
        }
        if rest.to_ascii_lowercase().starts_with("the ") {
            rest = &rest[4..];
        }
        let name = clean_phrase(rest, 200);
        if name.is_empty() {
            return Ok(Some(Intent::Clarify(
                "What file name should I search for in Google Drive?".into(),
            )));
        }
        let safe = name.replace('\'', " ");
        let query = format!("name contains '{safe}' or fullText contains '{safe}'");
        return Ok(Some(Intent::Google {
            action: "drive.search",
            args: json!({"query":query,"max_results":10}),
            title: format!("Find {name} in Google Drive"),
            write: false,
        }));
    }
    // Google Contacts: find an authorized contact.
    if has_word(&lower, "contact") && (has_word(&lower, "find") || has_word(&lower, "search")) {
        let query = if has_word(&lower, "authorized") {
            "authorized"
        } else {
            "contact"
        };
        return Ok(Some(Intent::Google {
            action: "contacts.search",
            args: json!({"query":query,"max_results":20}),
            title: "Find an authorized contact".into(),
            write: false,
        }));
    }
    // Add a task (Google Tasks) with owner approval.
    if (lower.starts_with("add a task") || lower.starts_with("add task"))
        && (has_word(&lower, "client") || has_word(&lower, "follow") || has_word(&lower, "google"))
    {
        let title = between_after(text, &lower, "task to ")
            .or_else(|| between_after(text, &lower, "task "))
            .map(|s| clean_phrase(s, 500))
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| clean_phrase(text, 500));
        let title = title
            .chars()
            .enumerate()
            .map(|(i, c)| if i == 0 { c.to_ascii_uppercase() } else { c })
            .collect::<String>();
        return Ok(Some(Intent::Google {
            action: "tasks.create",
            args: json!({"title":title}),
            title: format!("Add task: {title}"),
            write: true,
        }));
    }
    // GitHub issues and workflow failures through the configured MCP server.
    if has_word(&lower, "github") {
        let Some(repo) = repo_from_text(text) else {
            return Ok(Some(Intent::Clarify(
                "Which repository should I use? Include owner/repository.".into(),
            )));
        };
        if (has_word(&lower, "issue") || has_word(&lower, "issues"))
            && (has_word(&lower, "open") || has_word(&lower, "summarize"))
        {
            return Ok(Some(Intent::Workflow {
                name: "github_issues",
                args: json!({"repo":repo}),
                title: format!("GitHub issues for {repo}"),
                write: false,
            }));
        }
        if has_word(&lower, "workflow")
            && (has_word(&lower, "failed")
                || has_word(&lower, "fail")
                || has_word(&lower, "failure"))
        {
            return Ok(Some(Intent::Workflow {
                name: "github_ci",
                args: json!({"repo":repo}),
                title: format!("GitHub workflow runs for {repo}"),
                write: false,
            }));
        }
    }
    // Coding job: only an owner-approved repository path can be queued.
    if has_word(&lower, "review")
        && (has_word(&lower, "repository") || has_word(&lower, "repo"))
        && has_word(&lower, "patch")
    {
        let repo = std::env::var("JARVIS_WORKER_REPOS").ok().and_then(|s| {
            s.split(',')
                .map(str::trim)
                .find(|p| !p.is_empty())
                .map(String::from)
        });
        let Some(repo) = repo.filter(|r| worker_repo_allowed(r)) else {
            return Ok(Some(Intent::Clarify(
                "No approved worker repository is configured. Set JARVIS_WORKER_REPOS to an absolute path."
                    .into(),
            )));
        };
        return Ok(Some(Intent::Coding {
            repo,
            task: clean_phrase(text, 4000),
            title: "Review approved repository and return a patch".into(),
        }));
    }
    Ok(None)
}

fn extract_field(text: &str, lower: &str, key: &str) -> Option<String> {
    let marker = format!("{key} ");
    let idx = lower.find(&marker)? + marker.len();
    let rest = &text[idx..];
    let end = rest.find(char::is_whitespace).unwrap_or(rest.len());
    let value = rest[..end].trim_matches(|c: char| c == '"' || c == '\'');
    (!value.is_empty()).then(|| value.to_string())
}

fn google_account(state: &Connection) -> Result<Option<i64>> {
    sql(state
        .query_row(
            "select id from google_accounts where revoked=0 order by id limit 1",
            [],
            |r| r.get(0),
        )
        .optional())
}

fn ticket(
    g: &mut Gateway,
    kind: &str,
    title: &str,
    payload: Option<&str>,
    approval: bool,
    name: &str,
    ts: i64,
) -> Result<i64> {
    let id = store(g.db.task_create_payload(kind, title, name, payload, ts))?;
    if approval
        && !store(g.db.task_update(id, "waiting_approval", None, Some("owner approval"), ts))?
    {
        return Err(CONFLICT);
    }
    Ok(id)
}

fn finish_chat(
    g: &mut Gateway,
    text: &str,
    reply: &str,
    name: &str,
    ts: i64,
) -> Result<(i64, String)> {
    let id = store(g.db.task_create("chat", text, name, ts))?;
    if !store(g.db.task_update(id, "done", Some(reply), None, ts))? {
        return Err(DOWN);
    }
    Ok((id, reply.to_string()))
}

pub(crate) fn handle(
    g: &mut Gateway,
    intent: Intent,
    text: &str,
    name: &str,
    ts: i64,
) -> Result<(i64, String)> {
    match intent {
        Intent::Clarify(message) => finish_chat(g, text, &message, name, ts),
        Intent::CalendarFree {
            title,
            date,
            duration,
        } => {
            let tz = zone();
            let tz_name = tz.iana_name().unwrap_or("UTC").to_string();
            let payload = json!({
                "server":"calendar","action":"find_free","date":date,
                "duration":duration,"time_zone":tz_name,
                "working_start":540,"working_end":1080
            })
            .to_string();
            let id = ticket(g, "calendar", &title, Some(&payload), false, name, ts)?;
            let reply =
                format!("Calendar free-slot request for {title} on {date} is queued as task {id}.");
            Ok((id, reply))
        }
        Intent::Google {
            action,
            args,
            title,
            write,
        } => {
            let Some(account_id) = google_account(&g.state)? else {
                return finish_chat(
                    g,
                    text,
                    "Connect a Google account first, then ask again.",
                    name,
                    ts,
                );
            };
            let payload = json!({
                "action":action,"account_id":account_id,"args":args
            })
            .to_string();
            if payload.len() > 16384 {
                return finish_chat(g, text, "That request is too large.", name, ts);
            }
            let id = ticket(g, "google", &title, Some(&payload), write, name, ts)?;
            if write {
                return Ok((
                    id,
                    format!("Waiting for owner approval: {title} (task {id})."),
                ));
            }
            let task = store(g.db.task(id))?.ok_or(MISS)?;
            g.run_google(&task, ts)?;
            let done = store(g.db.task(id))?.ok_or(MISS)?;
            let reply = done
                .result
                .clone()
                .or(done.next_action.clone())
                .unwrap_or_else(|| format!("Google task {id}: {}.", done.status));
            Ok((id, reply))
        }
        Intent::Workflow {
            name: workflow,
            args,
            title,
            write,
        } => {
            let (request, is_write) = workflows::request(workflow, &args)?;
            if is_write != write {
                return Err(BAD);
            }
            let payload = json!({"name":workflow,"request":request}).to_string();
            let id = ticket(g, "workflow", &title, Some(&payload), write, name, ts)?;
            if write {
                return Ok((
                    id,
                    format!("Waiting for owner approval: {title} (task {id})."),
                ));
            }
            let task = store(g.db.task(id))?.ok_or(MISS)?;
            g.run_workflow(&task, ts)?;
            let done = store(g.db.task(id))?.ok_or(MISS)?;
            let reply = done
                .result
                .clone()
                .or(done.next_action.clone())
                .unwrap_or_else(|| format!("Workflow task {id}: {}.", done.status));
            Ok((id, reply))
        }
        Intent::Coding { repo, task, title } => {
            if !worker_repo_allowed(&repo) {
                return finish_chat(
                    g,
                    text,
                    "That repository is not in the approved worker list.",
                    name,
                    ts,
                );
            }
            let job = json!({"repo":repo,"task":task});
            let payload = json!({"job":job}).to_string();
            if payload.len() > 4096 {
                return finish_chat(g, text, "That coding request is too large.", name, ts);
            }
            let id = ticket(g, "coding", &title, Some(&payload), true, name, ts)?;
            Ok((
                id,
                format!("Waiting for owner approval before a worker runs: {title} (task {id})."),
            ))
        }
    }
}
