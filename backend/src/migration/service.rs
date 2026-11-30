use super::*;
use crate::projects;
use serde_json::json;
use std::collections::HashSet;

pub(super) fn copy(c: &mut Copy<'_>) -> Result<()> {
    c.report.database = "OpenCode service (session_v2)".into();
    c.note("Projects, session titles/archive state, and readable user/assistant text are copied. Source folders arrive disabled and must be selected in the native picker.");
    let mut ps = c
        .src
        .prepare("SELECT id,worktree,name FROM project ORDER BY time_created,id")
        .map_err(e)?;
    for r in ps
        .query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, Option<String>>(2)?,
            ))
        })
        .map_err(e)?
    {
        let (id, root, name) = r.map_err(e)?;
        let name = name.filter(|n| !n.trim().is_empty()).unwrap_or_else(|| {
            Path::new(&root)
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("Imported project")
                .to_owned()
        });
        if c.add("project", &id, &json!([root, name]))? && c.apply {
            let local = c.id("project", &id);
            c.dst
                .execute(
                    "INSERT INTO local_project(id,name)VALUES(?1,?2)",
                    params![local, name],
                )
                .map_err(e)?;
            if root != "/" {
                projects::import_folder_hint(c.dst, &local, &root)?;
            }
        }
    }
    if has(c.src, "project_directory")? {
        let mut q = c
            .src
            .prepare("SELECT project_id,directory FROM project_directory ORDER BY time_created")
            .map_err(e)?;
        for r in q
            .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))
            .map_err(e)?
        {
            let (id, p) = r.map_err(e)?;
            if c.add("additional-folder", &json!([id, p]).to_string(), &json!(p))? && c.apply {
                let local = c.id("project", &id);
                if project_exists(c.dst, &local)? {
                    projects::import_folder_hint(c.dst, &local, &p)?;
                }
            }
        }
    }
    let has_updated: bool = c.src.query_row("SELECT EXISTS(SELECT 1 FROM pragma_table_info('session_v2') WHERE name='time_updated')", [], |r| r.get(0)).map_err(e)?;
    let timestamp = if has_updated {
        "CASE WHEN time_updated>0 THEN time_updated ELSE time_created END"
    } else {
        "time_created"
    };
    let mut previous_sessions = HashSet::new();
    let mut qs=c.src.prepare(&format!("SELECT id,project_id,COALESCE(title,''),time_archived IS NOT NULL,{timestamp} FROM session_v2 ORDER BY time_created,id")).map_err(e)?;
    for r in qs
        .query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, bool>(3)?,
                r.get::<_, Option<i64>>(4)?,
            ))
        })
        .map_err(e)?
    {
        let (id, p, title, archived, updated_ms) = r.map_err(e)?;
        let local = c.id("session", &id);
        let new = c.add("session", &id, &json!([p, title, archived]))?;
        if !new {
            previous_sessions.insert(id.clone());
        }
        if new && c.apply {
            c.dst
                .execute(
                    "INSERT INTO task(id,title,archived)VALUES(?1,?2,?3)",
                    params![
                        local,
                        if title.is_empty() {
                            "Imported session"
                        } else {
                            &title
                        },
                        archived
                    ],
                )
                .map_err(e)?;
            let project = c.id("project", &p);
            if project_exists(c.dst, &project)? {
                projects::bind_task(c.dst, &local, Some(&project))?;
            }
        }
        // Replaying an older snapshot can supply missing dates for pre-upgrade
        // imports, but cannot replace later native activity or recreate a task.
        if c.apply
            && let Some(at) = updated_ms.filter(|at| *at > 0)
        {
            c.dst.execute("UPDATE task SET updated_ms=?2 WHERE id=?1 AND (updated_ms IS NULL OR updated_ms<?2)", params![local, at]).map_err(e)?;
        }
    }
    messages(c, &previous_sessions)?;
    if has(c.src, "automation")? {
        let has_count=c.src.query_row("SELECT EXISTS(SELECT 1 FROM pragma_table_info('automation') WHERE name='run_count')",[],|r|r.get::<_,bool>(0)).map_err(e)?;
        let mut qa=c.src.prepare("SELECT id,project_id,session_id,directory,name,trigger,tz,action,status,next_due_at,last_run_at,last_outcome,last_output FROM automation ORDER BY time_created,id").map_err(e)?;
        let rows=qa.query_map([],|r|Ok((r.get::<_,String>(0)?,json!({"project":r.get::<_,String>(1)?,"session":r.get::<_,Option<String>>(2)?,"directory":r.get::<_,String>(3)?,"name":r.get::<_,String>(4)?,"trigger":r.get::<_,String>(5)?,"timezone":r.get::<_,String>(6)?,"action":r.get::<_,String>(7)?,"status":r.get::<_,String>(8)?,"next_due":r.get::<_,Option<i64>>(9)?,"last_run":r.get::<_,Option<i64>>(10)?,"last_outcome":r.get::<_,Option<String>>(11)?,"last_output":r.get::<_,Option<String>>(12)?})))).map_err(e)?;
        for r in rows {
            let (id, v) = r.map_err(e)?;
            if has_count
                && let (Some(at), Some(outcome)) =
                    (v["last_run"].as_i64(), v["last_outcome"].as_str())
            {
                let number = c
                    .src
                    .query_row("SELECT run_count FROM automation WHERE id=?1", [&id], |r| {
                        r.get::<_, i64>(0)
                    })
                    .map_err(e)?;
                let action = v["action"]
                    .as_str()
                    .and_then(|s| serde_json::from_str::<Value>(s).ok());
                let label = match outcome {
                    "fired" if action.is_some_and(|a| a["type"] == "shell") => "Completed",
                    "fired" => "Triggered",
                    "failed" => "Failed",
                    "late" => "Late",
                    "skipped" => "Skipped",
                    "disabled" => "Disabled",
                    "expired" => "Expired",
                    other => other,
                };
                let key = json!([c.source, id, number]).to_string();
                super::result_sources::run(
                    c,
                    &key,
                    json!({"at":at,"name":v["name"],"outcome":label,"summary":v["last_output"].as_str().unwrap_or("The scheduler returned no output for this run.")}),
                    false,
                )?;
            }
            c.archive("automation-definition", &id, v)?;
        }
    }
    c.note("A latest-run snapshot creates one historical result for local review; service SQLite alone does not establish whether it was seen. Import the result archive or browser export with the same legacy server ID as the profile key to reconcile read markers. Prior missing executions are never fabricated.");
    c.note("User messages can include up to eight validated inline PNG, JPEG, GIF or WebP pictures. Messages previously imported without a stable local link and newly discovered pictures preceding imported history stay in the migration archive. A fresh destination can recover them in source order. External links, blob references, executable tool state and provider credentials are never followed.");
    Ok(())
}
fn project_exists(db: &Connection, id: &str) -> Result<bool> {
    db.query_row(
        "SELECT EXISTS(SELECT 1 FROM local_project WHERE id=?1)",
        [id],
        |r| r.get(0),
    )
    .map_err(e)
}
fn messages(c: &mut Copy<'_>, previous_sessions: &HashSet<String>) -> Result<()> {
    let mut msgs=c.src.prepare("SELECT id,session_id,type,data,seq,time_created FROM session_message ORDER BY session_id,seq,time_created,id").map_err(e)?;
    let has_parts = has(c.src, "session_part")?;
    let mut parts = if has_parts {
        Some(c.src.prepare("SELECT ordinal,type,data FROM session_part WHERE session_id=?1 AND message_id=?2 ORDER BY ordinal").map_err(e)?)
    } else {
        None
    };
    let refresh_logs = c.apply && has(c.dst, "activity_dirty")?;
    let mut deleted = std::collections::HashSet::new();
    if has(c.dst, "deleted_import_session")? {
        let mut q = c
            .dst
            .prepare("SELECT original FROM deleted_import_session WHERE source=?1")
            .map_err(e)?;
        for item in q
            .query_map([c.source], |r| r.get::<_, String>(0))
            .map_err(e)?
        {
            deleted.insert(item.map_err(e)?);
        }
    }
    let has_targets = has(c.dst, "legacy_message_target")?;
    let mut boundary: Option<(String, Option<Position>)> = None;
    for item in msgs
        .query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, Option<i64>>(4)?,
                r.get::<_, Option<i64>>(5)?,
            ))
        })
        .map_err(e)?
    {
        let (id, sid, role, raw, seq, time) = item.map_err(e)?;
        if deleted.contains(&sid) {
            c.skip("destination-session-removed");
            continue;
        }
        let mut fragment = vec![];
        let mut archives = vec![];
        if let Some(q) = parts.as_mut() {
            for part in q
                .query_map(params![sid, id], |r| {
                    Ok((
                        r.get::<_, i64>(0)?,
                        r.get::<_, String>(1)?,
                        r.get::<_, String>(2)?,
                    ))
                })
                .map_err(e)?
            {
                let (ord, kind, data) = part.map_err(e)?;
                if let Ok(v) = serde_json::from_str::<Value>(&data) {
                    if kind == "text"
                        && let Some(t) = v["text"].as_str()
                    {
                        fragment.push(t.to_owned());
                    } else if kind == "tool" {
                        tool_history(c, &sid, &id, ord, &v, refresh_logs)?;
                    }
                }
                archives.push(json!({"ordinal":ord,"type":kind,"data":data}));
            }
        }
        let key = json!([sid, id]).to_string();
        let v: Value = serde_json::from_str(&raw).unwrap_or_default();
        // Rune emits direct user messages and stores queued prompt fields under payload.
        let payload = &v["payload"];
        let body = if role == "user" {
            v["text"]
                .as_str()
                .or_else(|| payload["text"].as_str())
                .map(str::to_owned)
                .unwrap_or_else(|| fragment.join(""))
        } else if role == "assistant" {
            if fragment.is_empty() {
                v["content"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter(|v| v["type"] == "text")
                    .filter_map(|v| v["text"].as_str())
                    .collect::<Vec<_>>()
                    .join("")
            } else {
                fragment.join("")
            }
        } else {
            String::new()
        };
        let files = if role == "user" {
            v["files"]
                .as_array()
                .or_else(|| payload["files"].as_array())
                .map(Vec::as_slice)
                .unwrap_or_default()
        } else {
            &[]
        };
        let receipt = c.archive_record(
            "message-payload",
            &key,
            json!({"session":sid,"role":role,"data":raw,"parts":archives}),
        )?;
        let prior = receipt != Receipt::New;
        let linked=prior && !files.is_empty() && has_targets && c.dst.query_row(
            "SELECT EXISTS(SELECT 1 FROM legacy_message_target WHERE source=? AND original=?)",
            params![c.source,key], |r|r.get::<_,bool>(0)).map_err(e)?;
        if linked && receipt == Receipt::Unchanged {
            // The archived file list and original parts are byte-identical to the first import.
            // The stored row identity also survives native edits. No raster decode is needed.
            inc(&mut c.report.existing, "transcript-message");
            continue;
        }
        let photos = super::pictures::collect(c, &key, files);
        if !photos.is_empty() {
            if prior && !linked {
                // Older imports recorded the source ID but not which local message it became.
                // Matching role/body cannot distinguish repeated prompts or native edits.
                c.skip("unlinked-historical-image-turn");
                continue;
            }
            if !prior && previous_sessions.contains(&sid) {
                if boundary.as_ref().is_none_or(|(s, _)| s != &sid) {
                    boundary = Some((sid.clone(), last_imported_position(c, &sid)?));
                }
                if boundary
                    .as_ref()
                    .and_then(|(_, p)| p.as_ref())
                    .is_some_and(|p| p > &(seq, time, id.clone()))
                {
                    c.skip("historical-image-turn-before-imported-history");
                    continue;
                }
            }
        }
        let ids = photos.iter().map(|p| p.id.clone()).collect::<Vec<_>>();
        let body = code_one_protocol::images::wire(&body, &ids);
        if body.is_empty() {
            c.skip("messages-without-display-text");
            continue;
        }
        if c.add("transcript-message", &key, &json!([role, body]))? {
            if !photos.is_empty() {
                *c.report
                    .added
                    .entry("transcript-picture".into())
                    .or_default() += photos.len();
            }
            if !c.apply {
                continue;
            }
            let local = c.id("session", &sid);
            let inserted = c
                .dst
                .execute(
                    "INSERT INTO message(task_id,role,body) SELECT id,?2,?3 FROM task WHERE id=?1",
                    params![local, role, &*body],
                )
                .map_err(e)?;
            if inserted == 0 {
                c.skip("destination-session-removed");
            } else {
                let sequence = c.dst.last_insert_rowid();
                c.dst.execute("INSERT INTO legacy_message_target(source,original,sequence) VALUES(?1,?2,?3)",params![c.source,key,sequence]).map_err(e)?;
                for photo in photos {
                    photo.save(c.dst, &local)?;
                }
            }
        }
    }
    Ok(())
}

type Position = (Option<i64>, Option<i64>, String);

fn payload_exists(c: &Copy<'_>, key: &str) -> Result<bool> {
    if !c.has_receipts {
        return Ok(false);
    }
    c.dst.query_row("SELECT EXISTS(SELECT 1 FROM legacy_import WHERE source=? AND kind='message-payload' AND original=?)",params![c.source,key],|r|r.get(0)).map_err(e)
}

// Read the latest previously imported source position once per session with new images.
fn last_imported_position(c: &Copy<'_>, sid: &str) -> Result<Option<Position>> {
    if !c.has_receipts {
        return Ok(None);
    }
    let mut q=c.src.prepare("SELECT seq,time_created,id FROM session_message WHERE session_id=? ORDER BY seq DESC,time_created DESC,id DESC").map_err(e)?;
    let positions = q
        .query_map([sid], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get::<_, String>(2)?))
        })
        .map_err(e)?;
    for item in positions {
        let pos = item.map_err(e)?;
        if payload_exists(c, &json!([sid, &pos.2]).to_string())? {
            return Ok(Some(pos));
        }
    }
    Ok(None)
}

/// Keep historical calls visible in the activity log without creating runnable tool reviews.
fn tool_history(
    c: &mut Copy<'_>,
    sid: &str,
    message: &str,
    ordinal: i64,
    part: &Value,
    refresh: bool,
) -> Result<()> {
    let label = |v: &Value| {
        v.as_str()
            .unwrap_or("")
            .chars()
            .filter(|ch| !ch.is_control())
            .take(96)
            .collect::<String>()
    };
    let name = label(&part["name"]);
    if name.trim().is_empty() {
        return Ok(());
    }
    let status = label(&part["state"]["status"]);
    let detail = if status.is_empty() {
        format!("Imported tool · {name}")
    } else {
        format!("Imported tool · {name} · {status}")
    };
    let at = part["time"]["completed"]
        .as_i64()
        .or_else(|| part["time"]["created"].as_i64());
    let key = json!([sid, message, ordinal]).to_string();
    if c.add("tool-observation", &key, &json!([detail, at]))? && c.apply {
        let task = c.id("session", sid);
        c.dst.execute("INSERT INTO legacy_activity(task,entry,line) SELECT id,?2,coalesce(strftime('%Y-%m-%dT%H:%M:%fZ',?3/1000.0,'unixepoch')||'  ','')||?4 FROM task WHERE id=?1",
            params![task,c.id("tool-observation",&key),at,detail]).map_err(e)?;
        if refresh {
            c.dst
                .execute(
                    "INSERT OR IGNORE INTO activity_dirty SELECT id FROM task WHERE id=?1",
                    [task],
                )
                .map_err(e)?;
        }
    }
    Ok(())
}
