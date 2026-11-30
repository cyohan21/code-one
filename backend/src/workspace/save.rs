use super::{MAX_TEXT_BYTES, SaveResult, invalid, read_text, regular, revision};
use rustix::fs::{self, AtFlags, Mode, OFlags, RenameFlags};
use std::fs::File;
use std::io::{self, Write};

pub(super) fn update(dir: &File, name: &str, expected: &str, text: &str) -> io::Result<SaveResult> {
    if text.len() as u64 > MAX_TEXT_BYTES || text.contains('\0') {
        return Err(invalid("Choose UTF-8 text up to 64 MiB"));
    }
    let original = regular(dir, name, OFlags::RDWR)?;
    let current = read_text(&original)?;
    if current.revision != expected {
        return Ok(SaveResult::Conflict { current });
    }
    if current.text == text {
        return Ok(SaveResult::Saved {
            revision: current.revision,
        });
    }
    let meta = original.metadata()?;
    if meta.permissions().readonly() {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "File is read-only",
        ));
    }
    let tmp = format!(".code-one-save-{}", uuid::Uuid::new_v4());
    let flags = OFlags::CREATE | OFlags::EXCL | OFlags::WRONLY | OFlags::CLOEXEC;
    let mut staged = File::from(fs::openat(
        dir,
        tmp.as_str(),
        flags,
        Mode::RUSR | Mode::WUSR,
    )?);
    let mut cleanup = Temporary {
        dir,
        name: &tmp,
        remove: true,
    };
    staged.write_all(text.as_bytes())?;
    use std::os::unix::fs::PermissionsExt;
    staged.set_permissions(std::fs::Permissions::from_mode(
        meta.permissions().mode() & 0o777,
    ))?;
    staged.sync_all()?;

    // Exchange retains the displaced inode. A writer external to Code: One may
    // replace the destination after our first read. Verify what was displaced,
    // and restore it if its content changed during the save.
    fs::renameat_with(dir, tmp.as_str(), dir, name, RenameFlags::EXCHANGE)?;
    let displaced = regular(dir, &tmp, OFlags::RDONLY).and_then(|f| read_text(&f));
    match displaced {
        Ok(previous) if previous.revision == expected => Ok(SaveResult::Saved {
            revision: revision(text.as_bytes()),
        }),
        result => {
            // Do not destroy the displaced entry if recovery itself fails.
            cleanup.remove = false;
            fs::renameat_with(dir, tmp.as_str(), dir, name, RenameFlags::EXCHANGE).map_err(
                |e| {
                    io::Error::other(format!(
                        "Concurrent file change: recovery copy retained as {tmp} ({e})"
                    ))
                },
            )?;
            // A separate actor may have written a newer file to the destination
            // during recovery. Preserve that file too if it is not our staging content.
            cleanup.remove = regular(dir, &tmp, OFlags::RDONLY)
                .and_then(|f| read_text(&f))
                .is_ok_and(|doc| doc.text == text);
            result.map(|current| SaveResult::Conflict { current })
        }
    }
}

struct Temporary<'a> {
    dir: &'a File,
    name: &'a str,
    remove: bool,
}
impl Drop for Temporary<'_> {
    fn drop(&mut self) {
        if self.remove {
            let _ = fs::unlinkat(self.dir, self.name, AtFlags::empty());
        }
    }
}

pub(super) fn create(dir: &File, name: &str, bytes: &[u8]) -> io::Result<()> {
    if bytes.len() as u64 > MAX_TEXT_BYTES {
        return Err(invalid("Export exceeds 64 MiB"));
    }
    let tmp = format!(".code-one-create-{}", uuid::Uuid::new_v4());
    let mut output = File::from(fs::openat(
        dir,
        tmp.as_str(),
        OFlags::CREATE | OFlags::EXCL | OFlags::WRONLY | OFlags::CLOEXEC,
        Mode::RUSR | Mode::WUSR,
    )?);
    let _cleanup = Temporary {
        dir,
        name: &tmp,
        remove: true,
    };
    output.write_all(bytes)?;
    output.sync_all()?;
    fs::renameat_with(dir, tmp.as_str(), dir, name, RenameFlags::NOREPLACE)?;
    Ok(())
}
