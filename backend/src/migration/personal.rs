//! Native producer keys from Rune's session/coach.rs and restore/draft_doc.rs. Explicit
//! source-key/server matching is required before attaching personal content to a service task.
use super::*;
use base64::Engine as _;
use serde::Deserialize;
use serde_json::json;
#[derive(Deserialize)]
struct Thread {
    manual: bool,
    turns: Vec<(String, String)>,
}
fn present(db: &Connection, task: &str) -> Result<bool> {
    if !has(db, "task")? {
        return Ok(false);
    }
    db.query_row(
        "SELECT EXISTS(SELECT 1 FROM task WHERE id=?1)",
        [task],
        |r| r.get(0),
    )
    .map_err(e)
}
fn prior(c: &Copy<'_>, kind: &str, key: &str) -> Result<bool> {
    if !c.has_receipts {
        return Ok(false);
    }
    c.dst.query_row("SELECT EXISTS(SELECT 1 FROM legacy_import WHERE source=?1 AND kind=?2 AND original=?3)",params![c.source,kind,key],|r|r.get(0)).map_err(e)
}
fn title(text: &str, default: &str) -> String {
    let t = text
        .lines()
        .find(|l| !l.trim().is_empty())
        .unwrap_or(default);
    t.chars().take(120).collect()
}
fn insert_task(c: &mut Copy<'_>, id: &str, name: &str, manual: bool) -> Result<()> {
    if !c.apply {
        return Ok(());
    }
    c.dst
        .execute("INSERT INTO task(id,title)VALUES(?1,?2)", params![id, name])
        .map_err(e)?;
    if manual {
        c.dst
            .execute(
                "INSERT INTO task_tool_mode(task,mode)VALUES(?1,'manual')",
                [id],
            )
            .map_err(e)?;
    }
    Ok(())
}
fn blocked(c: &Copy<'_>, kind: &str, key: &str, local: &str) -> Result<bool> {
    Ok(prior(c, kind, key)? && !present(c.dst, local)?)
}
pub(super) fn threads(c: &mut Copy<'_>) -> Result<()> {
    let mut q = c
        .src
        .prepare("SELECT key,value FROM state WHERE name='code-one-manual-tasks' ORDER BY key")
        .map_err(e)?;
    for row in q
        .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))
        .map_err(e)?
    {
        let (key, body) = row.map_err(e)?;
        let (Ok([profile, server, kind, id]), Ok(thread)) = (
            serde_json::from_str::<[String; 4]>(&key),
            serde_json::from_str::<Thread>(&body),
        ) else {
            c.skip("unrecognized-manual-thread");
            continue;
        };
        if !matches!(profile.as_str(), "preview" | "live")
            || !matches!(kind.as_str(), "session" | "draft")
            || id.is_empty()
        {
            c.skip("unrecognized-manual-key");
            continue;
        }
        if !thread.manual && thread.turns.is_empty() {
            continue;
        }
        let service = c.id("session", &id);
        let candidate = c.id("manual-task", &key);
        let shared = profile == "live"
            && kind == "session"
            && server == c.source
            && prior(c, "session", &id)?;
        let local = if shared { service } else { candidate };
        if blocked(c, "manual-task", &key, &local)? || (shared && !present(c.dst, &local)?) {
            if c.apply {
                c.dst.execute("DELETE FROM legacy_archive WHERE source=?1 AND kind='manual-session-state' AND original=?2",params![c.source,json!(["code-one-manual-tasks",key]).to_string()]).map_err(e)?;
            }
            c.skip("deleted-manual-task");
            continue;
        }
        if c.add("manual-task", &key, &json!([profile, server, kind, id]))? {
            let name = thread
                .turns
                .first()
                .map(|(q, _)| title(q, "Manual coaching"))
                .unwrap_or_else(|| "Manual draft".to_owned());
            if !shared {
                insert_task(c, &local, &name, true)?;
            } else if c.apply {
                // Preserve Manual restrictions on the matched source session before importing messages.
                c.dst.execute("INSERT INTO task_tool_mode(task,mode) VALUES(?1,'manual') ON CONFLICT(task) DO UPDATE SET mode='manual'",[&local]).map_err(e)?;
            }
            if c.apply {
                c.dst.execute("INSERT INTO legacy_thread_target(source,record,server,kind,original,task)VALUES(?1,?2,?3,?4,?5,?6)",params![c.source,key,server,kind,id,local]).map_err(e)?;
            }
        }
        for (n, (question, answer)) in thread.turns.into_iter().enumerate() {
            for (role, body) in [("user", question), ("assistant", answer)] {
                if body.is_empty() || (role == "assistant" && body == "Choosing a coaching hint…")
                {
                    continue;
                }
                if c.add(
                    "manual-message",
                    &json!([key, n, role]).to_string(),
                    &json!(body),
                )? && c.apply
                {
                    c.dst
                        .execute(
                            "INSERT INTO message(task_id,role,body)VALUES(?1,?2,?3)",
                            params![local, role, body],
                        )
                        .map_err(e)?;
                }
            }
        }
        if c.apply {
            c.dst.execute("DELETE FROM legacy_archive WHERE source=?1 AND kind='manual-session-state' AND original=?2",params![c.source,json!(["code-one-manual-tasks",key]).to_string()]).map_err(e)?;
        }
    }
    Ok(())
}
enum Destination {
    Task(String),
    Detached,
    Deleted,
}
fn doc_target(c: &Copy<'_>, key: &str) -> Result<Destination> {
    let Some((window, tab)) = key.split_once(":draft:") else {
        return Ok(Destination::Detached);
    };
    if !window.starts_with("opencode.window.") || !window.ends_with(".dat") {
        return Ok(Destination::Detached);
    }
    let (kind, id, server) = if let Some(id) = tab.strip_prefix("draft:") {
        ("draft", id, None)
    } else {
        let Some((server, url)) = tab.split_once('\n') else {
            return Ok(Destination::Detached);
        };
        let Some((server_segment, id)) = url
            .strip_prefix("/server/")
            .and_then(|u| u.split_once("/session/"))
        else {
            return Ok(Destination::Detached);
        };
        if server.is_empty()
            || id.is_empty()
            || id.contains('/')
            || base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(server.as_bytes())
                != server_segment
        {
            return Ok(Destination::Detached);
        }
        ("session", id, Some(server))
    };
    if has(c.dst, "legacy_thread_target")? {
        let mut q=c.dst.prepare("SELECT DISTINCT task FROM legacy_thread_target WHERE source=?1 AND kind=?2 AND original=?3 AND (?4 IS NULL OR server=?4) LIMIT 2").map_err(e)?;
        let ids = q
            .query_map(params![c.source, kind, id, server], |r| {
                r.get::<_, String>(0)
            })
            .map_err(e)?
            .collect::<rusqlite::Result<Vec<_>>>()
            .map_err(e)?;
        if let [only] = ids.as_slice()
            && present(c.dst, only)?
        {
            return Ok(Destination::Task(only.clone()));
        }
    }
    if server == Some(c.source) && prior(c, "session", id)? {
        let task = c.id("session", id);
        if present(c.dst, &task)? {
            return Ok(Destination::Task(task));
        }
        return Ok(Destination::Deleted);
    }
    // Deletion cascades the thread binding but keeps content-free import receipts.
    // A newly discovered window may use a different draft key for the same deleted task.
    if c.has_receipts && has(c.dst,"legacy_thread_target")? && c.dst.query_row("SELECT EXISTS(SELECT 1 FROM legacy_import i
        WHERE i.source=?1 AND i.kind='manual-task' AND json_extract(i.original,'$[2]')=?2
        AND json_extract(i.original,'$[3]')=?3 AND (?4 IS NULL OR json_extract(i.original,'$[1]')=?4)
        AND NOT EXISTS (SELECT 1 FROM legacy_thread_target t WHERE t.source=i.source AND t.record=i.original))",
        params![c.source,kind,id,server], |r|r.get::<_,bool>(0)).map_err(e)? {
        return Ok(Destination::Deleted);
    }
    Ok(Destination::Detached)
}
pub(super) fn drafts(c: &mut Copy<'_>) -> Result<()> {
    if !has(c.src, "document")? {
        return Ok(());
    }
    let mut q=c.src.prepare("SELECT key,value FROM document WHERE key GLOB 'opencode.window.*.dat:draft:*' ORDER BY key").map_err(e)?;
    for row in q
        .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))
        .map_err(e)?
    {
        let (key, raw) = row.map_err(e)?;
        let Ok(v) = serde_json::from_str::<Value>(&raw) else {
            c.skip("invalid-draft-document");
            continue;
        };
        let text = v
            .as_str()
            .or_else(|| v["text"].as_str())
            .unwrap_or_default();
        if text.is_empty() {
            continue;
        }
        let destination = doc_target(c, &key)?;
        if matches!(destination, Destination::Deleted) {
            c.skip("deleted-session-draft");
            continue;
        }
        if !c.add("draft-text", &key, &json!(text))? {
            continue;
        }
        if c.apply {
            let mut attached = false;
            if let Destination::Task(task) = destination {
                let updated = c
                    .dst
                    .execute(
                        "UPDATE task SET draft=?2 WHERE id=?1 AND (draft='' OR draft=?2)",
                        params![task, text],
                    )
                    .map_err(e)?;
                attached = updated == 1;
            }
            if !attached {
                let id = c.id("draft-text", &key);
                // A detached recovered draft stays inert, including words from shell-mode fields.
                insert_task(c, &id, &title(text, "Recovered draft"), true)?;
                c.dst
                    .execute("INSERT INTO new_draft(task) VALUES(?)", [&id])
                    .map_err(e)?;
                c.dst
                    .execute("UPDATE task SET draft=?2 WHERE id=?1", params![id, text])
                    .map_err(e)?;
            }
        }
        if v.is_object() {
            c.skip("rich-draft-metadata-not-restored");
        }
    }
    Ok(())
}
pub(super) fn preferences(c: &mut Copy<'_>) -> Result<()> {
    let mut q=c.src.prepare("SELECT name,key,value FROM state WHERE (name='code-one-preview' AND key='editor') OR (name='opencode.global.dat' AND key IN('rune.settings','settings.v3')) ORDER BY CASE key WHEN 'rune.settings' THEN 0 WHEN 'editor' THEN 1 ELSE 2 END").map_err(e)?;
    for row in q
        .query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
            ))
        })
        .map_err(e)?
    {
        let (ns, key, raw) = row.map_err(e)?;
        let Ok(v) = serde_json::from_str::<Value>(&raw) else {
            continue;
        };
        let value = v["editorLayout"].as_bool().or_else(|| {
            v["workspaceLayout"].as_str().and_then(|s| match s {
                "agent" => Some(false),
                "editor" => Some(true),
                _ => None,
            })
        });
        if let Some(editor) = value
            && c.add(
                "interface-layout",
                &json!([ns, key]).to_string(),
                &json!(editor),
            )?
            && c.apply
        {
            c.dst
                .execute(
                    "INSERT INTO app_view(slot,editor)VALUES(1,?1) ON CONFLICT(slot)DO NOTHING",
                    [editor],
                )
                .map_err(e)?;
        }
        if let Some(enabled) = v["inlineSuggestions"].as_bool() {
            c.archive(
                "inline-suggestion-preference",
                &json!([ns, key]).to_string(),
                json!({"enabled":enabled,"requires_model_selection":enabled}),
            )?;
        }
    }
    Ok(())
}
