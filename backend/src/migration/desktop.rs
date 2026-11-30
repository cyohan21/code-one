use super::*;
use crate::projects;
use serde_json::json;
pub(super) fn copy(c: &mut Copy<'_>) -> Result<()> {
    c.report.database = "Rune native desktop state".into();
    super::personal::threads(c)?;
    super::personal::drafts(c)?;
    super::personal::preferences(c)?;
    let mut q = c
        .src
        .prepare(
            "SELECT name,key,value FROM state WHERE
 (name='opencode.global.dat' AND key GLOB 'code-one-library-*')
 OR name IN('code-one-manual-tasks','code-one-preview-manual-sessions') ORDER BY name,key",
        )
        .map_err(e)?;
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
        let (namespace, key, raw) = row.map_err(e)?;
        let parsed: Value = serde_json::from_str(&raw).unwrap_or(Value::String(raw));
        if namespace == "code-one-manual-tasks" {
            continue;
        }
        if namespace != "opencode.global.dat" {
            if key != "sessions" || !parsed.is_object() {
                c.skip("unrecognized-preview-index");
                continue;
            }
            for (id, record) in parsed.as_object().expect("validated object") {
                if record["id"].as_str() != Some(id) {
                    c.skip("unrecognized-preview-record");
                    continue;
                }
                let deleted = c.has_receipts && super::has(c.dst,"legacy_thread_target")? &&
                    c.dst.query_row("SELECT EXISTS(SELECT 1 FROM legacy_import i WHERE i.source=?1 AND i.kind='manual-task'
                    AND json_extract(i.original,'$[0]')='preview' AND json_extract(i.original,'$[2]')='session'
                    AND json_extract(i.original,'$[3]')=?2 AND NOT EXISTS(SELECT 1 FROM legacy_thread_target t WHERE t.source=i.source AND t.record=i.original))",
                    params![c.source,id],|r|r.get::<_,bool>(0)).map_err(e)?;
                if deleted {
                    c.skip("deleted-preview-session");
                } else if c.add("preview-session-metadata", id, record)? && c.apply {
                    c.dst.execute("INSERT OR IGNORE INTO legacy_preview_session(source,original,payload) VALUES(?1,?2,?3)",params![c.source,id,record.to_string()]).map_err(e)?;
                }
            }
            continue;
        }
        let tags = key
            .strip_prefix("code-one-library-")
            .and_then(|s| serde_json::from_str::<[String; 3]>(s).ok());
        let Some([kind, server, dir]) = tags else {
            c.skip("unknown-library-key");
            continue;
        };
        let Some(entries) = parsed.as_object() else {
            c.skip("invalid-library-record");
            continue;
        };
        for (id, rec) in entries {
            let original = json!([server, dir, id]).to_string();
            match kind.as_str() {
                "projects" => {
                    let Some(name) = rec["name"].as_str() else {
                        c.skip("invalid-desktop-project");
                        continue;
                    };
                    if c.add("desktop-project", &original, &json!(name))? && c.apply {
                        c.dst
                            .execute(
                                "INSERT INTO local_project(id,name)VALUES(?1,?2)",
                                params![c.id("desktop-project", &original), name],
                            )
                            .map_err(e)?;
                    }
                    let local = c.id("desktop-project", &original);
                    for path in std::iter::once(id.as_str()).chain(
                        rec["folders"]
                            .as_array()
                            .into_iter()
                            .flatten()
                            .filter_map(Value::as_str),
                    ) {
                        if c.add(
                            "desktop-folder-hint",
                            &json!([original, path]).to_string(),
                            &json!(path),
                        )? && c.apply
                        {
                            let present: bool = c
                                .dst
                                .query_row(
                                    "SELECT EXISTS(SELECT 1 FROM local_project WHERE id=?1)",
                                    [&local],
                                    |r| r.get(0),
                                )
                                .map_err(e)?;
                            if present {
                                projects::import_folder_hint(c.dst, &local, path)?;
                            }
                        }
                    }
                    c.archive("desktop-project-options", &original, rec.clone())?;
                }
                "skills" => c.archive("skill-registration", &original, rec.clone())?,
                _ => c.skip("unknown-library-kind"),
            }
        }
    }
    c.note("Desktop project names and folder hints are copied per source/server. Folder grants, skill registrations and automatic invocation require review and explicit selection in the new app.");
    c.note("Coaching turns retain their order and Manual mode. Use the legacy server ID as the source profile key to attach them to previously imported matching service sessions. Unmatched threads become separate Manual tasks.");
    c.note("Window draft text is restored; rich attachments, undo, browser IndexedDB and unsaved editor buffers require separate recovery. Existing destination layout takes precedence. Inline suggestions require selecting a provider and model.");
    Ok(())
}
