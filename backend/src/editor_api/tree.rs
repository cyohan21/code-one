//! Refresh only visible directories whose metadata changed; never read file contents.
use crate::workspace::Workspace;
use serde_json::{Map, Value, json};
use std::io;

pub(super) fn refresh(workspace: &Workspace, root: usize, request: &Value) -> io::Result<Value> {
    let paths = request["paths"]
        .as_array()
        .ok_or_else(|| super::bad("Missing explorer folders"))?;
    if paths.len() > 4096 {
        return Err(super::bad("Too many open explorer folders"));
    }
    let mut versions = Map::new();
    let mut directories = Map::new();
    let mut missing = Vec::new();
    for path in paths {
        let path = path
            .as_str()
            .ok_or_else(|| super::bad("Invalid explorer folder"))?;
        let metadata = workspace
            .shell_directory(root, path)
            .and_then(|(pin, _)| pin.metadata());
        let metadata = match metadata {
            Ok(value) => value,
            Err(error)
                if matches!(
                    error.kind(),
                    io::ErrorKind::NotFound | io::ErrorKind::NotADirectory
                ) =>
            {
                missing.push(path);
                continue;
            }
            Err(error) => return Err(error),
        };
        let version = json!(format!("{:?}:{}", metadata.modified()?, metadata.len()));
        if request["full"] == true || request["versions"][path] != version {
            directories.insert(path.into(), json!(workspace.list(root, path)?));
        }
        versions.insert(path.into(), version);
    }
    Ok(json!({"versions":versions,"directories":directories,"missing":missing}))
}
