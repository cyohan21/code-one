//! Notebook operations act on the selected cell in the full document.
use super::request;
use super::{
    Buffer, Editor, Workspace,
    buffer::{Book, multiline},
    kernel,
    view::{button, small},
};
use rune::{El, TextEdit, row};
use serde_json::{Value, json};
use uuid::Uuid;

#[derive(Default)]
pub(super) enum Catalog {
    #[default]
    Closed,
    Loading,
    Ready(Vec<Value>),
}

pub(super) fn kernel_button(e: &Editor, path: &str, book: &Book, state: &str) -> El {
    let label = book.doc["metadata"]["kernelspec"]["display_name"]
        .as_str()
        .or(book.doc["metadata"]["kernelspec"]["name"].as_str())
        .unwrap_or("Select kernel");
    let path = path.to_owned();
    button(label, "nb/kernels")
        .label(format!("Select kernel, {label}"))
        .disabled(state == "unavailable" || e.busy(&path, "shutdown"))
        .on_press(move |s: &mut Workspace| {
            let Some(book) = s.editor.files.get_mut(&path).and_then(|b| b.book.as_mut()) else {
                return;
            };
            if matches!(book.catalog, Catalog::Closed) {
                book.catalog = Catalog::Loading;
                request(s, json!({"op":"kernels","path":path}));
            } else {
                book.catalog = Catalog::Closed;
            }
        })
}

pub(super) fn kernel_choices(e: &Editor, path: &str, book: &Book) -> Option<El> {
    match &book.catalog {
        Catalog::Closed => None,
        Catalog::Loading => Some(small("Finding installed kernels…")),
        Catalog::Ready(choices) if choices.is_empty() => Some(small("No installed kernels found.")),
        Catalog::Ready(choices) => {
            let mut bar = row().w_full().flex_wrap().gap(4.).px(6.);
            for choice in choices {
                let name = choice["name"].as_str()?;
                let label = choice["display_name"].as_str().unwrap_or(name);
                let path = path.to_owned();
                let choice = choice.clone();
                bar = bar.child(
                    button(label, &format!("nb/kernel/{name}"))
                        .disabled(e.busy(&path, "run") || e.busy(&path, "shutdown"))
                        .on_press(move |s: &mut Workspace| {
                            let Some(book) =
                                s.editor.files.get_mut(&path).and_then(|b| b.book.as_mut())
                            else {
                                return;
                            };
                            book.catalog = Catalog::Closed;
                            if book.doc["metadata"]["kernelspec"]["name"] != choice["name"] {
                                request(
                                    s,
                                    json!({"op":"shutdown","path":path,"selectSpec":choice}),
                                );
                            }
                        }),
                );
            }
            Some(bar)
        }
    }
}

impl Buffer {
    pub(super) fn select_kernel(&mut self, spec: &Value) -> Result<(), String> {
        let book = self
            .book
            .as_mut()
            .filter(|_| self.preview)
            .ok_or("Reopen the notebook view to select its kernel")?;
        let meta = book.doc["metadata"]
            .as_object_mut()
            .ok_or("Fix notebook metadata in Source to select a kernel")?;
        let kernel = meta
            .entry("kernelspec")
            .or_insert_with(|| json!({}))
            .as_object_mut()
            .ok_or("Fix notebook kernel metadata in Source")?;
        for key in ["name", "display_name", "language"] {
            kernel.insert(key.to_owned(), spec[key].clone());
        }
        if let Some(info) = meta.get_mut("language_info").and_then(Value::as_object_mut)
            && spec["language"].as_str().is_some_and(|s| !s.is_empty())
        {
            info.insert("name".into(), spec["language"].clone());
        }
        self.sync();
        Ok(())
    }
}

#[derive(Clone, Copy)]
pub(super) enum CellEdit {
    Add(&'static str),
    Move(isize),
    Duplicate,
    Convert,
    Delete,
    ClearCell,
    ClearAll,
}

impl Book {
    fn change(&mut self, action: CellEdit) -> bool {
        let needs_ids = self.doc["nbformat_minor"].as_u64().unwrap_or(0) >= 5;
        let cells = self.doc["cells"].as_array_mut().expect("parsed notebook");
        let selected = self.selected.filter(|&i| i < cells.len());
        let clear = |cell: &mut Value| {
            if cell["cell_type"] == "code" {
                cell["outputs"] = json!([]);
                cell["execution_count"] = Value::Null;
            }
        };
        match (action, selected) {
            (CellEdit::Add(kind), anchor) => {
                let i = anchor.map_or(cells.len(), |i| i + 1);
                let mut cell = json!({"cell_type":kind,"source":"","metadata":{}});
                if needs_ids {
                    cell["id"] = json!(Uuid::new_v4().simple().to_string());
                }
                clear(&mut cell);
                cells.insert(i, cell);
                self.cells.insert(i, TextEdit::default());
                self.selected = Some(i);
            }
            (CellEdit::Delete, Some(i)) => {
                cells.remove(i);
                self.cells.remove(i);
                self.selected = cells.len().checked_sub(1).map(|last| i.min(last));
            }
            (CellEdit::Duplicate, Some(i)) => {
                let mut copy = cells[i].clone();
                if needs_ids || copy.get("id").is_some() {
                    copy["id"] = json!(Uuid::new_v4().simple().to_string());
                }
                self.cells
                    .insert(i + 1, TextEdit::new(multiline(&copy["source"])));
                cells.insert(i + 1, copy);
                self.selected = Some(i + 1);
            }
            (CellEdit::Move(step), Some(i)) => {
                let Some(target) = i.checked_add_signed(step).filter(|&n| n < cells.len()) else {
                    return false;
                };
                cells.swap(i, target);
                self.cells.swap(i, target);
                self.selected = Some(target);
            }
            (CellEdit::Convert, Some(i)) => {
                let cell = &mut cells[i];
                let object = cell.as_object_mut().expect("parsed cell");
                if object.get("cell_type") == Some(&json!("code")) {
                    object.insert("cell_type".into(), json!("markdown"));
                    object.remove("outputs");
                    object.remove("execution_count");
                } else {
                    object.insert("cell_type".into(), json!("code"));
                    object.remove("attachments");
                    clear(cell);
                }
            }
            (CellEdit::ClearCell, Some(i)) => clear(&mut cells[i]),
            (CellEdit::ClearAll, _) => cells.iter_mut().for_each(clear),
            _ => return false,
        }
        self.images.get_mut().clear();
        self.editing_markdown = match action {
            CellEdit::Add("markdown") => self.selected,
            _ => None,
        };
        true
    }
}

impl Buffer {
    fn notebook_history(&mut self, redo: bool) {
        let mut edit = self.edit.clone();
        if redo {
            edit.redo();
        } else {
            edit.undo();
        }
        if edit.text == self.edit.text {
            return;
        }
        let Some(mut book) = Book::parse(&edit.text) else {
            return;
        };
        book.selected = self
            .book
            .as_ref()
            .and_then(|b| b.selected)
            .and_then(|i| book.cells.len().checked_sub(1).map(|last| last.min(i)));
        book.more = true;
        self.book = Some(book);
        self.edit = edit;
        self.changed();
    }
}

pub(super) fn edit_button(
    path: &str,
    label: &str,
    key: &str,
    action: CellEdit,
    disabled: bool,
) -> El {
    let path = path.to_owned();
    button(label, key)
        .disabled(disabled)
        .on_press_tx(move |s: &mut Workspace, tx| {
            let Some(b) = s.editor.files.get_mut(&path) else {
                return;
            };
            let Some(book) = b.book.as_mut() else { return };
            if book.change(action) {
                if matches!(action, CellEdit::Add(_))
                    && let Some(i) = book.selected
                {
                    tx.focus_when_shown(format!("cell/{i}"), false);
                }
                b.sync();
            }
        })
}

pub(super) fn more_actions(e: &Editor, path: &str, b: &Buffer, state: &str) -> El {
    let book = b.book.as_ref().expect("notebook toolbar");
    let running = e.busy(path, "run");
    let mut commands = row().w_full().flex_wrap().center_y().gap(4.).px(6.);
    for (label, id, redo) in [("Undo", "undo", false), ("Redo", "redo", true)] {
        let path = path.to_owned();
        let (undos, redos) = b.edit.history_len();
        commands = commands.child(
            button(label, &format!("nb/{id}"))
                .disabled(running || if redo { redos == 0 } else { undos == 0 })
                .on_press(move |s: &mut Workspace| {
                    if let Some(b) = s.editor.files.get_mut(&path) {
                        b.notebook_history(redo);
                    }
                }),
        );
    }
    let Some(i) = book.selected.filter(|&i| i < book.cells.len()) else {
        return commands;
    };
    commands = commands.child(small(&format!("Cell {}", i + 1)));
    let cells = book.doc["cells"].as_array().expect("notebook");
    let code = cells[i]["cell_type"] == "code";
    if code {
        let path = path.to_owned();
        commands = commands.child(
            button("Complete", "nb/complete")
                .disabled(running || e.busy(&path, "shutdown") || state != "idle")
                .on_press(move |s: &mut Workspace| super::notebook_completion::ask(s, &path, i)),
        );
    }
    for (label, scope, range) in [
        ("Run Above", "above", &cells[..i]),
        ("Run Below", "below", &cells[i..]),
    ] {
        let path = path.to_owned();
        commands = commands.child(
            button(label, &format!("nb/{scope}"))
                .disabled(
                    running
                        || state == "unavailable"
                        || e.busy(&path, "shutdown")
                        || !range.iter().any(|c| c["cell_type"] == "code"),
                )
                .on_press(move |s: &mut Workspace| kernel(s, &path, scope, Some(i))),
        );
    }
    for (label, key, action, enabled) in [
        ("Clear cell output", "clear-cell", CellEdit::ClearCell, code),
        ("Move up", "move-up", CellEdit::Move(-1), i > 0),
        (
            "Move down",
            "move-down",
            CellEdit::Move(1),
            i + 1 < cells.len(),
        ),
        ("Duplicate", "duplicate", CellEdit::Duplicate, true),
        (
            if code { "To Markdown" } else { "To Code" },
            "convert",
            CellEdit::Convert,
            true,
        ),
        ("Delete cell", "delete-cell", CellEdit::Delete, true),
    ] {
        commands = commands.child(edit_button(
            path,
            label,
            &format!("nb/{key}"),
            action,
            running || !enabled,
        ));
    }
    commands
}

/// Modified Enter runs code or renders Markdown, optionally moving to the next cell.
pub(super) fn keyboard(
    s: &mut Workspace,
    path: &str,
    i: usize,
    ev: &rune::KeyEvent,
    tx: &mut rune::Tx,
) -> bool {
    if let Some(buffer) = s.editor.files.get_mut(path)
        && super::history::cell_key(buffer, i, ev)
    {
        return true;
    }
    if ev.key != rune::Key::Enter || !(ev.mods.ctrl || ev.mods.cmd || ev.mods.shift || ev.mods.alt)
    {
        return super::notebook_completion::key(s, path, i, ev, tx);
    }
    let Some(b) = s.editor.files.get_mut(path) else {
        return false;
    };
    let Some(book) = b.book.as_mut() else {
        return false;
    };
    if book.cells.get(i).is_none_or(|f| f.is_composing()) {
        return false;
    }
    book.completions = None;
    let advance = (ev.mods.shift || ev.mods.alt).then_some(ev.mods.alt);
    if book.doc["cells"][i]["cell_type"] == "code" {
        if !s.editor.busy(path, "run") && !s.editor.busy(path, "shutdown") {
            super::kernel_request(s, path, "run", Some(i), advance);
        }
    } else if let Some(insert) = advance {
        advance_cell(b, i, insert, tx);
    } else if book.editing_markdown == Some(i) {
        book.editing_markdown = None;
        tx.focus_when_shown(format!("markdown-cell/{i}"), false);
    }
    true
}

/// Pair printable brackets; Enter and Tab use the shared language-aware indentation path.
pub(super) fn editor_key(s: &mut Workspace, path: &str, index: usize, ev: &rune::KeyEvent) -> bool {
    if !matches!(ev.key, rune::Key::Text(_)) {
        return false;
    }
    let changed = {
        let Some(buffer) = s.editor.files.get_mut(path) else {
            return false;
        };
        let Some(cell) = buffer
            .book
            .as_mut()
            .and_then(|book| book.cells.get_mut(index))
        else {
            return false;
        };
        if super::editing_keys::skip_closer(cell, ev) {
            return true;
        }
        if !super::editing_keys::will_handle(cell, ev, true) || cell.is_composing() {
            return false;
        }
        super::editing_keys::handle(cell, ev, true)
    };
    if changed {
        if let Some(buffer) = s.editor.files.get_mut(path) {
            buffer.update_cell(index);
        }
    }
    changed
}

fn advance_cell(b: &mut Buffer, origin: usize, insert: bool, tx: &mut rune::Tx) {
    let Some(book) = b.book.as_mut() else { return };
    if book.selected != Some(origin) || origin >= book.cells.len() {
        return;
    }
    let next = origin + 1;
    if insert || next == book.cells.len() {
        if !book.change(CellEdit::Add("code")) {
            return;
        }
        b.sync();
    } else {
        book.selected = Some(next);
        book.editing_markdown =
            (book.doc["cells"][next]["cell_type"] == "markdown").then_some(next);
    }
    let key = format!("cell/{next}");
    tx.focus_when_shown(&key, false);
    tx.scroll_into_view(key);
}

impl Editor {
    pub(super) fn advance_after_kernel(&mut self, tx: &mut rune::Tx) {
        let Some((path, origin, insert)) = self.notebook_advance.take() else {
            return;
        };
        if self.active.as_ref() == Some(&path)
            && tx.focused() == Some(format!("cell/{origin}").as_str())
            && let Some(b) = self.files.get_mut(&path).filter(|b| b.preview)
        {
            advance_cell(b, origin, insert, tx);
        }
    }
}
