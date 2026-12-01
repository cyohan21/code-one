use super::{
    Editor, Workspace, request,
    view::{button, small},
};
use crate::providers::{Providers, provider_name};
use rune::time::Instant;
use rune::{El, Tx, col, row};
use serde_json::{Value, json};
use std::time::Duration;

#[derive(Default)]
pub(super) struct Suggestions {
    loaded: bool,
    enabled: bool,
    pub(super) model: String,
    origin: String,
    provider: String,
    browsing: Option<String>,
    choices: Vec<String>,
    choice_origin: String,
    pub(super) error: String,
    client: String,
    seq: u64,
    due: Option<Instant>,
    cancel: Option<String>,
    active: Option<(u64, String)>,
    pub(super) ghost: Option<(String, usize, u64, String)>,
    pub(super) point: Option<[f32; 2]>,
}
impl Suggestions {
    pub(super) fn stop(&mut self) {
        if let Some((_, path)) = self.active.take() {
            self.cancel = Some(path);
        }
        self.ghost = None;
        self.point = None;
        self.due = None;
    }
    pub(super) fn edited(&mut self) {
        self.stop();
        if self.enabled && !self.model.is_empty() {
            self.due = Some(Instant::now() + Duration::from_millis(650));
        }
    }
}
impl Editor {
    pub fn set_waker(&mut self, wake: rune::Waker) {
        self.wake = Some(wake);
    }
    pub fn settings(&self, providers: &Providers) -> El {
        let i = &self.inline;
        let saving = self.pending.values().any(|r| r["op"] == "inlineSet");
        let toggle = rune_kit::Switch::new(i.enabled)
            .label("Inline suggestions")
            .hide_label()
            .control_size(rune_kit::ControlSize::Regular)
            .disabled(
                saving || !i.loaded || self.pending.values().any(|r| r["op"] == "inlineSettings"),
            )
            .on_toggle(|s: &mut Workspace| {
                s.editor.inline.stop();
                request(
                    s,
                    json!({"op":"inlineSet","enabled":!s.editor.inline.enabled}),
                );
            })
            .build(crate::appearance::kit())
            .key("editor-inline-toggle");
        let mut out = col()
            .key("editor-inline-models")
            .focusable(true)
            .w_full()
            .items_start()
            .gap(8.)
            .child(
                row()
                    .w_full()
                    .center_y()
                    .gap(12.)
                    .child(
                        crate::settings::page_title("Inline suggestions")
                            .grow(1.)
                            .shrink()
                            .min_w(0.)
                            .wrap(),
                    )
                    .child(toggle),
            );
        if !i.enabled {
            if !i.error.is_empty() {
                out = out.child(small(&i.error));
            }
            return out;
        }
        if !i.model.is_empty() {
            out = out.child(
                small(&format!("{} · {}", provider_name(&i.provider), i.model))
                    .w_full()
                    .wrap(),
            );
        }
        out = out.child(small(
            "Choose which provider receives the code around your cursor. Press Tab to accept a suggestion.",
        ).w_full().wrap());
        for (id, available) in providers.inline_sources() {
            let source = id.to_owned();
            let trigger = button(provider_name(id), &format!("inline-provider/{id}"))
                .disabled(!available || saving)
                .on_press(move |s: &mut Workspace| {
                    let inline = &mut s.editor.inline;
                    inline.choices.clear();
                    inline.choice_origin.clear();
                    inline.error.clear();
                    inline.browsing = Some(source.clone());
                    request(s, json!({"op":"inlineModels","provider":source}));
                });
            out = out.child(crate::shell::picked(
                trigger,
                i.browsing.as_deref() == Some(id),
            ));
            if i.browsing.as_deref() != Some(id) {
                continue;
            }
            if self
                .pending
                .values()
                .any(|r| r["op"] == "inlineModels" && r["provider"] == id)
            {
                out = out.child(small("Loading models…"));
            }
            if !i.choice_origin.is_empty() {
                out = out.child(small(&i.choice_origin).w_full().wrap());
            }
            for model in &i.choices {
                let selection = json!({"op":"inlineSet","enabled":true,"provider":id,"origin":i.choice_origin,"model":model});
                let option = button(model, &format!("inline-model/{id}/{model}"))
                    .disabled(saving)
                    .on_press(move |s: &mut Workspace| request(s, selection.clone()));
                out = out.child(crate::shell::picked(
                    option,
                    i.provider == id && i.model == *model && i.origin == i.choice_origin,
                ));
            }
        }
        if !i.error.is_empty() {
            out = out.child(small(&i.error));
        }
        out
    }
    pub fn tick(&mut self, tx: &mut Tx) -> Option<Value> {
        self.advance_after_kernel(tx);
        self.close_poll(tx);
        if let Some(rx) = &self.copy_result
            && let Ok(result) = rx.try_recv()
        {
            self.status = result.unwrap_or_else(|e| e).into();
            self.copy_result = None;
        }
        if let Some(due) = self.explorer.due {
            if let Some(left) = due.checked_duration_since(Instant::now()) {
                tx.wake_after(left);
            } else if !self.pending.values().any(|v| v["op"] == "filterFiles") {
                self.explorer.due = None;
                let query = self.explorer.filter.text.trim();
                if !query.is_empty() {
                    return Some(self.track(json!({"op":"filterFiles","query":query})));
                }
            }
        }
        if let Some(request) = self.recovery_tick(tx) {
            return Some(request);
        }
        let op = if !self.inline.loaded {
            self.inline.loaded = true;
            json!({"op":"inlineSettings"})
        } else if let Some(path) = self.inline.cancel.take() {
            self.inline.seq += 1;
            json!({"op":"inlineCancel","path":path,"client":self.inline.client,"seq":self.inline.seq})
        } else {
            let Some(due) = self.inline.due else {
                return self.view_tick(tx);
            };
            if let Some(left) = due.checked_duration_since(Instant::now()) {
                tx.wake_after(left);
                return None;
            }
            self.inline.due = None;
            let path = self.active.as_deref()?;
            let b = self.files.get(path)?;
            if !b.edit.focused
                || b.preview
                || b.edit.focus != b.edit.anchor
                || !self.inline.enabled
                || self.inline.model.is_empty()
                || rune_kit::syntax::lang_for_path(path).is_none()
            {
                return None;
            }
            let caret = b.edit.focus;
            let start = b.edit.text.ceil_char_boundary(caret.saturating_sub(4096));
            let end = b
                .edit
                .text
                .floor_char_boundary((caret + 1024).min(b.edit.text.len()));
            if self.inline.client.is_empty() {
                self.inline.client = uuid::Uuid::new_v4().to_string();
            }
            self.inline.seq += 1;
            self.inline.active = Some((self.inline.seq, path.into()));
            json!({"op":"inlineComplete","client":self.inline.client,"seq":self.inline.seq,"path":path,"version":b.version,"caret":caret,
                "before":&b.edit.text[start..caret],"after":&b.edit.text[caret..end]})
        };
        Some(self.track(op))
    }

    pub(super) fn inline_response(&mut self, r: &Value, request: &Value) {
        let op = r["op"].as_str().unwrap_or("");
        if op == "inlineCancel" {
            return;
        }
        if op == "inlineComplete" {
            let path = request["path"].as_str().unwrap_or_default();
            let seq = request["seq"].as_u64().unwrap_or_default();
            if self.inline.active.as_ref() != Some(&(seq, path.to_owned())) {
                return;
            }
            self.inline.active = None;
            if let Some(err) = r["error"].as_str() {
                self.inline.error = err.into();
                return;
            }
            let Some(b) = self.files.get(path) else {
                return;
            };
            let caret = request["caret"].as_u64().unwrap_or_default() as usize;
            if self.active.as_deref() == Some(path)
                && b.version == request["version"].as_u64().unwrap_or(u64::MAX)
                && b.edit.focus == caret
                && b.edit.anchor == caret
                && b.edit.focused
                && let Some(text) = r["value"]
                    .as_str()
                    .filter(|s| !s.is_empty() && !s.starts_with("```"))
            {
                self.inline.ghost = Some((path.into(), caret, b.version, text.into()));
            }
            return;
        }
        if op == "inlineModels" && request["provider"].as_str() != self.inline.browsing.as_deref() {
            return;
        }
        if let Some(err) = r["error"].as_str() {
            self.inline.error = err.into();
            return;
        }
        let value = &r["value"];
        self.inline.error.clear();
        match op {
            "inlineSettings" | "inlineSet" => {
                self.inline.stop();
                self.inline.origin = super::string(value, "origin");
                self.inline.provider = value["provider"].as_str().unwrap_or("ollama").into();
                if op == "inlineSet" {
                    self.inline.browsing = None;
                }
                self.inline.model = super::string(value, "model");
                self.inline.enabled = value["enabled"]
                    .as_bool()
                    .unwrap_or(!self.inline.model.is_empty());
                self.inline.choices.clear();
                self.inline.choice_origin.clear();
            }
            "inlineModels" => {
                self.inline.choice_origin = super::string(value, "origin");
                self.inline.choices = value["models"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(Value::as_str)
                    .map(str::to_string)
                    .collect();
                if self.inline.choices.is_empty() {
                    self.inline.error = "No models are available for this connection.".into();
                }
            }
            _ => (),
        }
    }
    pub(super) fn track(&mut self, mut req: Value) -> Value {
        let id = uuid::Uuid::new_v4().to_string();
        req["workspace"] = json!(self.workspace);
        req["root"] = json!(self.root);
        req["ticket"] = json!(id);
        if req["op"] == "read" && req["side"] != true {
            self.last_read = id.clone();
        }
        self.pending.insert(id, req.clone());
        req
    }
}

pub(super) fn accept(s: &mut Workspace, path: &str) -> bool {
    let Some((p, at, rev, text)) = s.editor.inline.ghost.take() else {
        return false;
    };
    let Some(b) = s.editor.files.get_mut(path) else {
        return false;
    };
    if p != path || b.version != rev || b.edit.focus != at || b.edit.anchor != at {
        return false;
    }
    b.finish_burst();
    b.edit.insert(&text);
    b.changed();
    s.editor.inline.stop();
    true
}
