//! The explorer context menu uses the same Rune overlay in the native and browser clients.
use super::{Editor, Workspace, open_file, request};
use rune::{El, PointerPress, TextEdit};
use rune_kit::{Menu, MenuEntry, MenuItem};
use serde_json::json;

#[derive(Default)]
pub(super) struct Explorer {
    pub menu: Option<(String, bool, PointerPress)>,
    open_with: bool,
    pub form: Option<Form>,
    pub clipboard: Option<(String, bool)>,
    pub filter: TextEdit,
    pub results: Vec<String>,
    pub limited: bool,
    pub compare: Option<String>,
    pub comparing: String,
    pub comparison: Option<(String, super::diff::ChangeSet, usize)>,
    pub side: Option<String>,
    pub history: Option<(String, String)>,
    pub narrow_tree: bool,
    pub narrow: bool,
    pub available_width: f32,
    pub due: Option<rune::time::Instant>,
    pub queried: String,
}

pub(super) struct Form {
    pub action: &'static str,
    pub parent: String,
    pub input: TextEdit,
}

fn parent(path: &str) -> &str {
    path.rsplit_once('/').map_or("", |(dir, _)| dir)
}
fn leaf(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}
fn join(dir: &str, name: &str) -> String {
    if dir.is_empty() {
        name.into()
    } else {
        format!("{dir}/{name}")
    }
}

pub(super) fn show(s: &mut Workspace, path: &str, dir: bool, at: PointerPress) {
    s.editor.selected = Some(path.into());
    s.editor.target = None;
    s.editor.confirm_trash = false;
    s.editor.explorer.form = None;
    s.editor.explorer.open_with = false;
    s.editor.explorer.menu = Some((path.into(), dir, at));
}

pub(super) fn perform(
    s: &mut Workspace,
    action: &'static str,
    path: &str,
    dir: bool,
    tx: &mut rune::Tx,
) {
    s.editor.explorer.menu = None;
    s.editor.explorer.open_with = false;
    match action {
        "open" => open_file(s, path),
        "source" | "defaultEditor" => super::open_file_as(s, path, Some(action == "defaultEditor")),
        #[cfg(not(target_arch = "wasm32"))]
        "reveal" | "openExternal" => request(s, json!({"op":action,"path":path})),
        "side" => super::side::open(s, path),
        "timeline" => {
            s.editor.explorer.history = Some((path.to_owned(), "Loading Git history…".into()));
            request(s, json!({"op":"timeline","path":path}));
        }
        "chat" => {
            if let Some(text) = s.editor.context_text(path) {
                if text.len() <= code_one_protocol::pastes::MAX_ATTACHMENT_BYTES {
                    let text = text.to_owned();
                    s.attach_workspace_text(path, &text);
                    s.show_panel(true);
                    s.remember();
                } else {
                    s.editor.status = "This file exceeds the 1 MiB text attachment limit.".into();
                }
            } else {
                request(
                    s,
                    json!({"op":"fileContext","path":path,"destination":s.context_destination()}),
                );
            }
        }
        "terminal" => {
            crate::terminal::open_at(s, if dir { path } else { parent(path) });
        }
        "relative" => tx.copy(path),
        "absolute" => {
            let base = &s.editor.primary_path;
            let sep = if base.contains('\\') { '\\' } else { '/' };
            tx.copy(format!(
                "{}{sep}{}",
                base.trim_end_matches(['/', '\\']),
                path.replace('/', &sep.to_string())
            ));
        }
        "selectCompare" => s.editor.explorer.compare = Some(path.to_owned()),
        "compare" => {
            if let Some(left) = s.editor.explorer.compare.clone() {
                let req = s
                    .editor
                    .track(json!({"op":"compareFiles","path":path,"from":left,
                   "left":s.editor.context_text(&left).is_none().then_some(&left),
                   "right":s.editor.context_text(path).is_none().then_some(path)}));
                s.editor.explorer.comparing = req["ticket"].as_str().unwrap().to_owned();
                s.editor_request(req);
            }
        }
        "cut" | "copy" => s.editor.explorer.clipboard = Some((path.into(), action == "cut")),
        "paste" => {
            let Some((source, cut)) = s.editor.explorer.clipboard.clone() else {
                return;
            };
            let dest = if dir { path } else { parent(path) };
            let mut name = leaf(&source).to_owned();
            if !cut && parent(&source) == dest {
                let original = std::path::Path::new(&name);
                let stem = original
                    .file_stem()
                    .and_then(|v| v.to_str())
                    .unwrap_or(&name);
                let ext = original
                    .extension()
                    .map(|x| format!(".{}", x.to_string_lossy()))
                    .unwrap_or_default();
                let entries = s.editor.folders.get(dest);
                for n in 1..=1000 {
                    let suffix = if n == 1 {
                        " copy".into()
                    } else {
                        format!(" copy {n}")
                    };
                    let next = format!("{stem}{suffix}{ext}");
                    if !entries.is_some_and(|rows| rows.iter().any(|v| v["name"] == next)) {
                        name = next;
                        break;
                    }
                }
            }
            request(
                s,
                json!({"op":if cut {"move"} else {"copyEntry"},"path":source,"target":join(dest,&name)}),
            );
        }
        "newFile" | "newFolder" | "rename" => {
            let name = if action == "rename" { leaf(path) } else { "" };
            let prefix = if dir && action != "rename" {
                path
            } else {
                parent(path)
            };
            let mut input = TextEdit::new(name);
            input.set_selection(0, name.len());
            s.editor.explorer.form = Some(Form {
                action,
                parent: prefix.into(),
                input,
            });
            tx.focus("explorer-name", true);
        }
        "move" => {
            s.editor.target = Some(TextEdit::new(path));
            tx.focus("editor-move-target", true);
        }
        "trash" => {
            if s.editor
                .files
                .iter()
                .any(|(p, b)| b.dirty && (p == path || p.starts_with(&format!("{path}/"))))
            {
                s.editor.status =
                    "Save or discard these edits before moving the item to Trash.".into();
            } else {
                s.editor.confirm_trash = true;
            }
        }
        _ => (),
    }
}

impl Editor {
    pub(crate) fn context_layers(&self) -> Vec<El> {
        let mut layer = Vec::new();
        let Some((path, dir, point)) = &self.explorer.menu else {
            return layer;
        };
        let mut menu = Menu::new("explorer-context")
            .open(true)
            .at(point.x, point.y)
            .min_width(210.)
            .on_close(|s: &mut Workspace| s.editor.explorer.menu = None);
        let add = |m: Menu, action: &'static str, label: &'static str, on: bool| {
            let p = path.clone();
            let d = *dir;
            m.item(
                MenuItem::new(label)
                    .key(format!("explorer-{action}"))
                    .disabled(!on)
                    .danger(action == "trash")
                    .on_select_tx(move |s: &mut Workspace, tx| perform(s, action, &p, d, tx)),
            )
        };
        if *dir {
            menu = add(menu, "newFile", "New File…", true);
            menu = add(menu, "newFolder", "New Folder…", true);
        } else {
            menu = add(menu, "side", "Open to the Side", true);
            if super::buffer::has_rich_view(path) {
                let editors = [
                    ("source", "Text Editor"),
                    ("defaultEditor", "Default Editor"),
                ]
                .into_iter()
                .map(|(action, label)| {
                    let p = path.clone();
                    MenuEntry::item(
                        MenuItem::new(label)
                            .key(format!("explorer-{action}"))
                            .on_select_tx(move |s: &mut Workspace, tx| {
                                perform(s, action, &p, false, tx)
                            }),
                    )
                })
                .collect();
                menu = menu.item(
                    MenuItem::new("Open With…")
                        .key("explorer-open-with")
                        .submenu(editors, self.explorer.open_with)
                        .on_select(|s: &mut Workspace| s.editor.explorer.open_with = true)
                        .on_submenu(|s: &mut Workspace, open| s.editor.explorer.open_with = open),
                );
            } else {
                menu = add(menu, "open", "Open in Editor", true);
            }
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            if !*dir && code_one_protocol::external_document(path) {
                menu = add(menu, "openExternal", "Open in Default Application", true);
            }
            let label = if cfg!(target_os = "macos") {
                "Reveal in Finder"
            } else if cfg!(windows) {
                "Reveal in File Explorer"
            } else {
                "Reveal in File Manager"
            };
            menu = add(menu.separator(), "reveal", label, true);
        }
        menu = add(
            menu.separator(),
            "terminal",
            "Open in Integrated Terminal",
            true,
        );
        if !*dir {
            menu = add(menu, "timeline", "Open Timeline", true);
            menu = add(menu, "selectCompare", "Select for Compare", true);
            if self.explorer.compare.as_deref().is_some_and(|s| s != path) {
                menu = add(menu, "compare", "Compare with Selected", true);
            }
            menu = add(menu, "chat", "Add File to Chat", true);
        }
        if !path.is_empty() {
            menu = add(menu.separator(), "cut", "Cut", true);
            menu = add(menu, "copy", "Copy", true);
        }
        menu = add(menu, "paste", "Paste", self.explorer.clipboard.is_some());
        if !path.is_empty() {
            menu = add(
                menu.separator(),
                "absolute",
                "Copy Path",
                !self.primary_path.is_empty(),
            );
            menu = add(menu, "relative", "Copy Relative Path", true);
            menu = add(menu.separator(), "rename", "Rename…", true);
            menu = add(menu, "move", "Move…", true);
            menu = add(menu, "trash", "Delete…", true);
        }
        menu.build(crate::appearance::kit(), &mut layer);
        layer
    }
}

impl Explorer {
    pub fn refresh(&mut self) {
        self.results.clear();
        self.queried.clear();
        self.limited = false;
        self.due = (!self.filter.text.trim().is_empty())
            .then(|| rune::time::Instant::now() + std::time::Duration::from_millis(150));
    }
}
pub fn filter(e: &Editor) -> El {
    use rune::{row, text_input, tok};
    row()
        .w_full()
        .h(32.)
        .center_y()
        .px(8.)
        .child(
            text_input(&e.explorer.filter, tok::type_::LABEL)
                .key("explorer-filter")
                .label("Filter files")
                .align(rune::Align::Center)
                .single_line()
                .grow(1.)
                .min_w(0.)
                .spellcheck(false)
                .color(super::view::tone("text-text-base"))
                .on_edit(|s: &mut Workspace| &mut s.editor.explorer.filter)
                .on_input_change(|s: &mut Workspace, _| s.editor.explorer.refresh())
                .on_key_preview(|s: &mut Workspace, ev, _| match ev.key {
                    rune::Key::Escape if !s.editor.explorer.filter.text.is_empty() => {
                        s.editor.explorer.filter = TextEdit::new("");
                        s.editor.explorer.refresh();
                        true
                    }
                    rune::Key::Enter if !s.editor.explorer.filter.is_composing() => {
                        if let Some(path) = s.editor.explorer.results.first().cloned() {
                            open_file(s, &path);
                        }
                        true
                    }
                    _ => false,
                }),
        )
        .children(
            (e.explorer.filter.text.is_empty() && !e.explorer.filter.focused).then(|| {
                rune::text("Filter files")
                    .font(tok::type_::LABEL)
                    .color(super::view::tone("text-text-faint"))
                    .pin(Some(8.), Some(0.), Some(8.), Some(0.))
                    .align(rune::Align::Center)
                    .align_y(rune::Align::Center)
                    .a11y_hidden()
            }),
        )
}

pub fn matches(e: &Editor) -> Vec<El> {
    if e.explorer.queried != e.explorer.filter.text.trim() {
        return vec![super::view::small("Searching…")];
    }
    let mut rows = Vec::new();
    for path in &e.explorer.results {
        let id = path.clone();
        let menu = id.clone();
        rows.push(
            rune::row()
                .key(format!("filtered/{path}"))
                .role("button")
                .label(path.clone())
                .focusable(true)
                .h(28.)
                .w_full()
                .gap(6.)
                .px(2.)
                .center()
                .radius(6.)
                .hover(super::view::tone("overlay-simple-overlay-hover"))
                .child(super::view::file_icon(path))
                .child(super::view::small(path).min_w(0.).shrink().truncate_fade())
                .on_secondary_press(move |s: &mut Workspace, pt, _| show(s, &menu, false, pt))
                .on_press(move |s: &mut Workspace| open_file(s, &id)),
        );
    }
    if rows.is_empty() {
        rows.push(super::view::small("No matching files"));
    }
    if e.explorer.limited {
        rows.push(super::view::small("Refine the filter to see more files"));
    }
    rows
}
fn submit(s: &mut Workspace) {
    let Some(form) = &s.editor.explorer.form else {
        return;
    };
    let name = form.input.text.trim();
    if name.is_empty() || name.contains(['/', '\\']) || matches!(name, "." | "..") {
        s.editor.status = "Enter a single file or folder name.".into();
        return;
    }
    let target = join(&form.parent, name);
    let Some(path) = s.editor.selected.clone() else {
        return;
    };
    let op = if form.action == "rename" {
        "move"
    } else {
        form.action
    };
    request(s, json!({"op":op,"path":path,"target":target}));
}
pub fn form(e: &Editor) -> Option<El> {
    let form = e.explorer.form.as_ref()?;
    let caption = match form.action {
        "rename" => "Rename",
        "newFile" => "New file",
        _ => "New folder",
    };
    let confirm = if form.action == "rename" {
        "Rename"
    } else {
        "Create"
    };
    Some(
        rune::col()
            .w_full()
            .gap(4.)
            .padding(8.)
            .items_center()
            .child(super::view::small(caption))
            .child(
                rune::text_input(&form.input, rune::tok::type_::BODY)
                    .key("explorer-name")
                    .align(rune::Align::Center)
                    .label("Name")
                    .single_line()
                    .w_full()
                    .h(28.)
                    .on_edit(|s: &mut Workspace| {
                        &mut s.editor.explorer.form.as_mut().unwrap().input
                    })
                    .on_key_preview(|s: &mut Workspace, ev, _| match ev.key {
                        rune::Key::Escape => {
                            s.editor.explorer.form = None;
                            true
                        }
                        rune::Key::Enter
                            if s.editor
                                .explorer
                                .form
                                .as_ref()
                                .is_some_and(|f| !f.input.is_composing()) =>
                        {
                            submit(s);
                            true
                        }
                        _ => false,
                    }),
            )
            .child(
                rune::row()
                    .w_full()
                    .center()
                    .flex_wrap()
                    .gap(4.)
                    .child(super::view::button(confirm, "explorer-confirm-name").on_press(submit))
                    .child(
                        super::view::button("Cancel", "explorer-cancel-name")
                            .on_press(|s: &mut Workspace| s.editor.explorer.form = None),
                    ),
            ),
    )
}

impl Workspace {
    fn context_destination(&self) -> serde_json::Value {
        json!([
            self.current.as_ref().map(|t| &t.task.id),
            self.current.as_ref().and_then(|t| t.last_user),
            self.projects.selected()
        ])
    }

    pub(crate) fn receive_editor(&mut self, value: serde_json::Value) {
        if value["op"] == "release" || self.receive_parked_editor(&value) {
            return;
        }
        if value["op"] != "fileContext" {
            self.editor.receive(value);
            return;
        }
        let Some(ticket) = value["ticket"].as_str() else {
            return;
        };
        let Some(req) = self.editor.pending.remove(ticket) else {
            return;
        };
        if req["workspace"] != self.editor.workspace
            || req["destination"] != self.context_destination()
            || self.navigation.is_some()
        {
            return;
        }
        if let Some(error) = value["error"].as_str() {
            self.editor.status = error.to_owned().into();
        } else if let (Some(name), Some(text)) =
            (req["path"].as_str(), value["value"]["text"].as_str())
        {
            self.attach_workspace_text(name, text);
            self.show_panel(true);
            self.remember();
        }
    }
}
