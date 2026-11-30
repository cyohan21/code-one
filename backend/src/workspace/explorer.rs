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
        self.search_paths(root, &query, &mut 100_000, 250)
    }
    pub fn search_paths(
        &self,
        root: usize,
        query: &str,
        budget: &mut usize,
        limit: usize,
    ) -> io::Result<(Vec<String>, bool)> {
        let mut matches = Vec::new();
        let mut dirs = vec![String::new()];
        while let Some(dir) = dirs.pop() {
            let entries = match self.list_limited(root, &dir, budget) {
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
            let mut preferred = Vec::new();
            for item in entries {
                if item.kind == "directory" {
                    if query
                        .strip_prefix(&item.path.to_lowercase())
                        .is_some_and(|rest| rest.starts_with('/'))
                    {
                        preferred.push(item.path);
                    } else {
                        dirs.push(item.path);
                    }
                } else if item.kind == "file" && item.path.to_lowercase().contains(query) {
                    matches.push(item.path);
                }
                if matches.len() >= limit {
                    matches.sort();
                    return Ok((matches, true));
                }
            }
            dirs.extend(preferred);
            if *budget == 0 {
                matches.sort();
                return Ok((matches, true));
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

impl Workspace {
    /// Show history for one validated regular file. No shell, pager, text conversion or external diff.
    pub fn timeline(&self, root: usize, file: &str) -> io::Result<String> {
        use std::{
            io::{Read, Seek},
            process::{Command, Stdio},
            time::{Duration, Instant},
        };
        self.copy_source(root, file)?;
        let (_pin, cwd) = self.shell_directory(root, "")?;
        let mut output = tempfile::tempfile()?;
        let mut child = Command::new("git")
            .current_dir(cwd)
            .args([
                "--no-pager",
                "--literal-pathspecs",
                "--no-optional-locks",
                "-c",
                "core.fsmonitor=false",
                "log",
                "--no-show-signature",
                "--no-ext-diff",
                "--no-textconv",
                "--follow",
                "-100",
                "--format=%h  %as  %s",
                "--",
                file,
            ])
            .env("GIT_TERMINAL_PROMPT", "0")
            .env("GIT_NO_LAZY_FETCH", "1")
            .stdin(Stdio::null())
            .stderr(Stdio::null())
            .stdout(output.try_clone()?)
            .spawn()?;
        let deadline = Instant::now() + Duration::from_secs(15);
        loop {
            if output.metadata()?.len() > 1024 * 1024 || Instant::now() >= deadline {
                let _ = child.kill();
                let _ = child.wait();
                return Err(io::Error::other(
                    "Git history exceeded the time or output limit",
                ));
            }
            if let Some(status) = child.try_wait()? {
                if !status.success() {
                    return Err(io::Error::other(
                        "Git history is unavailable for this workspace",
                    ));
                }
                break;
            }
            std::thread::sleep(Duration::from_millis(25));
        }
        output.rewind()?;
        let mut bytes = Vec::new();
        output.take(1024 * 1024).read_to_end(&mut bytes)?;
        let report = String::from_utf8_lossy(&bytes);
        Ok(if report.trim().is_empty() {
            "No commits for this file.".into()
        } else {
            report.trim_end().into()
        })
    }
}
