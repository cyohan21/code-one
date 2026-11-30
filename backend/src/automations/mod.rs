//! Persist a scheduled occurrence before handing it to a runner. Never retry an external action
//! implicitly: a crash after dispatch cannot prove whether that action already took effect.
use rusqlite::{Connection, OptionalExtension, Row, TransactionBehavior, params};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use thiserror::Error;

mod trigger;
pub use trigger::Trigger;

#[derive(Debug, Error)]
pub enum Error {
    #[error("{0}")]
    Invalid(String),
    #[error("Automation or run not found")]
    Missing,
    #[error("This operation conflicts with the current state")]
    Conflict,
    #[error(transparent)]
    Database(#[from] rusqlite::Error),
    #[error(transparent)]
    Json(#[from] serde_json::Error),
}
pub type Result<T> = std::result::Result<T, Error>;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Model {
    pub provider: String,
    pub id: String,
    #[serde(default)]
    pub host: Option<String>,
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct ScheduleSpec {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<Model>,
    pub name: String,
    #[serde(default)]
    pub project: Option<String>,
    pub prompt: String,
    #[serde(default)]
    pub skills: Vec<String>,
    pub trigger: Trigger,
}
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    Active,
    Paused,
    Completed,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Schedule {
    pub id: String,
    pub spec: ScheduleSpec,
    pub status: Status,
    pub created_ms: i64,
    pub next_due_ms: Option<i64>,
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Outcome {
    Observed { status: String, summary: String },
    Succeeded { output: String },
    Failed { error: String },
    Interrupted { reason: String },
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Run {
    pub id: String,
    pub schedule_id: String,
    pub spec: ScheduleSpec,
    pub due_ms: i64,
    pub started_ms: i64,
    pub finished_ms: Option<i64>,
    pub outcome: Option<Outcome>,
    pub seen: bool,
}

pub fn init(db: &Connection) -> Result<()> {
    db.execute_batch("
        CREATE TABLE IF NOT EXISTS automation_schedules(
            id TEXT PRIMARY KEY NOT NULL, spec TEXT NOT NULL, created_ms INTEGER NOT NULL,
            status TEXT NOT NULL CHECK(status IN ('active','paused','completed')), next_due_ms INTEGER,
            CHECK((status='active') = (next_due_ms IS NOT NULL))
        );
        CREATE INDEX IF NOT EXISTS automation_next ON automation_schedules(status,next_due_ms,id);
        CREATE TABLE IF NOT EXISTS automation_runs(
            id TEXT PRIMARY KEY NOT NULL, schedule_id TEXT NOT NULL, spec TEXT NOT NULL,
            due_ms INTEGER NOT NULL, started_ms INTEGER NOT NULL,
            finished_ms INTEGER, outcome TEXT, seen INTEGER NOT NULL DEFAULT 0 CHECK(seen IN (0,1)),
            UNIQUE(schedule_id,due_ms), CHECK((finished_ms IS NULL)=(outcome IS NULL))
        );
        CREATE INDEX IF NOT EXISTS automation_history ON automation_runs(started_ms DESC,id);
        CREATE INDEX IF NOT EXISTS automation_unseen ON automation_runs(seen,finished_ms);")?;
    Ok(())
}
fn decode<T: DeserializeOwned>(data: &str, col: usize) -> rusqlite::Result<T> {
    serde_json::from_str(data).map_err(|e| {
        rusqlite::Error::FromSqlConversionFailure(col, rusqlite::types::Type::Text, Box::new(e))
    })
}
const SCHEDULE_COLUMNS: &str = "id,spec,status,created_ms,next_due_ms";
const RUN_COLUMNS: &str = "id,schedule_id,spec,due_ms,started_ms,finished_ms,outcome,seen";
fn schedule_row(r: &Row<'_>) -> rusqlite::Result<Schedule> {
    let status = match r.get::<_, String>(2)?.as_str() {
        "active" => Status::Active,
        "paused" => Status::Paused,
        "completed" => Status::Completed,
        _ => return Err(rusqlite::Error::InvalidQuery),
    };
    Ok(Schedule {
        id: r.get(0)?,
        spec: decode(&r.get::<_, String>(1)?, 1)?,
        status,
        created_ms: r.get(3)?,
        next_due_ms: r.get(4)?,
    })
}
fn run_row(r: &Row<'_>) -> rusqlite::Result<Run> {
    let outcome: Option<String> = r.get(6)?;
    Ok(Run {
        id: r.get(0)?,
        schedule_id: r.get(1)?,
        spec: decode(&r.get::<_, String>(2)?, 2)?,
        due_ms: r.get(3)?,
        started_ms: r.get(4)?,
        finished_ms: r.get(5)?,
        outcome: outcome.as_deref().map(|v| decode(v, 6)).transpose()?,
        seen: r.get(7)?,
    })
}

pub fn get(db: &Connection, id: &str) -> Result<Schedule> {
    db.query_row(
        &format!("SELECT {SCHEDULE_COLUMNS} FROM automation_schedules WHERE id=?1"),
        [id],
        schedule_row,
    )
    .optional()?
    .ok_or(Error::Missing)
}
pub fn list(db: &Connection) -> Result<Vec<Schedule>> {
    let mut stmt = db.prepare(&format!(
        "SELECT {SCHEDULE_COLUMNS} FROM automation_schedules ORDER BY created_ms,id"
    ))?;
    Ok(stmt
        .query_map([], schedule_row)?
        .collect::<rusqlite::Result<_>>()?)
}

pub fn create(db: &Connection, spec: &ScheduleSpec, now_ms: i64) -> Result<Schedule> {
    if spec.name.trim().is_empty()
        || spec.name.len() > 256
        || spec.prompt.trim().is_empty()
        || spec.prompt.len() > 128 * 1024
        || spec
            .project
            .as_ref()
            .is_some_and(|s| s.trim().is_empty() || s.len() > 4096)
        || spec.skills.len() > 100
        || spec
            .skills
            .iter()
            .any(|n| n.trim().is_empty() || n.len() > 100)
    {
        return Err(Error::Invalid(
            "Supply a name, prompt and valid project and skill references".into(),
        ));
    }
    let due = spec.trigger.first(now_ms)?;
    let id = uuid::Uuid::new_v4().to_string();
    db.execute("INSERT INTO automation_schedules(id,spec,created_ms,status,next_due_ms) VALUES(?1,?2,?3,'active',?4)",params![id,serde_json::to_string(spec)?,now_ms,due])?;
    Ok(Schedule {
        id,
        spec: spec.clone(),
        status: Status::Active,
        created_ms: now_ms,
        next_due_ms: Some(due),
    })
}

pub fn pause(db: &Connection, id: &str) -> Result<()> {
    if db.execute("UPDATE automation_schedules SET status='paused',next_due_ms=NULL WHERE id=?1 AND status IN ('active','paused')",[id])?==0 {
        get(db,id)?; return Err(Error::Conflict);
    }
    Ok(())
}
pub fn resume(db: &mut Connection, id: &str, now_ms: i64) -> Result<Schedule> {
    let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let mut s = get(&tx, id)?;
    match s.status {
        Status::Completed => return Err(Error::Conflict),
        Status::Active => {}
        Status::Paused => {
            let due = s.spec.trigger.first(now_ms)?;
            tx.execute(
                "UPDATE automation_schedules SET status='active',next_due_ms=?2 WHERE id=?1",
                params![id, due],
            )?;
            s.status = Status::Active;
            s.next_due_ms = Some(due);
        }
    }
    tx.commit()?;
    Ok(s)
}
/// Delete future scheduling; retain the immutable record of work already claimed.
pub fn delete(db: &Connection, id: &str) -> Result<()> {
    if db.execute("DELETE FROM automation_schedules WHERE id=?1", [id])? == 0 {
        return Err(Error::Missing);
    }
    Ok(())
}

/// An immediate SQLite transaction prevents two workers from dispatching the same occurrence.
/// For recurring work, an outage produces one catch-up run and then the next future civil time.
pub fn claim_due(db: &mut Connection, now_ms: i64, limit: usize) -> Result<Vec<Run>> {
    if limit > 128 {
        return Err(Error::Invalid("Claim at most 128 runs at once".into()));
    }
    let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let pending = {
        let sql = format!(
            "SELECT {SCHEDULE_COLUMNS} FROM automation_schedules WHERE status='active' AND next_due_ms<=?1 ORDER BY next_due_ms,id LIMIT ?2"
        );
        let mut stmt = tx.prepare(&sql)?;
        stmt.query_map(params![now_ms, limit as i64], schedule_row)?
            .collect::<rusqlite::Result<Vec<_>>>()?
    };
    let mut runs = Vec::with_capacity(pending.len());
    for s in pending {
        let due = s.next_due_ms.ok_or(Error::Conflict)?;
        let id = uuid::Uuid::new_v4().to_string();
        tx.execute("INSERT INTO automation_runs(id,schedule_id,spec,due_ms,started_ms) VALUES(?1,?2,?3,?4,?5)",
            params![id,s.id,serde_json::to_string(&s.spec)?,due,now_ms])?;
        let next = s.spec.trigger.after_claim(due, now_ms)?;
        let status = if next.is_some() {
            "active"
        } else {
            "completed"
        };
        tx.execute(
            "UPDATE automation_schedules SET status=?2,next_due_ms=?3 WHERE id=?1",
            params![s.id, status, next],
        )?;
        runs.push(Run {
            id,
            schedule_id: s.id,
            spec: s.spec,
            due_ms: due,
            started_ms: now_ms,
            finished_ms: None,
            outcome: None,
            seen: false,
        });
    }
    tx.commit()?;
    Ok(runs)
}

pub fn get_run(db: &Connection, id: &str) -> Result<Run> {
    db.query_row(
        &format!("SELECT {RUN_COLUMNS} FROM automation_runs WHERE id=?1"),
        [id],
        run_row,
    )
    .optional()?
    .ok_or(Error::Missing)
}
pub fn finish(db: &Connection, id: &str, outcome: &Outcome, now_ms: i64) -> Result<()> {
    let body = serde_json::to_string(outcome)?;
    if body.len() > 1024 * 1024 {
        return Err(Error::Invalid("Automation result exceeds 1 MiB".into()));
    }
    if db.execute(
        "UPDATE automation_runs SET outcome=?2,finished_ms=?3 WHERE id=?1 AND finished_ms IS NULL",
        params![id, body, now_ms],
    )? == 0
        && get_run(db, id)?.outcome.as_ref() != Some(outcome)
    {
        return Err(Error::Conflict);
    }
    Ok(())
}
/// Only call after acquiring exclusive executor ownership (or with a cutoff known to have no
/// surviving workers). An interrupted action is recorded, never dispatched a second time.
pub fn recover_interrupted(db: &Connection, started_before_ms: i64, now_ms: i64) -> Result<usize> {
    let o = Outcome::Interrupted {
        reason: "The runner stopped before recording a result.".into(),
    };
    Ok(db.execute("UPDATE automation_runs SET outcome=?1,finished_ms=?2 WHERE finished_ms IS NULL AND started_ms<?3",
        params![serde_json::to_string(&o)?,now_ms,started_before_ms])?)
}
pub fn history(db: &Connection, only_unread: bool, limit: usize) -> Result<Vec<Run>> {
    if limit > 1000 {
        return Err(Error::Invalid("Request up to 1000 history rows".into()));
    }
    let mut st=db.prepare(&format!("SELECT {RUN_COLUMNS} FROM automation_runs WHERE (?1=0 OR (seen=0 AND finished_ms IS NOT NULL)) ORDER BY started_ms DESC,rowid DESC LIMIT ?2"))?;
    Ok(st
        .query_map(params![only_unread, limit as i64], run_row)?
        .collect::<rusqlite::Result<_>>()?)
}
pub fn mark_seen(db: &Connection, id: &str) -> Result<()> {
    if db.execute(
        "UPDATE automation_runs SET seen=1 WHERE id=?1 AND finished_ms IS NOT NULL",
        [id],
    )? == 0
    {
        get_run(db, id)?;
        return Err(Error::Conflict);
    }
    Ok(())
}

/// Lightweight paged summaries. The full immutable result is loaded only when opened.
pub fn recent_summaries(
    db: &Connection,
    before: Option<i64>,
    limit: u8,
) -> Result<Vec<serde_json::Value>> {
    let mut stmt = db.prepare(
        "SELECT rowid,id,json_extract(spec,'$.name'),started_ms,
        coalesce(json_extract(outcome,'$.status'),json_extract(outcome,'$.type')),seen FROM automation_runs
        WHERE (?1 IS NULL OR rowid < ?1) ORDER BY rowid DESC LIMIT ?2",
    )?;
    Ok(stmt
        .query_map(params![before, limit], |row| {
            Ok(serde_json::json!({
                "cursor":row.get::<_,i64>(0)?, "id":row.get::<_,String>(1)?,
                "name":row.get::<_,String>(2)?, "started_ms":row.get::<_,i64>(3)?,
                "outcome":row.get::<_,Option<String>>(4)?, "seen":row.get::<_,bool>(5)?
            }))
        })?
        .collect::<rusqlite::Result<_>>()?)
}
