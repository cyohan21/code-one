//! Durable daily task lists and the user's focus preferences.
use chrono::{Local, Utc};
use rusqlite::{Connection, params};
use serde::Serialize;
use serde_json::{Value, json};
use uuid::Uuid;

// Task tracking can ship while enforcement is in progress, but never present focus as active
// until all three approved restriction adapters are available.
const ENFORCEMENT_READY: bool = false;

#[derive(Serialize)]
struct Item {
    id: String,
    list: String,
    title: String,
    repeat: String,
    completed: bool,
}

#[derive(Serialize)]
struct List {
    id: String,
    name: String,
    items: Vec<Item>,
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
            repeat TEXT NOT NULL CHECK(repeat IN ('daily','once')), created_ms INTEGER NOT NULL
        );
        CREATE INDEX IF NOT EXISTS todo_item_list ON todo_item(list_id,created_ms,id);
        CREATE TABLE IF NOT EXISTS todo_completion(
            item_id TEXT NOT NULL REFERENCES todo_item(id) ON DELETE CASCADE,
            local_date TEXT NOT NULL, completed_ms INTEGER NOT NULL,
            PRIMARY KEY(item_id,local_date)
        );
        CREATE TABLE IF NOT EXISTS focus_settings(
            slot INTEGER PRIMARY KEY CHECK(slot=1), enabled INTEGER NOT NULL DEFAULT 0 CHECK(enabled IN (0,1)),
            lists TEXT NOT NULL DEFAULT '[]', domains TEXT NOT NULL DEFAULT '[]', apps TEXT NOT NULL DEFAULT '[]'
        );
        INSERT OR IGNORE INTO focus_settings(slot) VALUES(1);
        CREATE TABLE IF NOT EXISTS focus_unlock(
            id TEXT PRIMARY KEY NOT NULL, local_date TEXT NOT NULL, unlocked_ms INTEGER NOT NULL
        );
        CREATE INDEX IF NOT EXISTS focus_unlock_day ON focus_unlock(local_date,unlocked_ms DESC);
        CREATE TABLE IF NOT EXISTS focus_history(
            id TEXT PRIMARY KEY NOT NULL, local_date TEXT NOT NULL, event TEXT NOT NULL,
            happened_ms INTEGER NOT NULL, details TEXT NOT NULL DEFAULT '{}'
        );",
    )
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
        .prepare("SELECT id,name FROM todo_list WHERE archived=0 ORDER BY created_ms,id")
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
                   SELECT 1 FROM todo_completion c WHERE c.item_id=i.id AND c.local_date=?2)
                 FROM todo_item i WHERE i.list_id=?1 AND (i.repeat='daily' OR date(i.created_ms/1000,'unixepoch','localtime')<=?2)
                 ORDER BY i.created_ms,i.id",
            )
            .map_err(|e| e.to_string())?;
        let items = items
            .query_map(params![list_id, date], |r| {
                Ok(Item {
                    id: r.get(0)?,
                    list: list_id.clone(),
                    title: r.get(1)?,
                    repeat: r.get(2)?,
                    completed: r.get(3)?,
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

fn string_array(
    value: &Value,
    key: &str,
    max_count: usize,
    max_len: usize,
) -> Result<Vec<String>, String> {
    let values = value[key]
        .as_array()
        .ok_or_else(|| format!("{key} must be a list"))?;
    if values.len() > max_count {
        return Err(format!("Too many {key}"));
    }
    values
        .iter()
        .map(|entry| {
            let value = entry.as_str().unwrap_or_default().trim();
            if value.is_empty() || value.len() > max_len {
                return Err(format!("Invalid {key} entry"));
            }
            Ok(value.to_owned())
        })
        .collect()
}

fn normalized_domains(value: &Value) -> Result<Vec<String>, String> {
    string_array(value, "domains", 200, 253)?
        .into_iter()
        .map(|domain| {
            let domain = domain
                .trim_start_matches("https://")
                .trim_start_matches("http://")
                .trim_end_matches('/')
                .to_ascii_lowercase();
            if domain.is_empty()
                || domain.contains('/')
                || domain.contains(' ')
                || !domain.contains('.')
                || domain.starts_with('.')
                || domain.ends_with('.')
            {
                return Err(format!("Invalid website domain: {domain}"));
            }
            Ok(domain)
        })
        .collect()
}

fn normalized_apps(value: &Value) -> Result<Vec<Value>, String> {
    let values = value["apps"]
        .as_array()
        .ok_or_else(|| "apps must be a list".to_owned())?;
    if values.len() > 100 {
        return Err("Too many apps".into());
    }
    let mut apps: Vec<Value> = Vec::with_capacity(values.len());
    for entry in values {
        let (id, name) = if let Some(id) = entry.as_str() {
            (id.trim(), id.trim())
        } else {
            (
                entry["id"].as_str().unwrap_or_default().trim(),
                entry["name"].as_str().unwrap_or_default().trim(),
            )
        };
        if id.is_empty() || id.len() > 1024 || name.is_empty() || name.len() > 255 {
            return Err("Invalid apps entry".into());
        }
        if !apps.iter().any(|app| app["id"].as_str() == Some(id)) {
            apps.push(json!({"id":id,"name":name}));
        }
    }
    Ok(apps)
}

fn save_focus(db: &Connection, request: &Value) -> Result<(), String> {
    let selected = string_array(request, "lists", 100, 64)?;
    let domains = normalized_domains(request)?;
    let apps = normalized_apps(request)?;
    let enabled = request["enabled"]
        .as_bool()
        .ok_or("Choose whether focus mode is enabled")?;
    if enabled && !ENFORCEMENT_READY {
        return Err("Focus mode is held until all restriction paths are ready".into());
    }
    if enabled && selected.is_empty() {
        return Err("Choose at least one task list before enabling focus mode".into());
    }
    for id in &selected {
        let exists: bool = db
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM todo_list WHERE id=?1 AND archived=0)",
                [id],
                |r| r.get(0),
            )
            .map_err(|e| e.to_string())?;
        if !exists {
            return Err("One of the selected task lists no longer exists".into());
        }
    }
    db.execute(
        "UPDATE focus_settings SET enabled=?1,lists=?2,domains=?3,apps=?4 WHERE slot=1",
        params![
            enabled,
            serde_json::to_string(&selected).map_err(|e| e.to_string())?,
            serde_json::to_string(&domains).map_err(|e| e.to_string())?,
            serde_json::to_string(&apps).map_err(|e| e.to_string())?
        ],
    )
    .map_err(|e| e.to_string())?;
    Ok(())
}

pub fn dispatch(db: &mut Connection, request: &Value) -> Result<Value, String> {
    let action = request["action"].as_str().unwrap_or_default();
    let date = today();
    match action {
        "tasks.list" => {
            let lists = lists(db, &date)?;
            let focus: (bool, String, String, String) = db
                .query_row(
                    "SELECT enabled,lists,domains,apps FROM focus_settings WHERE slot=1",
                    [],
                    |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
                )
                .map_err(|e| e.to_string())?;
            let unlocked: bool = db
                .query_row(
                    "SELECT EXISTS(SELECT 1 FROM focus_unlock WHERE local_date=?1)",
                    [&date],
                    |r| r.get(0),
                )
                .map_err(|e| e.to_string())?;
            let lists_selected: Vec<String> =
                serde_json::from_str(&focus.1).map_err(|e| e.to_string())?;
            let domains: Vec<String> = serde_json::from_str(&focus.2).map_err(|e| e.to_string())?;
            let stored_apps: Vec<Value> =
                serde_json::from_str(&focus.3).map_err(|e| e.to_string())?;
            let apps = normalized_apps(&json!({"apps":stored_apps}))?;
            let required = lists
                .iter()
                .filter(|list| lists_selected.contains(&list.id))
                .collect::<Vec<_>>();
            let complete = !required.is_empty()
                && required
                    .iter()
                    .all(|list| list.items.iter().all(|item| item.completed));
            Ok(
                json!({"page":"tasks","date":date,"lists":lists,"focus":{"enabled":focus.0,"lists":lists_selected,"domains":domains,"apps":apps,"unlocked":unlocked,"complete":complete,"ready":ENFORCEMENT_READY,"active":ENFORCEMENT_READY && focus.0 && !unlocked && !complete}}),
            )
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
                    "UPDATE todo_list SET name=?2 WHERE id=?1 AND archived=0",
                    params![id, name],
                )
                .map_err(|e| e.to_string())?;
            if changed == 0 {
                return Err("Task list not found".into());
            }
            dispatch(db, &json!({"action":"tasks.list"}))
        }
        "tasks.archive_list" => {
            let id = text(request, "id", 64)?;
            let changed = db
                .execute("UPDATE todo_list SET archived=1 WHERE id=?1", [&id])
                .map_err(|e| e.to_string())?;
            if changed == 0 {
                return Err("Task list not found".into());
            }
            let saved: String = db
                .query_row("SELECT lists FROM focus_settings WHERE slot=1", [], |r| {
                    r.get(0)
                })
                .map_err(|e| e.to_string())?;
            let mut selected: Vec<String> =
                serde_json::from_str(&saved).map_err(|e| e.to_string())?;
            selected.retain(|list| list != &id);
            db.execute(
                "UPDATE focus_settings SET lists=?1 WHERE slot=1",
                [serde_json::to_string(&selected).map_err(|e| e.to_string())?],
            )
            .map_err(|e| e.to_string())?;
            dispatch(db, &json!({"action":"tasks.list"}))
        }
        "tasks.create_item" => {
            let list = text(request, "list", 64)?;
            let title = text(request, "title", 300)?;
            let repeat = request["repeat"].as_str().unwrap_or("daily");
            if !matches!(repeat, "daily" | "once") {
                return Err("Choose daily or once".into());
            }
            let exists: bool = db
                .query_row(
                    "SELECT EXISTS(SELECT 1 FROM todo_list WHERE id=?1 AND archived=0)",
                    [&list],
                    |r| r.get(0),
                )
                .map_err(|e| e.to_string())?;
            if !exists {
                return Err("Task list not found".into());
            }
            db.execute(
                "INSERT INTO todo_item(id,list_id,title,repeat,created_ms) VALUES(?1,?2,?3,?4,?5)",
                params![
                    Uuid::new_v4().to_string(),
                    list,
                    title,
                    repeat,
                    Utc::now().timestamp_millis()
                ],
            )
            .map_err(|e| e.to_string())?;
            dispatch(db, &json!({"action":"tasks.list"}))
        }
        "tasks.complete" => {
            let id = text(request, "id", 64)?;
            let completed = request["completed"]
                .as_bool()
                .ok_or("Choose a completion state")?;
            if completed {
                db.execute("INSERT OR IGNORE INTO todo_completion(item_id,local_date,completed_ms) SELECT id,?2,?3 FROM todo_item WHERE id=?1", params![id,date,Utc::now().timestamp_millis()]).map_err(|e| e.to_string())?;
            } else {
                db.execute(
                    "DELETE FROM todo_completion WHERE item_id=?1 AND local_date=?2",
                    params![id, date],
                )
                .map_err(|e| e.to_string())?;
            }
            dispatch(db, &json!({"action":"tasks.list"}))
        }
        "tasks.delete_item" => {
            let id = text(request, "id", 64)?;
            let changed = db
                .execute("DELETE FROM todo_item WHERE id=?1", [&id])
                .map_err(|e| e.to_string())?;
            if changed == 0 {
                return Err("Task not found".into());
            }
            dispatch(db, &json!({"action":"tasks.list"}))
        }
        "focus.save" => {
            save_focus(db, request)?;
            dispatch(db, &json!({"action":"tasks.list"}))
        }
        "focus.unlock" => {
            if !ENFORCEMENT_READY {
                return Err("Focus mode is not active yet".into());
            }
            db.execute(
                "INSERT INTO focus_unlock(id,local_date,unlocked_ms) VALUES(?1,?2,?3)",
                params![
                    Uuid::new_v4().to_string(),
                    date,
                    Utc::now().timestamp_millis()
                ],
            )
            .map_err(|e| e.to_string())?;
            db.execute("INSERT INTO focus_history(id,local_date,event,happened_ms,details) VALUES(?1,?2,'unlocked',?3,'{}')", params![Uuid::new_v4().to_string(),date,Utc::now().timestamp_millis()]).map_err(|e|e.to_string())?;
            dispatch(db, &json!({"action":"tasks.list"}))
        }
        _ => Err("Unknown task or focus action".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn database() -> Connection {
        let db = Connection::open_in_memory().unwrap();
        init(&db).unwrap();
        db
    }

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

    #[test]
    fn focus_rejects_bad_domains_and_cannot_activate_before_adapters_are_ready() {
        let mut db = database();
        let created = dispatch(
            &mut db,
            &json!({"action":"tasks.create_list","name":"Today"}),
        )
        .unwrap();
        let list = created["lists"][0]["id"].as_str().unwrap();
        assert!(dispatch(&mut db, &json!({"action":"focus.save","enabled":false,"lists":[list],"domains":["example.com/path"],"apps":[]})).is_err());
        assert!(dispatch(&mut db, &json!({"action":"focus.save","enabled":true,"lists":[list],"domains":["https://example.com"],"apps":[]})).is_err());
        let state = dispatch(&mut db, &json!({"action":"tasks.list"})).unwrap();
        assert_eq!(state["focus"]["ready"], false);
        assert_eq!(state["focus"]["active"], false);
    }
}
