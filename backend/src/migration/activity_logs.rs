//! Attach the reference app's per-session log to an existing imported task.
use super::{Result, e, has};
use cap_fs_ext::{DirExt, FollowSymlinks, OpenOptionsFollowExt};
use cap_std::fs::{Dir, OpenOptions};
use rusqlite::{Connection, params};
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::{
    collections::{HashMap, HashSet},
    io::Read,
    path::Path,
};

#[derive(Default, Serialize)]
pub struct LogReport {
    matched_files: usize,
    unmatched_files: usize,
    added: usize,
    existing: usize,
    incomplete_lines: usize,
}

fn digest(scope: &str, session: &str) -> String {
    let mut hash = Sha256::new();
    for value in [scope, session] {
        hash.update((value.len() as u64).to_be_bytes());
        hash.update(value.as_bytes());
    }
    format!("{:x}", hash.finalize())
}

pub fn recover(
    db: &Connection,
    folder: &Path,
    source: &str,
    scope: &str,
    apply: bool,
) -> Result<LogReport> {
    if source.trim().is_empty() || scope.trim().is_empty() || !has(db, "legacy_import")? {
        return Err(
            "Import the matching sessions first and supply their original server identifier."
                .into(),
        );
    }
    let mut sessions = HashMap::new();
    let mut q = db.prepare("SELECT i.original,t.id FROM legacy_import i JOIN task t ON t.id=i.local_id WHERE i.source=?1 AND i.kind='session'
        UNION SELECT l.original,t.id FROM legacy_thread_target l JOIN task t ON t.id=l.task WHERE l.source=?1 AND l.kind='session' AND (l.server=?2 OR (?2='Code One offline preview' AND json_extract(l.record,'$[0]')='preview'))").map_err(e)?;
    for pair in q
        .query_map([source, scope], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
        })
        .map_err(e)?
    {
        let (original, task) = pair.map_err(e)?;
        sessions
            .entry(digest(scope, &original))
            .and_modify(|known: &mut Option<String>| {
                if known.as_ref() != Some(&task) {
                    *known = None;
                }
            })
            .or_insert(Some(task));
    }
    let dir = Dir::open_ambient_dir(folder, cap_std::ambient_authority()).map_err(e)?;
    let mut report = LogReport::default();
    let initialized = has(db, "legacy_activity")?;
    let dirty = apply && has(db, "activity_dirty")?;
    for entry in dir.entries().map_err(e)? {
        let entry = entry.map_err(e)?;
        let key = entry.file_name();
        let Some(key) = key.to_str() else {
            continue;
        };
        if key.len() != 64
            || !key.bytes().all(|b| b.is_ascii_hexdigit())
            || !entry.file_type().map_err(e)?.is_dir()
        {
            continue;
        }
        let Some(Some(task)) = sessions.get(key) else {
            report.unmatched_files += 1;
            continue;
        };
        let mut op = OpenOptions::new();
        op.read(true).follow(FollowSymlinks::No);
        #[cfg(unix)]
        {
            use cap_fs_ext::OpenOptionsExt;
            op.custom_flags(rustix::fs::OFlags::NONBLOCK.bits() as i32);
        }
        let sub = dir.open_dir_nofollow(key).map_err(e)?;
        let file = sub.open_with("actions.txt", &op).map_err(e)?.into_std();
        let meta = file.metadata().map_err(e)?;
        const LIMIT: u64 = 16 * 1024 * 1024;
        if !meta.is_file() || meta.len() > LIMIT {
            return Err("Select a regular activity log of at most 16 MiB per task.".into());
        }
        file.try_lock_shared()
            .map_err(|_| "A selected log is being written. Retry when idle.")?;
        let mut bytes = Vec::new();
        file.take(LIMIT + 1).read_to_end(&mut bytes).map_err(e)?;
        if bytes.len() as u64 > LIMIT {
            return Err("Legacy activity log exceeds 16 MiB.".into());
        }
        if !bytes.ends_with(b"\n") {
            report.incomplete_lines += 1;
            let end = bytes
                .iter()
                .rposition(|&byte| byte == b'\n')
                .map_or(0, |n| n + 1);
            bytes.truncate(end);
        }
        let text = std::str::from_utf8(&bytes).map_err(e)?;
        if !matches!(
            text.lines().next(),
            Some("Code: One · Task activity" | "Code One by Openly · Task activity")
        ) {
            return Err("Unrecognized legacy activity log.".into());
        }
        report.matched_files += 1;
        let before = report.added;
        let mut seen = HashSet::new();
        for line in text.lines().skip(2) {
            let Some((body, id)) = line.rsplit_once("\t#") else {
                report.incomplete_lines += 1;
                continue;
            };
            if id.len() != 64 || !id.bytes().all(|b| b.is_ascii_hexdigit()) {
                report.incomplete_lines += 1;
                continue;
            }
            if !seen.insert(id) || initialized
                && db
                    .query_row(
                        "SELECT EXISTS(SELECT 1 FROM legacy_activity WHERE task=?1 AND entry=?2)",
                        params![task, id],
                        |r| r.get::<_, bool>(0),
                    )
                    .map_err(e)?
            {
                report.existing += 1;
            } else {
                if apply {
                    db.execute(
                        "INSERT INTO legacy_activity(task,entry,line) VALUES(?1,?2,?3)",
                        params![task, id, body],
                    )
                    .map_err(e)?;
                }
                report.added += 1;
            }
        }
        if dirty && report.added != before {
            db.execute("INSERT OR IGNORE INTO activity_dirty VALUES(?1)", [task])
                .map_err(e)?;
        }
    }
    Ok(report)
}
