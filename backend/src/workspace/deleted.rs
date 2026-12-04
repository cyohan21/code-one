//! Keep undo copies outside the project where possible, for the lifetime of its grant.
use super::{Workspace, invalid};
use std::{fs::File, io};

pub(crate) struct Deleted {
    pub root: usize,
    pub path: String,
    name: String,
    _directory: tempfile::TempDir,
}
impl Workspace {
    pub(crate) fn delete(&self, root: usize, path: &str) -> io::Result<Deleted> {
        if path.is_empty() {
            return Err(invalid("Select a file or folder to delete"));
        }
        let (parent, name) = path.rsplit_once('/').unwrap_or(("", path));
        let (pin, cwd) = self.shell_directory(root, parent)?;
        let storage = code_one_protocol::profile()?.join("editor-deleted");
        std::fs::create_dir_all(&storage)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&storage, std::fs::Permissions::from_mode(0o700))?;
        }
        // Prefer the profile so ordinary git add/status never sees undo copies.
        // A different filesystem uses a private sibling for the same atomic move.
        let mut directory = tempfile::Builder::new()
            .prefix(".code-one-deleted-")
            .tempdir_in(storage)?;
        let mut grant = staging(&pin, &directory)?;
        if let Err(error) = grant.move_between(0, name, 1, name) {
            if error.kind() != io::ErrorKind::CrossesDevices {
                return Err(error);
            }
            directory = tempfile::Builder::new()
                .prefix(".code-one-deleted-")
                .tempdir_in(cwd)?;
            grant = staging(&pin, &directory)?;
            grant.move_between(0, name, 1, name)?;
        }
        Ok(Deleted {
            root,
            path: path.into(),
            name: name.into(),
            _directory: directory,
        })
    }
}
fn staging(parent: &File, directory: &tempfile::TempDir) -> io::Result<Workspace> {
    let holding = Workspace::open(&[directory.path().to_owned()])?;
    let (pin, _) = holding.shell_directory(0, "")?;
    Workspace::open_handles(vec![parent.try_clone()?, pin])
}
impl Deleted {
    pub(crate) fn restore(&self, workspace: &Workspace) -> io::Result<()> {
        let parent = self.path.rsplit_once('/').map_or("", |(p, _)| p);
        let (pin, _) = workspace.shell_directory(self.root, parent)?;
        // Pin only during the operation, so Windows can still move/delete the parent later.
        staging(&pin, &self._directory)?.move_between(1, &self.name, 0, &self.name)
    }
}
