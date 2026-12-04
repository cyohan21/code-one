//! Keep the explorer current when terminal commands and other apps change files.
use super::Editor;
use rune::{Tx, time::Instant};
use serde_json::{Map, Value, json};
use std::time::Duration;

const POLL_INTERVAL: Duration = Duration::from_millis(500);
const RECONCILE_POLLS: u8 = 60; // Keep the full reconciliation interval at 30 seconds.

#[derive(Default)]
pub(super) struct Refresh {
    next: Option<Instant>,
    versions: Map<String, Value>,
    polls: u8,
}
impl Editor {
    pub(super) fn refresh_tree_tick(&mut self, tx: &mut Tx) -> Option<Value> {
        if self.workspace.is_empty() {
            return None;
        }
        let now = Instant::now();
        if let Some(left) = self
            .tree_refresh
            .next
            .and_then(|t| t.checked_duration_since(now))
        {
            tx.wake_after(left);
            return None;
        }
        // Do not race saves, creation/deletion, undo, folder loads or recovery uploads.
        if !self.pending.is_empty() {
            return None;
        }
        let paths = std::iter::once(String::new())
            .chain(
                self.expanded
                    .iter()
                    .filter(|path| {
                        let mut ancestor = path.as_str();
                        while let Some((parent, _)) = ancestor.rsplit_once('/') {
                            if !self.expanded.contains(parent) {
                                return false;
                            }
                            ancestor = parent;
                        }
                        true
                    })
                    .cloned(),
            )
            .collect::<Vec<_>>();
        self.tree_refresh.next = Some(now + POLL_INTERVAL);
        tx.wake_after(POLL_INTERVAL);
        // Periodically reconcile even on filesystems with coarse directory timestamps.
        self.tree_refresh.polls = (self.tree_refresh.polls + 1) % RECONCILE_POLLS;
        Some(self.track(json!({"op":"refreshTree","paths":paths,
            "versions":self.tree_refresh.versions,"full":self.tree_refresh.polls == 0})))
    }
    pub(super) fn refresh_tree_reply(&mut self, value: &Value) {
        if let Some(versions) = value["versions"].as_object() {
            self.tree_refresh.versions = versions.clone();
        }
        let mut changed = false;
        if let Some(dirs) = value["directories"].as_object() {
            for (path, entries) in dirs {
                if let Some(entries) = entries.as_array() {
                    changed |= self.folders.get(path) != Some(entries);
                    self.folders.insert(path.clone(), entries.clone());
                }
            }
        }
        if let Some(missing) = value["missing"].as_array() {
            for path in missing.iter().filter_map(Value::as_str) {
                changed |= self.folders.remove(path).is_some();
                self.expanded.remove(path);
            }
        }
        if changed && !self.explorer.filter.text.trim().is_empty() {
            self.explorer.refresh();
        }
    }
}
