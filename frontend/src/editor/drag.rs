use super::Workspace;
use rune::{Drag, Phase, Tx};
use serde_json::json;

pub(super) fn drag(s: &mut Workspace, source: &str, gesture: &Drag, tx: &mut Tx) {
    if gesture.cancelled() {
        s.editor.drop_dir = None;
        return;
    }
    let [x, y] = gesture.window_point();
    let released = gesture.phase == Phase::Up;
    let source = source.to_owned();
    if gesture.phase == Phase::Down && !s.editor.tree_selection.paths.contains(&source) {
        s.editor.tree_selection.only(&source);
        s.editor.selected = Some(source.clone());
    }
    tx.read_elements(move |s: &mut Workspace, nodes, _| {
        let contains = |r: [f32; 4]| x >= r[0] && x < r[0] + r[2] && y >= r[1] && y < r[1] + r[3];
        let target = nodes
            .iter()
            .any(|n| n.key.as_deref() == Some("editor-tree") && contains(n.rect))
            .then(|| {
                let entry = nodes
                    .iter()
                    .filter(|n| contains(n.rect))
                    .filter_map(|n| n.key.as_deref())
                    .find_map(|k| k.strip_prefix("entry/"));
                let Some(path) = entry else {
                    return String::new();
                };
                let parent = path.rsplit_once('/').map_or("", |(p, _)| p);
                let dir = s.editor.folders.get(parent).is_some_and(|rows| {
                    rows.iter()
                        .any(|r| r["path"] == path && r["kind"] == "directory")
                });
                if dir { path.into() } else { parent.into() }
            })
            .filter(|dest| {
                s.editor
                    .tree_selection
                    .roots(&source)
                    .iter()
                    .all(|p| dest != p && !dest.starts_with(&format!("{p}/")))
            });
        if released {
            s.editor.drop_dir = None;
            if let Some(dest) = target {
                let actions = s
                    .editor
                    .tree_selection
                    .roots(&source)
                    .iter()
                    .filter(|p| dest != p.rsplit_once('/').map_or("", |(dir, _)| dir))
                    .map(|p| {
                        let name = p.rsplit('/').next().unwrap();
                        let target = if dest.is_empty() {
                            name.into()
                        } else {
                            format!("{dest}/{name}")
                        };
                        json!({"op":"move","path":p,"target":target})
                    })
                    .collect();
                super::file_batch::begin(s, actions);
            }
        } else {
            s.editor.drop_dir = target;
        }
    });
}
