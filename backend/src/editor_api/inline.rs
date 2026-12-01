use super::{bad, field, lock};
use crate::provider::{self, ChatError, direct};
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
    #[serde(default)]
    enabled: bool,
    #[serde(default = "legacy_provider")]
    provider: String,
    origin: String,
    model: String,
}

fn legacy_provider() -> String {
    "ollama".into()
}

fn origin(provider: &str) -> io::Result<String> {
    if provider == "codex" {
        Ok(String::new())
    } else {
        direct::host(provider).map_err(io::Error::other)
    }
}

fn catalog(provider: &str) -> io::Result<(String, Vec<String>)> {
    let host = origin(provider)?;
    let models = if provider == "codex" {
        provider::probe().map(|info| info.models)
    } else {
        direct::models(provider)
    }
    .map_err(io::Error::other)?;
    if host != origin(provider)? {
        return Err(bad("Provider connection changed. Refresh models."));
    }
    Ok((host, models.into_iter().map(|m| m.id).collect()))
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
            Ok(file) => {
                let mut saved: Value = serde_json::from_reader(file)?;
                if saved.get("enabled").is_none() && saved.is_object() {
                    saved["enabled"] =
                        json!(saved["model"].as_str().is_some_and(|m| !m.is_empty()));
                }
                Ok(serde_json::from_value(saved)?)
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Choice::default()),
            Err(e) => Err(e),
        }
    }
    pub fn settings(&self, op: &str, r: &Value) -> io::Result<Value> {
        match op {
            "inlineSettings" => Ok(json!(self.choice()?)),
            "inlineModels" => {
                let provider = r["provider"].as_str().unwrap_or("ollama");
                let (host, models) = catalog(provider)?;
                Ok(json!({"origin":host,"provider":provider,"models":models}))
            }
            "inlineSet" => {
                let _guard = lock(&self.settings)?;
                let mut choice = self.choice()?;
                choice.enabled = r["enabled"]
                    .as_bool()
                    .ok_or_else(|| bad("Missing inline suggestion state"))?;
                if choice.enabled && r.get("model").is_some() {
                    choice.origin = field(r, "origin")?.into();
                    choice.model = field(r, "model")?.into();
                    choice.provider = r["provider"].as_str().unwrap_or("ollama").into();
                    let (host, models) = catalog(&choice.provider)?;
                    if host != choice.origin || !models.contains(&choice.model) {
                        return Err(bad("Choose an available model from this connection."));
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
            if !choice.enabled
                || choice.model.is_empty()
                || origin(&choice.provider)? != choice.origin
            {
                return Err(bad("Inline suggestions are off for this connection"));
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
            let reply = provider::stream_selected(
                &choice.provider,
                Some(&choice.model),
                Some(&choice.origin),
                &prompt,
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
