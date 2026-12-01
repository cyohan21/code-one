use super::{
    Buffer, Editor, Workspace, request,
    view::{button, small},
};
use crate::providers::{Providers, provider_name};
use rune::time::Instant;
use rune::{El, Key, KeyEvent, TextEdit, Tx, col, row, text};
use serde_json::{Value, json};
use std::borrow::Cow;
use std::time::Duration;

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(super) enum Surface {
    #[default]
    Source,
    Side,
    Cell(usize),
}

impl Surface {
    fn key(self) -> Cow<'static, str> {
        match self {
            Self::Source => "editor-source".into(),
            Self::Side => "explorer-side-source".into(),
            Self::Cell(i) => format!("cell/{i}").into(),
        }
    }

    fn path(self, e: &Editor) -> Option<&str> {
        match self {
            Self::Side => e.explorer.side.as_deref(),
            _ => e.active.as_deref(),
        }
    }

    fn field(self, b: &Buffer) -> Option<&TextEdit> {
        match self {
            Self::Cell(i) => {
                let book = b.book.as_ref()?;
                (b.preview && book.doc["cells"][i]["cell_type"] == "code")
                    .then(|| book.cells.get(i))
                    .flatten()
            }
            Self::Source if b.preview => None,
            _ if rune_kit::syntax::lang_for_path(&b.path).is_some() => Some(&b.edit),
            _ => None,
        }
    }
}

fn single_caret(field: &TextEdit) -> bool {
    field.focus == field.anchor && !field.has_extra_carets() && !field.is_composing()
}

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
    surface: Surface,
    ghost: Option<(String, usize, u64, String)>,
    point: Option<[f32; 2]>,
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
    pub(super) fn blurred(&mut self, surface: Surface) {
        if self.surface == surface {
            self.stop();
        }
    }
    pub(super) fn edited(&mut self, surface: Surface) {
        self.stop();
        if self.enabled && !self.model.is_empty() {
            self.surface = surface;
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
            let surface = self.inline.surface;
            let path = surface.path(self)?;
            let b = self.files.get(path)?;
            let field = surface.field(b)?;
            if !single_caret(field) || tx.focused() != Some(surface.key().as_ref()) {
                return None;
            }
            let caret = field.focus;
            let start = field.text.ceil_char_boundary(caret.saturating_sub(4096));
            let end = field
                .text
                .floor_char_boundary((caret + 1024).min(field.text.len()));
            let mut request = json!({"op":"inlineComplete","path":path,"version":b.version,"caret":caret,
                "before":&field.text[start..caret],"after":&field.text[caret..end]});
            let path = path.to_owned();
            if self.inline.client.is_empty() {
                self.inline.client = uuid::Uuid::new_v4().to_string();
            }
            self.inline.seq += 1;
            self.inline.active = Some((self.inline.seq, path));
            request["client"] = json!(self.inline.client);
            request["seq"] = json!(self.inline.seq);
            request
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
            if self.inline.surface.path(self) == Some(path)
                && b.version == request["version"].as_u64().unwrap_or(u64::MAX)
                && let Some(field) = self.inline.surface.field(b)
                && single_caret(field)
                && field.focus == caret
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

impl Suggestions {
    fn current<'a>(&'a self, path: &str, surface: Surface, b: &Buffer) -> Option<(&'a str, usize)> {
        if self.surface != surface {
            return None;
        }
        let (file, at, version, words) = self.ghost.as_ref()?;
        let field = surface.field(b)?;
        (file == path && b.version == *version && single_caret(field) && field.focus == *at)
            .then_some((words, *at))
    }

    pub(super) fn preview(&self, mut paper: El, path: &str, surface: Surface, b: &Buffer) -> El {
        let Some((words, at)) = self.current(path, surface, b) else {
            return paper;
        };
        if let Some([x, y]) = self.point {
            let font = super::view::code_style();
            let mut overlay = row().key("editor-inline-suggestion").absolute(x, y).child(
                text(words)
                    .font(font)
                    .color(crate::appearance::palette().text_secondary),
            );
            // Shift the visible suffix after the ghost when completing inside a line.
            let field = surface.field(b).unwrap();
            let suffix = field.text[at..].split('\n').next().unwrap_or_default();
            if !suffix.is_empty() {
                overlay = overlay.fill(super::view::tone("background-bg-base")).child(
                    text(suffix)
                        .font(font)
                        .color(super::view::tone("text-text-base")),
                );
            }
            paper = paper.child(overlay);
        }
        paper.on_layout_tx(move |_: &mut Workspace, _, tx| {
            tx.read_elements(move |s: &mut Workspace, nodes, _| {
                let key = surface.key();
                if s.editor.inline.surface == surface
                    && s.editor.inline.ghost.is_some()
                    && let Some(n) = nodes
                        .iter()
                        .find(|n| n.key.as_deref() == Some(key.as_ref()))
                    && let Some(c) = n.caret
                {
                    s.editor.inline.point = Some([c[0] - n.rect[0] + 2., c[1] - n.rect[1]]);
                }
            });
        })
    }
}

pub(super) fn key(s: &mut Workspace, path: &str, surface: Surface, ev: &KeyEvent) -> bool {
    let inline = &mut s.editor.inline;
    if surface != inline.surface {
        return false;
    }
    if ev.key == Key::Escape {
        let pending = inline.due.is_some() || inline.active.is_some() || inline.ghost.is_some();
        inline.stop();
        return pending;
    }
    if ev.key != Key::Tab || ev.mods.cmd || ev.mods.ctrl || ev.mods.alt || ev.mods.shift {
        return false;
    }
    let Some(b) = s.editor.files.get_mut(path) else {
        return false;
    };
    if inline.point.is_none() || inline.current(path, surface, b).is_none() {
        return false;
    }
    let (_, _, _, words) = inline.ghost.take().unwrap();
    match surface {
        Surface::Cell(i) => {
            let cell = &mut b.book.as_mut().unwrap().cells[i];
            cell.undo_group(|edit| edit.insert(&words));
            b.update_cell(i);
        }
        _ => {
            b.finish_burst();
            b.edit.undo_group(|edit| edit.insert(&words));
            b.changed();
        }
    }
    inline.stop();
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn late_split_completion_cannot_land_in_the_main_editor() {
        let path = "sum.py";
        let mut editor = Editor::default();
        editor.active = Some(path.into());
        editor.explorer.side = Some(path.into());
        editor
            .files
            .insert(path.into(), Buffer::open(path, "return", "1"));
        editor.inline.surface = Surface::Side;
        editor.inline.active = Some((1, path.into()));
        let request = json!({"path":path,"seq":1,"caret":0,"version":0});
        let response = json!({"op":"inlineComplete","value":"def "});
        editor.inline_response(&response, &request);
        let b = editor.files.get_mut(path).unwrap();
        assert!(editor.inline.current(path, Surface::Side, b).is_some());
        assert!(editor.inline.current(path, Surface::Source, b).is_none());
        b.edit.set_selection(1, 1);
        assert!(editor.inline.current(path, Surface::Side, b).is_none());

        editor.inline.active = Some((2, path.into()));
        editor.inline.blurred(Surface::Side);
        editor.inline_response(
            &response,
            &json!({"path":path,"seq":2,"caret":1,"version":0}),
        );
        assert!(editor.inline.ghost.is_none());
    }
}
