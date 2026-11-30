use super::{Error, Result};
use cap_fs_ext::{DirExt, FollowSymlinks, OpenOptionsFollowExt};
use cap_std::fs::{Dir, OpenOptions};
use std::{
    io::{ErrorKind, Read, Write},
    path::{Component, Path, PathBuf},
};

const MAX: usize = 128 * 1024;

pub(super) fn check(markdown: &str) -> Result<()> {
    if markdown.len() > MAX || markdown.trim().is_empty() || markdown.contains('\0') {
        return Err(Error::Invalid(
            "A skill must contain nonempty UTF-8 Markdown up to 128 KiB".into(),
        ));
    }
    Ok(())
}

/// All ordinary path components below the volume root must be real directories. The caller
/// canonicalizes the user's initial choice once; subsequent reads use this exact stored route.
fn directory(path: &Path) -> Result<Dir> {
    let mut root = PathBuf::new();
    let mut dirs = Vec::new();
    for c in path.components() {
        match c {
            Component::Prefix(_) | Component::RootDir => root.push(c.as_os_str()),
            Component::Normal(name) => dirs.push(name),
            _ => return Err(Error::Invalid("Expected a canonical skill path".into())),
        }
    }
    if !root.is_absolute() {
        return Err(Error::Invalid("Expected an absolute skill path".into()));
    }
    let mut dir = Dir::open_ambient_dir(root, cap_std::ambient_authority())?;
    for name in dirs {
        dir = dir.open_dir_nofollow(name)?;
    }
    Ok(dir)
}

fn read_in(dir: &Dir) -> Result<String> {
    let mut options = OpenOptions::new();
    options.read(true).follow(FollowSymlinks::No);
    #[cfg(unix)]
    {
        use cap_fs_ext::OpenOptionsExt;
        options.custom_flags(rustix::fs::OFlags::NONBLOCK.bits() as i32);
    }
    let f = dir.open_with("SKILL.md", &options)?;
    let meta = f.metadata()?;
    if !meta.is_file() || meta.len() > MAX as u64 {
        return Err(Error::Invalid(
            "Expected a regular SKILL.md up to 128 KiB".into(),
        ));
    }
    let mut text = String::new();
    f.take(MAX as u64 + 1).read_to_string(&mut text)?;
    check(&text)?;
    Ok(text)
}

pub(super) fn read(path: &Path) -> Result<String> {
    let parent = path
        .parent()
        .ok_or_else(|| Error::Invalid("Missing skill directory".into()))?;
    read_in(&directory(parent)?)
}

fn child_directory(root: &Dir, name: &str) -> Result<Dir> {
    match root.create_dir(name) {
        Ok(()) => {}
        Err(e) if e.kind() == ErrorKind::AlreadyExists => {}
        Err(e) => return Err(e.into()),
    }
    Ok(root.open_dir_nofollow(name)?)
}

pub(super) fn ensure_project_library(root: &Path) -> Result<()> {
    let config = child_directory(&directory(root)?, ".opencode")?;
    child_directory(&config, "skills")?;
    Ok(())
}

pub(super) fn save(root: &Path, name: &str, markdown: &str) -> Result<()> {
    save_in_dir(&directory(root)?, name, markdown)
}
pub(super) fn save_project_handle(handle: std::fs::File, name: &str, markdown: &str) -> Result<()> {
    let config = child_directory(&Dir::from_std_file(handle), ".opencode")?;
    save_in_dir(&child_directory(&config, "skills")?, name, markdown)
}
fn save_in_dir(root: &Dir, name: &str, markdown: &str) -> Result<()> {
    let dir = child_directory(root, name)?;
    match read_in(&dir) {
        Ok(old) if old == markdown => return Ok(()),
        Ok(_) => return Err(Error::Conflict),
        Err(Error::File(e)) if e.kind() == ErrorKind::NotFound => {}
        Err(e) => return Err(e),
    }
    let temp = format!(".{}.tmp", uuid::Uuid::new_v4());
    let mut options = OpenOptions::new();
    options.create_new(true).write(true);
    #[cfg(unix)]
    {
        use cap_fs_ext::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut f = dir.open_with(&temp, &options)?;
    let published = (|| {
        f.write_all(markdown.as_bytes())?;
        f.sync_all()?;
        drop(f);
        dir.hard_link(&temp, &dir, "SKILL.md")
    })();
    let cleanup = dir.remove_file(&temp);
    published?;
    cleanup?;
    Ok(())
}
