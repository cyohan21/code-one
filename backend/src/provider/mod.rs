//! Text providers use the local Codex login. Credentials stay with the installed client.
mod chat;
pub use chat::{ChatError, stream};
mod rpc;

use rpc::{Error, Rpc};
use serde_json::{Value, json};
use std::sync::atomic::AtomicBool;

#[derive(Debug)]
pub struct ModelInfo {
    pub id: String,
    pub name: String,
    pub is_default: bool,
}

#[derive(Debug)]
pub struct ProviderInfo {
    pub plan: Option<String>,
    pub models: Vec<ModelInfo>,
}

fn message(error: Error) -> String {
    match error {
        Error::Failed(reason) => reason,
        Error::Cancelled => "Request cancelled.".into(),
    }
}

fn account(rpc: &mut Rpc, cancel: &AtomicBool) -> Result<Value, Error> {
    let reply = rpc.call("account/read", json!({"refreshToken":false}), cancel)?;
    let account = &reply["account"];
    if account["type"] != "chatgpt" {
        return Err("Sign in to ChatGPT in your local Codex client to use this provider.".into());
    }
    let mut identity = account.clone();
    identity["userId"] = reply["userId"].clone();
    identity["workspaceId"] = reply["workspaceRouting"]["chatgptAccountId"].clone();
    Ok(identity)
}

/// Read-only probe of the existing login and its selectable provider models.
pub fn probe() -> Result<ProviderInfo, String> {
    let cancel = AtomicBool::new(false);
    let mut rpc = Rpc::connect(&cancel).map_err(message)?;
    let account = account(&mut rpc, &cancel).map_err(message)?;
    catalog(&mut rpc, &account, &cancel)
}

fn catalog(rpc: &mut Rpc, account: &Value, cancel: &AtomicBool) -> Result<ProviderInfo, String> {
    let mut cursor = Value::Null;
    let mut models = Vec::new();
    let mut pages = 0;
    loop {
        pages += 1;
        if pages > 32 {
            return Err("Codex returned too many model pages.".into());
        }
        let page = rpc
            .call(
                "model/list",
                json!({"modelProvider":"openai","includeHidden":false,"cursor":cursor,"limit":100}),
                cancel,
            )
            .map_err(message)?;
        let rows = page["data"]
            .as_array()
            .ok_or("Codex returned an invalid model catalog.")?;
        for row in rows {
            let Some(id) = row["model"].as_str().or(row["id"].as_str()) else {
                continue;
            };
            if id.is_empty() || row["hidden"] == true {
                continue;
            }
            models.push(ModelInfo {
                id: id.into(),
                name: row["displayName"].as_str().unwrap_or(id).into(),
                is_default: row["isDefault"].as_bool().unwrap_or(false),
            });
        }
        let next = &page["nextCursor"];
        if next.is_null() {
            break;
        }
        if !next.is_string() || next == &cursor || models.len() > 2048 {
            return Err("Codex returned an invalid catalog cursor.".into());
        }
        cursor = next.clone();
    }
    if models.is_empty() {
        return Err("Codex reports no available OpenAI chat models.".into());
    }
    Ok(ProviderInfo {
        plan: account["planType"].as_str().map(str::to_owned),
        models,
    })
}

mod usage;
pub use usage::{Usage, UsageWindow, usage};

/// The account must remain the same over the catalog and plan reads. Account
/// identity is compared inside the process and is never serialized to the UI.
pub fn dashboard() -> Result<(ProviderInfo, Result<Usage, String>), String> {
    let cancel = AtomicBool::new(false);
    let mut rpc = Rpc::connect(&cancel).map_err(message)?;
    let before = account(&mut rpc, &cancel).map_err(message)?;
    let info = catalog(&mut rpc, &before, &cancel)?;
    let usage = usage::read(&mut rpc, &before, &cancel, true);
    let after = account(&mut rpc, &cancel).map_err(message)?;
    if before != after {
        return Err("The local Codex account changed. Refresh Usage.".into());
    }
    Ok((info, usage))
}

mod reset;
pub(crate) use reset::{change, controls};
pub(crate) mod connections;
pub mod direct;

/// Route a saved model and bind self-hosted requests to the origin the user selected.
pub fn stream_selected(
    provider: &str,
    model: Option<&str>,
    host: Option<&str>,
    prompt: &str,
    cancel: &std::sync::atomic::AtomicBool,
    collect: impl FnMut(&str),
) -> Result<(), ChatError> {
    if provider == "codex" {
        return stream(prompt, model, cancel, collect);
    }
    let model = model.ok_or_else(|| ChatError::Unavailable("Select a model".into()))?;
    if provider == "ollama" {
        let host = host.ok_or_else(|| ChatError::Unavailable("Select an Ollama server".into()))?;
        direct::stream_at(host, provider, prompt, model, cancel, collect)
    } else {
        direct::stream(provider, prompt, model, cancel, collect)
    }
}
