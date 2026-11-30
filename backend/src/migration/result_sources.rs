//! Normalize only explicitly selected local archives or a JSON export from one browser origin.
use super::*;
use cap_fs_ext::{FollowSymlinks, OpenOptionsFollowExt};
use cap_std::fs::{Dir, OpenOptions};
use serde_json::json;
use std::{ffi::OsStr, io::Read};
fn init(db: &Connection) -> Result<()> {
    db.execute_batch("CREATE TABLE legacy_desktop_run(id TEXT PRIMARY KEY,record TEXT NOT NULL,seen INTEGER NOT NULL);
 CREATE TABLE state(name TEXT NOT NULL,key TEXT NOT NULL,value TEXT NOT NULL,PRIMARY KEY(name,key));").map_err(e)
}
pub(super) fn directory(path: &Path) -> Result<Connection> {
    let db = Connection::open_in_memory().map_err(e)?;
    init(&db)?;
    let dir = Dir::open_ambient_dir(path, cap_std::ambient_authority()).map_err(e)?;
    for ent in dir.entries().map_err(e)? {
        let ent = ent.map_err(e)?;
        let file = ent.file_name();
        let p = Path::new(&file);
        if p.extension() != Some(OsStr::new("json")) {
            continue;
        }
        let Some(stem) = p
            .file_stem()
            .and_then(OsStr::to_str)
            .filter(|s| s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit()))
        else {
            continue;
        };
        if !ent.file_type().map_err(e)?.is_file() {
            continue;
        }
        let mut op = OpenOptions::new();
        op.read(true).follow(FollowSymlinks::No);
        #[cfg(unix)]
        {
            use cap_fs_ext::OpenOptionsExt;
            op.custom_flags(rustix::fs::OFlags::NONBLOCK.bits() as i32);
        }
        let f = dir.open_with(p, &op).map_err(e)?;
        let m = f.metadata().map_err(e)?;
        if !m.is_file() || m.len() > 2 * 1024 * 1024 {
            return Err("Automation result is not a regular file under 2 MiB".into());
        }
        let mut raw = String::new();
        f.take(2 * 1024 * 1024 + 1)
            .read_to_string(&mut raw)
            .map_err(e)?;
        if raw.len() > 2 * 1024 * 1024 {
            return Err("Automation result exceeds the import limit".into());
        }
        let v: Value = serde_json::from_str(&raw).map_err(e)?;
        let id = v["id"].as_str().ok_or("Missing legacy run identifier")?;
        if format!("{:x}", Sha256::digest(id.as_bytes())) != stem {
            return Err("A legacy result filename does not match its record ID".into());
        }
        let seen = match dir.symlink_metadata(p.with_extension("seen")) {
            Ok(m) => m.is_file(),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => false,
            Err(problem) => return Err(e(problem)),
        };
        db.execute(
            "INSERT INTO legacy_desktop_run VALUES(?1,?2,?3)",
            params![id, raw, seen],
        )
        .map_err(e)?;
    }
    Ok(db)
}
pub(super) fn browser(path: &Path) -> Result<Connection> {
    let f = std::fs::File::open(path).map_err(e)?;
    if !f.metadata().map_err(e)?.is_file() {
        return Err("Select a JSON file".into());
    }
    let mut raw = vec![];
    f.take(32 * 1024 * 1024 + 1)
        .read_to_end(&mut raw)
        .map_err(e)?;
    if raw.len() > 32 * 1024 * 1024 {
        return Err("Browser export exceeds 32 MiB".into());
    }
    let v: Value = serde_json::from_slice(&raw).map_err(e)?;
    let entries = v
        .as_object()
        .ok_or("Expected a JSON object of localStorage keys and string values")?;
    let db = Connection::open_in_memory().map_err(e)?;
    init(&db)?;
    let mut previews = serde_json::Map::new();
    let mut recognized = false;
    for (k, v) in entries {
        if k == "opencode-rune-storage:documents" {
            let docs = v
                .as_object()
                .ok_or("Expected an object of IndexedDB draft documents")?;
            db.execute_batch("CREATE TABLE document(key TEXT PRIMARY KEY,value TEXT NOT NULL)")
                .map_err(e)?;
            for (key, value) in docs {
                let Some((window, _)) = key.split_once(":draft:") else {
                    continue;
                };
                if window.starts_with("opencode.window.") && window.ends_with(".dat") {
                    let raw = value
                        .as_str()
                        .ok_or("Expected the original draft document string")?;
                    db.execute("INSERT INTO document VALUES(?1,?2)", params![key, raw])
                        .map_err(e)?;
                    recognized = true;
                }
            }
            continue;
        }
        if let Some(id) = k.strip_prefix("openly.code-one.run.") {
            let raw = v.as_str().ok_or("Expected a saved run string")?;
            let r: Value = serde_json::from_str(raw).map_err(e)?;
            if r["id"].as_str() != Some(id) {
                return Err("Browser result key does not match run ID".into());
            }
            let seen = entries
                .get(&format!("openly.code-one.seen.{id}"))
                .and_then(Value::as_str)
                == Some("1");
            db.execute(
                "INSERT INTO legacy_desktop_run VALUES(?1,?2,?3)",
                params![id, raw, seen],
            )
            .map_err(e)?;
            recognized = true;
            continue;
        }
        if let Some(id) = k.strip_prefix("openly.code-one.sample-session.")
            && let Some(raw) = v.as_str()
        {
            previews.insert(id.to_owned(), serde_json::from_str(raw).map_err(e)?);
            recognized = true;
            continue;
        }
        let (ns, key) = if let Some(key) = k.strip_prefix("opencode.global.dat:")
            && (key.starts_with("code-one-library-")
                || matches!(key, "rune.settings" | "settings.v3"))
        {
            ("opencode.global.dat", key.to_owned())
        } else if k.starts_with("code-one-library-") {
            ("opencode.global.dat", k.clone())
        } else if k == "openly.code-one.preview.editor" {
            ("code-one-preview", "editor".to_owned())
        } else if let Some(inner) = k.strip_prefix("openly.code-one.coach.") {
            let Ok([_origin, key]) = serde_json::from_str::<[String; 2]>(inner) else {
                continue;
            };
            ("code-one-manual-tasks", key)
        } else {
            continue;
        };
        if let Some(raw) = v.as_str() {
            db.execute(
                "INSERT OR REPLACE INTO state VALUES(?1,?2,?3)",
                params![ns, key, raw],
            )
            .map_err(e)?;
            recognized = true;
        }
    }
    if !previews.is_empty() {
        db.execute(
            "INSERT INTO state VALUES('code-one-preview-manual-sessions','sessions',?1)",
            [json!(previews).to_string()],
        )
        .map_err(e)?;
    }
    if !recognized {
        return Err("No supported Code: One records in this browser export".into());
    }
    Ok(db)
}
pub(super) fn runs(c: &mut Copy<'_>) -> Result<()> {
    let mut q = c
        .src
        .prepare("SELECT id,record,seen FROM legacy_desktop_run ORDER BY id")
        .map_err(e)?;
    for row in q
        .query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, bool>(2)?,
            ))
        })
        .map_err(e)?
    {
        let (id, raw, seen) = row.map_err(e)?;
        let v: Value = serde_json::from_str(&raw).map_err(e)?;
        run(c, &id, v, seen)?;
    }
    c.note("Saved automation results retain their recorded status and summary. A matching .seen file or browser seen marker preserves a read result; opening it in Code: One also marks it read. Reimport never marks a locally read item unread.");
    Ok(())
}
pub(super) fn run(c: &mut Copy<'_>, id: &str, v: Value, seen: bool) -> Result<()> {
    let (at, name, status, summary) = match (
        v["at"].as_i64(),
        v["name"].as_str(),
        v["outcome"].as_str(),
        v["summary"].as_str(),
    ) {
        (Some(at), Some(name), Some(st), Some(body))
            if !name.trim().is_empty() && chrono::DateTime::from_timestamp_millis(at).is_some() =>
        {
            (at, name, st, body)
        }
        _ => {
            c.skip("invalid-run-record");
            return Ok(());
        }
    };
    let local = c.id("archived-run", id);
    if c.add("archived-run", id, &json!([name, at, status, summary]))? && c.apply {
        let spec = crate::automations::ScheduleSpec {
            model: None,
            name: name.into(),
            project: None,
            prompt: String::new(),
            skills: vec![],
            trigger: crate::automations::Trigger::Once { at_ms: at },
        };
        let outcome = crate::automations::Outcome::Observed {
            status: status.into(),
            summary: summary.into(),
        };
        c.dst.execute("INSERT INTO automation_runs(id,schedule_id,spec,due_ms,started_ms,finished_ms,outcome,seen)VALUES(?1,?2,?3,?4,?4,?4,?5,?6)",params![local,c.id("historical-occurrence",id),serde_json::to_string(&spec).map_err(e)?,at,serde_json::to_string(&outcome).map_err(e)?,seen]).map_err(e)?;
    }
    if seen && c.add("run-seen", id, &json!(true))? && c.apply {
        c.dst
            .execute("UPDATE automation_runs SET seen=1 WHERE id=?1", [local])
            .map_err(e)?;
    }
    Ok(())
}
