use super::{
    Dir, File, FollowSymlinks, MAX_TEXT_BYTES, OpenOptions, OpenOptionsExt, OpenOptionsFollowExt,
    REPARSE, SaveResult, file, invalid, path, read_text_bounded,
};
use crate::workspace::revision;
use std::{
    io::{self, Write},
    os::windows::fs::MetadataExt,
    path::Path,
};
use uuid::Uuid;
use winx::file::ShareMode;

fn identity(file: &File) -> io::Result<(u64, u64)> {
    let info = winx::winapi_util::file::information(file)?;
    let id = (info.volume_serial_number(), info.file_index());
    if id.0 == 0 || id.1 == 0 {
        return Err(invalid("This volume cannot identify the original file"));
    }
    Ok(id)
}

fn replace(dir: &Path, name: &str, staged: &str, backup: &str) -> io::Result<()> {
    let paths = [dir.join(name), dir.join(staged), dir.join(backup)];
    let [dest, source, backup] = paths.each_ref().map(|p| p.to_str());
    winsafe::ReplaceFile(
        dest.ok_or_else(|| invalid("Invalid file path"))?,
        source.ok_or_else(|| invalid("Invalid staging path"))?,
        Some(backup.ok_or_else(|| invalid("Invalid backup path"))?),
        Default::default(),
    )
    .map_err(|e| io::Error::from_raw_os_error(e.raw() as i32))
}

pub(super) fn update(dir: &Dir, name: &str, expected: &str, text: &str) -> io::Result<SaveResult> {
    if text.len() as u64 > MAX_TEXT_BYTES || text.contains('\0') {
        return Err(invalid("Choose UTF-8 text up to 64 MiB"));
    }
    // Deny new writers (including through another hard link) for the entire
    // operation. Delete sharing is required by ReplaceFile for its backup.
    let mut opts = OpenOptions::new();
    opts.read(true)
        .share_mode((ShareMode::FILE_SHARE_READ | ShareMode::FILE_SHARE_DELETE).bits())
        .follow(FollowSymlinks::No);
    let original = dir.open_with(name, &opts)?.into_std();
    let meta = original.metadata()?;
    if !meta.is_file() || meta.file_attributes() & REPARSE != 0 {
        return Err(invalid("Choose a regular file"));
    }
    let current = read_text_bounded(&original, MAX_TEXT_BYTES)?;
    if current.revision != expected {
        return Ok(SaveResult::Conflict { current });
    }
    if current.text == text {
        return Ok(SaveResult::Saved {
            revision: current.revision,
        });
    }
    if meta.permissions().readonly() {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "File is read-only",
        ));
    }
    let original_id = identity(&original)?;
    let parent = path(dir)?;
    let staged = format!(".code-one-save-{}", Uuid::new_v4());
    let backup = format!(".code-one-backup-{}", Uuid::new_v4());
    let mut create = OpenOptions::new();
    create
        .write(true)
        .create_new(true)
        .share_mode(0)
        .follow(FollowSymlinks::No);
    let mut output = dir.open_with(&staged, &create)?.into_std();
    let prepared = output
        .write_all(text.as_bytes())
        .and_then(|_| output.sync_all());
    let staging_id = identity(&output);
    drop(output);
    if let Err(error) = prepared {
        let _ = dir.remove_file(&staged);
        return Err(error);
    }
    let staging_id = staging_id?;
    // Windows preserves the destination's ACL and named streams. Supplying a
    // backup retains the actual displaced entry when another editor renamed
    // the destination between the revision check and native replacement.
    if let Err(error) = replace(&parent, name, &staged, &backup) {
        // Some ReplaceFile errors leave the original at backup. In that case
        // keep both files and name them so the user can recover either copy.
        if dir.symlink_metadata(&backup).is_ok() {
            return Err(io::Error::other(format!(
                "Save interrupted. Recovery files: {backup} and {staged} ({error})"
            )));
        }
        if file(dir, &staged).and_then(|f| identity(&f)).ok() == Some(staging_id) {
            let _ = dir.remove_file(&staged);
        }
        return Err(error);
    }
    let displaced = file(dir, &backup);
    if displaced
        .as_ref()
        .is_ok_and(|f| identity(f).ok() == Some(original_id))
    {
        dir.remove_file(&backup).map_err(|e| {
            io::Error::other(format!(
                "File saved. The previous revision remains at {backup} ({e})"
            ))
        })?;
        return Ok(SaveResult::Saved {
            revision: revision(text.as_bytes()),
        });
    }
    // Use non-replacing moves for recovery. Even a non-text or reparse entry
    // displaced by a concurrent rename must be put back without following it.
    let changed = displaced.and_then(|f| read_text_bounded(&f, MAX_TEXT_BYTES));
    let rescue = format!(".code-one-recovery-{}", Uuid::new_v4());
    let move_entry = |from: &str, to: &str| -> io::Result<()> {
        let from = parent.join(from);
        let to = parent.join(to);
        winsafe::MoveFile(
            from.to_str()
                .ok_or_else(|| invalid("Invalid source path"))?,
            to.to_str().ok_or_else(|| invalid("Invalid target path"))?,
        )
        .map_err(|e| io::Error::from_raw_os_error(e.raw() as i32))
    };
    move_entry(name, &rescue)
        .and_then(|_| move_entry(&backup, name))
        .map_err(|e| {
            io::Error::other(format!(
                "Concurrent save interrupted. Check {backup} and {rescue} for recovery ({e})"
            ))
        })?;
    if file(dir, &rescue)
        .and_then(|f| {
            Ok(identity(&f)? == staging_id && read_text_bounded(&f, MAX_TEXT_BYTES)?.text == text)
        })
        .unwrap_or(false)
    {
        dir.remove_file(&rescue)?;
    } else {
        return Err(io::Error::other(format!(
            "A concurrent edit was restored. A second change is available at {rescue}"
        )));
    }
    changed.map(|current| SaveResult::Conflict { current })
}
