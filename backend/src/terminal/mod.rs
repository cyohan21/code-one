//! Human-operated shell sessions. A workspace grant sets the initial directory;
//! the terminal runs with the user's operating-system permissions.
mod session;
use crate::editor_api::EditorApi;
use serde_json::{Value, json};
use session::Session;
use std::{
    collections::HashMap,
    io,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};
use uuid::Uuid;

#[derive(Default)]
pub struct TerminalApi {
    sessions: Mutex<HashMap<String, Arc<Session>>>,
}

impl TerminalApi {
    pub fn dispatch(&self, editor: &EditorApi, request: Value) -> Result<Value, String> {
        let op = request["op"].as_str().ok_or("Missing terminal operation")?;
        let mut response = json!({"op":op,"id":request["id"],"ticket":request["ticket"]});
        match self.perform(editor, op, &request) {
            Ok(v) => response["value"] = v,
            Err(e) => response["error"] = json!(e.to_string()),
        }
        Ok(response)
    }

    fn perform(&self, editor: &EditorApi, op: &str, r: &Value) -> io::Result<Value> {
        let workspace = r["workspace"].as_str().unwrap_or_default();
        if op == "open" {
            let root = r["root"].as_u64().unwrap_or_default() as usize;
            let (_pin, cwd, lifetime) =
                editor.terminal_root(workspace, root, r["directory"].as_str().unwrap_or(""))?;
            let mut sessions = self.sessions.lock().map_err(poison)?;
            sessions.retain(|_, s| s.valid());
            if sessions.len() >= 16 {
                return Err(io::Error::other(
                    "Close an existing terminal before opening another",
                ));
            }
            let (rows, cols) = size(r)?;
            let s = Session::start(workspace, &cwd, rows, cols, lifetime)?;
            let id = Uuid::new_v4().to_string();
            sessions.insert(id.clone(), s);
            return Ok(json!({"id":id}));
        }
        if op == "list" {
            let sessions = self.sessions.lock().map_err(poison)?;
            return Ok(json!(
                sessions
                    .iter()
                    .filter(|(_, s)| s.workspace == workspace && s.valid())
                    .map(|(id, _)| id)
                    .collect::<Vec<_>>()
            ));
        }
        let id = r["id"].as_str().unwrap_or_default();
        let mut sessions = self.sessions.lock().map_err(poison)?;
        let s = sessions
            .get(id)
            .filter(|s| s.workspace == workspace && s.valid())
            .cloned()
            .ok_or_else(|| {
                io::Error::new(
                    io::ErrorKind::NotFound,
                    "Terminal session ended or workspace access changed",
                )
            })?;
        if op == "close" {
            sessions.remove(id);
            drop(sessions);
            s.terminate();
            return Ok(Value::Null);
        }
        drop(sessions);
        match op {
            "input" => {
                let text = r["text"]
                    .as_str()
                    .ok_or_else(|| io::Error::other("Missing terminal input"))?;
                if text.len() > 64 * 1024 {
                    return Err(io::Error::other("Terminal input exceeds 64 KiB"));
                }
                s.write(text.as_bytes())?;
                Ok(Value::Null)
            }
            "resize" => {
                let (rows, cols) = size(r)?;
                s.resize(rows, cols)?;
                Ok(Value::Null)
            }
            "read" => {
                let after = r["after"].as_u64();
                let scroll = r["scroll"].as_u64().unwrap_or(0).min(4096) as usize;
                Ok(s.snapshot(after, scroll, r["buffer"] == true)?)
            }
            "wait" => {
                let after = r["after"].as_u64();
                let deadline = Instant::now() + Duration::from_secs(1);
                loop {
                    let v = s.snapshot(after, 0, r["buffer"] == true)?;
                    if !v.is_null() || Instant::now() >= deadline {
                        return Ok(v);
                    }
                    std::thread::sleep(Duration::from_millis(25));
                }
            }
            _ => Err(io::Error::other("Unknown terminal operation")),
        }
    }
}

fn size(r: &Value) -> io::Result<(u16, u16)> {
    let rows = r["rows"].as_u64().unwrap_or(24);
    let cols = r["cols"].as_u64().unwrap_or(80);
    if !(2..=200).contains(&rows) || !(8..=500).contains(&cols) {
        return Err(io::Error::other(
            "Terminal size must be 2–200 rows and 8–500 columns",
        ));
    }
    Ok((rows as u16, cols as u16))
}
fn poison<T>(_: std::sync::PoisonError<T>) -> io::Error {
    io::Error::other("Terminal operation interrupted")
}
