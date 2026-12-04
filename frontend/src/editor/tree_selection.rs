//! Explorer selection is independent of the document currently being edited.
use super::{Editor, Workspace};
use rune::{Drag, Phase, Tx};
use std::collections::BTreeSet;

#[derive(Default)]
pub(super) struct Selection {
    pub paths: BTreeSet<String>,
    sweep: BTreeSet<String>,
}

impl Selection {
    pub fn only(&mut self, path: &str) {
        self.paths.clear();
        if !path.is_empty() {
            self.paths.insert(path.into());
        }
    }
    pub fn roots(&self, context: &str) -> Vec<String> {
        let paths = if self.paths.contains(context) {
            self.paths.iter().cloned().collect::<Vec<_>>()
        } else {
            vec![context.into()]
        };
        paths
            .iter()
            .filter(|p| {
                !p.is_empty()
                    && !paths
                        .iter()
                        .any(|parent| parent != *p && p.starts_with(&format!("{parent}/")))
            })
            .cloned()
            .collect()
    }
}

pub(super) fn click(s: &mut Workspace, path: &str, tx: &mut Tx) -> bool {
    s.editor.selected = Some(path.into());
    if tx.mods().primary() {
        if !s.editor.tree_selection.paths.remove(path) {
            s.editor.tree_selection.paths.insert(path.into());
        } else {
            s.editor.selected = s.editor.tree_selection.paths.iter().next_back().cloned();
        }
        tx.focus("editor-tree", false);
        true
    } else {
        s.editor.tree_selection.only(path);
        false
    }
}

pub(super) fn drag(s: &mut Workspace, source: &str, g: &mut Drag, tx: &mut Tx) {
    if g.phase == Phase::Down {
        g.data = if tx.mods().primary() { 1. } else { 0. };
        s.editor.tree_selection.sweep = s.editor.tree_selection.paths.clone();
    }
    if g.data == 0. {
        super::drag::drag(s, source, g, tx);
        return;
    }
    if g.phase == Phase::Down {
        return;
    }
    if g.phase == Phase::Move {
        g.data = 2.;
    }
    // A click also receives Down/Up. Only a gesture that crossed the drag threshold
    // may sweep rows; otherwise the ordinary Cmd-click handler owns the toggle.
    if g.data != 2. {
        return;
    }
    if g.cancelled() {
        s.editor.tree_selection.paths = s.editor.tree_selection.sweep.clone();
        s.editor.selected = s.editor.tree_selection.paths.iter().next_back().cloned();
        return;
    }
    let [x, y] = g.window_point();
    let source = source.to_owned();
    tx.read_elements(move |s: &mut Workspace, nodes, tx| {
        let rows: Vec<_> = nodes
            .iter()
            .filter_map(|n| {
                let key = n.key.as_deref()?;
                key.strip_prefix("entry/")
                    .or_else(|| key.strip_prefix("filtered/"))
                    .map(|path| (path, n.rect))
            })
            .collect();
        let from = rows.iter().position(|(path, _)| *path == source);
        let to = rows
            .iter()
            .position(|(_, r)| x >= r[0] && x < r[0] + r[2] && y >= r[1] && y < r[1] + r[3]);
        if let (Some(from), Some(to)) = (from, to) {
            let mut paths = s.editor.tree_selection.sweep.clone();
            paths.extend(
                rows[from.min(to)..=from.max(to)]
                    .iter()
                    .map(|(p, _)| p.to_string()),
            );
            if paths == s.editor.tree_selection.paths {
                tx.live_only();
            }
            s.editor.tree_selection.paths = paths;
            s.editor.selected = Some(rows[to].0.into());
        } else {
            tx.live_only();
        }
    });
}

impl Editor {
    pub(super) fn selected_paths(&self, context: &str) -> Vec<String> {
        if self.tree_selection.paths.contains(context) {
            self.tree_selection.paths.iter().cloned().collect()
        } else {
            vec![context.into()]
        }
    }
}
