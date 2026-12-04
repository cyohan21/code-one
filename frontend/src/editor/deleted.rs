//! Explorer undo never consumes text-input undo; hold unsaved buffers until restoration.
use super::{Editor, Workspace, buffer::Buffer, explorer, history};
use rune::{Key, KeyEvent, Tx};
use serde_json::Value;
use std::collections::BTreeMap;

#[derive(Default)]
pub(super) struct History {
    entries: Vec<Entry>,
    available: bool,
}
struct Entry {
    path: String,
    files: BTreeMap<String, Buffer>,
    folders: BTreeMap<String, Vec<Value>>,
    active: Option<String>,
    expanded: Vec<String>,
}
impl History {
    pub(super) fn available(&self) -> bool {
        self.available
    }
}
fn inside(path: &str, parent: &str) -> bool {
    path == parent
        || path
            .strip_prefix(parent)
            .is_some_and(|p| p.starts_with('/'))
}
impl Editor {
    pub(super) fn deleted_reply(&mut self, op: &str, path: &str, value: &Value) {
        self.deleted.available = value["undoAvailable"] == true;
        if op == "delete" {
            let files = std::mem::take(&mut self.files);
            let (deleted, kept) = files.into_iter().partition(|(p, _)| inside(p, path));
            self.files = kept;
            let folders = std::mem::take(&mut self.folders);
            let (deleted_folders, kept_folders) =
                folders.into_iter().partition(|(p, _)| inside(p, path));
            self.folders = kept_folders;
            self.deleted.entries.push(Entry {
                path: path.into(),
                files: deleted,
                folders: deleted_folders,
                active: self.active.clone().filter(|p| inside(p, path)),
                expanded: self
                    .expanded
                    .iter()
                    .filter(|p| inside(p, path))
                    .cloned()
                    .collect(),
            });
            self.relocate(path, None);
            if self.active.is_none() {
                self.select_remaining_tab();
            }
            self.selected = self.tree_selection.paths.iter().next_back().cloned();
        } else if let Some(restored) = value["target"].as_str() {
            if self
                .deleted
                .entries
                .last()
                .is_some_and(|e| e.path == restored)
            {
                let entry = self.deleted.entries.pop().unwrap();
                for (path, buf) in entry.files {
                    self.files.entry(path.clone()).or_insert(buf);
                    self.recall_file(&path);
                }
                self.folders.extend(entry.folders);
                self.expanded.extend(entry.expanded);
                if let Some(active) = entry.active {
                    self.active = Some(active);
                }
            }
            self.selected = Some(restored.into());
            self.tree_selection.only(restored);
        }
        self.explorer.refresh();
        if let Some(dirs) = value["directories"].as_object() {
            for (dir, rows) in dirs {
                if let Some(rows) = rows.as_array() {
                    self.folders.insert(dir.clone(), rows.clone());
                }
            }
        }
    }
}
pub(super) fn shortcut(s: &mut Workspace, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if s.editor.explorer.form.is_some()
        || s.editor.explorer.filter.focused
        || s.editor.target.is_some()
    {
        return false;
    }
    if history::shortcut(ev) == Some(false) && s.editor.deleted.available() {
        explorer::perform(s, "undoDelete", "", true, tx);
        return true;
    }
    if let Some(path) = s.editor.selected.clone() {
        let action = match ev.edit_command() {
            Some('c') => Some("copy"),
            Some('x') => Some("cut"),
            Some('v') => Some("paste"),
            _ => None,
        };
        if let Some(action) = action {
            let dir = s
                .editor
                .folders
                .get(path.rsplit_once('/').map_or("", |(p, _)| p))
                .is_some_and(|rows| {
                    rows.iter()
                        .any(|r| r["path"] == path && r["kind"] == "directory")
                });
            explorer::perform(s, action, &path, dir, tx);
            return true;
        }
    }
    if !ev.mods.cmd
        && !ev.mods.ctrl
        && !ev.mods.alt
        && !ev.mods.shift
        && matches!(ev.key, Key::Delete | Key::Backspace)
        && let Some(path) = s.editor.selected.clone().filter(|p| !p.is_empty())
    {
        explorer::perform(s, "delete", &path, false, tx);
        return true;
    }
    false
}
