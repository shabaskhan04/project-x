use super::*;

/// Named MCP workflows. Each entry is: name, server, tool, risk, fields.
/// The owner configures a matching server and tool in mcp.json. Read
/// workflows run at once. Write workflows always wait for owner approval.
const WORKFLOWS: &[(&str, &str, &str, &str, &[&str])] = &[
    (
        "gmail_search",
        "gmail",
        "search_messages",
        "read",
        &["query"],
    ),
    (
        "gmail_summarize",
        "gmail",
        "search_messages",
        "read",
        &["query"],
    ),
    (
        "gmail_draft",
        "gmail",
        "create_draft",
        "write",
        &["to", "subject", "body"],
    ),
    ("drive_find", "drive", "search_files", "read", &["query"]),
    ("drive_get", "drive", "get_file", "read", &["id"]),
    ("tasks_list", "tasks", "list_tasks", "read", &[]),
    ("tasks_create", "tasks", "create_task", "write", &["title"]),
    ("notion_search", "notion", "search", "read", &["query"]),
    ("notion_get", "notion", "get_page", "read", &["id"]),
    ("github_repo", "github", "get_repository", "read", &["repo"]),
    ("github_issues", "github", "list_issues", "read", &["repo"]),
    (
        "github_pr",
        "github",
        "get_pull_request",
        "read",
        &["repo", "number"],
    ),
    (
        "github_ci",
        "github",
        "get_workflow_runs",
        "read",
        &["repo"],
    ),
    (
        "github_issue_create",
        "github",
        "create_issue",
        "write",
        &["repo", "title", "body"],
    ),
    (
        "github_pr_create",
        "github",
        "create_pull_request",
        "write",
        &["repo", "title", "head", "base", "body"],
    ),
];

pub(crate) fn names() -> Vec<&'static str> {
    WORKFLOWS.iter().map(|w| w.0).collect()
}

/// Build the exact MCP request for a workflow. Arguments must contain only the
/// listed fields, each a non-empty bounded string.
pub(crate) fn request(name: &str, args: &Value) -> Result<(Value, bool)> {
    let (_, server, tool, risk, fields) =
        WORKFLOWS.iter().find(|w| w.0 == name).copied().ok_or(BAD)?;
    let obj = args.as_object().ok_or(BAD)?;
    if obj.len() != fields.len() {
        return Err(BAD);
    }
    let mut exact = serde_json::Map::new();
    for f in fields {
        let value = obj.get(*f).and_then(|x| x.as_str()).ok_or(BAD)?;
        let max = if *f == "body" { 4000 } else { 1024 };
        let text = if *f == "body" {
            value
                .chars()
                .all(|c| !c.is_control() || matches!(c, '\n' | '\r' | '\t'))
        } else {
            !value.chars().any(char::is_control)
        };
        if value.trim().is_empty() || value.len() > max || !text {
            return Err(BAD);
        }
        exact.insert((*f).into(), json!(value));
    }
    let request = json!({
        "server": server,
        "tool": tool,
        "arguments": Value::Object(exact)
    });
    Ok((request, risk == "write"))
}

fn excerpt(v: &Value) -> Result<String> {
    let text = super::mcp_text(v)?;
    Ok(text.chars().take(4096).collect())
}

/// Run an approved write workflow task. A failed or ambiguous call becomes
/// `unknown`, never a silent second write.
pub(crate) fn run(
    db: &mut Store,
    state: &Connection,
    task: &jarvis_storage::Task,
    name: &str,
    request: &Value,
    ts: i64,
    call: &mut dyn FnMut(&Value, &Store, &Connection) -> Result<Value>,
) -> Result<()> {
    if !db.task_approved_exact(task) {
        store(db.task_update(
            task.id,
            "failed",
            None,
            Some("approval arguments changed"),
            ts,
        ))?;
        return Ok(());
    }
    if task.status == "queued"
        && !store(db.task_update(task.id, "running", None, Some("workflow"), ts))?
    {
        return Err(CONFLICT);
    }
    match call(request, db, state) {
        Ok(v) => match excerpt(&v) {
            Ok(text) => {
                let result: String = format!("Workflow {name}: {text}")
                    .chars()
                    .take(1000)
                    .collect();
                if !store(db.task_update(task.id, "done", Some(&result), None, ts))? {
                    return Err(CONFLICT);
                }
            }
            Err(e) => workflow_error(db, task.id, e, ts)?,
        },
        Err(e) => workflow_error(db, task.id, e, ts)?,
    }
    Ok(())
}

fn workflow_error(db: &mut Store, id: i64, e: Code, ts: i64) -> Result<()> {
    if matches!(e, DENY | BAD | MISS | Code::PRECONDITION_REQUIRED) {
        store(db.task_update(id, "failed", None, Some("workflow access denied"), ts))?;
    } else {
        store(db.task_update(
            id,
            "unknown",
            None,
            Some("check the app before resuming"),
            ts,
        ))?;
    }
    Ok(())
}
