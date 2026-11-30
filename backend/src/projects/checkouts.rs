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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::projects;
    use std::fs;
    #[test]
    fn linked_heads_require_both_grants_and_a_matching_backlink() {
        let scratch = tempfile::tempdir().unwrap();
        let base = scratch.path().canonicalize().unwrap();
        let root = base.join("repo");
        let linked = base.join("linked");
        let admin = root.join(".git/worktrees/linked");
        fs::create_dir_all(&admin).unwrap();
        fs::create_dir(&linked).unwrap();
        fs::write(root.join(".git/HEAD"), "ref: refs/heads/main\n").unwrap();
        fs::write(
            linked.join(".git"),
            format!("gitdir: {}\n", admin.display()),
        )
        .unwrap();
        fs::write(
            admin.join("gitdir"),
            format!("{}\n", linked.join(".git").display()),
        )
        .unwrap();
        fs::write(admin.join("commondir"), "../..\n").unwrap();
        fs::write(
            admin.join("HEAD"),
            "8738ae9d8738ae9d8738ae9d8738ae9d8738ae9d\n",
        )
        .unwrap();
        let db = Connection::open_in_memory().unwrap();
        db.execute_batch("PRAGMA foreign_keys=ON; CREATE TABLE task(id TEXT PRIMARY KEY);")
            .unwrap();
        projects::init(&db).unwrap();
        let pid = projects::create(&db, "Repo").unwrap();
        projects::grant_selected(&db, &pid, &root).unwrap();
        projects::grant_selected(&db, &pid, &linked).unwrap();
        let id = |p: &Path| {
            db.query_row(
                "SELECT id FROM project_folder WHERE path=?",
                [p.to_str().unwrap()],
                |r| r.get::<_, String>(0),
            )
            .unwrap()
        };
        let (main, extra) = (id(&root), id(&linked));
        let db = Mutex::new(db);
        let rows = list(&db, &pid).unwrap();
        assert_eq!(
            rows.iter().map(|c| c.branch.as_deref()).collect::<Vec<_>>(),
            [Some("main"), Some("Detached · 8738ae9")]
        );
        {
            let db = db.lock().unwrap();
            db.execute("INSERT INTO task VALUES('t')", []).unwrap();
            projects::bind_task(&db, "t", Some(&pid)).unwrap();
            projects::set_checkout(&db, "t", Some(&extra)).unwrap();
            assert_eq!(
                projects::checkout_root(&db, "t").unwrap().unwrap(),
                linked.canonicalize().unwrap()
            );
            db.execute("UPDATE project_folder SET enabled=0 WHERE id=?", [&extra])
                .unwrap();
            assert!(projects::checkout_root(&db, "t").is_err());
        }
        assert_eq!(list(&db, &pid).unwrap().len(), 1);
        db.lock()
            .unwrap()
            .execute("UPDATE project_folder SET enabled=1 WHERE id=?", [&extra])
            .unwrap();
        fs::write(admin.join("gitdir"), "/unrelated/.git").unwrap();
        assert_eq!(list(&db, &pid).unwrap().len(), 1);
        db.lock()
            .unwrap()
            .execute("UPDATE project_folder SET enabled=0 WHERE id=?", [&main])
            .unwrap();
        assert!(list(&db, &pid).unwrap().is_empty());
    }
}
