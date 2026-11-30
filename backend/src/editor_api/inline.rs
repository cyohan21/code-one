use super::{bad, field, lock};
use crate::provider::{ChatError, direct};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    fs,
    io::{self, Write},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
};
use uuid::Uuid;

#[derive(Default, Serialize, Deserialize)]
struct Choice {
    origin: String,
    model: String,
}

#[derive(Default)]
pub(super) struct Inline {
    settings: Mutex<()>,
    clients: Mutex<HashMap<Uuid, (u64, Arc<AtomicBool>)>>,
}
impl Inline {
    fn choice(&self) -> io::Result<Choice> {
        let path = code_one_protocol::profile()?.join("editor-inline.json");
        match fs::File::open(path) {
            Ok(file) => Ok(serde_json::from_reader(file)?),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Choice::default()),
            Err(e) => Err(e),
        }
    }
    pub fn settings(&self, op: &str, r: &Value) -> io::Result<Value> {
        match op {
            "inlineSettings" => Ok(json!(self.choice()?)),
            "inlineModels" => {
                let host = direct::ollama_host().map_err(io::Error::other)?;
                let models = direct::models("ollama").map_err(io::Error::other)?;
                if direct::ollama_host().map_err(io::Error::other)? != host {
                    return Err(bad("Ollama connection changed; refresh models"));
                }
                Ok(
                    json!({"origin":host,"models":models.into_iter().map(|m|m.id).collect::<Vec<_>>()}),
                )
            }
            "inlineSet" => {
                let _guard = lock(&self.settings)?;
                let mut choice = Choice::default();
                if r["enabled"] == true {
                    choice.origin = field(r, "origin")?.into();
                    choice.model = field(r, "model")?.into();
                    if direct::ollama_host().map_err(io::Error::other)? != choice.origin
                        || !direct::models("ollama")
                            .map_err(io::Error::other)?
                            .iter()
                            .any(|m| m.id == choice.model)
                    {
                        return Err(bad(
                            "Choose a model available at the configured Ollama host",
                        ));
                    }
                }
                let dir = code_one_protocol::profile()?;
                let mut tmp = tempfile::NamedTempFile::new_in(&dir)?;
                serde_json::to_writer(&mut tmp, &choice)?;
                tmp.flush()?;
                tmp.as_file().sync_all()?;
                tmp.persist(dir.join("editor-inline.json"))?;
                for (_, flag) in lock(&self.clients)?.values() {
                    flag.store(true, Ordering::Release);
                }
                Ok(json!(choice))
            }
            _ => Err(bad("Unknown inline setting")),
        }
    }
    pub fn complete(&self, op: &str, r: &Value) -> io::Result<Value> {
        let client = Uuid::parse_str(field(r, "client")?).map_err(io::Error::other)?;
        let seq = r["seq"]
            .as_u64()
            .ok_or_else(|| bad("Missing completion sequence"))?;
        let cancel = Arc::new(AtomicBool::new(op == "inlineCancel"));
        let choice;
        {
            let _guard = lock(&self.settings)?;
            let mut clients = lock(&self.clients)?;
            if clients.get(&client).is_some_and(|(last, _)| *last >= seq) {
                return Ok(Value::Null);
            }
            if clients.len() >= 256 && !clients.contains_key(&client) {
                clients.retain(|_, (_, flag)| !flag.load(Ordering::Acquire));
            }
            if clients.len() >= 256 && !clients.contains_key(&client) {
                return Err(bad("Too many concurrent editor windows"));
            }
            if let Some((_, previous)) = clients.insert(client, (seq, cancel.clone())) {
                previous.store(true, Ordering::Release);
            }
            if op == "inlineCancel" {
                return Ok(Value::Null);
            }
            choice = self.choice()?;
        }
        let result = (|| {
            if choice.model.is_empty()
                || direct::ollama_host().map_err(io::Error::other)? != choice.origin
            {
                return Err(bad("Inline suggestions are off for this Ollama connection"));
            }
            let before = field(r, "before")?;
            let after = field(r, "after")?;
            if before.len() > 4096 || after.len() > 1024 {
                return Err(bad("Completion context is too large"));
            }
            let prompt = format!(
                "Complete the code at the cursor. Return only the short text to insert, without markdown fences, explanations, or repetition.\n\nBefore cursor:\n{before}\n\nAfter cursor:\n{after}"
            );
            let mut answer = String::new();
            let reply = direct::stream_at(
                &choice.origin,
                "ollama",
                &prompt,
                &choice.model,
                &cancel,
                |delta| {
                    if answer.len() < 4096 {
                        answer.extend(delta.chars().take(1024));
                    }
                },
            );
            match reply {
                Err(ChatError::Cancelled) => Ok(Value::Null),
                Err(ChatError::Unavailable(e)) => Err(io::Error::other(e)),
                Ok(()) if cancel.load(Ordering::Acquire) => Ok(Value::Null),
                Ok(()) => Ok(json!(
                    answer
                        .lines()
                        .next()
                        .unwrap_or("")
                        .trim_end()
                        .chars()
                        .take(240)
                        .collect::<String>()
                )),
            }
        })();
        cancel.store(true, Ordering::Release);
        result
    }
}
