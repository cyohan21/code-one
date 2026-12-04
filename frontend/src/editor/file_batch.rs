//! Serialize grouped explorer actions through the existing, session-owned file API.
use super::{Editor, Workspace};
use serde_json::Value;
use std::collections::VecDeque;

#[derive(Default)]
pub(super) struct Batch {
    queue: VecDeque<Value>,
    inflight: Option<String>,
}
impl Batch {
    pub fn ack(&mut self, ticket: &str, failed: bool) {
        if self.inflight.as_deref() == Some(ticket) {
            self.inflight = None;
            if failed {
                self.queue.clear();
            }
        }
    }
    pub fn active(&self) -> bool {
        self.inflight.is_some() || !self.queue.is_empty()
    }
}
pub(super) fn begin(s: &mut Workspace, actions: Vec<Value>) {
    if s.editor.batch.active() || !s.editor.pending.is_empty() {
        s.editor.status = "Wait for the current file operation to finish.".into();
        return;
    }
    s.editor.batch.queue = actions.into();
    if let Some(req) = s.editor.batch_request() {
        s.editor_request(req);
    }
}
pub(super) fn move_to(s: &mut Workspace, context: &str, target: &str) {
    let paths = s.editor.tree_selection.roots(context);
    let grouped = paths.len() > 1;
    let actions = paths
        .iter()
        .filter_map(|path| {
            let target = if grouped {
                let name = path.rsplit('/').next().unwrap();
                if target.is_empty() {
                    name.into()
                } else {
                    format!("{}/{name}", target.trim_end_matches('/'))
                }
            } else {
                target.to_owned()
            };
            (target != *path).then(|| serde_json::json!({"op":"move","path":path,"target":target}))
        })
        .collect();
    begin(s, actions);
}
impl Editor {
    pub(super) fn batch_request(&mut self) -> Option<Value> {
        if self.batch.inflight.is_some() || !self.pending.is_empty() {
            return None;
        }
        let req = self.batch.queue.pop_front()?;
        let req = self.track(req);
        self.batch.inflight = req["ticket"].as_str().map(str::to_owned);
        Some(req)
    }
}
