//! Copy selected OpenCode service or desktop SQLite records. Only a human-selected source
//! reaches this API. No old credential, executable job, directory grant or permission is reused.
//! Reuse the same source_key for subsequent snapshots from the same logical service/profile.
pub mod activity_logs;
mod desktop;
mod handoff;
pub use handoff::{Handoff, activate_schedule, review_schedule};
mod personal;
mod pictures;
mod result_sources;
mod service;
mod source;
use rusqlite::{Connection, OptionalExtension, params};
use serde::Serialize;
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{collections::BTreeMap, path::Path};
pub type Result<T> = std::result::Result<T, String>;
fn e(v: impl std::fmt::Display) -> String {
    v.to_string()
}
pub fn init(db: &Connection) -> Result<()> {
    db.execute_batch("CREATE TABLE IF NOT EXISTS legacy_import(source TEXT NOT NULL,kind TEXT NOT NULL,original TEXT NOT NULL,local_id TEXT NOT NULL,fingerprint TEXT NOT NULL,PRIMARY KEY(source,kind,original));
 CREATE TABLE IF NOT EXISTS legacy_archive(source TEXT NOT NULL,kind TEXT NOT NULL,original TEXT NOT NULL,payload TEXT NOT NULL,PRIMARY KEY(source,kind,original));
 CREATE TABLE IF NOT EXISTS legacy_thread_target(source TEXT NOT NULL,record TEXT NOT NULL,server TEXT NOT NULL,kind TEXT NOT NULL,original TEXT NOT NULL,task TEXT NOT NULL REFERENCES task(id) ON DELETE CASCADE,PRIMARY KEY(source,record));
 CREATE TABLE IF NOT EXISTS legacy_handoff(source TEXT NOT NULL,original TEXT NOT NULL,destination TEXT NOT NULL,review TEXT NOT NULL,PRIMARY KEY(source,original));
 CREATE INDEX IF NOT EXISTS import_local ON legacy_import(local_id,kind);
 CREATE TABLE IF NOT EXISTS legacy_message_target(source TEXT NOT NULL,original TEXT NOT NULL,sequence INTEGER NOT NULL REFERENCES message(sequence) ON DELETE CASCADE,PRIMARY KEY(source,original));
 CREATE TABLE IF NOT EXISTS deleted_import_session(source TEXT NOT NULL, original TEXT NOT NULL, PRIMARY KEY(source,original));
 CREATE TABLE IF NOT EXISTS legacy_activity(task TEXT NOT NULL REFERENCES task(id) ON DELETE CASCADE,entry TEXT NOT NULL,line TEXT NOT NULL,UNIQUE(task,entry));
 CREATE TABLE IF NOT EXISTS legacy_preview_session(source TEXT NOT NULL,original TEXT NOT NULL,payload TEXT NOT NULL,PRIMARY KEY(source,original));
 CREATE TRIGGER IF NOT EXISTS forget_preview_metadata BEFORE DELETE ON task BEGIN
   DELETE FROM legacy_preview_session WHERE (source,original) IN
    (SELECT source,original FROM legacy_thread_target WHERE task=OLD.id AND kind='session' AND json_extract(record,'$[0]')='preview');
 END;
 CREATE TRIGGER IF NOT EXISTS forget_imported_session AFTER DELETE ON task BEGIN
   INSERT OR IGNORE INTO deleted_import_session SELECT source,original FROM legacy_import WHERE local_id=OLD.id AND kind='session';
   DELETE FROM legacy_archive WHERE kind='message-payload' AND (source,json_extract(original,'$[0]')) IN
     (SELECT source,original FROM legacy_import WHERE local_id=OLD.id AND kind='session');
 END;
 -- Split preview indexes from older imports by session so permanent deletion removes its metadata.
 INSERT OR IGNORE INTO legacy_preview_session SELECT a.source,i.key,i.value FROM legacy_archive a,json_each(a.payload) i
 WHERE a.kind='manual-session-state' AND a.original='[\"code-one-preview-manual-sessions\",\"sessions\"]'
 AND json_type(a.payload)='object' AND i.type='object' AND json_extract(i.value,'$.id')=i.key;
 DELETE FROM legacy_archive WHERE kind='manual-session-state' AND original='[\"code-one-preview-manual-sessions\",\"sessions\"]' AND json_type(payload)='object';
 DELETE FROM legacy_preview_session AS p WHERE EXISTS (
    SELECT 1 FROM legacy_import i WHERE i.source=p.source AND i.kind='manual-task'
    AND json_extract(i.original,'$[0]')='preview' AND json_extract(i.original,'$[2]')='session'
    AND json_extract(i.original,'$[3]')=p.original AND NOT EXISTS
     (SELECT 1 FROM legacy_thread_target t WHERE t.source=i.source AND t.record=i.original));").map_err(e)
}
#[derive(Default, Serialize)]
pub struct Report {
    pub database: String,
    pub applied: bool,
    pub added: BTreeMap<String, usize>,
    pub existing: BTreeMap<String, usize>,
    pub changed_kept: BTreeMap<String, usize>,
    pub skipped: BTreeMap<String, usize>,
    pub notes: Vec<String>,
}
fn inc(map: &mut BTreeMap<String, usize>, k: &str) {
    *map.entry(k.to_owned()).or_default() += 1;
}
struct Copy<'a> {
    src: &'a Connection,
    dst: &'a Connection,
    source: &'a str,
    apply: bool,
    has_receipts: bool,
    report: Report,
}
fn has(db: &Connection, table: &str) -> Result<bool> {
    db.query_row(
        "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type='table' AND name=?1)",
        [table],
        |r| r.get(0),
    )
    .map_err(e)
}
#[derive(PartialEq, Eq)]
enum Receipt {
    New,
    Unchanged,
    Changed,
}

impl Copy<'_> {
    fn id(&self, kind: &str, id: &str) -> String {
        let bytes = serde_json::to_vec(&(self.source, kind, id)).expect("strings serialize");
        format!("legacy-{:x}", Sha256::digest(bytes))
    }
    fn add(&mut self, kind: &str, id: &str, payload: &Value) -> Result<bool> {
        Ok(self.record(kind, id, payload)? == Receipt::New)
    }
    fn record(&mut self, kind: &str, id: &str, payload: &Value) -> Result<Receipt> {
        let data = serde_json::to_vec(payload).map_err(e)?;
        let fp = format!("{:x}", Sha256::digest(data));
        let old: Option<String> = if self.has_receipts {
            self.dst.query_row("SELECT fingerprint FROM legacy_import WHERE source=?1 AND kind=?2 AND original=?3",params![self.source,kind,id],|r|r.get(0)).optional().map_err(e)?
        } else {
            None
        };
        if let Some(old) = old {
            return if old == fp {
                inc(&mut self.report.existing, kind);
                Ok(Receipt::Unchanged)
            } else {
                inc(&mut self.report.changed_kept, kind);
                Ok(Receipt::Changed)
            };
        }
        inc(&mut self.report.added, kind);
        if self.apply {
            self.dst.execute("INSERT INTO legacy_import(source,kind,original,local_id,fingerprint)VALUES(?1,?2,?3,?4,?5)",params![self.source,kind,id,self.id(kind,id),fp]).map_err(e)?;
        }
        Ok(Receipt::New)
    }
    fn archive(&mut self, kind: &str, id: &str, payload: Value) -> Result<()> {
        self.archive_record(kind, id, payload).map(|_| ())
    }
    fn archive_record(&mut self, kind: &str, id: &str, payload: Value) -> Result<Receipt> {
        let receipt = self.record(kind, id, &payload)?;
        if receipt == Receipt::New && self.apply {
            self.dst
                .execute(
                    "INSERT INTO legacy_archive(source,kind,original,payload)VALUES(?1,?2,?3,?4)",
                    params![self.source, kind, id, payload.to_string()],
                )
                .map_err(e)?;
        }
        Ok(receipt)
    }
    fn note(&mut self, text: &str) {
        self.report.notes.push(text.to_owned());
    }
    fn skip(&mut self, what: &str) {
        inc(&mut self.report.skipped, what);
    }
}
pub fn dry_run(dst: &Connection, path: &Path, source_key: &str) -> Result<Report> {
    let snap = source::Snapshot::open(path)?;
    run(dst, &snap.db, source_key, false)
}
pub fn import(dst: &mut Connection, path: &Path, source_key: &str) -> Result<Report> {
    if let Some(dest) = dst.path().filter(|p| !p.is_empty()) {
        let dest = Path::new(dest).canonicalize().map_err(e)?;
        let source = path.canonicalize().map_err(e)?;
        if dest == source {
            return Err("Source and destination must be distinct databases".into());
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            let a = dest.metadata().map_err(e)?;
            let b = source.metadata().map_err(e)?;
            if (a.dev(), a.ino()) == (b.dev(), b.ino()) {
                return Err("Source and destination must be distinct databases".into());
            }
        }
    }

    let snap = source::Snapshot::open(path)?;
    let tx = dst
        .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
        .map_err(e)?;
    init(&tx)?;
    let report = run(&tx, &snap.db, source_key, true)?;
    tx.commit().map_err(e)?;
    Ok(report)
}
fn run(dst: &Connection, src: &Connection, key: &str, apply: bool) -> Result<Report> {
    if key.trim().is_empty() || key.len() > 256 {
        return Err("Choose a stable source profile identifier".into());
    }
    let mut c = Copy {
        dst,
        src,
        source: key,
        apply,
        has_receipts: has(dst, "legacy_import")?,
        report: Report {
            applied: apply,
            ..Default::default()
        },
    };
    if has(src, "session_v2")? && has(src, "project")? && has(src, "session_message")? {
        service::copy(&mut c)?;
    } else if has(src, "state")? {
        desktop::copy(&mut c)?;
        if has(src, "legacy_desktop_run")? {
            c.report.database = "Selected legacy results or browser export".into();
            result_sources::runs(&mut c)?;
        }
    } else {
        return Err("Unrecognized source schema. Select an OpenCode v2 service or Rune desktop state SQLite snapshot.".into());
    }
    Ok(c.report)
}

/// Inspect destination receipts through a private snapshot, without starting Code: One,
/// initializing a destination profile or touching running scheduler state.
pub fn inspect_profile<T>(root: &Path, f: impl FnOnce(&Connection) -> Result<T>) -> Result<T> {
    let path = root.join("code-one.sqlite");
    if path.try_exists().map_err(e)? {
        let snapshot = source::Snapshot::open(&path)?;
        f(&snapshot.db)
    } else {
        let db = Connection::open_in_memory().map_err(e)?;
        f(&db)
    }
}
