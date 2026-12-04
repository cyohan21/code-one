//! Durable to-do lists and tasks.
use chrono::{DateTime, Local, Utc};
use rusqlite::{Connection, params};
use serde::Serialize;
use serde_json::{Value, json};
use uuid::Uuid;

#[derive(Serialize)]
struct Item {
    id: String,
    list: String,
    title: String,
    repeat: String,
    completed: bool,
    due_at: Option<String>,
    parent: Option<String>,
    overdue: bool,
}

#[derive(Serialize)]
struct List {
    id: String,
    name: String,
    items: Vec<Item>,
}

fn deadline(request: &Value) -> Result<Option<String>, String> {
    let value = match &request["due_at"] {
        Value::Null => "",
        Value::String(value) => value.trim(),
        _ => return Err("Enter a valid due date".into()),
    };
    if value.is_empty() {
        return Ok(None);
    }
    DateTime::parse_from_rfc3339(value)
        .map(|date| Some(date.with_timezone(&Utc).to_rfc3339()))
        .map_err(|_| "Enter a valid date and time with a timezone".into())
}

fn today() -> String {
    Local::now().format("%Y-%m-%d").to_string()
}

pub fn init(db: &Connection) -> rusqlite::Result<()> {
    db.execute_batch(
        "CREATE TABLE IF NOT EXISTS todo_list(
            id TEXT PRIMARY KEY NOT NULL, name TEXT NOT NULL CHECK(length(name) BETWEEN 1 AND 120),
            created_ms INTEGER NOT NULL, archived INTEGER NOT NULL DEFAULT 0 CHECK(archived IN (0,1))
        );
        CREATE TABLE IF NOT EXISTS todo_item(
            id TEXT PRIMARY KEY NOT NULL, list_id TEXT NOT NULL REFERENCES todo_list(id) ON DELETE CASCADE,
            title TEXT NOT NULL CHECK(length(title) BETWEEN 1 AND 300),
            repeat TEXT NOT NULL CHECK(repeat IN ('daily','once')), created_ms INTEGER NOT NULL,
            due_at TEXT
        );
        CREATE INDEX IF NOT EXISTS todo_item_list ON todo_item(list_id,created_ms,id);
        CREATE TABLE IF NOT EXISTS todo_completion(
            item_id TEXT NOT NULL REFERENCES todo_item(id) ON DELETE CASCADE,
            local_date TEXT NOT NULL, completed_ms INTEGER NOT NULL,
            PRIMARY KEY(item_id,local_date)
        );
         DROP TABLE IF EXISTS focus_history;
         DROP TABLE IF EXISTS focus_unlock;
         DROP TABLE IF EXISTS focus_settings;",
    )?;
    let has_due_at = {
        let mut statement = db.prepare("PRAGMA table_info(todo_item)")?;
        let columns = statement.query_map([], |row| row.get::<_, String>(1))?;
        columns.filter_map(Result::ok).any(|name| name == "due_at")
    };
    if !has_due_at {
        db.execute("ALTER TABLE todo_item ADD COLUMN due_at TEXT", [])?;
    }
    let columns = db
        .prepare("PRAGMA table_info(todo_item)")?
        .query_map([], |row| row.get::<_, String>(1))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    if !columns.iter().any(|name| name == "parent_id") {
        db.execute("ALTER TABLE todo_item ADD COLUMN parent_id TEXT REFERENCES todo_item(id) ON DELETE CASCADE", [])?;
    }
    db.execute(
        "CREATE INDEX IF NOT EXISTS todo_item_parent ON todo_item(parent_id)",
        [],
    )?;
    Ok(())
}

fn text(value: &Value, key: &str, maximum: usize) -> Result<String, String> {
    let value = value[key].as_str().unwrap_or_default().trim();
    if value.is_empty() || value.len() > maximum {
        return Err(format!(
            "Enter a value of 1 to {maximum} characters for {key}"
        ));
    }
    Ok(value.to_owned())
}

fn lists(db: &Connection, date: &str) -> Result<Vec<List>, String> {
    let mut query = db
        .prepare("SELECT id,name FROM todo_list ORDER BY created_ms,id")
        .map_err(|e| e.to_string())?;
    let rows = query
        .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))
        .map_err(|e| e.to_string())?
        .collect::<rusqlite::Result<Vec<_>>>()
        .map_err(|e| e.to_string())?;
    let mut output = Vec::with_capacity(rows.len());
    for (list_id, name) in rows {
        let mut items = db
            .prepare(
                "SELECT i.id,i.title,i.repeat,EXISTS(
                   SELECT 1 FROM todo_completion c WHERE c.item_id=i.id AND (i.repeat='once' OR c.local_date=?2)),i.due_at,i.parent_id
                 FROM todo_item i WHERE i.list_id=?1 AND (i.repeat='daily' OR date(i.created_ms/1000,'unixepoch','localtime')<=?2)
                 ORDER BY i.created_ms,i.id",
            )
            .map_err(|e| e.to_string())?;
        let items = items
            .query_map(params![list_id, date], |r| {
                let completed = r.get::<_, bool>(3)?;
                Ok(Item {
                    id: r.get(0)?,
                    list: list_id.clone(),
                    title: r.get(1)?,
                    repeat: r.get(2)?,
                    completed,
                    due_at: r.get(4)?,
                    parent: r.get(5)?,
                    overdue: !completed
                        && r.get::<_, Option<String>>(4)?
                            .and_then(|v| DateTime::parse_from_rfc3339(&v).ok())
                            .is_some_and(|v| v.timestamp_millis() < Utc::now().timestamp_millis()),
                })
            })
            .map_err(|e| e.to_string())?
            .collect::<rusqlite::Result<Vec<_>>>()
            .map_err(|e| e.to_string())?;
        output.push(List {
            id: list_id,
            name,
            items,
        });
    }
    Ok(output)
}

pub fn dispatch(db: &mut Connection, request: &Value) -> Result<Value, String> {
    let action = request["action"].as_str().unwrap_or_default();
    let date = today();
    match action {
        "tasks.list" => {
            let lists = lists(db, &date)?;
            Ok(json!({"page":"tasks","date":date,"lists":lists}))
        }

        "tasks.create_list" => {
            let name = text(request, "name", 120)?;
            db.execute(
                "INSERT INTO todo_list(id,name,created_ms) VALUES(?1,?2,?3)",
                params![
                    Uuid::new_v4().to_string(),
                    name,
                    Utc::now().timestamp_millis()
                ],
            )
            .map_err(|e| e.to_string())?;
            dispatch(db, &json!({"action":"tasks.list"}))
        }
        "tasks.rename_list" => {
            let id = text(request, "id", 64)?;
            let name = text(request, "name", 120)?;
            let changed = db
                .execute(
                    "UPDATE todo_list SET name=?2 WHERE id=?1",
                    params![id, name],
                )
                .map_err(|e| e.to_string())?;
            if changed == 0 {
                return Err("Task list not found".into());
            }
            dispatch(db, &json!({"action":"tasks.list"}))
        }
        "tasks.delete_list" => {
            let id = text(request, "id", 64)?;
            let transaction = db.transaction().map_err(|e| e.to_string())?;
            transaction.execute("DELETE FROM todo_completion WHERE item_id IN (SELECT id FROM todo_item WHERE list_id=?1)", [&id]).map_err(|e| e.to_string())?;
            transaction
                .execute("DELETE FROM todo_item WHERE list_id=?1", [&id])
                .map_err(|e| e.to_string())?;
            transaction
                .execute("DELETE FROM todo_list WHERE id=?1", [&id])
                .map_err(|e| e.to_string())?;
            transaction.commit().map_err(|e| e.to_string())?;
            dispatch(db, &json!({"action":"tasks.list"}))
        }
        "tasks.set_due" => {
            let id = text(request, "id", 64)?;
            let due = deadline(request)?;
            if db
                .execute(
                    "UPDATE todo_item SET due_at=?2 WHERE id=?1",
                    params![id, due],
                )
                .map_err(|e| e.to_string())?
                == 0
            {
                return Err("Task not found".into());
            }
            dispatch(db, &json!({"action":"tasks.list"}))
        }
        "tasks.create_item" => {
            let list = text(request, "list", 64)?;
            let title = text(request, "title", 300)?;
            let parent = match &request["parent"] {
                Value::Null => None,
                Value::String(id) if !id.is_empty() && id.len() <= 64 => Some(id.clone()),
                _ => return Err("Choose a valid parent task".into()),
            };
            if let Some(parent) = &parent {
                let valid: bool = db.query_row("SELECT EXISTS(SELECT 1 FROM todo_item WHERE id=?1 AND list_id=?2 AND parent_id IS NULL)", params![parent,list], |r| r.get(0)).map_err(|e| e.to_string())?;
                if !valid {
                    return Err("Choose a parent task in the same list".into());
                }
            }
            let due = deadline(request)?;
            let repeat = request["repeat"].as_str().unwrap_or("once");
            if !matches!(repeat, "daily" | "once") {
                return Err("Choose daily or once".into());
            }
            let exists: bool = db
                .query_row(
                    "SELECT EXISTS(SELECT 1 FROM todo_list WHERE id=?1)",
                    [&list],
                    |r| r.get(0),
                )
                .map_err(|e| e.to_string())?;
            if !exists {
                return Err("Task list not found".into());
            }
            let transaction = db.transaction().map_err(|e| e.to_string())?;
            transaction.execute(
                "INSERT INTO todo_item(id,list_id,title,repeat,created_ms,due_at,parent_id) VALUES(?1,?2,?3,?4,?5,?6,?7)",
                params![
                    Uuid::new_v4().to_string(),
                    list,
                    title,
                    repeat,
                    Utc::now().timestamp_millis(),
                    due,
                    parent
                ],
            )
            .map_err(|e| e.to_string())?;
            if let Some(parent) = &parent {
                transaction
                    .execute("DELETE FROM todo_completion WHERE item_id=?1", [parent])
                    .map_err(|e| e.to_string())?;
            }
            transaction.commit().map_err(|e| e.to_string())?;
            let mut reply = dispatch(db, &json!({"action":"tasks.list"}))?;
            reply["created_parent"] = json!(parent);
            Ok(reply)
        }
        "tasks.complete" => {
            let id = text(request, "id", 64)?;
            let completed = request["completed"]
                .as_bool()
                .ok_or("Choose a completion state")?;
            let transaction = db.transaction().map_err(|e| e.to_string())?;
            if completed {
                let pending: bool = transaction.query_row("SELECT EXISTS(SELECT 1 FROM todo_item child WHERE child.parent_id=?1 AND NOT EXISTS(SELECT 1 FROM todo_completion c WHERE c.item_id=child.id AND (child.repeat='once' OR c.local_date=?2)))", params![id,date], |r| r.get(0)).map_err(|e| e.to_string())?;
                if pending {
                    return Err("Complete all subtasks before completing this task".into());
                }
                transaction.execute("INSERT OR IGNORE INTO todo_completion(item_id,local_date,completed_ms) SELECT id,?2,?3 FROM todo_item WHERE id=?1", params![id,date,Utc::now().timestamp_millis()]).map_err(|e| e.to_string())?;
            } else {
                transaction.execute("DELETE FROM todo_completion WHERE item_id=?1 AND (local_date=?2 OR EXISTS(SELECT 1 FROM todo_item WHERE id=?1 AND repeat='once'))", params![id,date]).map_err(|e| e.to_string())?;
                transaction.execute("DELETE FROM todo_completion WHERE item_id=(SELECT parent_id FROM todo_item WHERE id=?1)", [&id]).map_err(|e| e.to_string())?;
            }
            transaction.commit().map_err(|e| e.to_string())?;
            dispatch(db, &json!({"action":"tasks.list"}))
        }
        "tasks.delete_item" => {
            let id = text(request, "id", 64)?;
            let transaction = db.transaction().map_err(|e| e.to_string())?;
            transaction.execute("DELETE FROM todo_completion WHERE item_id IN (SELECT id FROM todo_item WHERE id=?1 OR parent_id=?1)", [&id]).map_err(|e| e.to_string())?;
            let changed = transaction
                .execute("DELETE FROM todo_item WHERE id=?1 OR parent_id=?1", [&id])
                .map_err(|e| e.to_string())?;
            if changed == 0 {
                return Err("Task not found".into());
            }
            transaction.commit().map_err(|e| e.to_string())?;
            dispatch(db, &json!({"action":"tasks.list"}))
        }

        _ => Err("Unknown task action".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tasks_create_complete_and_reload() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("tasks.sqlite");
        let mut db = Connection::open(&path).unwrap();
        init(&db).unwrap();
        let created = dispatch(
            &mut db,
            &json!({"action":"tasks.create_list","name":"Today"}),
        )
        .unwrap();
        let list = created["lists"][0]["id"].as_str().unwrap().to_owned();
        let created = dispatch(
            &mut db,
            &json!({"action":"tasks.create_item","list":list,"title":"Review PR","repeat":"daily"}),
        )
        .unwrap();
        let item = created["lists"][0]["items"][0]["id"]
            .as_str()
            .unwrap()
            .to_owned();
        assert_eq!(created["lists"][0]["items"][0]["completed"], false);

        let completed = dispatch(
            &mut db,
            &json!({"action":"tasks.complete","id":item,"completed":true}),
        )
        .unwrap();
        assert_eq!(completed["lists"][0]["items"][0]["completed"], true);
        drop(db);

        let mut db = Connection::open(path).unwrap();
        init(&db).unwrap();
        let reloaded = dispatch(&mut db, &json!({"action":"tasks.list"})).unwrap();
        assert_eq!(reloaded["lists"][0]["items"][0]["completed"], true);
    }
}
