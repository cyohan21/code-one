use super::{account, message, rpc::Rpc};
use serde_json::{Value, json};
use std::sync::atomic::AtomicBool;

#[derive(Debug)]
pub struct UsageWindow {
    pub bucket: String,
    pub minutes: Option<u64>,
    pub remaining_percent: u8,
    pub resets_at: Option<i64>,
}

#[derive(Debug)]
pub struct Usage {
    pub plan: Option<String>,
    pub windows: Vec<UsageWindow>,
    pub available_resets: Option<u64>,
}

fn windows(name: &str, limits: &Value, output: &mut Vec<UsageWindow>) {
    for key in ["primary", "secondary"] {
        let window = &limits[key];
        let Some(used) = window["usedPercent"].as_u64().filter(|v| *v <= 100) else {
            continue;
        };
        output.push(UsageWindow {
            bucket: limits["limitName"].as_str().unwrap_or(name).into(),
            minutes: window["windowDurationMins"].as_u64(),
            remaining_percent: (100 - used) as u8,
            resets_at: window["resetsAt"].as_i64(),
        });
    }
}

/// Fresh, read-only provider data. Missing fields mean the provider did not report them.
pub fn usage() -> Result<Usage, String> {
    let cancel = AtomicBool::new(false);
    let mut rpc = Rpc::connect(&cancel).map_err(message)?;
    let account = account(&mut rpc, &cancel).map_err(message)?;
    read(&mut rpc, &account, &cancel)
}

pub(super) fn read(rpc: &mut Rpc, account: &Value, cancel: &AtomicBool) -> Result<Usage, String> {
    let data = rpc
        .call(
            "account/rateLimits/read",
            json!({"excludeResetCreditDetails":true}),
            cancel,
        )
        .map_err(message)?;
    let mut output = Vec::new();
    if let Some(buckets) = data["rateLimitsByLimitId"]
        .as_object()
        .filter(|m| !m.is_empty())
    {
        for (name, value) in buckets {
            windows(name, value, &mut output);
        }
    } else {
        windows("Codex", &data["rateLimits"], &mut output);
    }
    Ok(Usage {
        plan: data["rateLimits"]["planType"]
            .as_str()
            .or(account["planType"].as_str())
            .map(str::to_owned),
        windows: output,
        available_resets: data["rateLimitResetCredits"]["availableCount"].as_u64(),
    })
}
