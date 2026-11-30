//! Compact per-task invalidation for multiple clients. Streaming deltas already use WatchRun.
use super::{Connection, Reply};
use code_one_protocol::tasks::TaskChange;
use rusqlite::OptionalExtension;
pub(super) fn init(db: &Connection) -> rusqlite::Result<()> {
    db.execute_batch("CREATE TABLE IF NOT EXISTS task_clock(slot INTEGER PRIMARY KEY, revision INTEGER NOT NULL,inbox INTEGER NOT NULL);
        INSERT OR IGNORE INTO task_clock VALUES(1,1,1);
        CREATE TABLE IF NOT EXISTS task_changed(task TEXT PRIMARY KEY REFERENCES task(id) ON DELETE CASCADE,
        history INTEGER NOT NULL DEFAULT 0, permissions INTEGER NOT NULL DEFAULT 0, draft INTEGER NOT NULL DEFAULT 0);")?;
    for (name, event, id, column, inbox) in [
        (
            "inbox_insert",
            "INSERT ON task_inbox",
            "NEW.task",
            "history",
            true,
        ),
        (
            "inbox_update",
            "UPDATE ON task_inbox",
            "NEW.task",
            "history",
            true,
        ),
        (
            "checkout_selected",
            "INSERT ON task_checkout",
            "NEW.task",
            "history",
            false,
        ),
        (
            "checkout_changed",
            "UPDATE ON task_checkout",
            "NEW.task",
            "history",
            false,
        ),
        (
            "checkout_removed",
            "DELETE ON task_checkout WHEN EXISTS(SELECT 1 FROM task WHERE id=OLD.task)",
            "OLD.task",
            "history",
            false,
        ),
        ("created", "INSERT ON task", "NEW.id", "history", true),
        (
            "updated",
            "UPDATE OF title,archived ON task",
            "NEW.id",
            "history",
            true,
        ),
        (
            "draft",
            "UPDATE OF draft ON task WHEN OLD.draft IS NOT NEW.draft",
            "NEW.id",
            "draft",
            false,
        ),
        (
            "message",
            "INSERT ON message",
            "NEW.task_id",
            "history",
            false,
        ),
        (
            "run",
            "INSERT ON agent_run",
            "NEW.task_id",
            "history",
            false,
        ),
        (
            "attention",
            "UPDATE OF state ON agent_run WHEN (OLD.state='awaiting_approval') != (NEW.state='awaiting_approval')",
            "NEW.task_id",
            "permissions",
            true,
        ),
        (
            "mode",
            "UPDATE OF mode ON task_tool_mode",
            "NEW.task",
            "permissions",
            false,
        ),
        (
            "new_mode",
            "INSERT ON task_tool_mode",
            "NEW.task",
            "permissions",
            false,
        ),
        (
            "bound",
            "INSERT ON task_project",
            "NEW.task",
            "history",
            true,
        ),
        (
            "rebound",
            "UPDATE OF project ON task_project WHEN OLD.project IS NOT NEW.project",
            "NEW.task",
            "history",
            true,
        ),
        (
            "unbound",
            "DELETE ON task_project WHEN EXISTS(SELECT 1 FROM task WHERE id=OLD.task)",
            "OLD.task",
            "history",
            true,
        ),
    ] {
        let update = if inbox {
            "revision=revision+1,inbox=revision+1"
        } else {
            "revision=revision+1"
        };
        db.execute_batch(&format!("CREATE TRIGGER IF NOT EXISTS sync_{name} AFTER {event} BEGIN
            UPDATE task_clock SET {update} WHERE slot=1;
            INSERT INTO task_changed(task,{column}) SELECT {id},revision FROM task_clock WHERE slot=1
              ON CONFLICT(task) DO UPDATE SET {column}=excluded.{column}; END;"))?;
    }
    db.execute_batch(
        "CREATE TRIGGER IF NOT EXISTS sync_inbox_time AFTER UPDATE OF updated_ms ON task BEGIN
        UPDATE task_clock SET revision=revision+1,inbox=revision+1 WHERE slot=1; END;
        CREATE TRIGGER IF NOT EXISTS sync_removed AFTER DELETE ON task BEGIN
        UPDATE task_clock SET revision=revision+1,inbox=revision+1 WHERE slot=1; END;",
    )
}
pub(super) fn read(db: &Connection, since: i64, current: Option<&str>) -> rusqlite::Result<Reply> {
    let (revision, inbox): (i64, i64) = db.query_row(
        "SELECT revision,inbox FROM task_clock WHERE slot=1",
        [],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?;
    let since = if since > revision { 0 } else { since };
    let mut change = None;
    if let Some(id) = current
        && since != revision
    {
        let task = db
            .query_row(
                "SELECT t.archived,CASE WHEN coalesce(c.draft,1)>?2 THEN t.draft END,
            coalesce(c.history,1)>?2,coalesce(c.permissions,1)>?2
            FROM task t LEFT JOIN task_changed c ON c.task=t.id WHERE t.id=?1 AND t.archived<>2",
                rusqlite::params![id, since],
                |r| {
                    Ok((
                        r.get::<_, bool>(0)?,
                        r.get::<_, Option<String>>(1)?,
                        r.get::<_, bool>(2)?,
                        r.get::<_, bool>(3)?,
                    ))
                },
            )
            .optional()?;
        change = match task {
            None => Some(TaskChange::Closed { archived: false }),
            Some((true, ..)) => Some(TaskChange::Closed { archived: true }),
            Some((false, draft, history, permissions))
                if draft.is_some() || history || permissions =>
            {
                Some(TaskChange::Updated {
                    draft,
                    history,
                    permissions,
                })
            }
            _ => None,
        };
    }
    Ok(Reply::Changes {
        revision,
        inbox: inbox > since,
        current: change,
    })
}
