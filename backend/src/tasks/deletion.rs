//! Active-session deletion has its own state (2), outside both the inbox (0) and archive (1).
//! Store the deadline with its single-use undo token so it survives either process closing.
use super::{Connection, Failure, Reply, StatusCode, db_error, invalid};
use crate::runs::{Db, Jobs};
use rusqlite::{OptionalExtension, params};
use std::sync::{Arc, mpsc};
use std::time::Duration;

pub(super) fn init(db: &Connection) -> rusqlite::Result<()> {
    db.execute_batch("CREATE TABLE IF NOT EXISTS session_delete(task TEXT PRIMARY KEY REFERENCES task(id) ON DELETE CASCADE, token TEXT UNIQUE NOT NULL, due INTEGER NOT NULL);
    CREATE TABLE IF NOT EXISTS spent_delete_token(token TEXT PRIMARY KEY);
    CREATE TABLE IF NOT EXISTS deleted_task(id TEXT PRIMARY KEY);
    CREATE TRIGGER IF NOT EXISTS spend_session_delete AFTER DELETE ON session_delete BEGIN
      INSERT OR IGNORE INTO spent_delete_token VALUES(OLD.token); END;
    CREATE TRIGGER IF NOT EXISTS block_deleted_task BEFORE INSERT ON task WHEN EXISTS(SELECT 1 FROM deleted_task WHERE id=NEW.id)
      BEGIN SELECT RAISE(ABORT,'This session was deleted'); END;
    CREATE TRIGGER IF NOT EXISTS block_deleted_image BEFORE INSERT ON chat_image
      WHEN EXISTS(SELECT 1 FROM deleted_task WHERE id=NEW.owner) OR EXISTS(SELECT 1 FROM session_delete WHERE task=NEW.owner)
      BEGIN SELECT RAISE(ABORT,'This session closed'); END;")
}

fn conflict() -> Failure {
    (
        StatusCode::CONFLICT,
        "This deletion is no longer available.".into(),
    )
}
fn now() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

pub(super) fn stage(db: &mut Connection, id: &str, token: &str) -> Result<Reply, Failure> {
    if uuid::Uuid::parse_str(token).is_err() {
        return Err(invalid("Invalid deletion token."));
    }
    let tx = db.transaction().map_err(db_error)?;
    let at = now();
    let existing: Option<i64> = tx
        .query_row(
            "SELECT due FROM session_delete WHERE task=?1 AND token=?2",
            params![id, token],
            |r| r.get(0),
        )
        .optional()
        .map_err(db_error)?;
    let due = match existing {
        Some(due) if due > at => due,
        Some(_) => return Err(conflict()),
        None => {
            if tx
                .query_row(
                    "SELECT EXISTS(SELECT 1 FROM tool_review WHERE task=? AND state='executing')",
                    [id],
                    |r| r.get::<_, bool>(0),
                )
                .map_err(db_error)?
            {
                return Err((
                    StatusCode::CONFLICT,
                    "Wait for the approved action to finish before deleting this session.".into(),
                ));
            }
            if tx.execute("UPDATE task SET archived=2 WHERE id=?1 AND archived=0 AND NOT EXISTS(SELECT 1 FROM new_draft WHERE task=?1)
          AND NOT EXISTS(SELECT 1 FROM spent_delete_token WHERE token=?2)",params![id,token]).map_err(db_error)? != 1 {return Err(conflict());}
            let due = at + 8_000;
            tx.execute(
                "INSERT INTO session_delete(task,token,due) VALUES(?1,?2,?3)",
                params![id, token, due],
            )
            .map_err(db_error)?;
            tx.execute("UPDATE app_view SET selected=NULL WHERE selected=?", [id])
                .map_err(db_error)?;
            due
        }
    };
    tx.commit().map_err(db_error)?;
    Ok(Reply::DeleteWindow {
        remaining_ms: due - at,
    })
}

pub(super) fn undo(db: &mut Connection, id: &str, token: &str) -> Result<Reply, Failure> {
    let tx = db.transaction().map_err(db_error)?;
    if tx
        .execute(
            "DELETE FROM session_delete WHERE task=?1 AND token=?2 AND due>?3",
            params![id, token, now()],
        )
        .map_err(db_error)?
        != 1
    {
        return Err(conflict());
    }
    if tx
        .execute("UPDATE task SET archived=0 WHERE id=? AND archived=2", [id])
        .map_err(db_error)?
        != 1
    {
        return Err(conflict());
    }
    tx.commit().map_err(db_error)?;
    Ok(Reply::Saved)
}

fn sweep(
    db: &mut Connection,
    jobs: &Jobs,
    logs: &std::path::Path,
    tools: &code_one_backend::tools::Host,
) -> Result<Option<i64>, String> {
    loop {
        let (due, id): (i64, String) = match db
            .query_row(
                "SELECT due,task FROM session_delete ORDER BY due LIMIT 1",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()
            .map_err(|e| e.to_string())?
        {
            Some(pair) => pair,
            None => {
                // A transient file lock must not leave a private log behind until restart.
                let mut q=db.prepare("SELECT d.task_id FROM activity_dirty d JOIN deleted_task t ON t.id=d.task_id").map_err(|e|e.to_string())?;
                let dirty = q
                    .query_map([], |r| r.get::<_, String>(0))
                    .map_err(|e| e.to_string())?
                    .collect::<rusqlite::Result<Vec<_>>>()
                    .map_err(|e| e.to_string())?;
                drop(q);
                for id in dirty {
                    crate::activity::sync(db, logs, &id)?;
                }
                return Ok(None);
            }
        };
        let wait = due - now();
        if wait > 0 {
            return Ok(Some(wait));
        }
        let tx = db.transaction().map_err(|e| e.to_string())?;
        let mut q=tx.prepare("SELECT id FROM agent_run WHERE task_id=? AND state IN ('running','awaiting_approval')").map_err(|e|e.to_string())?;
        let running = q
            .query_map([&id], |r| r.get::<_, String>(0))
            .map_err(|e| e.to_string())?
            .collect::<rusqlite::Result<Vec<_>>>()
            .map_err(|e| e.to_string())?;
        drop(q);
        if tx
            .execute("DELETE FROM task WHERE id=? AND archived=2", [&id])
            .map_err(|e| e.to_string())?
            != 1
        {
            return Err("Unexpected pending session state".into());
        }
        tx.execute("INSERT INTO deleted_task VALUES(?)", [&id])
            .map_err(|e| e.to_string())?;
        tx.commit().map_err(|e| e.to_string())?;
        tools.forget_task(&id);
        for run in running {
            jobs.cancel(&run);
        }
        jobs.1.notify_waiters();
        crate::activity::sync(db, logs, &id)?;
    }
}

pub(super) fn worker(
    db: Db,
    jobs: Jobs,
    logs: Arc<std::path::PathBuf>,
    tools: Arc<code_one_backend::tools::Host>,
) -> mpsc::SyncSender<()> {
    let (send, rx) = mpsc::sync_channel(1);
    std::thread::spawn(move || {
        loop {
            let result = match db.lock() {
                Ok(mut c) => sweep(&mut c, &jobs, &logs, &tools),
                Err(_) => return,
            };
            let wait = match result {
                Ok(None) => {
                    if rx.recv().is_err() {
                        return;
                    }
                    continue;
                }
                Ok(Some(ms)) => Duration::from_millis(ms as u64),
                Err(e) => {
                    eprintln!("Session deletion cleanup: {e}");
                    Duration::from_secs(1)
                }
            };
            if matches!(
                rx.recv_timeout(wait),
                Err(mpsc::RecvTimeoutError::Disconnected)
            ) {
                return;
            }
        }
    });
    send
}
