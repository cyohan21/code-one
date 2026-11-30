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
pub(super) fn locations(
    roots: &[PathBuf],
    workspace: &crate::workspace::Workspace,
) -> io::Result<(PathBuf, PathBuf)> {
    let mut view = Sha256::new();
    let mut drafts = Sha256::new();
    for (index, path) in roots.iter().enumerate() {
        view.update(path.canonicalize()?.as_os_str().as_encoded_bytes());
        view.update([0]);
        let (handle, _) = workspace.shell_directory(index, "")?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            let stat = handle.metadata()?;
            drafts.update(stat.dev().to_le_bytes());
            drafts.update(stat.ino().to_le_bytes());
            view.update(stat.dev().to_le_bytes());
            view.update(stat.ino().to_le_bytes());
        }
        #[cfg(windows)]
        {
            let identity = crate::projects::windows_identity(&handle).map_err(io::Error::other)?;
            drafts.update(identity.as_bytes());
            drafts.update([0]);
        }
    }
    let dir = code_one_protocol::profile()?.join("editor-views");
    Ok((
        dir.join(format!("{:x}.json", view.finalize())),
        dir.join(format!("{:x}.json", drafts.finalize())),
    ))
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
