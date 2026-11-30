//! Only a verified paused prompt schedule can be transferred to the new standalone runner.
//! The caller separately obtains explicit acknowledgment about both source ownership and delivery.
use super::*;
use crate::automations::{self, ScheduleSpec, Trigger};
use serde_json::json;
#[derive(Serialize)]
pub struct Handoff {
    pub source_key: String,
    pub original_id: String,
    pub observed_status: String,
    pub original_target: Value,
    pub candidate: Option<ScheduleSpec>,
    pub blockers: Vec<String>,
    pub destination_id: Option<String>,
    pub delivery: &'static str,
}
fn trigger(raw: &Value, tz: &str, now: i64) -> Result<Trigger> {
    match raw["type"].as_str() {
        Some("at") => {
            let ms = chrono::DateTime::parse_from_rfc3339(raw["at"].as_str().unwrap_or_default())
                .map_err(|_| "One-time schedule needs an explicit timezone offset")?
                .timestamp_millis();
            if ms <= now {
                return Err("A past one-time schedule cannot be replayed".into());
            }
            Ok(Trigger::Once { at_ms: ms })
        }
        Some("every") => {
            Trigger::interval(raw["every"].as_str().unwrap_or_default()).map_err(|e| e.to_string())
        }
        Some("cron") => Trigger::cron(raw["cron"].as_str().unwrap_or_default(), tz, now)
            .map_err(|e| e.to_string()),
        _ => Err("Event triggers and unsupported schedules must be recreated explicitly".into()),
    }
}
fn inspect(dst: &Connection, src: &Connection, key: &str, id: &str, now: i64) -> Result<Handoff> {
    if key.trim().is_empty() || key.len() > 256 || id.is_empty() || id.len() > 256 {
        return Err("Supply the original source key and schedule ID".into());
    }
    if !has(src, "automation")? || !has(dst, "legacy_archive")? {
        return Err("Import a recognized service snapshot before reviewing its schedules".into());
    }
    let saved:String=dst.query_row("SELECT payload FROM legacy_archive WHERE source=?1 AND kind='automation-definition' AND original=?2",params![key,id],|r|r.get(0)).optional().map_err(e)?.ok_or("Import this schedule definition first")?;
    let saved: Value = serde_json::from_str(&saved).map_err(e)?;
    let (project,name,rule,zone,action,status,expires,attempt):(String,String,String,String,String,String,Option<i64>,Option<i64>)=src.query_row("SELECT project_id,name,trigger,tz,action,status,expires_at,retry_at FROM automation WHERE id=?1",[id],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?,r.get(4)?,r.get(5)?,r.get(6)?,r.get(7)?))).optional().map_err(e)?.ok_or("The selected proof snapshot does not contain this schedule")?;
    let mut blockers = vec![];
    for (field, val) in [
        ("project", &project),
        ("name", &name),
        ("trigger", &rule),
        ("timezone", &zone),
        ("action", &action),
    ] {
        if saved[field].as_str() != Some(val) {
            blockers.push(format!("Archived and proof {field} differ"));
        }
    }
    if status != "paused" {
        blockers.push("The source snapshot must show this schedule paused".into());
    }
    if expires.is_some() {
        blockers.push("A source expiration cannot be represented by this runner".into());
    }
    if attempt.is_some() {
        blockers.push("An outstanding source retry must be reconciled".into());
    }
    let action: Value = serde_json::from_str(&action).map_err(e)?;
    let rule: Value = serde_json::from_str(&rule).map_err(e)?;
    let target = action["to"].clone();
    let recognized_target = target.as_object().is_some_and(|obj| {
        obj.len() == 1
            && ["session", "subagent"].iter().any(|k| {
                obj.get(*k)
                    .and_then(Value::as_str)
                    .is_some_and(|v| !v.is_empty())
            })
    });
    if !recognized_target
        || action.as_object().is_none_or(|obj| {
            obj.keys()
                .any(|k| !matches!(k.as_str(), "type" | "prompt" | "to"))
        })
    {
        blockers.push(
            "The original action contains delivery or model options this runner cannot verify"
                .into(),
        );
    }

    let prompt = action["prompt"].as_str().unwrap_or_default();
    if action["type"] != "prompt" || prompt.trim().is_empty() {
        blockers.push(
            "Only standalone text prompts can run here; shell and code actions remain inert".into(),
        );
    }
    let trigger = match trigger(&rule, &zone, now) {
        Ok(t) => Some(t),
        Err(why) => {
            blockers.push(why);
            None
        }
    };
    let local:Option<String>=dst.query_row("SELECT l.local_id FROM legacy_import l JOIN local_project p ON p.id=l.local_id WHERE l.source=?1 AND l.kind='project' AND l.original=?2",params![key,project],|r|r.get(0)).optional().map_err(e)?;
    if local.is_none() {
        blockers.push("The destination project is unavailable".into());
    }
    let destination_id = if has(dst, "legacy_handoff")? {
        dst.query_row(
            "SELECT destination FROM legacy_handoff WHERE source=?1 AND original=?2",
            params![key, id],
            |r| r.get(0),
        )
        .optional()
        .map_err(e)?
    } else {
        None
    };
    Ok(Handoff {
        source_key: key.into(),
        original_id: id.into(),
        observed_status: status,
        original_target: target,
        candidate: trigger.map(|trigger| ScheduleSpec {
            model: None,
            name,
            project: local,
            prompt: prompt.into(),
            skills: vec![],
            trigger,
        }),
        blockers,
        destination_id,
        delivery: "Code: One runs the prompt independently and delivers the result to its automation inbox. Source session/subagent delivery and tools are not carried over.",
    })
}
pub fn review_schedule(dst: &Connection, path: &Path, key: &str, id: &str) -> Result<Handoff> {
    let snap = source::Snapshot::open(path)?;
    inspect(
        dst,
        &snap.db,
        key,
        id,
        chrono::Utc::now().timestamp_millis(),
    )
}
pub fn activate_schedule(
    dst: &mut Connection,
    path: &Path,
    key: &str,
    id: &str,
    source_stopped: bool,
    standalone_delivery: bool,
) -> Result<Handoff> {
    if !source_stopped || !standalone_delivery {
        return Err(
            "Confirm source ownership and standalone inbox delivery before resuming".into(),
        );
    }
    let snap = source::Snapshot::open(path)?;
    let now = chrono::Utc::now().timestamp_millis();
    let tx = dst
        .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
        .map_err(e)?;
    init(&tx)?;
    let mut view = inspect(&tx, &snap.db, key, id, now)?;
    if !view.blockers.is_empty() {
        return Err(view.blockers.join(". "));
    }
    if view.destination_id.is_none() {
        let new = automations::create(
            &tx,
            view.candidate.as_ref().ok_or("Unsupported schedule")?,
            now,
        )
        .map_err(e)?;
        tx.execute("INSERT INTO legacy_handoff(source,original,destination,review)VALUES(?1,?2,?3,?4)",params![key,id,new.id,json!({"status":view.observed_status,"original_target":view.original_target,"standalone_delivery":true,"confirmed_at_ms":now}).to_string()]).map_err(e)?;
        view.destination_id = Some(new.id);
    }
    tx.commit().map_err(e)?;
    Ok(view)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cron_handoff_requires_paused_proof_and_both_confirmations() {
        let tmp = tempfile::tempdir().unwrap();
        let file = tmp.path().join("service.sqlite");
        let src = Connection::open(&file).unwrap();
        src.execute_batch("CREATE TABLE automation(id,project_id,name,trigger,tz,action,status,expires_at,retry_at)").unwrap();
        let rule = json!({"type":"cron","cron":"*/15 6-22 * * 1-5"}).to_string();
        let action =
            json!({"type":"prompt","prompt":"Review the queue","to":{"session":"old"}}).to_string();
        src.execute("INSERT INTO automation VALUES('a','p','Review',?1,'America/Denver',?2,'active',NULL,NULL)",params![rule,action]).unwrap();
        let mut dst = Connection::open_in_memory().unwrap();
        dst.execute_batch("CREATE TABLE task(id TEXT PRIMARY KEY)")
            .unwrap();
        init(&dst).unwrap();
        automations::init(&dst).unwrap();
        dst.execute_batch("CREATE TABLE local_project(id); INSERT INTO local_project VALUES('local'); INSERT INTO legacy_import VALUES('test','project','p','local','f')").unwrap();
        let record = json!({"project":"p","name":"Review","timezone":"America/Denver","trigger":rule,"action":action});
        dst.execute(
            "INSERT INTO legacy_archive VALUES('test','automation-definition','a',?1)",
            [record.to_string()],
        )
        .unwrap();
        assert!(activate_schedule(&mut dst, &file, "test", "a", true, true).is_err());
        src.execute("UPDATE automation SET status='paused'", [])
            .unwrap();
        let snapshot = std::fs::read(&file).unwrap();
        for (stopped, inbox) in [(false, false), (true, false), (false, true)] {
            assert!(activate_schedule(&mut dst, &file, "test", "a", stopped, inbox).is_err());
        }
        let review = review_schedule(&dst, &file, "test", "a").unwrap();
        assert!(review.blockers.is_empty());
        assert!(automations::list(&dst).unwrap().is_empty());
        let transferred = activate_schedule(&mut dst, &file, "test", "a", true, true).unwrap();
        assert!(transferred.destination_id.is_some());
        assert_eq!(
            transferred.destination_id,
            activate_schedule(&mut dst, &file, "test", "a", true, true)
                .unwrap()
                .destination_id
        );
        let rows = automations::list(&dst).unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].spec.project.as_deref(), Some("local"));
        assert_eq!(
            rows[0].spec.trigger,
            Trigger::Cron {
                expression: "*/15 6-22 * * 1-5".into(),
                timezone: "America/Denver".into()
            }
        );
        assert_eq!(snapshot, std::fs::read(&file).unwrap());
    }
}
