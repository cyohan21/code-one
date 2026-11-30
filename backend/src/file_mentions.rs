//! Human-selected prompt context. Resolve every read through the active editor handle or
//! the session project's enabled, identity-checked native folder grants.
use crate::{editor_api::EditorApi, projects, tools, workspace::Workspace};
use code_one_protocol::mentions::{Action, Found, MAX_BYTES, Request, Result as Outcome};
use rusqlite::Connection;
use std::{
    path::{Path, PathBuf},
    sync::Mutex,
};

type Result<T> = std::result::Result<T, String>;
struct Folder {
    id: String,
    path: PathBuf,
    workspace: Workspace,
    root: usize,
}

fn directories(
    db: &Connection,
    editor: &EditorApi,
    r: &Request,
) -> Result<(Vec<Folder>, Option<PathBuf>, bool)> {
    let e = |e: std::io::Error| e.to_string();
    let current = r
        .scope
        .editor
        .as_ref()
        .map(|(id, root)| -> Result<_> {
            let ws = editor.mention_workspace(id).map_err(e)?;
            let (_, dir) = ws.shell_directory(*root, "").map_err(e)?;
            Ok(Folder {
                id: id.clone(),
                path: dir,
                workspace: ws,
                root: *root,
            })
        })
        .transpose();
    let current = if r.scope.project.is_some() {
        current.unwrap_or(None)
    } else {
        current?
    };
    let open = current.as_ref().map(|f| f.path.clone());
    if let Some(task) = &r.scope.task {
        let valid: bool = db
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM task WHERE id=? AND archived=0)",
                [task],
                |row| row.get(0),
            )
            .map_err(|e| e.to_string())?;
        if !valid || projects::bound_project(db, task)? != r.scope.project {
            return Err("The session's project changed.".into());
        }
    }
    let Some(project) = &r.scope.project else {
        return Ok((current.into_iter().collect(), open, false));
    };
    let filter = match &r.action {
        Action::Read { folder, .. } => Some(folder),
        _ => None,
    };
    const MAX_ROOTS: usize = 64;
    let mut q = db
        .prepare(
            "SELECT id,path,identity FROM project_folder
        WHERE project=?1 AND enabled=1 AND identity IS NOT NULL AND (?2 IS NULL OR id=?2)
        ORDER BY position,id LIMIT ?3",
        )
        .map_err(|e| e.to_string())?;
    let rows = q
        .query_map(
            rusqlite::params![project, filter, (MAX_ROOTS + 1) as i64],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .map_err(|e| e.to_string())?;
    let mut folders = Vec::new();
    let mut limited = false;
    for (n, row) in rows.enumerate() {
        if n == MAX_ROOTS {
            limited = true;
            break;
        }
        let (id, path, identity) = row.map_err(|e| e.to_string())?;
        let (path, workspace) = match tools::mention_workspace(path, identity) {
            Ok(grant) => grant,
            Err(_) if filter.is_none() => {
                limited = true;
                continue;
            }
            Err(err) => return Err(err),
        };
        folders.push(Folder {
            id,
            path,
            workspace,
            root: 0,
        });
    }
    Ok((folders, open, limited))
}

fn buffer_path(editor: Option<&Path>, folder: &Path, path: &str) -> Option<String> {
    let absolute = folder.join(path);
    let file = absolute.strip_prefix(editor?).ok()?;
    file.to_str()
        .map(|p| p.replace(std::path::MAIN_SEPARATOR, "/"))
}

pub fn handle(db: &Mutex<Connection>, editor: &EditorApi, r: &Request) -> Result<Outcome> {
    let (folders, open, mut limited) = {
        let db = db.lock().map_err(|_| "Could not read folder grants")?;
        directories(&db, editor, r)?
    };
    match &r.action {
        Action::Search { query } => {
            if query.len() > 1024 {
                return Err("File query exceeds 1024 bytes.".into());
            }
            let query = query.to_lowercase();
            let mut budget = 30_000;
            let mut files = Vec::new();

            for f in folders {
                if budget == 0 || files.len() >= 60 {
                    limited = true;
                    break;
                }
                let (paths, cut) = f
                    .workspace
                    .search_paths(f.root, &query, &mut budget, 60 - files.len())
                    .map_err(|e| e.to_string())?;
                limited |= cut;
                let name = f
                    .path
                    .file_name()
                    .unwrap_or(f.path.as_os_str())
                    .to_string_lossy();
                for path in paths {
                    let buffer = buffer_path(open.as_deref(), &f.path, &path);
                    files.push(Found {
                        folder: f.id.clone(),
                        name: name.to_string(),
                        path,
                        buffer,
                    });
                }
            }
            files.sort_by_key(|f| {
                let path = f.path.to_lowercase();
                (
                    path != query,
                    !path.rsplit('/').next().unwrap_or("").starts_with(&query),
                    path.len(),
                    path,
                )
            });
            Ok(Outcome::Search { files, limited })
        }
        Action::Read {
            folder,
            path,
            lines,
            prefer_buffer,
        } => {
            let f = folders
                .iter()
                .find(|f| &f.id == folder)
                .ok_or("The selected folder grant was removed.")?;
            if let Some(range) = lines {
                range.validate()?;
            }
            let buffer = buffer_path(open.as_deref(), &f.path, path);
            if *prefer_buffer && buffer.is_some() {
                f.workspace
                    .tool_directory(f.root, path)
                    .map_err(|e| e.to_string())?;
                return Ok(Outcome::Read { buffer, text: None });
            }
            let bytes = if lines.is_some() {
                8 * 1024 * 1024
            } else {
                MAX_BYTES as u64
            };
            let doc = f
                .workspace
                .read_bounded(f.root, path, bytes)
                .map_err(|e| e.to_string())?;
            let text = if let Some(range) = lines {
                range.extract(&doc.text)?.to_owned()
            } else {
                doc.text
            };
            Ok(Outcome::Read {
                buffer,
                text: Some(text),
            })
        }
    }
}
