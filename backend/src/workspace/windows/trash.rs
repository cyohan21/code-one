use super::{Dir, OsMetadataExt, REPARSE, invalid, path};
use std::{
    fs::File,
    io,
    os::windows::fs::{MetadataExt, OpenOptionsExt},
    path::{Component, Path, Prefix},
};
use winx::file::{AccessMode, Flags, ShareMode};

// Shell parsing names for local drive paths differ from the verbatim paths
// returned from GetFinalPathNameByHandle. Remote shares have no local Bin.
fn shell_path(path: &Path) -> io::Result<String> {
    let mut parts = path.components();
    let Some(Component::Prefix(prefix)) = parts.next() else {
        return Err(invalid("Expected a local drive path"));
    };
    let drive = match prefix.kind() {
        Prefix::Disk(c) | Prefix::VerbatimDisk(c) => c as char,
        _ => {
            return Err(io::Error::new(
                io::ErrorKind::Unsupported,
                "This location has no local Recycle Bin",
            ));
        }
    };
    let root = format!("{drive}:\\");
    if winsafe::GetDriveType(Some(&root)) != winsafe::co::DRIVE::FIXED {
        return Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "A local fixed drive with a Recycle Bin is required",
        ));
    }
    Ok(format!(
        "{drive}:{}",
        parts
            .as_path()
            .to_str()
            .ok_or_else(|| invalid("Invalid shell path"))?
    ))
}

fn open_item(path: &Path) -> io::Result<File> {
    let f = std::fs::OpenOptions::new()
        .access_mode(AccessMode::FILE_READ_ATTRIBUTES.bits())
        .share_mode(ShareMode::all().bits())
        .custom_flags(
            (Flags::FILE_FLAG_OPEN_REPARSE_POINT | Flags::FILE_FLAG_BACKUP_SEMANTICS).bits(),
        )
        .open(path)?;
    let meta = f.metadata()?;
    if meta.file_attributes() & REPARSE != 0 || !(meta.is_dir() || meta.is_file()) {
        return Err(invalid("Choose a regular file or folder"));
    }
    Ok(f)
}

fn in_recycle_bin(path: &Path) -> bool {
    let mut components = path.components();
    matches!(components.next(), Some(Component::Prefix(_)))
        && matches!(components.next(), Some(Component::RootDir))
        && matches!(components.next(), Some(Component::Normal(name))
            if name.eq_ignore_ascii_case("$Recycle.Bin") || name.eq_ignore_ascii_case("RECYCLER"))
}

// Explorer can operate on an HTML document and a localized companion folder
// as one item. The editor selected one entry, so preserve an existing pair.
fn connected_html(dir: &Dir, name: &str, folder: bool) -> io::Result<bool> {
    const SUFFIXES: &[&str] = &[
        "_archivos",
        "_arquivos",
        "_bestanden",
        "_bylos",
        "-dateien",
        "_datoteke",
        "_dosyalar",
        "_elemei",
        "_failid",
        "_fails",
        "_fajlovi",
        "_ficheiros",
        "_fichiers",
        "-filer",
        ".files",
        "_files",
        "_file",
        "_fitxers",
        "_fitxategiak",
        "_pliki",
        "_soubory",
        "_tiedostot",
    ];
    let exists = |relative: String| match dir.symlink_metadata(relative) {
        Ok(_) => Ok(true),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(e),
    };
    let name = name.to_ascii_lowercase();
    if folder {
        if let Some(stem) = SUFFIXES.iter().find_map(|suffix| name.strip_suffix(suffix)) {
            return Ok(exists(format!("{stem}.htm"))? || exists(format!("{stem}.html"))?);
        }
    } else if let Some(stem) = name
        .strip_suffix(".htm")
        .or_else(|| name.strip_suffix(".html"))
    {
        for suffix in SUFFIXES {
            if exists(format!("{stem}{suffix}"))? {
                return Ok(true);
            }
        }
    }
    Ok(false)
}

pub(super) fn recycle(dir: &Dir, name: &str) -> io::Result<()> {
    let meta = dir.symlink_metadata(name)?;
    if meta.file_attributes() & REPARSE != 0 {
        return Err(invalid("Choose a regular file or folder"));
    }
    if connected_html(dir, name, meta.is_dir())? {
        return Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "Windows links this HTML page and its asset folder. Manage the pair in Explorer.",
        ));
    }
    let full = path(dir)?.join(name);
    if in_recycle_bin(&full) {
        return Err(invalid("Select an item outside the Recycle Bin"));
    }
    let shell_name = shell_path(&full)?;
    let original = open_item(&full)?;
    let id = winx::winapi_util::file::information(&original)?;
    if id.volume_serial_number() == 0 || id.file_index() == 0 {
        return Err(invalid("This volume cannot identify the selected item"));
    }
    // Request FOFX_RECYCLEONDELETE via the Shell STA. A second operation
    // that would permanently remove the entry is never queued.
    const E_NOTIMPL: i32 = 0x80004001u32 as i32;
    win_desktop_utils::move_to_recycle_bin(&shell_name).map_err(|e| match e {
        win_desktop_utils::Error::WindowsApi {
            code: E_NOTIMPL, ..
        } => io::Error::new(
            io::ErrorKind::Unsupported,
            "Windows Shell does not implement moving items to the Recycle Bin",
        ),
        other => io::Error::other(other),
    })?;
    let destination = winx::file::get_file_path(&original)?;
    if !in_recycle_bin(&destination) {
        return Err(io::Error::other(
            "Windows did not confirm the selected item reached the Recycle Bin",
        ));
    }
    Ok(())
}
