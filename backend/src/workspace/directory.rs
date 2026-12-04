use super::{Entry, invalid};
use rustix::fs::{self, AtFlags, Dir, FileType, Mode, OFlags};
use std::fs::File;
use std::io;
#[cfg(target_os = "linux")]
use std::os::fd::AsRawFd;
use std::path::Path;
use std::process::Command;

#[derive(Debug)]
pub(super) struct Root(File);

const DIRECTORY: OFlags = OFlags::RDONLY
    .union(OFlags::DIRECTORY)
    .union(OFlags::NOFOLLOW)
    .union(OFlags::CLOEXEC);

impl Root {
    pub fn from_handle(dir: File) -> io::Result<Self> {
        if !dir.metadata()?.is_dir() {
            return Err(invalid("Grant must be an open directory"));
        }
        Ok(Self(dir))
    }

    pub fn open(selected: &Path) -> io::Result<Self> {
        if !selected.is_absolute() {
            return Err(invalid("Select an absolute folder path"));
        }
        let canonical = selected.canonicalize()?;
        Ok(Self(fs::open(canonical, DIRECTORY, Mode::empty())?.into()))
    }

    pub(super) fn dir(&self, path: &str) -> io::Result<File> {
        let mut dir = self.0.try_clone()?;
        if path.is_empty() {
            return Ok(dir);
        }
        for component in path.split('/') {
            validate(component)?;
            dir = fs::openat(dir, component, DIRECTORY, Mode::empty())?.into();
        }
        Ok(dir)
    }

    pub fn parent<'a>(&self, path: &'a str) -> io::Result<(File, &'a str)> {
        if path.starts_with('/') {
            return Err(invalid("Choose a workspace-relative path"));
        }
        let (parent, name) = path.rsplit_once('/').unwrap_or(("", path));
        validate(name)?;
        Ok((self.dir(parent)?, name))
    }

    pub fn list(&self, path: &str, budget: &mut usize) -> io::Result<Vec<Entry>> {
        let dir = self.dir(path)?;
        let mut entries = Vec::new();
        for item in Dir::read_from(&dir)?.take(*budget) {
            *budget -= 1;
            let item = item?;
            let Ok(name) = item.file_name().to_str() else {
                continue;
            };
            if validate(name).is_err() || name.starts_with(".code-one-deleted-") {
                continue;
            }
            let stat = match fs::statat(&dir, name, AtFlags::SYMLINK_NOFOLLOW) {
                Ok(stat) => stat,
                Err(rustix::io::Errno::NOENT) => continue,
                Err(e) => return Err(e.into()),
            };
            let kind = match FileType::from_raw_mode(stat.st_mode) {
                FileType::RegularFile => "file",
                FileType::Directory => "directory",
                FileType::Symlink => "link",
                _ => "special",
            };
            let relative = if path.is_empty() {
                name.into()
            } else {
                format!("{path}/{name}")
            };
            entries.push(Entry {
                name: name.into(),
                path: relative,
                kind,
            });
        }
        entries.sort_by(|a, b| {
            (a.kind != "directory", &a.name).cmp(&(b.kind != "directory", &b.name))
        });
        Ok(entries)
    }

    pub fn trash(&self, path: &str) -> io::Result<()> {
        let (dir, name) = self.parent(path)?;
        let kind =
            FileType::from_raw_mode(fs::statat(&dir, name, AtFlags::SYMLINK_NOFOLLOW)?.st_mode);
        if !matches!(kind, FileType::Directory | FileType::RegularFile) {
            return Err(invalid("Choose a regular file or folder"));
        }
        // The tool receives a relative leaf and its working directory is the open
        // parent itself, even if a path component was renamed after we opened it.
        #[cfg(target_os = "macos")]
        let (program, args): (&str, &[&str]) = ("/usr/bin/trash", &[]);
        #[cfg(target_os = "linux")]
        let (program, args): (&str, &[&str]) = ("/usr/bin/gio", &["trash", "--"]);
        let cwd = pinned_cwd(&dir)?;
        if !Path::new(program).is_file() {
            return Err(io::Error::new(
                io::ErrorKind::Unsupported,
                "The system Trash is unavailable",
            ));
        }
        let output = Command::new(program)
            .args(args)
            .arg(format!("./{name}"))
            .current_dir(cwd)
            .output()?;
        if !output.status.success() {
            return Err(io::Error::other(format!(
                "Could not move item to the system Trash: {}",
                String::from_utf8_lossy(&output.stderr).trim()
            )));
        }
        Ok(())
    }
}

fn validate(component: &str) -> io::Result<()> {
    if matches!(component, "" | "." | "..") || component.contains('\0') {
        return Err(invalid(
            "Choose a workspace-relative path with ordinary components",
        ));
    }
    Ok(())
}

pub(super) fn pinned_cwd(dir: &File) -> io::Result<std::path::PathBuf> {
    #[cfg(target_os = "macos")]
    {
        use std::os::unix::fs::MetadataExt;
        let id = dir.metadata()?;
        Ok(format!("/.vol/{}/{}", id.dev(), id.ino()).into())
    }
    #[cfg(target_os = "linux")]
    {
        Ok(format!("/proc/self/fd/{}", dir.as_raw_fd()).into())
    }
}
