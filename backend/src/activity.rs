//! SQLite is the source of truth; each task also gets a private, readable activity file.
use rusqlite::{Connection, OptionalExtension};
use std::{
    fs,
    io::{self, Write},
    path::Path,
};
pub fn init(db: &Connection, root: &Path) -> Result<Vec<String>, String> {
    db.execute_batch("CREATE TABLE IF NOT EXISTS activity(sequence INTEGER PRIMARY KEY,task_id TEXT NOT NULL REFERENCES task(id) ON DELETE CASCADE, at TEXT NOT NULL DEFAULT(strftime('%Y-%m-%dT%H:%M:%fZ','now')),detail TEXT NOT NULL);
        CREATE INDEX IF NOT EXISTS activity_task ON activity(task_id,sequence);
        CREATE TRIGGER IF NOT EXISTS activity_create AFTER INSERT ON task BEGIN INSERT INTO activity(task_id,detail) VALUES(NEW.id,'Task created'); END;
        DROP TRIGGER IF EXISTS activity_archive;
        CREATE TRIGGER activity_archive AFTER UPDATE OF archived ON task WHEN NEW.archived!=OLD.archived AND NEW.archived<>2 AND OLD.archived<>2 BEGIN INSERT INTO activity(task_id,detail) VALUES(NEW.id,CASE NEW.archived WHEN 1 THEN 'Task archived' ELSE 'Task restored' END); END;
        CREATE TRIGGER IF NOT EXISTS activity_run AFTER INSERT ON agent_run BEGIN INSERT INTO activity(task_id,detail) VALUES(NEW.task_id,'Agent started · '||COALESCE(NEW.model,'default model')); END;
        CREATE TRIGGER IF NOT EXISTS activity_end AFTER UPDATE OF state ON agent_run WHEN NEW.state!=OLD.state BEGIN INSERT INTO activity(task_id,detail) VALUES(NEW.task_id,'Agent '||NEW.state); END;").map_err(|e|e.to_string())?;
    // Keep crash recovery proportional to the number of unfinished exports.
    if !db
        .table_exists(None, "activity_dirty")
        .map_err(|e| e.to_string())?
    {
        db.execute_batch("BEGIN;
        CREATE TABLE activity_dirty(task_id TEXT PRIMARY KEY);
        INSERT INTO activity_dirty SELECT id FROM task;
        CREATE TRIGGER dirty_activity AFTER INSERT ON activity BEGIN INSERT OR IGNORE INTO activity_dirty VALUES(NEW.task_id); END;
        CREATE TRIGGER dirty_deleted_task AFTER DELETE ON task BEGIN INSERT OR IGNORE INTO activity_dirty VALUES(OLD.id); END;
        COMMIT;").map_err(|e|e.to_string())?;
    }
    fs::create_dir_all(root).map_err(|e| e.to_string())?;
    db.execute_batch("CREATE TRIGGER IF NOT EXISTS activity_tool AFTER INSERT ON tool_event BEGIN
        INSERT INTO activity(task_id,detail) SELECT task,'Tool '||json_extract(proposal,'$.tool')||' · '||NEW.state||' · '||COALESCE(json_extract(proposal,'$.path'),json_extract(proposal,'$.name'),'') FROM tool_review WHERE id=NEW.review; END;").map_err(|e| e.to_string())?;
    init_response_traces(db).map_err(|e| e.to_string())?;
    let mut q = db
        .prepare("SELECT task_id FROM activity_dirty")
        .map_err(|e| e.to_string())?;
    let dirty = q
        .query_map([], |r| r.get::<_, String>(0))
        .map_err(|e| e.to_string())?
        .collect::<rusqlite::Result<Vec<_>>>()
        .map_err(|e| e.to_string())?;
    Ok(dirty)
}
// The trigger and backfill commit together so restarting never duplicates receipts.
fn init_response_traces(db: &Connection) -> rusqlite::Result<()> {
    let tx = db.unchecked_transaction()?;
    if !tx.query_row("SELECT EXISTS(SELECT 1 FROM sqlite_schema WHERE type='trigger' AND name='activity_response')", [], |r| r.get::<_, bool>(0))? {
        let detail = "SELECT a.task_id, 'Provider response' ||
            coalesce(' · ' || c.provider, '') ||
            coalesce(' · ' || coalesce(json_extract(r.receipt,'$.model'), a.model), '') ||
            ' · ' || coalesce(json_extract(r.receipt,'$.total') || ' tokens', 'Token total unavailable') ||
            coalesce(' · input ' || json_extract(r.receipt,'$.input'), '') ||
            coalesce(' · output ' || json_extract(r.receipt,'$.output'), '') ||
            coalesce(' · cached input ' || json_extract(r.receipt,'$.cached_input'), '') ||
            coalesce(' · reasoning ' || json_extract(r.receipt,'$.reasoning'), '') ||
            CASE WHEN json_extract(r.receipt,'$.usd_ticks') IS NOT NULL
                 THEN printf(' · $%.10f', json_extract(r.receipt,'$.usd_ticks') / 10000000000.0) ELSE '' END AS detail
            FROM response_receipt r JOIN agent_run a ON a.id=r.run LEFT JOIN run_connection c ON c.id=a.id";
        tx.execute_batch(&format!("CREATE TRIGGER activity_response AFTER INSERT ON response_receipt BEGIN
            INSERT INTO activity(task_id,detail) {detail} WHERE r.rowid=NEW.rowid; END;
            INSERT INTO activity(task_id,detail,at)
            SELECT task_id,detail,'Time unavailable' FROM ({detail} ORDER BY r.rowid);"))?;
    }
    tx.commit()
}
pub fn stats(
    db: &Connection,
    id: &str,
) -> rusqlite::Result<code_one_protocol::response_usage::SessionStats> {
    db.query_row("SELECT count(*),count(*) FILTER(WHERE role='user'),count(*) FILTER(WHERE role='assistant'),
        (SELECT strftime('%Y-%m-%d %H:%M UTC',at) FROM activity WHERE task_id=?1 AND detail='Task created'
         AND NOT EXISTS(SELECT 1 FROM legacy_import WHERE local_id=?1) ORDER BY sequence LIMIT 1),
        (SELECT strftime('%Y-%m-%d %H:%M UTC',updated_ms/1000,'unixepoch') FROM task WHERE id=?1)
        FROM message WHERE task_id=?1", [id], |r| Ok(code_one_protocol::response_usage::SessionStats {
            messages:r.get::<_,i64>(0)? as u64,user:r.get::<_,i64>(1)? as u64,assistant:r.get::<_,i64>(2)? as u64,created:r.get(3)?,updated:r.get(4)?
        }))
}
pub fn read(db: &Connection, id: &str) -> Result<String, String> {
    let mut q = db
        .prepare("SELECT line FROM (SELECT 0 AS imported,0 AS historic,rowid AS seq,line FROM legacy_activity WHERE task=?1 UNION ALL SELECT 1,at='Time unavailable',sequence,at || '  ' || detail FROM activity WHERE task_id=?1) ORDER BY imported, historic DESC, seq")
        .map_err(|e| e.to_string())?;
    let rows = q
        .query_map([id], |r| Ok(format!("{}\n", r.get::<_, String>(0)?)))
        .map_err(|e| e.to_string())?;
    let mut text = String::new();
    for row in rows {
        text.push_str(&row.map_err(|e| e.to_string())?);
    }
    Ok(text)
}
pub(crate) fn filename(id: &str) -> String {
    use sha2::{Digest, Sha256};
    match uuid::Uuid::parse_str(id) {
        Ok(uuid) if uuid.to_string() == id => format!("{id}.log"),
        _ => format!("{:x}.log", Sha256::digest(id.as_bytes())),
    }
}
pub fn sync(db: &Connection, root: &Path, id: &str) -> Result<(), String> {
    export(db, root, id)?;
    db.execute("DELETE FROM activity_dirty WHERE task_id=?1", [id])
        .map_err(|e| e.to_string())?;
    Ok(())
}
fn export(db: &Connection, root: &Path, id: &str) -> Result<(), String> {
    let path = root.join(filename(id));
    if db
        .query_row("SELECT 1 FROM task WHERE id=?1", [id], |_| Ok(()))
        .optional()
        .map_err(|e| e.to_string())?
        .is_none()
    {
        return match fs::remove_file(path) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
            r => r.map_err(|e| e.to_string()),
        };
    }
    let text = read(db, id)?;
    if fs::read(&path).is_ok_and(|bytes| bytes == text.as_bytes()) {
        return Ok(());
    }
    let mut staged = tempfile::NamedTempFile::new_in(root).map_err(|e| e.to_string())?;
    staged
        .write_all(text.as_bytes())
        .map_err(|e| e.to_string())?;
    staged.persist(path).map_err(|e| e.to_string())?;
    Ok(())
}
