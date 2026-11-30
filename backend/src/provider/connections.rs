//! Verified model catalogs are process-local and short lived. Only model/host preference persists.
use super::{direct, probe};
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    sync::{Mutex, OnceLock},
    time::{Duration, Instant},
};
struct Catalog {
    origin: String,
    models: Value,
    seen: Instant,
}
fn cache() -> &'static Mutex<HashMap<String, Catalog>> {
    static CACHE: OnceLock<Mutex<HashMap<String, Catalog>>> = OnceLock::new();
    CACHE.get_or_init(Mutex::default)
}
pub fn context(id: &str, host: Option<&str>, model: &str) -> Option<super::ContextLimit> {
    let cache = cache().lock().ok()?;
    let c = cache.get(id)?;
    if c.seen.elapsed() >= Duration::from_secs(300) || host.is_some_and(|h| h != c.origin) {
        return None;
    }
    let model = c.models.as_array()?.iter().find(|m| m["id"] == model)?;
    serde_json::from_value(model["context"].clone()).ok()
}
pub(crate) fn remember_codex(models: &Value) {
    if let Ok(mut cache) = cache().lock() {
        cache.insert(
            "codex".into(),
            Catalog {
                origin: String::new(),
                models: models.clone(),
                seen: Instant::now(),
            },
        );
    }
}
pub(crate) fn forget(id: &str) {
    if let Ok(mut cache) = cache().lock() {
        cache.remove(id);
    }
}
fn rows() -> Result<Vec<Value>, String> {
    let mut rows = direct::statuses()?;
    rows.insert(
        0,
        json!({"id":"codex","host":"","auth":"Local Codex login","canStore":false}),
    );
    let mut cache = cache()
        .lock()
        .map_err(|_| "Could not load verified models.")?;
    cache.retain(|_, c| c.seen.elapsed() < Duration::from_secs(300));
    for row in &mut rows {
        if let Some(c) = row["id"]
            .as_str()
            .and_then(|id| cache.get(id))
            .filter(|c| row["host"] == c.origin && row["auth"] != "Missing key")
        {
            row["models"] = c.models.clone();
            row["validFor"] = json!(300u64.saturating_sub(c.seen.elapsed().as_secs()));
        }
    }
    Ok(rows)
}
pub(crate) fn snapshot() -> Result<Value, String> {
    Ok(json!({"rows":rows()?,"selection":direct::choice()?}))
}
pub(crate) fn action(request: &Value) -> Result<Value, String> {
    let id = request["provider"].as_str().unwrap_or("");
    let before = rows()?;
    let provider = before.iter().find(|r| r["id"] == id);
    let fixed = provider.and_then(|r| r["host"].as_str()).unwrap_or("");
    match request["action"].as_str() {
        Some("connections") => {}
        Some("check") => {
            forget(id);
            let list = if id == "codex" {
                probe()?.models
            } else {
                direct::models(id)?
            };
            // The host might have changed while model discovery was in flight.
            let after = rows()?;
            if !after.iter().any(|r| r["id"] == id && r["host"] == fixed) {
                return Err("The provider address changed. Verify the connection again.".into());
            }
            cache()
                .lock()
                .map_err(|_| "Could not save the verified model list.")?
                .insert(
                    id.into(),
                    Catalog {
                        origin: fixed.into(),
                        models: json!(list),
                        seen: Instant::now(),
                    },
                );
        }
        Some("set_host") => {
            direct::set_host(request["host"].as_str().ok_or("Enter an Ollama host.")?)?;
            forget("ollama");
        }
        Some("set_key") => {
            direct::save_key(
                id,
                request["host"].as_str().unwrap_or(""),
                request["key"].as_str().ok_or("Enter an API key.")?,
            )?;
            forget(id);
        }
        Some("forget_key") => {
            direct::forget_key(id, request["host"].as_str().unwrap_or(""))?;
            forget(id);
        }
        Some("choose") => {
            let model = request["model"].as_str().ok_or("Choose a model.")?;
            if !provider
                .and_then(|r| r["models"].as_array())
                .is_some_and(|models| models.iter().any(|m| m["id"] == model))
                || request["host"] != fixed
            {
                return Err("Verify the connection before choosing this model.".into());
            }
            direct::set_choice(id, model, fixed)?;
        }
        _ => return Err("Unknown connection operation.".into()),
    }
    snapshot()
}

/// Restore a user's chosen provider after restarting Code One or catalog expiry.
/// Never poll a new origin merely because the Ollama address changed.
pub(crate) fn restore_choice() {
    let Ok(selection) = direct::choice() else {
        return;
    };
    let Some(id) = selection["provider"].as_str().filter(|id| *id != "codex") else {
        return;
    };
    let Ok(rows) = rows() else {
        return;
    };
    let Some(row) = rows
        .iter()
        .find(|r| r["id"] == id && r["host"] == selection["host"])
    else {
        return;
    };
    if row["models"].is_array() || row["auth"] == "Missing key" {
        return;
    }
    static LAST: OnceLock<Mutex<HashMap<String, Instant>>> = OnceLock::new();
    let key = format!("{id}:{}", row["host"]);
    {
        let Ok(mut checks) = LAST.get_or_init(Mutex::default).lock() else {
            return;
        };
        if checks
            .get(&key)
            .is_some_and(|t| t.elapsed() < Duration::from_secs(60))
        {
            return;
        }
        checks.insert(key, Instant::now());
    }
    let _ = action(&json!({"action":"check","provider":id}));
}
