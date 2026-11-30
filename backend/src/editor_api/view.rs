//! Editor position metadata contains only relative paths and offsets. It never grants file access.
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{self, Write},
    path::{Component, Path, PathBuf},
};

#[derive(Default, Serialize, Deserialize)]
struct FileView {
    path: String,
    anchor: usize,
    caret: usize,
    scroll: [f32; 2],
    preview: bool,
}
#[derive(Default, Serialize, Deserialize)]
struct Layout {
    active: Option<String>,
    files: Vec<FileView>,
}
fn key(path: &str) -> bool {
    !path.is_empty()
        && path.len() <= 4096
        && Path::new(path)
            .components()
            .all(|p| matches!(p, Component::Normal(_)))
}
fn check(view: &Layout) -> io::Result<()> {
    if view.files.len() > 64
        || view.active.as_deref().is_some_and(|p| !key(p))
        || view
            .files
            .iter()
            .any(|v| !key(&v.path) || v.scroll.iter().any(|n| !n.is_finite() || *n < 0.))
    {
        return Err(io::Error::other("Invalid editor view metadata"));
    }
    Ok(())
}
pub(super) fn location(roots: &[PathBuf]) -> io::Result<PathBuf> {
    let mut hash = Sha256::new();
    for path in roots {
        // Only used to group UI preferences for paths selected in the host picker.
        let absolute = path.canonicalize()?;
        hash.update(absolute.as_os_str().as_encoded_bytes());
        hash.update([0]);
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            let meta = absolute.metadata()?;
            hash.update(meta.dev().to_le_bytes());
            hash.update(meta.ino().to_le_bytes());
        }
    }
    Ok(code_one_protocol::profile()?
        .join("editor-views")
        .join(format!("{:x}.json", hash.finalize())))
}
pub(super) fn load(path: &Path) -> Option<Value> {
    let file = fs::File::open(path).ok()?;
    if file.metadata().ok()?.len() > 512 * 1024 {
        return None;
    }
    let layout: Layout = serde_json::from_reader(file).ok()?;
    check(&layout).ok()?;
    serde_json::to_value(layout).ok()
}
pub(super) fn store(path: &Path, value: &Value) -> io::Result<()> {
    let layout: Layout = serde_json::from_value(value.clone())?;
    check(&layout)?;
    let dir = path
        .parent()
        .ok_or_else(|| io::Error::other("Invalid editor profile"))?;
    fs::create_dir_all(dir)?;
    let mut tmp = tempfile::NamedTempFile::new_in(dir)?;
    serde_json::to_writer(&mut tmp, &layout)?;
    tmp.flush()?;
    tmp.persist(path)?;
    Ok(())
}
