use super::{account, message, rpc::Rpc};
use serde_json::{Value, json};
use std::sync::atomic::AtomicBool;

#[derive(Debug)]
pub struct UsageWindow {
    pub bucket: String,
    pub(crate) codex: bool,
    pub minutes: Option<u64>,
    pub remaining_percent: u8,
    pub resets_at: Option<i64>,
}

#[derive(Debug)]
pub struct Usage {
    pub plan: Option<String>,
    pub windows: Vec<UsageWindow>,
    pub available_resets: Option<u64>,
    pub(crate) owner: Option<String>,
    pub(crate) credits: Vec<Value>,
}

fn windows(name: &str, limits: &Value, output: &mut Vec<UsageWindow>) {
    for key in ["primary", "secondary"] {
        let window = &limits[key];
        let Some(used) = window["usedPercent"].as_u64().filter(|v| *v <= 100) else {
            continue;
        };
        output.push(UsageWindow {
            codex: name.eq_ignore_ascii_case("codex"),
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
    read(&mut rpc, &account, &cancel, false)
}

pub(super) fn read(
    rpc: &mut Rpc,
    account: &Value,
    cancel: &AtomicBool,
    details: bool,
) -> Result<Usage, String> {
    let data = rpc
        .call(
            "account/rateLimits/read",
            json!({"excludeResetCreditDetails":!details}),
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
    let account_id = data["accountId"].as_str();
    if account_id.is_some()
        && account["workspaceId"]
            .as_str()
            .is_some_and(|workspace| Some(workspace) != account_id)
    {
        return Err("Codex returned usage for a different account. Refresh Usage.".into());
    }
    let owner = account["userId"]
        .as_str()
        .or(account["email"].as_str())
        .zip(account_id.or(account["workspaceId"].as_str()))
        .map(|ids| json!(ids).to_string());
    let credits = data["rateLimitResetCredits"]["credits"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    Ok(Usage {
        owner,
        credits,
        plan: data["rateLimits"]["planType"]
            .as_str()
            .or(account["planType"].as_str())
            .map(str::to_owned),
        windows: output,
        available_resets: data["rateLimitResetCredits"]["availableCount"].as_u64(),
    })
}
