//! Durable run state and a cancellation handle that never outlives the owning process.
use code_one_backend::{provider, skills};
use code_one_protocol::tasks::Run;
use rusqlite::{Connection, OptionalExtension, params};
use std::{
    collections::HashMap,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
};

type Db = Arc<Mutex<Connection>>;
#[derive(Clone, Default)]
pub struct Jobs(Arc<Mutex<HashMap<String, Arc<AtomicBool>>>>);
pub fn init(db: &Connection) -> rusqlite::Result<()> {
    db.execute_batch("CREATE TABLE IF NOT EXISTS agent_run(
        id TEXT PRIMARY KEY,task_id TEXT NOT NULL REFERENCES task(id) ON DELETE CASCADE,
        state TEXT NOT NULL, body TEXT NOT NULL DEFAULT '',error TEXT NOT NULL DEFAULT '',
        model TEXT, submitted TEXT, created INTEGER NOT NULL DEFAULT (unixepoch()));
        CREATE UNIQUE INDEX IF NOT EXISTS agent_run_active ON agent_run(task_id) WHERE state='running';
        CREATE TABLE IF NOT EXISTS run_connection(id TEXT PRIMARY KEY REFERENCES agent_run(id) ON DELETE CASCADE,provider TEXT NOT NULL,host TEXT);
        UPDATE agent_run SET state='interrupted',error='The backend restarted' WHERE state='running';")
}

pub fn snapshot(db: &Connection, id: &str) -> Result<Run, String> {
    db.query_row(
        "SELECT id,task_id,state,body,error FROM agent_run WHERE id=?1",
        [id],
        |r| {
            Ok(Run {
                id: r.get(0)?,
                task: r.get(1)?,
                state: r.get(2)?,
                text: r.get(3)?,
                error: r.get(4)?,
            })
        },
    )
    .optional()
    .map_err(|e| e.to_string())?
    .ok_or_else(|| "Run does not exist".into())
}

impl Jobs {
    pub fn start(
        &self,
        store: &Db,
        logs: &Arc<std::path::PathBuf>,
        request: &code_one_protocol::tasks::RunRequest,
    ) -> Result<Run, String> {
        let code_one_protocol::tasks::RunRequest {
            id,
            task,
            message,
            model,
            provider: which,
            host,
        } = request;
        let which = which.as_deref().unwrap_or("codex");
        if !matches!(
            which,
            "codex" | "ollama" | "anthropic" | "xai" | "google" | "openai-api"
        ) {
            return Err("Unknown provider".into());
        }
        if uuid::Uuid::parse_str(id).is_err()
            || message
                .as_ref()
                .is_some_and(|s| s.trim().is_empty() || s.len() > 256 * 1024)
        {
            return Err("Invalid run or empty message".into());
        }
        let cancel = Arc::new(AtomicBool::new(false));
        let mut guard = store.lock().map_err(|_| "Storage lock failed")?;
        let tx = guard.transaction().map_err(|e| e.to_string())?;
        if let Ok(existing) = snapshot(&tx, id) {
            let params: (Option<String>, Option<String>) = tx
                .query_row(
                    "SELECT submitted,model FROM agent_run WHERE id=?1",
                    [id],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )
                .map_err(|e| e.to_string())?;
            let binding: Option<(String, Option<String>)> = tx
                .query_row(
                    "SELECT provider,host FROM run_connection WHERE id=?1",
                    [id],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )
                .optional()
                .map_err(|e| e.to_string())?;
            if binding.is_some_and(|(p, h)| p != which || &h != host) {
                return Err("Run ID belongs to a different provider connection".into());
            }
            if &existing.task != task || &params.0 != message || &params.1 != model {
                return Err("Run ID already used for a different request".into());
            }
            return Ok(existing);
        }
        if tx
            .query_row("SELECT archived FROM task WHERE id=?1", [task], |r| {
                r.get::<_, bool>(0)
            })
            .map_err(|_| "Task does not exist")?
        {
            return Err("Restore the task before sending a message".into());
        }
        tx.execute(
            "INSERT INTO agent_run(id,task_id,state,model,submitted) VALUES(?1,?2,'running',?3,?4)",
            params![id, task, model, message],
        )
        .map_err(|e| e.to_string())?;
        tx.execute(
            "INSERT INTO run_connection(id,provider,host) VALUES(?1,?2,?3)",
            params![id, which, host],
        )
        .map_err(|e| e.to_string())?;
        if let Some(text) = message {
            tx.execute(
                "INSERT INTO message(task_id,role,body) VALUES(?1,'user',?2)",
                params![task, text],
            )
            .map_err(|e| e.to_string())?;
            tx.execute(
                "UPDATE task SET draft='' WHERE id=?1 AND draft=?2",
                params![task, text],
            )
            .map_err(|e| e.to_string())?;
        }
        let mut history = Vec::new();
        {
            let mut stmt=tx.prepare("SELECT role,body FROM message WHERE task_id=?1 ORDER BY sequence DESC LIMIT 80").map_err(|e|e.to_string())?;
            let mut rows = stmt.query([task]).map_err(|e| e.to_string())?;
            let mut bytes = 0;
            while let Some(row) = rows.next().map_err(|e| e.to_string())? {
                let role: String = row.get(0).map_err(|e| e.to_string())?;
                let body: String = row.get(1).map_err(|e| e.to_string())?;
                bytes += role.len() + body.len() + 8;
                if bytes > 320 * 1024 {
                    break;
                }
                history.push((role, body));
            }
        }
        if history.first().is_none_or(|(role, _)| role != "user") {
            return Err("No pending user message".into());
        }
        let project = code_one_backend::projects::bound_project(&tx, task)?;
        let selected =
            skills::resolve(&tx, project.as_deref(), &history[0].1).map_err(|e| e.to_string())?;
        let mut prompt = String::new();
        for skill in selected {
            prompt.push_str(&format!(
                "Requested skill {}:\n{}\n\n",
                skill.name, skill.markdown
            ));
        }
        for (role, body) in history.iter().rev() {
            prompt.push_str(&format!("{role}: {body}\n\n"));
        }
        if prompt.len() > 512 * 1024 {
            return Err("Conversation and requested skills exceed the input limit".into());
        }
        tx.commit().map_err(|e| e.to_string())?;
        crate::activity::sync(&guard, logs, task)?;
        let initial = snapshot(&guard, id)?;
        self.0
            .lock()
            .map_err(|_| "Run registry lock failed")?
            .insert(id.to_owned(), cancel.clone());
        drop(guard);
        let store = store.clone();
        let id = id.to_owned();
        let task = task.to_owned();
        let model = model.clone();
        let which = which.to_owned();
        let host = host.clone();
        let jobs = self.clone();
        let logs = logs.clone();
        std::thread::spawn(move || {
            let collect = |part: &str| {
                if let Ok(db) = store.lock() {
                    let _ = db.execute(
                        "UPDATE agent_run SET body=body||?2 WHERE id=?1 AND state='running'",
                        params![id, part],
                    );
                }
            };
            let result = match which.as_str() {
                "codex" => provider::stream(&prompt, model.as_deref(), &cancel, collect),
                "ollama" => match (host.as_deref(), model.as_deref()) {
                    (Some(host), Some(model)) => {
                        provider::direct::stream_at(host, &which, &prompt, model, &cancel, collect)
                    }
                    _ => Err(provider::ChatError::Unavailable(
                        "Select an Ollama server and model".into(),
                    )),
                },
                _ => match model.as_deref() {
                    Some(model) => {
                        provider::direct::stream(&which, &prompt, model, &cancel, collect)
                    }
                    None => Err(provider::ChatError::Unavailable("Select a model".into())),
                },
            };
            if let Ok(mut db) = store.lock()
                && let Ok(tx) = db.transaction()
            {
                let (state, error) = match result {
                    Ok(()) if !cancel.load(Ordering::Acquire) => ("completed", String::new()),
                    Err(provider::ChatError::Unavailable(e)) => ("failed", e),
                    _ => ("cancelled", String::new()),
                };
                let wrote = tx.execute(
                    "UPDATE agent_run SET state=?2,error=?3 WHERE id=?1 AND state='running'",
                    params![id, state, error],
                );
                if wrote==Ok(1) && (state!="completed" || tx.execute("INSERT INTO message(task_id,role,body) SELECT ?2,'assistant',body FROM agent_run WHERE id=?1",params![id,task]).is_ok()) {let _=tx.commit();}
            }
            if let Ok(db) = store.lock() {
                let _ = crate::activity::sync(&db, &logs, &task);
            }
            if let Ok(mut jobs) = jobs.0.lock() {
                jobs.remove(&id);
            }
        });
        Ok(initial)
    }
    pub fn cancel(&self, id: &str) {
        if let Ok(jobs) = self.0.lock()
            && let Some(job) = jobs.get(id)
        {
            job.store(true, Ordering::Release);
        }
    }
}
