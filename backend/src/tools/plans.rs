//! Persistent planning documents, isolated from project and provider credential folders.
use super::{
    Result, e,
    policy::{self, Grant, MAX_CONTENT},
};
use serde_json::{Value, json};

pub(super) fn filename(path: &str) -> Result<()> {
    policy::relative(path)?;
    if path.contains('/')
        || path.len() > 160
        || path.starts_with('.')
        || !matches!(
            std::path::Path::new(path)
                .extension()
                .and_then(|s| s.to_str()),
            Some("md" | "markdown" | "txt" | "svg")
        )
    {
        return Err(
            "Plan files must be Markdown, text, or SVG documents with a plain filename".into(),
        );
    }
    Ok(())
}
const PROVIDERS: [(&str, &str); 6] = [
    ("codex", ".codex"),
    ("anthropic", ".claude"),
    ("google", ".gemini"),
    ("xai", ".grok"),
    ("openai-api", ".openai"),
    ("ollama", ".ollama"),
];
fn location(
    task: &str,
    provider: &str,
) -> Result<(crate::workspace::Workspace, std::path::PathBuf, String)> {
    uuid::Uuid::parse_str(task).map_err(e)?;
    let folder = PROVIDERS
        .iter()
        .find(|(id, _)| *id == provider)
        .ok_or("Unknown plan provider")?
        .1;
    let home = std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .ok_or("Cannot find the provider's folder")?;
    let home = std::path::PathBuf::from(home).canonicalize().map_err(e)?;
    let ws = crate::workspace::Workspace::open(std::slice::from_ref(&home)).map_err(e)?;
    Ok((ws, home, format!("{folder}/code-one/plans/{task}")))
}
fn grant(task: &str, provider: &str) -> Result<Grant> {
    let (ws, home, relative) = location(task, provider)?;
    let mut path = String::new();
    for part in relative.split('/') {
        if !path.is_empty() {
            path.push('/');
        }
        path.push_str(part);
        if let Err(error) = ws.create_dir(0, &path)
            && error.kind() != std::io::ErrorKind::AlreadyExists
        {
            return Err(e(error));
        }
    }
    let (handle, _) = ws.shell_directory(0, &relative).map_err(e)?;
    policy::from_handle(home.join(relative), handle)
}
pub(super) fn for_run(db: &rusqlite::Connection, task: &str, run: &str) -> Result<Grant> {
    let provider: String = db.query_row("SELECT c.provider FROM run_connection c JOIN agent_run a ON a.id=c.id WHERE a.id=?1 AND a.task_id=?2",rusqlite::params![run,task],|r|r.get(0)).map_err(e)?;
    grant(task, &provider)
}
pub(super) fn instructions() -> &'static str {
    "Plan may create design documents and mockups ONLY in the current provider's persistent code-one/plans/<session> directory (for example ~/.codex/code-one/plans/ or ~/.claude/code-one/plans/), outside all source folders. Request {\"code_one_proposal\":{\"tool\":\"write_plan\",\"path\":\"design.md\",\"content\":\"complete document\"}}. Plain filenames ending .md, .markdown, .txt or .svg only, up to 64 KiB. For existing documents, read_plan with path first, then write_plan with the returned expected_revision. Omit expected_revision only for a new document. These documents appear under Plan files. Never create or edit application source, write to a project folder, save skills, or run arbitrary commands in Plan mode."
}
pub(super) fn list(task: &str) -> Result<Vec<Value>> {
    if uuid::Uuid::parse_str(task).is_err() {
        return Ok(vec![]);
    }
    let mut files = vec![];
    for (provider, _) in PROVIDERS {
        let (ws, _, relative) = location(task, provider)?;
        let entries = match ws.list(0, &relative) {
            Ok(entries) => entries,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
            // An absent or inaccessible provider folder must not disable the
            // mode picker or hide other providers' documents. Explicit reads
            // and writes still report their actual filesystem error.
            Err(_) => continue,
        };
        for entry in entries
            .into_iter()
            .filter(|v| filename(&v.name).is_ok())
            .take(128)
        {
            files.push(json!({"provider":provider,"name":entry.name}));
        }
    }
    Ok(files)
}
pub fn read(task: &str, provider: &str, path: &str) -> Result<Value> {
    filename(path)?;
    let g = grant(task, provider)?;
    let document = g
        .workspace
        .read_bounded(0, path, MAX_CONTENT as u64)
        .map_err(e)?;
    Ok(
        json!({"action":"tools.plan_read","task":task,"provider":provider,"name":path,"directory":g.path,"document":document}),
    )
}
