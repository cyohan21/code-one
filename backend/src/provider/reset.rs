//! Reset actions require a fresh view of the same local login and a still-available, named credit.
//! Polling quota never consumes credits. A monitor consumes only after explicit per-account opt-in.
use super::{Usage, account, message, rpc::Rpc, usage};
use rusqlite::{Connection, OptionalExtension, params};
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    fs,
    path::Path,
    sync::{Mutex, OnceLock, atomic::AtomicBool},
    time::{SystemTime, UNIX_EPOCH},
};
use uuid::Uuid;

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |t| t.as_secs())
}
type Tickets = HashMap<String, (String, u64)>;
fn tickets() -> &'static Mutex<Tickets> {
    static CACHE: OnceLock<Mutex<Tickets>> = OnceLock::new();
    CACHE.get_or_init(Mutex::default)
}
fn ticket(owner: &str) -> Result<String, String> {
    let mut tickets = tickets()
        .lock()
        .map_err(|_| "Could not bind the account observation.")?;
    tickets.retain(|_, (_, at)| now().saturating_sub(*at) < 300);
    if tickets.len() >= 256
        && let Some(old) = tickets
            .iter()
            .min_by_key(|(_, v)| v.1)
            .map(|(k, _)| k.clone())
    {
        tickets.remove(&old);
    }
    let id = Uuid::new_v4().to_string();
    tickets.insert(id.clone(), (owner.to_owned(), now()));
    Ok(id)
}
fn store(root: &Path) -> Result<Connection, String> {
    let db = Connection::open(root.join("provider-policy.sqlite3"))
        .map_err(|_| "Could not open provider preferences.")?;
    db.busy_timeout(std::time::Duration::from_secs(5))
        .map_err(|_| "Cannot configure provider preferences.")?;
    db.execute_batch("CREATE TABLE IF NOT EXISTS reset_policy(owner TEXT PRIMARY KEY, enabled INTEGER NOT NULL DEFAULT 0, low_until INTEGER NOT NULL DEFAULT 0);
                      CREATE TABLE IF NOT EXISTS reset_attempt(owner TEXT NOT NULL, credit TEXT NOT NULL, request TEXT NOT NULL, PRIMARY KEY(owner,credit));").map_err(|_|"Could not initialize provider preferences.")?;
    Ok(db)
}
fn policy(db: &Connection, owner: &str) -> Result<(bool, i64), String> {
    db.query_row(
        "SELECT enabled, low_until FROM reset_policy WHERE owner=?1",
        [owner],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )
    .optional()
    .map(|o| o.unwrap_or((false, 0)))
    .map_err(|_| "Cannot read the account's reset preference.".into())
}

pub(crate) fn controls(usage: &Usage) -> Result<Value, String> {
    let Some(owner) = &usage.owner else {
        return Ok(Value::Null);
    };
    if usage.available_resets.is_none() {
        return Ok(Value::Null);
    }
    let root = code_one_protocol::profile().map_err(|_| "Cannot locate the Code One profile.")?;
    let db = store(&root)?;
    let (enabled, _) = policy(&db, owner)?;
    let credits = usage
        .credits
        .iter()
        .filter_map(|c| {
            Some(json!({
                "id":c["id"].as_str()?, "title":c["title"].as_str().unwrap_or("Usage reset"),
                "expiresAt":c["expiresAt"],"status":c["status"]
            }))
        })
        .collect::<Vec<_>>();
    Ok(json!({"ticket":ticket(owner)?,"enabled":enabled,"credits":credits}))
}

pub(crate) fn change(request: &Value) -> Result<Option<String>, String> {
    let token = request["ticket"]
        .as_str()
        .ok_or("Refresh Usage to verify the local account.")?;
    let owner = tickets()
        .lock()
        .map_err(|_| "Cannot check the local login.")?
        .get(token)
        .filter(|(_, at)| now().saturating_sub(*at) < 300)
        .map(|(o, _)| o.clone())
        .ok_or("Usage expired. Refresh before changing reset settings.")?;
    let root = code_one_protocol::profile().map_err(|_| "Cannot locate the Code One profile.")?;
    let lock = fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(root.join("provider-policy.lock"))
        .map_err(|_| "Could not lock the reset preference.")?;
    lock.lock()
        .map_err(|_| "Could not lock the reset preference.")?;
    let cancel = AtomicBool::new(false);
    let mut rpc = Rpc::connect(&cancel).map_err(message)?;
    let identity = account(&mut rpc, &cancel).map_err(message)?;
    let limits = usage::read(&mut rpc, &identity, &cancel, true)?;
    if limits.owner.as_ref() != Some(&owner) || limits.available_resets.is_none() {
        return Err("The local Codex account or reset availability changed. Refresh Usage.".into());
    }
    let db = store(&root)?;
    let (enabled, latch) = policy(&db, &owner)?;
    if account(&mut rpc, &cancel).map_err(message)? != identity {
        return Err("The local Codex account changed. Refresh Usage.".into());
    }
    if request["action"] == "auto" {
        let enabled = request["enabled"]
            .as_bool()
            .ok_or("Choose a reset preference.")?;
        db.execute("INSERT INTO reset_policy(owner,enabled) VALUES(?1,?2) ON CONFLICT(owner) DO UPDATE SET enabled=excluded.enabled",params![owner,enabled]).map_err(|_|"Could not save your reset preference.")?;
        return Ok(None);
    }
    let available = limits.credits.iter().filter(|c| {
        c["status"] == "available"
            && c["expiresAt"].as_u64().is_none_or(|at| at > now())
            && c["id"].as_str().is_some()
    });
    let active: Vec<_> = limits
        .windows
        .iter()
        .filter(|w| w.codex && w.resets_at.is_some_and(|at| at > now() as i64))
        .collect();
    let low_until = active
        .iter()
        .filter(|w| w.remaining_percent < 5)
        .filter_map(|w| w.resets_at)
        .max()
        .unwrap_or(0);
    let credit = match request["action"].as_str() {
        Some("redeem") if request["confirmed"] == true => {
            if limits.available_resets == Some(0) {
                return Err("Codex reports no available reset credits.".into());
            }
            let requested = request["credit"].as_str().ok_or("Select a reset credit.")?;
            available
                .clone()
                .find(|c| c["id"] == requested)
                .ok_or("The selected credit is no longer available.")?
        }
        Some("monitor") if enabled => {
            if !active.is_empty() && low_until == 0 && latch != 0 {
                db.execute(
                    "UPDATE reset_policy SET low_until=0 WHERE owner=?1",
                    [&owner],
                )
                .map_err(|_| "Cannot rearm the reset preference.")?;
            }
            if low_until == 0 || latch > now() as i64 || limits.available_resets == Some(0) {
                return Ok(None);
            }
            let Some(credit) = available
                .clone()
                .min_by_key(|c| c["expiresAt"].as_u64().unwrap_or(u64::MAX))
            else {
                return Ok(None);
            };
            credit
        }
        Some("monitor") => return Ok(None),
        _ => return Err("Explicit confirmation is required to use a credit.".into()),
    };
    let credit = credit["id"].as_str().ok_or("Missing credit ID.")?;
    let key = Uuid::new_v4().to_string();
    db.execute(
        "INSERT OR IGNORE INTO reset_attempt(owner,credit,request) VALUES(?1,?2,?3)",
        params![owner, credit, key],
    )
    .map_err(|_| "Could not record the reset request.")?;
    let key: String = db
        .query_row(
            "SELECT request FROM reset_attempt WHERE owner=?1 AND credit=?2",
            params![owner, credit],
            |r| r.get(0),
        )
        .map_err(|_| "Could not read the reset request.")?;
    // Mark this low episode durably before sending a potentially irreversible action.
    if low_until > 0 {
        db.execute("INSERT INTO reset_policy(owner,enabled,low_until) VALUES(?1,?2,?3) ON CONFLICT(owner) DO UPDATE SET low_until=excluded.low_until",params![owner,enabled,low_until]).map_err(|_|"Cannot record the low-usage episode.")?;
    }
    let result = rpc
        .call(
            "account/rateLimitResetCredit/consume",
            json!({"creditId":credit,"idempotencyKey":key}),
            &cancel,
        )
        .map_err(|_| "Reset outcome unknown. Refresh Usage before retrying.")?;
    let status = match result["outcome"].as_str() {
        Some("reset" | "alreadyRedeemed") => "Reset applied to eligible Codex limits.",
        Some("noCredit") => "Codex reports no available reset credit.",
        Some("nothingToReset") => "Codex reports no eligible usage limit.",
        _ => return Err("Codex did not confirm the reset outcome. Refresh Usage.".into()),
    };
    Ok(Some(status.into()))
}
