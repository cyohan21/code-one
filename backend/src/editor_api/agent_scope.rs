//! Reuse the session's host-picked editor folders as agent grants, including after restart.
use super::{bad, folders, view};
use crate::workspace::Workspace;
use std::{io, path::PathBuf};

pub(crate) struct AgentScope {
    pub binding: String,
    pub roots: Vec<PathBuf>,
    pub workspace: Workspace,
}
impl AgentScope {
    pub(crate) fn for_task(task: &str) -> io::Result<Option<Self>> {
        Self::load(&folders::key(task)?, None)
    }
    pub(crate) fn for_binding(binding: &str) -> io::Result<Self> {
        let (key, identity) = binding
            .strip_prefix("editor:")
            .and_then(|s| s.split_once(':'))
            .ok_or_else(|| bad("Invalid editor scope"))?;
        if [key, identity]
            .iter()
            .any(|s| s.len() != 64 || !s.bytes().all(|c| c.is_ascii_hexdigit()))
        {
            return Err(bad("Invalid editor scope"));
        }
        Self::load(key, Some(identity))?
            .ok_or_else(|| bad("The editor folder is no longer granted"))
    }
    fn load(key: &str, expected: Option<&str>) -> io::Result<Option<Self>> {
        let Some(saved) = folders::load(key)? else {
            return Ok(None);
        };
        if saved.roots.is_empty()
            || saved.roots.len() > 16
            || expected.is_some_and(|value| value != saved.identity)
        {
            return Err(bad(
                "The editor folder changed. Open the folder again before continuing.",
            ));
        }
        let workspace = Workspace::open(&saved.roots)?;
        let (_, drafts) = view::locations(&saved.roots, &workspace)?;
        if folders::identity(Some(&drafts))? != saved.identity {
            return Err(bad(
                "The editor folder was replaced. Open the folder again before continuing.",
            ));
        }
        Ok(Some(Self {
            binding: format!("editor:{key}:{}", saved.identity),
            roots: saved.roots,
            workspace,
        }))
    }
}
