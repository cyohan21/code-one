//! Checkpoint only after a typing pause. Preserve the previous atomic checkpoint until
//! every chunk of a large paste has arrived. Saving and discarding serialize with that upload.
use super::{Editor, buffer::Buffer};
use rune::{Tx, time::Instant};
use serde_json::{Value, json};
use std::{collections::VecDeque, time::Duration};
use uuid::Uuid;
const DELAY: Duration = Duration::from_millis(550);
const CONTINUOUS: Duration = Duration::from_secs(2);
const CHUNK: usize = 384 * 1024;
#[derive(Default)]
pub(super) struct Draft {
    pub id: String,
    pub stamp: String,
    pub missing: bool,
    saved_version: Option<u64>,
    seen: Option<u64>,
    first: Option<Instant>,
    due: Option<Instant>,
    parts: VecDeque<Value>,
    base_required: bool,
    retry: Option<Instant>,
    pub action: Option<Action>,
}
#[derive(Copy, Clone, PartialEq, Eq)]
pub(super) enum Action {
    Save,
    Close,
    Reload,
}
impl Action {
    fn key(self) -> &'static str {
        match self {
            Self::Save => "save",
            Self::Close => "close",
            Self::Reload => "reload",
        }
    }
}
fn patch<'a>(old: &str, new: &'a str) -> (usize, usize, &'a str) {
    let a = old.as_bytes();
    let b = new.as_bytes();
    let common = a.iter().zip(b).take_while(|(x, y)| x == y).count();
    let prefix = new.floor_char_boundary(common);
    let shared = a[prefix..]
        .iter()
        .rev()
        .zip(b[prefix..].iter().rev())
        .take_while(|(x, y)| x == y)
        .count();
    let end = new.ceil_char_boundary(new.len() - shared);
    (prefix, new.len() - end, &new[prefix..end])
}
fn add_payload(parts: &mut VecDeque<Value>, op: &mut Value, key: &str, value: &str) {
    if value.len() <= CHUNK {
        op[key] = json!(value);
        return;
    }
    let mut index = 0;
    let mut start = 0;
    while start < value.len() {
        let end = value.floor_char_boundary((start + CHUNK).min(value.len()));
        parts.push_back(json!({"op":"draftPart","path":op["path"],"id":op["id"],"previous":op["previous"],"stamp":op["stamp"],"field":key,"index":index,"data":&value[start..end]}));
        index += 1;
        start = end;
    }
    op[format!("{key}Parts")] = json!(index);
}
impl Buffer {
    pub(super) fn rebase_pending_checkpoint(&mut self) {
        if !self.draft.parts.is_empty() {
            self.draft.parts.clear();
            self.draft.seen = None;
            self.draft.due = None;
        }
    }
    pub(super) fn awaiting_checkpoint(&self) -> bool {
        self.dirty && self.draft.saved_version != Some(self.version)
    }
    fn checkpoint(&mut self) {
        if self.draft.id.is_empty() {
            self.draft.id = Uuid::new_v4().to_string();
        }
        let stamp = Uuid::new_v4().to_string();
        let (prefix, suffix, data) = patch(&self.saved, &self.edit.text);
        let mut op = json!({"op":"draftPut","path":self.path,"revision":self.revision,"previous":self.draft.stamp,
            "id":self.draft.id,"stamp":stamp,"prefix":prefix,"suffix":suffix,"version":self.version});
        add_payload(&mut self.draft.parts, &mut op, "inserted", data);
        if self.draft.base_required {
            add_payload(&mut self.draft.parts, &mut op, "base", &self.saved);
        }
        self.draft.parts.push_back(op);
    }
    pub(super) fn recovered(&mut self, v: &Value) {
        if let Some(base) = v["base"].as_str() {
            self.saved = base.into();
            self.dirty =
                self.saved != self.edit.text || v["missing"] == true || v["disk"].is_object();
            self.draft.id = super::string(&v["recovery"], "id");
            self.draft.stamp = super::string(&v["recovery"], "stamp");
            self.draft.missing = v["missing"] == true;
            self.draft.saved_version = Some(self.version);
            if v["disk"].is_object() {
                self.conflict = Some(v["disk"].clone());
                self.compare(super::diff::Kind::DiskToWorking);
            }
        }
    }
    pub(super) fn saved_draft(&mut self) {
        let deferred = self.draft.action.take();
        self.draft = Draft {
            action: deferred,
            ..Draft::default()
        };
    }
}
impl Editor {
    pub(super) fn recovery_tick(&mut self, tx: &mut Tx) -> Option<Value> {
        // A directory operation changes the paths of every descendant buffer.
        if self.pending.values().any(|r| {
            matches!(
                r["op"].as_str(),
                Some("move" | "trash" | "delete" | "undoDelete")
            )
        }) {
            return None;
        }
        let now = Instant::now();
        let mut chosen = None;
        for (path, b) in &mut self.files {
            if self.pending.values().any(|r| {
                r["path"] == *path
                    && matches!(
                        r["op"].as_str(),
                        Some(
                            "draftPut"
                                | "draftPart"
                                | "draftDrop"
                                | "save"
                                | "move"
                                | "trash"
                                | "delete"
                                | "undoDelete"
                        )
                    )
            }) {
                continue;
            }
            if let Some(action) = b.draft.action.take() {
                b.draft.parts.clear();
                let op = match action {
                    Action::Save => {
                        json!({"op":"save","path":path,"revision":b.revision,"text":b.edit.text,
                        "draftId":b.draft.id,"draftStamp":b.draft.stamp,"createRecovered":b.draft.missing})
                    }
                    _ => json!({"op":"draftDrop","path":path,"id":b.draft.id,"stamp":b.draft.stamp,
                            "action":action.key(),"version":b.version}),
                };
                chosen = Some(op);
                break;
            }
            if let Some(r) = b.draft.parts.pop_front() {
                chosen = Some(r);
                break;
            }
            if let Some(wait) = b
                .draft
                .retry
                .and_then(|due| due.checked_duration_since(now))
            {
                tx.wake_after(wait);
                continue;
            }
            if !b.dirty {
                if !b.draft.stamp.is_empty() {
                    chosen = Some(
                        json!({"op":"draftDrop","path":path,"id":b.draft.id,"stamp":b.draft.stamp,"action":"clean","version":b.version}),
                    );
                    break;
                }
                continue;
            }
            if b.draft.saved_version == Some(b.version) {
                continue;
            }
            let start = *b.draft.first.get_or_insert(now);
            if b.draft.seen != Some(b.version) {
                b.draft.seen = Some(b.version);
                b.draft.due = Some((now + DELAY).min(start + CONTINUOUS));
            }
            if let Some(wait) = b.draft.due.and_then(|due| due.checked_duration_since(now)) {
                tx.wake_after(wait);
                continue;
            }
            b.checkpoint();
            b.draft.first = None;
            b.draft.due = None;
            chosen = b.draft.parts.pop_front();
            break;
        }
        chosen.map(|op| self.track(op))
    }
    pub(super) fn recovery_reply(&mut self, path: &str, r: &Value, req: &Value) {
        if let Some(err) = r["error"].as_str() {
            let discard_close = req["op"] == "draftDrop" && req["action"] == "close";
            if let Some(b) = self.files.get_mut(path) {
                b.draft.parts.clear();
                if !discard_close {
                    b.draft.retry = Some(Instant::now() + Duration::from_secs(5));
                }
            } else {
                return;
            }
            if discard_close {
                let warning = format!(
                    "Discarded the open copy, but could not clear its recovery record: {err}"
                );
                self.close_file(path);
                self.status = warning.into();
                return;
            }
            self.status = format!("Could not update recovery copy: {err}").into();
            return;
        }
        let Some(b) = self.files.get_mut(path) else {
            return;
        };
        match r["op"].as_str() {
            Some("draftPut") => {
                if r["value"]["needBase"] == true {
                    b.draft.base_required = true;
                    return;
                }
                b.draft.id = super::string(&r["value"], "id");
                b.draft.stamp = super::string(&r["value"], "stamp");
                b.draft.saved_version = req["version"].as_u64();
                b.draft.base_required = false;
                b.draft.retry = None;
            }
            Some("draftDrop") => {
                let version = b.version;
                b.saved_draft();
                if req["version"] == version {
                    match req["action"].as_str() {
                        Some("close") => self.close_file(path),
                        Some("reload") => {
                            if let Some(disk) = b.conflict.take() {
                                *b = Buffer::open(
                                    path,
                                    disk["text"].as_str().unwrap_or_default(),
                                    disk["revision"].as_str().unwrap_or_default(),
                                );
                                self.status.clear();
                            }
                        }
                        _ => {}
                    }
                }
            }
            _ => {}
        }
    }
    pub(super) fn request_action(&mut self, path: &str, kind: Action) {
        let no_recovery_to_remove = kind == Action::Close
            && self.files.get(path).is_some_and(|b| {
                b.image.is_none()
                    && b.draft.id.is_empty()
                    && b.draft.stamp.is_empty()
                    && b.draft.parts.is_empty()
            });
        if no_recovery_to_remove {
            self.close_file(path);
            return;
        }
        if let Some(b) = self.files.get_mut(path)
            && b.image.is_none()
        {
            b.finish_burst();
            b.draft.action = Some(kind);
        }
    }
    pub(super) fn pending_save(&self) -> bool {
        self.files
            .values()
            .any(|b| matches!(b.draft.action, Some(Action::Save)))
            || self.pending.values().any(|r| r["op"] == "save")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn sparse_utf8_patches_roundtrip() {
        for (a, b) in [
            ("🥭 before", "🥝 before"),
            ("a☀Z", "a☁Z"),
            ("é", ""),
            ("", "🙂"),
            ("naïve", "naïve"),
            ("alpha\r\n", "alpha\n"),
        ] {
            let (p, s, replace) = patch(a, b);
            assert_eq!(format!("{}{}{}", &a[..p], replace, &a[a.len() - s..]), b);
        }
    }

    #[test]
    fn discard_closes_a_file_without_waiting_for_a_recovery_checkpoint() {
        let path = "notes.py";
        let mut editor = Editor::default();
        let mut buffer = Buffer::open(path, "base", "revision");
        buffer.edit.insert(" changed");
        buffer.changed();
        editor.files.insert(path.into(), buffer);
        editor.discard = Some(path.into());

        editor.request_action(path, Action::Close);

        assert!(!editor.files.contains_key(path));
        assert!(editor.discard.is_none());
        assert_eq!(editor.dirty(), 0);
    }

    #[test]
    fn explicit_discard_closes_when_a_missing_folder_grant_blocks_cleanup() {
        let path = "notes.py";
        let mut editor = Editor::default();
        let mut buffer = Buffer::open(path, "base", "revision");
        buffer.edit.insert(" changed");
        buffer.changed();
        buffer.draft.id = "recovery-id".into();
        buffer.draft.stamp = "recovery-stamp".into();
        editor.files.insert(path.into(), buffer);
        editor.discard = Some(path.into());

        editor.recovery_reply(
            path,
            &json!({"error":"Open a folder to grant access"}),
            &json!({"op":"draftDrop","action":"close"}),
        );

        assert!(!editor.files.contains_key(path));
        assert!(editor.discard.is_none());
        assert!(editor.status.contains("Discarded the open copy"));
        assert!(editor.status.contains("recovery record"));
    }
}
