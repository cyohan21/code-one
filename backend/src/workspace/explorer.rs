//! Explorer operations remain relative to the directory granted by the user.
use super::{Workspace, invalid};
#[cfg(unix)]
use cap_std::fs::PermissionsExt;
use cap_std::fs::{Dir, OpenOptions};
use std::io;
use std::path::{Path, PathBuf};

impl Workspace {
    pub fn filter_files(&self, root: usize, query: &str) -> io::Result<(Vec<String>, bool)> {
        let query = query.trim().to_lowercase();
        if query.is_empty() {
            return Ok((Vec::new(), false));
        }
        if query.len() > 1024 {
            return Err(invalid("File filter exceeds 1024 bytes"));
        }
        let mut matches = Vec::new();
        let mut dirs = vec![String::new()];
        let mut visited = 0;
        while let Some(dir) = dirs.pop() {
            let entries = match self.list(root, &dir) {
                Ok(rows) => rows,
                Err(e)
                    if !dir.is_empty()
                        && matches!(
                            e.kind(),
                            io::ErrorKind::PermissionDenied | io::ErrorKind::NotFound
                        ) =>
                {
                    continue;
                }
                Err(e) => return Err(e),
            };
            for item in entries {
                visited += 1;
                if item.kind == "directory" {
                    dirs.push(item.path);
                } else if item.kind == "file" && item.path.to_lowercase().contains(&query) {
                    matches.push(item.path);
                }
                if visited >= 100_000 || matches.len() >= 250 {
                    matches.sort();
                    return Ok((matches, true));
                }
            }
        }
        matches.sort();
        Ok((matches, false))
    }

    pub fn copy_entry(&self, root: usize, source: &str, target: &str) -> io::Result<()> {
        if source.is_empty() || Path::new(target).starts_with(source) {
            return Err(invalid("Choose a location outside the source"));
        }
        // Pin the destination while creating a private sibling staging area.
        let parent = target.rsplit_once('/').map_or("", |(p, _)| p);
        let (_pin, cwd) = self.shell_directory(root, parent)?;
        let tmp = tempfile::Builder::new()
            .prefix(".code-one-copy-")
            .tempdir_in(cwd)?;
        let stage = Dir::open_ambient_dir(tmp.path(), cap_std::ambient_authority())?;
        let staged = PathBuf::from("entry");
        let marker = tmp.path().file_name().unwrap().to_string_lossy();
        let mut pending = vec![(source.to_owned(), staged)];
        while let Some((path, destination)) = pending.pop() {
            match self.shell_directory(root, &path) {
                Ok((_source_pin, _)) => {
                    stage.create_dir(&destination)?;
                    for item in self.list(root, &path)? {
                        if item.name == marker || !matches!(item.kind, "directory" | "file") {
                            return Err(invalid(
                                "Copy requires regular files and folders outside the destination",
                            ));
                        }
                        pending.push((item.path, destination.join(item.name)));
                    }
                }
                Err(_) => {
                    let mut input = self.copy_source(root, &path)?;
                    let mut output = stage.open_with(
                        &destination,
                        OpenOptions::new().create_new(true).write(true),
                    )?;
                    io::copy(&mut input, &mut output)?;
                    output.sync_all()?;
                    // Keep executable bits when copying a script or program. Never propagate elevated modes.
                    #[cfg(unix)]
                    {
                        use std::os::unix::fs::PermissionsExt;
                        let mode = input.metadata()?.permissions().mode() & 0o777;
                        output.set_permissions(cap_std::fs::Permissions::from_mode(mode))?;
                    }
                }
            }
        }
        drop(stage);
        let working = PathBuf::from(parent).join(marker.as_ref()).join("entry");
        self.move_entry(
            root,
            &working
                .to_string_lossy()
                .replace(std::path::MAIN_SEPARATOR, "/"),
            target,
        )
    }
}
