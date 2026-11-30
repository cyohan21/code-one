//! The caller's generation tags observations, preventing older responses replacing newer reads.
use crate::provider;
use serde_json::{Value, json};
use std::time::{SystemTime, UNIX_EPOCH};

pub fn dispatch(request: Value) -> Result<Value, String> {
    let generation = request["generation"]
        .as_u64()
        .ok_or("Missing provider request generation.")?;
    match request["action"].as_str() {
        Some("open_usage") => {
            open::that("https://chatgpt.com/codex/settings/usage")
                .map_err(|_| "Could not open the Codex usage dashboard.")?;
            Ok(json!({"generation":generation,"action":"open_usage"}))
        }
        Some("refresh" | "redeem" | "auto" | "monitor") => {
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
                    usage
                }
                Err(reason) => {
                    data["connected"] = json!(false);
                    data["error"] = json!(reason);
                    return Ok(data);
                }
            };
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
