use code_one_backend::{
    automations::{self, Outcome, Run},
    provider, skills,
};
use rusqlite::Connection;
use std::sync::{
    Arc, Mutex,
    atomic::AtomicBool,
    mpsc::{Receiver, SyncSender, sync_channel},
};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis()
        .min(i64::MAX as u128) as i64
}
type Db = Arc<Mutex<Connection>>;
pub fn start(store: Db) -> SyncSender<()> {
    let (tx, rx) = sync_channel(1);
    std::thread::spawn(move || run(store, rx));
    tx
}
fn run(store: Db, rx: Receiver<()>) {
    loop {
        let claim = (|| {
            let mut db = store
                .lock()
                .map_err(|_| "Storage unavailable".to_string())?;
            let due = automations::claim_due(&mut db, now(), 1)
                .map_err(|e| e.to_string())?
                .pop();
            let next: Option<i64> = db
                .query_row(
                    "SELECT min(next_due_ms) FROM automation_schedules WHERE status='active'",
                    [],
                    |r| r.get(0),
                )
                .map_err(|e| e.to_string())?;
            Ok::<_, String>((due, next))
        })();
        match claim {
            Ok((Some(job), _)) => {
                let outcome = execute(&store, &job)
                    .map(|output| Outcome::Succeeded { output })
                    .unwrap_or_else(|error| Outcome::Failed { error });
                if let Ok(db) = store.lock()
                    && let Err(e) = automations::finish(&db, &job.id, &outcome, now())
                {
                    eprintln!("Cannot record automation outcome: {e}");
                }
            }
            rest => {
                let ms = match rest {
                    Ok((_, at)) => at
                        .map(|t| t.saturating_sub(now()).clamp(1, 60000))
                        .unwrap_or(60000),
                    Err(_) => 1000,
                };
                if matches!(
                    rx.recv_timeout(Duration::from_millis(ms as u64)),
                    Err(std::sync::mpsc::RecvTimeoutError::Disconnected)
                ) {
                    return;
                }
            }
        }
    }
}
fn execute(db: &Db, job: &Run) -> Result<String, String> {
    let mut prompt = job.spec.prompt.clone();
    let mut references = prompt.clone();
    for name in &job.spec.skills {
        references.push_str(&format!(" \"${{{name}}}\""));
    }
    let resolved = {
        let db = db.lock().map_err(|_| "Cannot open skills")?;
        skills::resolve(&db, job.spec.project.as_deref(), &references).map_err(|e| e.to_string())?
    };
    for skill in resolved {
        prompt.push_str(&format!(
            "\n\nRequested skill {}:\n{}",
            skill.name, skill.markdown
        ));
    }
    let mut result = String::new();
    let choice = job.spec.model.as_ref();
    provider::stream_selected(
        choice.map_or("codex", |m| m.provider.as_str()),
        choice.map(|m| m.id.as_str()),
        choice.and_then(|m| m.host.as_deref()),
        &prompt,
        &AtomicBool::new(false),
        |part| result.push_str(part),
    )
    .map_err(|e| match e {
        provider::ChatError::Cancelled => "Automation cancelled".into(),
        provider::ChatError::Unavailable(msg) => msg,
    })?;
    Ok(result)
}
