//! Native runtime writes and historical imports have different clocks.
use rusqlite::{Connection, TransactionBehavior};

pub(super) fn schema(db: &mut Connection) -> rusqlite::Result<()> {
    let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let upgraded: bool = tx.query_row(
        "SELECT EXISTS(SELECT 1 FROM pragma_table_info('task') WHERE name='updated_ms')",
        [],
        |r| r.get(0),
    )?;
    if !upgraded {
        tx.execute_batch("ALTER TABLE task ADD COLUMN updated_ms INTEGER;")?;
        if tx.table_exists(None, "activity")? {
            // A legacy import used to emit a synthetic 'Task created' activity.
            // Keep only actual runtime evidence for these imported tasks.
            tx.execute_batch(
                "UPDATE task SET updated_ms=(
                SELECT CAST(unixepoch(a.at,'subsec')*1000 AS INTEGER)
                FROM activity a WHERE a.task_id=task.id AND (a.detail!='Task created'
                    OR NOT EXISTS(SELECT 1 FROM legacy_import l WHERE l.local_id=task.id))
                ORDER BY a.sequence DESC LIMIT 1);",
            )?;
        }
    }
    tx.commit()
}

pub(super) fn record(db: &Connection) -> rusqlite::Result<()> {
    // Only the live service connection records wall time. Offline profile imports
    // share the schema, but must only write dates observed in the source.
    db.execute_batch("CREATE TEMP TRIGGER session_activity_time AFTER INSERT ON main.activity BEGIN
        UPDATE task SET updated_ms=CAST(unixepoch(NEW.at,'subsec')*1000 AS INTEGER) WHERE id=NEW.task_id;
        END;
        CREATE TEMP TRIGGER session_title_time AFTER UPDATE OF title ON main.task
        WHEN OLD.title IS NOT NEW.title BEGIN
        UPDATE task SET updated_ms=CAST(unixepoch('now','subsec')*1000 AS INTEGER) WHERE id=NEW.id;
        END;
        CREATE TEMP TRIGGER session_message_time AFTER INSERT ON main.message BEGIN
        UPDATE task SET updated_ms=CAST(unixepoch('now','subsec')*1000 AS INTEGER) WHERE id=NEW.task_id;
        END;")
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn upgrade_uses_historical_runtime_evidence_and_skips_import_time() {
        let mut db = Connection::open_in_memory().unwrap();
        db.execute_batch(
            "CREATE TABLE task(id TEXT PRIMARY KEY,title TEXT);
            CREATE TABLE message(task_id TEXT);
            CREATE TABLE activity(sequence INTEGER PRIMARY KEY, task_id TEXT, at TEXT, detail TEXT);
            CREATE TABLE legacy_import(local_id TEXT);
            INSERT INTO task(id) VALUES ('native'),('import'),('continued'),('unknown');
            INSERT INTO legacy_import VALUES('import'),('continued');
            INSERT INTO activity(task_id,at,detail) VALUES
            ('native','2022-05-10T00:00:00Z','Task created'),
            ('import','2024-01-01T00:00:00Z','Task created'),
            ('continued','2024-01-01T00:00:00Z','Task created'),
            ('continued','2024-01-02T00:00:00Z','Agent completed');",
        )
        .unwrap();
        schema(&mut db).unwrap();
        let time = |id: &str| {
            db.query_row("SELECT updated_ms FROM task WHERE id=?", [id], |r| {
                r.get::<_, Option<i64>>(0)
            })
            .unwrap()
        };
        assert_eq!(time("native"), Some(1652140800000));
        assert_eq!(time("import"), None);
        assert_eq!(time("unknown"), None);
        assert_eq!(time("continued"), Some(1704153600000));
        db.execute("INSERT INTO message VALUES('import')", [])
            .unwrap();
        assert_eq!(time("import"), None);
        record(&db).unwrap();
        db.execute("INSERT INTO message VALUES('import')", [])
            .unwrap();
        assert!(time("import").unwrap() > 1704153600000);
    }
}
