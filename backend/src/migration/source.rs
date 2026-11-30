use super::Result;
use rusqlite::Connection;
use std::{
    ffi::OsString,
    fs,
    path::{Path, PathBuf},
    time::SystemTime,
};
use tempfile::TempDir;

fn sidecar(p: &Path, suffix: &str) -> PathBuf {
    let mut path = OsString::from(p);
    path.push(suffix);
    path.into()
}
#[derive(PartialEq)]
struct Stamp {
    bytes: u64,
    modified: SystemTime,
    #[cfg(unix)]
    file: (u64, u64, i64, i64),
}
fn stamp(p: &Path) -> Result<Option<Stamp>> {
    let m = match fs::metadata(p) {
        Ok(m) => m,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e.to_string()),
    };
    if !m.is_file() {
        return Err("Select a regular SQLite database file".into());
    }
    #[cfg(unix)]
    use std::os::unix::fs::MetadataExt;
    Ok(Some(Stamp {
        bytes: m.len(),
        modified: m.modified().map_err(|e| e.to_string())?,
        #[cfg(unix)]
        file: (m.dev(), m.ino(), m.ctime(), m.ctime_nsec()),
    }))
}
/// SQLite never opens the original file. Copy its main file and adjacent WAL into a private
/// directory; reject a changing source or rollback journal instead of accepting a torn copy.
pub(super) struct Snapshot {
    pub db: Connection,
    _temp: TempDir,
}
impl Snapshot {
    pub fn open(source: &Path) -> Result<Self> {
        let source = source.canonicalize().map_err(|e| e.to_string())?;
        if source.is_dir() || source.extension() == Some(std::ffi::OsStr::new("json")) {
            let db = if source.is_dir() {
                super::result_sources::directory(&source)?
            } else {
                super::result_sources::browser(&source)?
            };
            return Ok(Self {
                db,
                _temp: tempfile::tempdir().map_err(|e| e.to_string())?,
            });
        }
        let wal = sidecar(&source, "-wal");
        let journal = sidecar(&source, "-journal");
        let a = stamp(&source)?.ok_or("Source does not exist")?;
        let w = stamp(&wal)?;
        if stamp(&journal)?.is_some() {
            return Err("Close the source app or use a consistent SQLite backup before importing a rollback-journal database.".into());
        }
        let temp = tempfile::tempdir().map_err(|e| e.to_string())?;
        let copy = temp.path().join("copy.sqlite");
        fs::copy(&source, &copy).map_err(|e| e.to_string())?;
        if w.as_ref().is_some_and(|s| s.bytes > 0) {
            fs::copy(&wal, sidecar(&copy, "-wal")).map_err(|e| e.to_string())?;
        }
        if stamp(&source)?.as_ref() != Some(&a) || stamp(&wal)? != w || stamp(&journal)?.is_some() {
            return Err("The source changed while taking its snapshot. Retry when idle or select an offline backup.".into());
        }
        let db = Connection::open(&copy).map_err(|e| e.to_string())?;
        db.execute_batch("PRAGMA trusted_schema=OFF;PRAGMA query_only=ON;BEGIN;")
            .map_err(|e| e.to_string())?;
        Ok(Self { db, _temp: temp })
    }
}
