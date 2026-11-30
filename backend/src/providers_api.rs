//! The caller's generation tags observations, preventing older responses replacing newer reads.
use crate::provider;
use serde_json::{Value, json};
use std::time::{SystemTime, UNIX_EPOCH};

pub fn dispatch(request: Value) -> Result<Value, String> {
    let generation = request["generation"]
        .as_u64()
        .ok_or("Missing provider request generation.")?;
    match request["action"].as_str() {
        Some("connections" | "check" | "set_host" | "set_key" | "forget_key" | "choose") => {
            let mut reply = json!({"generation":generation,"action":"connections"});
            match provider::connections::action(&request) {
                Ok(catalog) => reply["catalog"] = catalog,
                Err(reason) => {
                    reply["error"] = json!(reason);
                    reply["catalog"] = provider::connections::snapshot().unwrap_or(Value::Null);
                }
            }
            Ok(reply)
        }
        Some("open_usage") => {
            let link = match request["provider"].as_str() {
                None | Some("codex") => "https://chatgpt.com/codex/settings/usage",
                Some("openai-api") => "https://platform.openai.com/usage",
                Some("anthropic") => "https://console.anthropic.com/settings/usage",
                Some("google") => "https://aistudio.google.com/usage",
                Some("xai") => "https://console.x.ai/team/default/usage",
                _ => return Err("This provider has no plan dashboard.".into()),
            };
            open::that(link).map_err(|_| "Could not open the Codex usage dashboard.")?;
            Ok(json!({"generation":generation,"action":"open_usage"}))
        }
        Some("refresh" | "redeem" | "auto" | "monitor") => {
            if request["action"] == "refresh" {
                provider::connections::restore_choice();
            }
            let notice = if request["action"] == "refresh" {
                None
            } else {
                provider::change(&request)?
            };
            let mut data =
                json!({"generation":generation,"action":"refresh","source":"Local Codex"});
            data["notice"] = json!(notice);
            let usage = match provider::dashboard() {
                Ok((info, usage)) => {
                    data["connected"] = json!(true);
                    data["plan"] = json!(info.plan);
                    data["models"] = json!(
                        info.models
                            .into_iter()
                            .map(|m| json!({"id":m.id,"name":m.name,"default":m.is_default}))
                            .collect::<Vec<_>>()
                    );
                    provider::connections::remember_codex(&data["models"]);
                    usage
                }
                Err(reason) => {
                    provider::connections::forget("codex");
                    data["catalog"] = provider::connections::snapshot().unwrap_or(Value::Null);
                    data["connected"] = json!(false);
                    data["error"] = json!(reason);
                    return Ok(data);
                }
            };
            data["catalog"] = provider::connections::snapshot().unwrap_or(Value::Null);
            match usage {
                Ok(usage) => {
                    data["controls"] = provider::controls(&usage)?;
                    data["plan"] = json!(usage.plan);
                    data["windows"]=json!(usage.windows.into_iter().map(|w|json!({"bucket":w.bucket,"minutes":w.minutes,"remaining":w.remaining_percent,"resetsAt":w.resets_at})).collect::<Vec<_>>());
                    data["availableResets"] = json!(usage.available_resets);
                    data["checkedAt"] = json!(
                        SystemTime::now()
                            .duration_since(UNIX_EPOCH)
                            .map_err(|_| "Cannot determine observation time.")?
                            .as_secs()
                    );
                }
                Err(reason) => data["error"] = json!(reason),
            }
            Ok(data)
        }
        _ => Err("Unknown provider action.".into()),
    }
}
