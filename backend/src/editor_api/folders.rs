//! Persist only host-selected roots. Reopening compares the identity of the opened
//! directory handles, so replacing a directory at the same path requires a new pick.
use super::bad;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    fs, io,
    path::{Path, PathBuf},
};

#[derive(Deserialize, Serialize)]
pub(super) struct Selection {
    pub roots: Vec<PathBuf>,
    pub identity: String,
}

pub(super) fn key(session: &str) -> io::Result<String> {
    if session.is_empty() || session.len() > 512 {
        return Err(bad("Invalid editor session"));
    }
    // Imported sessions and native tasks use different ID formats.
    Ok(format!("{:x}", Sha256::digest(session.as_bytes())))
}

fn record(key: &str) -> io::Result<PathBuf> {
    Ok(code_one_protocol::profile()?
        .join("editor-folders")
        .join(format!("{key}.json")))
}

pub(super) fn load(session: &str) -> io::Result<Option<Selection>> {
    match fs::File::open(record(session)?) {
        Ok(file) => Ok(Some(serde_json::from_reader(file)?)),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
    }
}

pub(super) fn save(session: &str, roots: &[PathBuf], identity: &str) -> io::Result<()> {
    let path = record(session)?;
    let dir = path.parent().unwrap();
    fs::create_dir_all(dir)?;
    let file = tempfile::NamedTempFile::new_in(dir)?;
    let roots = roots
        .iter()
        .map(fs::canonicalize)
        .collect::<io::Result<_>>()?;
    serde_json::to_writer(
        &file,
        &Selection {
            roots,
            identity: identity.into(),
        },
    )?;
    file.as_file().sync_all()?;
    file.persist(path)?;
    Ok(())
}

pub(super) fn identity(drafts: Option<&Path>) -> io::Result<&str> {
    drafts
        .and_then(Path::file_stem)
        .and_then(|s| s.to_str())
        .ok_or_else(|| bad("Could not identify this folder"))
}
