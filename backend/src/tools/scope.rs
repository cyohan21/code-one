//! Scope keys bind a run to its verified editor selection, or its existing project grants.
use super::{Result, e, policy};
use crate::{editor_api::agent_scope::AgentScope, projects};
use rusqlite::Connection;
use std::path::PathBuf;

pub(super) fn binding(db: &Connection, task: &str) -> Result<Option<String>> {
    if let Some(editor) = AgentScope::for_task(task).map_err(e)? {
        return Ok(Some(editor.binding));
    }
    projects::bound_project(db, task)
}
pub(super) fn roots(db: &Connection, scope: &str) -> Result<Vec<PathBuf>> {
    if scope.starts_with("editor:") {
        return Ok(AgentScope::for_binding(scope).map_err(e)?.roots);
    }
    projects::scope(db, scope)
}
pub(super) fn primary(db: &Connection, scope: &str) -> Result<Option<PathBuf>> {
    if scope.starts_with("editor:") {
        return Ok(roots(db, scope)?.into_iter().next());
    }
    projects::primary_root(db, scope)
}
pub(super) fn start(db: &Connection, task: &str, scope: &str) -> Result<Option<PathBuf>> {
    if scope.starts_with("editor:") {
        primary(db, scope)
    } else {
        projects::checkout_root(db, task)
    }
}
pub(super) fn grant(db: &Connection, scope: &str, index: usize) -> Result<policy::Grant> {
    if scope.starts_with("editor:") {
        let editor = AgentScope::for_binding(scope).map_err(e)?;
        if index >= editor.roots.len() {
            return Err("Folder has no active editor grant".into());
        }
        let (file, path) = editor.workspace.shell_directory(index, "").map_err(e)?;
        return policy::from_handle(path, file);
    }
    policy::grant(db, scope, index)
}
