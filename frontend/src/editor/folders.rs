//! Bind the human editor to the conversation. Keep in-flight edits and replies
//! with their original session while another conversation is visible.
use super::{Editor, Workspace};
use crate::terminal::Terminal;
use rune::Tx;
use serde_json::{Value, json};
use std::collections::HashMap;
use uuid::Uuid;

#[derive(Default)]
pub(crate) struct Folders {
    active: String,
    blank: String,
    window: String,
    parked: HashMap<String, (Editor, Terminal)>,
}

fn stored_id(key: &str, renew: bool) -> String {
    #[cfg(all(not(test), not(target_arch = "wasm32")))]
    let previous = crate::appearance_preferences::read_preference(key);
    #[cfg(all(not(test), target_arch = "wasm32"))]
    let storage = web_sys::window().and_then(|w| w.session_storage().ok().flatten());
    #[cfg(all(not(test), target_arch = "wasm32"))]
    let previous = storage
        .as_ref()
        .and_then(|s| s.get_item(key).ok().flatten());
    #[cfg(test)]
    let previous: Option<String> = {
        let _ = key;
        None
    };
    if !renew
        && let Some(id) = previous
        && Uuid::parse_str(&id).is_ok()
    {
        return id;
    }
    let id = Uuid::new_v4().to_string();
    #[cfg(all(not(test), not(target_arch = "wasm32")))]
    let _ = crate::appearance_preferences::save_preference(key, &id);
    #[cfg(all(not(test), target_arch = "wasm32"))]
    if let Some(storage) = storage {
        let _ = storage.set_item(key, &id);
    }
    id
}

impl Folders {
    pub(crate) fn checkpoint_pending(&self) -> bool {
        self.parked
            .values()
            .any(|(e, _)| e.files.values().any(|b| b.awaiting_checkpoint()))
    }
    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn owner(&self) -> &str {
        &self.active
    }
    pub(crate) fn blank_id(&mut self) -> &str {
        if self.blank.is_empty() {
            self.blank = stored_id("editor-draft-id", false);
        }
        &self.blank
    }
    pub(crate) fn materialized(&mut self, id: &str) {
        if self.blank_id() == id {
            self.blank = stored_id("editor-draft-id", true);
        }
    }
}

impl Workspace {
    pub(crate) fn agent_editor_context(
        &self,
        task: &str,
    ) -> Option<code_one_protocol::tasks::EditorContext> {
        (self.folders.active == task)
            .then(|| self.editor.agent_context())
            .flatten()
    }
    pub(crate) fn sync_editor_folder(&mut self, tx: &mut Tx) -> bool {
        if self.current.is_none() {
            self.folders.blank_id();
        }
        let owner = self
            .current
            .as_ref()
            .map(|c| c.task.id.as_str())
            .unwrap_or(self.folders.blank.as_str());
        let changed = self.folders.active != owner;
        if changed {
            let owner = owner.to_owned();
            let previous = std::mem::replace(&mut self.folders.active, owner.clone());
            let (mut editor, terminal) = self.folders.parked.remove(&owner).unwrap_or_default();
            editor.wake.clone_from(&self.editor.wake);
            let old = std::mem::replace(&mut self.editor, editor);
            let terminal = std::mem::replace(&mut self.terminal, terminal);
            if !previous.is_empty() && (!old.workspace.is_empty() || !old.pending.is_empty()) {
                self.folders.parked.insert(previous, (old, terminal));
            }
        }
        if self.folders.window.is_empty() {
            self.folders.window = stored_id("editor-window-id", false);
        }
        if self.editor_layout && !self.busy && !self.editor.folder_checked {
            self.editor.folder_checked = true;
            let req = self.editor.track(json!({"op":"restoreFolder","session":self.folders.active,"window":self.folders.window}));
            self.editor_request(req);
        }
        // Flush any recovery copies and tab positions before releasing an idle grant.
        let mut outgoing = Vec::new();
        self.folders.parked.retain(|_, (e, terminal)| {
            if let Some(req) = e
                .batch_request()
                .or_else(|| e.recovery_tick(tx))
                .or_else(|| e.view_tick(tx))
            {
                outgoing.push(req);
            }
            if e.batch.active()
                || !e.pending.is_empty()
                || e.session.saving_view()
                || e.dirty() > 0
                || terminal.attached()
                || e.kernel_states.values().any(|k| k == "idle" || k == "busy")
            {
                return true;
            }
            if !e.workspace.is_empty() {
                outgoing.push(json!({"op":"release","workspace":e.workspace}));
            }
            false
        });
        for request in outgoing {
            self.editor_request(request);
        }
        changed
    }

    pub(crate) fn editor_folder_request(&mut self, mut req: Value) {
        req["session"] = json!(self.folders.active);
        req["window"] = json!(self.folders.window);
        super::request(self, req);
    }

    pub(crate) fn receive_parked_editor(&mut self, v: &Value) -> bool {
        let Some(ticket) = v["ticket"].as_str() else {
            return false;
        };
        if let Some((editor, _)) = self
            .folders
            .parked
            .values_mut()
            .find(|(e, _)| e.pending.contains_key(ticket))
        {
            if v["op"] == "fileContext" {
                editor.pending.remove(ticket);
            } else {
                editor.receive(v.clone());
            }
            return true;
        }
        false
    }

    pub(crate) fn receive_terminal(&mut self, v: Value) {
        if let Some((_, terminal)) = self
            .folders
            .parked
            .values_mut()
            .find(|(_, t)| t.expects(&v))
        {
            terminal.receive(v);
        } else {
            self.terminal.receive(v);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::Buffer;
    use super::*;

    #[test]
    fn pending_editor_reply_returns_to_the_original_session() {
        let mut s = Workspace::default();
        let mut parked = Editor {
            workspace: "first".into(),
            ..Default::default()
        };
        parked
            .files
            .insert("sum.rs".into(), Buffer::open("sum.rs", "one", "r1"));
        let read = parked.track(json!({"op":"read","path":"other.rs"}));
        s.folders
            .parked
            .insert("first task".into(), (parked, Terminal::default()));
        s.editor.workspace = "second".into();
        let mut reply = read;
        reply["value"] = json!({"text":"two","revision":"r2"});
        s.receive_editor(reply);
        assert!(s.editor.files.is_empty());
        assert_eq!(
            s.folders.parked["first task"].0.active.as_deref(),
            Some("other.rs")
        );
    }

    #[test]
    fn draft_identity_survives_its_first_save_and_the_next_draft_gets_a_new_id() {
        let mut s = Workspace::default();
        let owner = s.folders.blank_id().to_owned();
        assert_eq!(s.compose_id(), owner);
        s.folders.materialized("another session");
        assert_eq!(s.folders.blank_id(), owner);
        s.folders.materialized(&owner);
        s.reset_new_id();
        assert_ne!(s.compose_id(), owner);
    }
}
