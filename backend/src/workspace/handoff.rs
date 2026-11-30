//! Hand an explicitly selected granted document to the local desktop.
use super::{Workspace, invalid};
use std::{
    fs::File,
    io,
    path::{Path, PathBuf},
};

impl Workspace {
    pub fn reveal(&self, root: usize, path: &str) -> io::Result<()> {
        let file = self
            .shell_directory(root, path)
            .map(|(dir, _)| dir)
            .or_else(|_| self.copy_source(root, path))?;
        reveal_path(&actual_path(&file)?)
    }

    pub fn open_external(&self, root: usize, path: &str) -> io::Result<()> {
        if !code_one_protocol::external_document(path) {
            return Err(invalid("Choose a document, image or media file"));
        }
        let file = self.copy_source(root, path)?;
        let actual = actual_path(&file)?;
        // Recheck after resolving the open handle in case the file was renamed.
        if !actual
            .to_str()
            .is_some_and(code_one_protocol::external_document)
        {
            return Err(invalid(
                "The document changed location. Refresh the explorer.",
            ));
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            if file.metadata()?.permissions().mode() & 0o111 != 0 {
                return Err(invalid(
                    "Executable files cannot be opened as external documents",
                ));
            }
        }
        open_document(&actual)
    }
}

fn actual_path(file: &File) -> io::Result<PathBuf> {
    #[cfg(target_os = "macos")]
    {
        use std::{ffi::OsString, os::unix::ffi::OsStringExt};
        Ok(OsString::from_vec(rustix::fs::getpath(file)?.into_bytes()).into())
    }
    #[cfg(target_os = "linux")]
    {
        use std::os::fd::AsRawFd;
        std::fs::read_link(format!("/proc/self/fd/{}", file.as_raw_fd()))
    }
    #[cfg(windows)]
    {
        let path = winx::file::get_file_path(file)?;
        // Explorer takes conventional DOS or UNC paths. Preserve the original path
        // when it does not have the standard extended-length prefix.
        let Some(s) = path.to_str() else {
            return Err(invalid("The desktop cannot represent this path"));
        };
        if let Some(part) = s.strip_prefix(r"\\?\UNC\") {
            Ok(format!(r"\\{part}").into())
        } else if let Some(part) = s.strip_prefix(r"\\?\") {
            Ok(part.into())
        } else {
            Ok(path)
        }
    }
}

#[cfg(not(windows))]
fn launch(program: &str, args: &[&std::ffi::OsStr]) -> io::Result<()> {
    let status = std::process::Command::new(program)
        .args(args)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()?;
    if status.success() {
        Ok(())
    } else {
        Err(io::Error::other(format!(
            "The desktop could not open the selection ({status})"
        )))
    }
}
#[cfg(target_os = "macos")]
fn reveal_path(path: &Path) -> io::Result<()> {
    launch("/usr/bin/open", &["-R".as_ref(), path.as_os_str()])
}
#[cfg(target_os = "macos")]
fn open_document(path: &Path) -> io::Result<()> {
    launch("/usr/bin/open", &[path.as_os_str()])
}

#[cfg(target_os = "linux")]
fn reveal_path(path: &Path) -> io::Result<()> {
    // FileManager1 selects the entry; desktops without a file manager on D-Bus still open its folder.
    let uri = url::Url::from_file_path(path).map_err(|_| invalid("Invalid document path"))?;
    let items = format!("['{}']", uri.as_str().replace('\'', "%27"));
    if launch(
        "gdbus",
        &[
            "call".as_ref(),
            "--session".as_ref(),
            "--timeout".as_ref(),
            "3".as_ref(),
            "--dest".as_ref(),
            "org.freedesktop.FileManager1".as_ref(),
            "--object-path".as_ref(),
            "/org/freedesktop/FileManager1".as_ref(),
            "--method".as_ref(),
            "org.freedesktop.FileManager1.ShowItems".as_ref(),
            items.as_ref(),
            "".as_ref(),
        ],
    )
    .is_ok()
    {
        return Ok(());
    }
    open_document(path.parent().unwrap_or(path))
}
#[cfg(target_os = "linux")]
fn open_document(path: &Path) -> io::Result<()> {
    match launch("gio", &["open".as_ref(), path.as_os_str()]) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => launch("xdg-open", &[path.as_os_str()]),
        other => other,
    }
}

#[cfg(windows)]
fn open_document(path: &Path) -> io::Result<()> {
    use winsafe::{HWND, co::SW, prelude::*};
    HWND::NULL
        .ShellExecute(
            "open",
            path.to_str()
                .ok_or_else(|| invalid("Invalid document name"))?,
            None,
            None,
            SW::SHOWNORMAL,
        )
        .map_err(|e| io::Error::from_raw_os_error(e.raw() as i32))
}
#[cfg(windows)]
fn reveal_path(path: &Path) -> io::Result<()> {
    // Use Explorer from the Windows installation rather than a workspace executable.
    let system = PathBuf::from(
        winsafe::GetSystemDirectory().map_err(|e| io::Error::from_raw_os_error(e.raw() as i32))?,
    );
    let explorer = system
        .parent()
        .ok_or_else(|| invalid("Windows directory unavailable"))?
        .join("explorer.exe");
    let select = format!("/select,{}", path.display());
    let mut child = std::process::Command::new(explorer).arg(select).spawn()?;
    std::thread::spawn(move || {
        let _ = child.wait();
    });
    Ok(())
}
