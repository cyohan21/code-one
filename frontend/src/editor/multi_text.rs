//! Retain existing Rune carets while its pointer handler creates the newest range.
use super::{Editor, Workspace};
use rune::{Caret, El, Key, KeyEvent, PointerButton, TextEdit};

#[derive(Default)]
pub(super) struct Gesture {
    field: String,
    saved: Vec<Caret>,
}
impl Gesture {
    pub fn clear(&mut self) {
        self.saved.clear();
    }
    pub fn key(&mut self, ev: &KeyEvent) {
        if !matches!(ev.key, Key::Modifier { .. }) {
            self.clear();
        }
    }
}
fn edit<'a>(e: &'a mut Editor, path: &str, cell: Option<usize>) -> Option<&'a mut TextEdit> {
    let b = e.files.get_mut(path)?;
    match cell {
        Some(i) => b.book.as_mut()?.cells.get_mut(i),
        None => Some(&mut b.edit),
    }
}
pub(super) fn field(el: El, path: &str, cell: Option<usize>, side: bool) -> El {
    let id = format!("{side}/{path}/{cell:?}");
    let select_id = id.clone();
    let press_path = path.to_owned();
    let select_path = path.to_owned();
    el.on_any_press(move |s: &mut Workspace, button, point, tx| {
        let inside = point.x >= 0. && point.x < point.w && point.y >= 0. && point.y < point.h;
        if inside && button == PointerButton::Primary && tx.mods().primary() {
            let saved = edit(&mut s.editor, &press_path, cell)
                .map(|e| e.carets())
                .unwrap_or_default();
            s.editor.multi_text = Gesture {
                field: id.clone(),
                saved,
            };
        } else if s.editor.multi_text.field == id {
            s.editor.multi_text.clear();
        }
        tx.live_only();
    })
    .on_input_selection(move |s: &mut Workspace, _| {
        if s.editor.multi_text.field == select_id && !s.editor.multi_text.saved.is_empty() {
            let saved = s.editor.multi_text.saved.clone();
            if let Some(e) = edit(&mut s.editor, &select_path, cell) {
                let primary = Caret::selection(e.anchor, e.focus);
                e.set_carets(primary, saved);
            }
        }
    })
}
