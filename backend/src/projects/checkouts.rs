//! Inspect only HEAD and the worktree registration files inside current project grants.
use super::{Result, err};
use crate::{tools::mention_workspace, workspace::Workspace};
use code_one_protocol::tasks::Checkout;
use rusqlite::Connection;
use std::path::{Component, Path, PathBuf};
use std::sync::Mutex;

type Grant = (String, String, Option<String>, bool);
fn grants(db: &Connection, project: &str) -> Result<Vec<Grant>> {
    let mut q = db
        .prepare(
            "SELECT id,path,identity,enabled FROM project_folder WHERE project=?1 AND
        (id=(SELECT id FROM project_folder WHERE project=?1 ORDER BY position,id LIMIT 1)
        OR (enabled=1 AND identity IS NOT NULL)) ORDER BY position,id LIMIT 32",
        )
        .map_err(err)?;
    q.query_map([project], |r| {
        Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))
    })
    .map_err(err)?
    .collect::<rusqlite::Result<_>>()
    .map_err(err)
}
struct Root {
    id: String,
    path: PathBuf,
    workspace: Workspace,
}
impl Root {
    fn read(&self, file: &str) -> Option<String> {
        self.workspace
            .read_bounded(0, file, 4096)
            .ok()
            .map(|doc| doc.text.trim_end().to_owned())
    }
}
fn local_path(base: &Path, value: &str) -> Option<PathBuf> {
    if value.is_empty() || value.chars().any(char::is_control) {
        return None;
    }
    let mut normal = PathBuf::new();
    for part in base.join(value).components() {
        match part {
            Component::ParentDir => {
                if !normal.pop() {
                    return None;
                }
            }
            _ => normal.push(part),
        }
    }
    Some(normal)
}
fn label(head: &str) -> Option<String> {
    if let Some(branch) = head.strip_prefix("ref: refs/heads/") {
        return (!branch.is_empty()
            && branch.len() <= 512
            && !branch.chars().any(char::is_control))
        .then(|| branch.to_owned());
    }
    (matches!(head.len(), 40 | 64) && head.bytes().all(|c| c.is_ascii_hexdigit()))
        .then(|| format!("Detached · {}", &head[..7]))
}
fn checkout<'a>(root: &Root, roots: &'a [Root]) -> Option<(&'a Path, String)> {
    if let Some(head) = root.read(".git/HEAD") {
        return Some((
            roots.iter().find(|r| r.id == root.id)?.path.as_path(),
            label(&head)?,
        ));
    }
    let pointer = root.read(".git")?;
    let admin = local_path(&root.path, pointer.strip_prefix("gitdir: ")?)?;
    // A linked checkout's pointer is a hint, never authority to open that target.
    for repo in roots {
        let Ok(name) = admin.strip_prefix(repo.path.join(".git/worktrees")) else {
            continue;
        };
        if name.components().count() != 1 {
            continue;
        }
        let base = format!(".git/worktrees/{}", name.to_str()?);
        let back = repo.read(&format!("{base}/gitdir"))?;
        if local_path(&admin, &back)? != root.path.join(".git")
            || repo.read(&format!("{base}/commondir"))?.as_str() != "../.."
        {
            return None;
        }
        return Some((&repo.path, label(&repo.read(&format!("{base}/HEAD"))?)?));
    }
    None
}

pub fn list(db: &Mutex<Connection>, project: &str) -> Result<Vec<Checkout>> {
    let snapshot = grants(&*db.lock().map_err(err)?, project)?;
    let Some((primary_id, _, Some(_), true)) = snapshot.first() else {
        return Ok(vec![]);
    };
    let mut roots = vec![];
    for (id, path, identity, enabled) in &snapshot {
        if let Some(identity) = identity
            && *enabled
            && let Ok((path, workspace)) = mention_workspace(path.clone(), identity.clone())
        {
            roots.push(Root {
                id: id.clone(),
                path,
                workspace,
            });
        }
    }
    let Some(primary) = roots.first().filter(|r| &r.id == primary_id) else {
        return Ok(vec![]);
    };
    let found = checkout(primary, &roots);
    let mut result = vec![Checkout {
        id: primary.id.clone(),
        path: primary.path.to_string_lossy().into(),
        branch: found.as_ref().map(|(_, name)| name.clone()),
    }];
    if let Some((common, _)) = found {
        for root in &roots[1..] {
            if let Some((repo, branch)) = checkout(root, &roots)
                && repo == common
            {
                result.push(Checkout {
                    id: root.id.clone(),
                    path: root.path.to_string_lossy().into(),
                    branch: Some(branch),
                });
            }
        }
    }
    if grants(&*db.lock().map_err(err)?, project)? != snapshot {
        return Ok(vec![]);
    }
    Ok(result)
}
