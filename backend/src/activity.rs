//! SQLite is the source of truth; each task also gets a private, readable activity file.
use rusqlite::{Connection, OptionalExtension};
use std::{
    fs,
    io::{self, Write},
    path::Path,
};
pub fn init(db: &Connection, root: &Path) -> Result<(), String> {
    db.execute_batch("CREATE TABLE IF NOT EXISTS activity(sequence INTEGER PRIMARY KEY,task_id TEXT NOT NULL REFERENCES task(id) ON DELETE CASCADE, at TEXT NOT NULL DEFAULT(strftime('%Y-%m-%dT%H:%M:%fZ','now')),detail TEXT NOT NULL);
        CREATE INDEX IF NOT EXISTS activity_task ON activity(task_id,sequence);
        CREATE TRIGGER IF NOT EXISTS activity_create AFTER INSERT ON task BEGIN INSERT INTO activity(task_id,detail) VALUES(NEW.id,'Task created'); END;
        CREATE TRIGGER IF NOT EXISTS activity_archive AFTER UPDATE OF archived ON task WHEN NEW.archived!=OLD.archived BEGIN INSERT INTO activity(task_id,detail) VALUES(NEW.id,CASE NEW.archived WHEN 1 THEN 'Task archived' ELSE 'Task restored' END); END;
        CREATE TRIGGER IF NOT EXISTS activity_run AFTER INSERT ON agent_run BEGIN INSERT INTO activity(task_id,detail) VALUES(NEW.task_id,'Agent started · '||COALESCE(NEW.model,'default model')); END;
        CREATE TRIGGER IF NOT EXISTS activity_end AFTER UPDATE OF state ON agent_run WHEN NEW.state!=OLD.state BEGIN INSERT INTO activity(task_id,detail) VALUES(NEW.task_id,'Agent '||NEW.state); END;").map_err(|e|e.to_string())?;
    fs::create_dir_all(root).map_err(|e| e.to_string())?;
    for entry in fs::read_dir(root).map_err(|e| e.to_string())?.flatten() {
        let file = entry.path();
        if file.extension().is_some_and(|ext| ext == "log")
            && let Some(id) = file.file_stem().and_then(|s| s.to_str())
            && uuid::Uuid::parse_str(id).is_ok()
        {
            sync(db, root, id)?;
        }
    }
    let mut q = db
        .prepare("SELECT DISTINCT task_id FROM activity")
        .map_err(|e| e.to_string())?;
    for id in q
        .query_map([], |r| r.get::<_, String>(0))
        .map_err(|e| e.to_string())?
    {
        let id = id.map_err(|e| e.to_string())?;
        if !root.join(format!("{id}.log")).exists() {
            sync(db, root, &id)?;
        }
    }
    Ok(())
}
pub fn read(db: &Connection, id: &str) -> Result<String, String> {
    let mut q = db
        .prepare("SELECT at,detail FROM activity WHERE task_id=?1 ORDER BY sequence")
        .map_err(|e| e.to_string())?;
    let rows = q
        .query_map([id], |r| {
            Ok(format!(
                "{}  {}\n",
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?
            ))
        })
        .map_err(|e| e.to_string())?;
    let mut text = String::new();
    for row in rows {
        text.push_str(&row.map_err(|e| e.to_string())?);
    }
    Ok(text)
}
pub fn sync(db: &Connection, root: &Path, id: &str) -> Result<(), String> {
    if uuid::Uuid::parse_str(id).is_err() {
        return Ok(());
    }
    let path = root.join(format!("{id}.log"));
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
    let mut staged = tempfile::NamedTempFile::new_in(root).map_err(|e| e.to_string())?;
    staged
        .write_all(text.as_bytes())
        .map_err(|e| e.to_string())?;
    staged.persist(path).map_err(|e| e.to_string())?;
    Ok(())
}
