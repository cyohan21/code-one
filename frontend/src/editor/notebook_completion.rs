//! Jupyter reports completion offsets in Unicode code points. Rune selections use UTF-8 bytes.
use super::{Buffer, Workspace, buffer::Book, request, view::button};
use rune::{El, Key, KeyEvent, Tx, row};
use serde_json::{Value, json};
use std::ops::Range;

pub(super) struct Matches {
    cell: usize,
    version: u64,
    caret: usize,
    range: Range<usize>,
    items: Vec<String>,
    active: usize,
}

impl Matches {
    fn current(&self, book: &Book, version: u64, index: usize) -> bool {
        book.selected == Some(index)
            && index == self.cell
            && self.version == version
            && book
                .cells
                .get(index)
                .is_some_and(|f| f.focus == self.caret && f.anchor == f.focus)
    }
}

pub(super) fn ask(s: &mut Workspace, path: &str, i: usize) {
    if s.editor.busy(path, "shutdown") || s.editor.busy(path, "run") {
        return;
    }
    if s.editor.kernel_states.get(path).map(String::as_str) != Some("idle") {
        s.editor.status = "Run a cell to start kernel completions.".into();
        return;
    }
    let Some(b) = s.editor.files.get_mut(path) else {
        return;
    };
    let Some(book) = b.book.as_mut() else { return };
    let Some(field) = book.cells.get(i) else {
        return;
    };
    if book.doc["cells"][i]["cell_type"] != "code"
        || field.is_composing()
        || field.anchor != field.focus
    {
        return;
    }
    book.completions = None;
    let name = book.doc["metadata"]["kernelspec"]["name"]
        .as_str()
        .unwrap_or("python3");
    let req = json!({"op":"complete","path":path,"cell":i,"kernel":name,"source":field.text,
        "position":field.text[..field.focus].chars().count(),"caret":field.focus,"version":b.version});
    request(s, req);
}

pub(super) fn receive(b: &mut Buffer, req: &Value, result: &Value) -> Option<&'static str> {
    let book = b.book.as_mut()?;
    let i = req["cell"].as_u64()? as usize;
    let field = book.cells.get(i)?;
    if !b.preview
        || book.selected != Some(i)
        || req["version"].as_u64()? != b.version
        || field.focus != req["caret"].as_u64()? as usize
        || field.anchor != field.focus
        || req["source"].as_str()? != field.text
    {
        return None;
    }
    let at = |n: &Value| {
        field
            .text
            .char_indices()
            .map(|(i, _)| i)
            .chain(std::iter::once(field.text.len()))
            .nth(usize::try_from(n.as_u64()?).ok()?)
    };
    let range = at(&result["start"])?..at(&result["end"])?;
    if range.start > field.focus || range.end < field.focus {
        return None;
    }
    let items: Vec<String> = serde_json::from_value(result["matches"].clone()).ok()?;
    if items.is_empty() {
        return Some("No completions");
    }
    book.completions = Some(Matches {
        cell: i,
        version: b.version,
        caret: field.focus,
        range,
        items,
        active: 0,
    });
    Some("")
}

fn apply(s: &mut Workspace, path: &str, index: usize, choice: usize, tx: &mut Tx) {
    let Some(b) = s.editor.files.get_mut(path) else {
        return;
    };
    let Some(book) = b.book.as_mut() else { return };
    let Some(matches) = book
        .completions
        .take()
        .filter(|m| m.current(book, b.version, index))
    else {
        return;
    };
    let Some(item) = matches.items.get(choice) else {
        return;
    };
    let field = &mut book.cells[index];
    field.set_selection(matches.range.start, matches.range.end);
    field.insert(item);
    b.update_cell(index);
    tx.focus_when_shown(format!("cell/{index}"), false);
}

pub(super) fn key(s: &mut Workspace, path: &str, i: usize, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if ev.mods.ctrl && (ev.is_command(' ') || matches!(&ev.key,Key::Text(k) if k == " ")) {
        ask(s, path, i);
        return true;
    }
    let Some(b) = s.editor.files.get_mut(path) else {
        return false;
    };
    let Some(book) = b.book.as_mut() else {
        return false;
    };
    if !book
        .completions
        .as_ref()
        .is_some_and(|m| m.current(book, b.version, i))
    {
        return false;
    }
    let matches = book.completions.as_mut().unwrap();
    match ev.key {
        Key::Escape => book.completions = None,
        Key::Down => matches.active = (matches.active + 1) % matches.items.len(),
        Key::Up => {
            matches.active = (matches.active + matches.items.len() - 1) % matches.items.len()
        }
        Key::Tab | Key::Enter => {
            let choice = matches.active;
            apply(s, path, i, choice, tx);
        }
        _ => return false,
    }
    true
}

pub(super) fn choices(b: &Buffer, book: &Book, path: &str, i: usize) -> Option<El> {
    let m = book
        .completions
        .as_ref()
        .filter(|m| m.current(book, b.version, i))?;
    let mut bar = row().w_full().flex_wrap().gap(3.);
    // Keep a very broad language-server reply from adding thousands of controls to one frame.
    let start = m.active / 12 * 12;
    for (offset, label) in m.items.iter().skip(start).take(12).enumerate() {
        let n = start + offset;
        let path = path.to_owned();
        bar = bar.child(
            button(label, &format!("nb/completion/{n}"))
                .border(
                    1.,
                    if n == m.active {
                        super::view::tone("border-border-base")
                    } else {
                        rune::Color::TRANSPARENT
                    },
                )
                .on_press_tx(move |s: &mut Workspace, tx| apply(s, &path, i, n, tx)),
        );
    }
    Some(bar)
}
