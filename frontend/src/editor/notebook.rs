//! Notebook operations act on the selected cell in the full document.
use super::{
    Buffer, Editor, Workspace,
    buffer::{Book, multiline},
    kernel,
    view::{button, small},
};
use rune::{El, TextEdit, row};
use serde_json::{Value, json};
use uuid::Uuid;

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
