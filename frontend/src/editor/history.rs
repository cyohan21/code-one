//! Group a burst of edits in one file into a single Rune undo step.
use super::buffer::Buffer;
use rune::{Key, KeyEvent, TextEdit, time::Instant};
use std::time::Duration;

const TYPING_PAUSE: Duration = Duration::from_millis(750);

#[derive(Default)]
pub(super) struct Burst {
    before: Option<TextEdit>,
    last_change: Option<Instant>,
    multiple: bool,
}

impl Buffer {
    /// Called before Rune or an editor command mutates the working copy. Keep
    /// just one starting snapshot per burst. Rune stores the finished step as a delta.
    pub(super) fn editing(&mut self) -> &mut TextEdit {
        if !self.edit.is_composing()
            && self
                .burst
                .last_change
                .is_some_and(|t| t.elapsed() >= TYPING_PAUSE)
        {
            self.finish_burst();
        }
        if self.burst.last_change.is_none() {
            let before = self.burst.before.get_or_insert_with(|| {
                self.edit.break_history_group();
                self.edit.clone()
            });
            // Rune also requests the model after applying an input, just before
            // notifying us of the change. Keep the selection that preceded that edit.
            let moved = (before.anchor, before.focus) != (self.edit.anchor, self.edit.focus)
                || before.has_extra_carets()
                || self.edit.has_extra_carets();
            if moved
                && before.history_len() == self.edit.history_len()
                && before.text == self.edit.text
            {
                copy_selection(&self.edit, before);
            }
        }
        &mut self.edit
    }

    pub(super) fn note_change(&mut self) {
        self.burst.multiple |= self.burst.last_change.replace(Instant::now()).is_some();
    }

    pub(super) fn finish_burst(&mut self) {
        if self.edit.is_composing() {
            return;
        }
        let burst = std::mem::take(&mut self.burst);
        if burst.multiple
            && let Some(mut before) = burst.before
        {
            before.undo_group(|field| {
                field.text.clone_from(&self.edit.text);
                copy_selection(&self.edit, field);
            });
            before.focused = self.edit.focused;
            self.edit = before;
        }
        self.edit.break_history_group();
    }
}

fn copy_selection(from: &TextEdit, to: &mut TextEdit) {
    let carets = from.carets();
    to.set_carets(carets[0], carets[1..].iter().copied());
}

/// Rune uses Command on macOS. Accept physical Control as well in the file editor.
pub(super) fn shortcut(ev: &KeyEvent) -> Option<bool> {
    let m = ev.mods;
    if m.alt || (m.ctrl && m.logo) || !(m.cmd || m.ctrl) {
        return None;
    }
    let letter = match &ev.key {
        Key::Command(c) => c.to_ascii_lowercase(),
        Key::Text(s) if s.len() == 1 => s.as_bytes()[0].to_ascii_lowercase() as char,
        _ => return None,
    };
    match letter {
        'z' => Some(m.shift),
        'y' if !m.shift => Some(true),
        _ => None,
    }
}

/// Notebook code cells own their text history independently of the JSON source buffer.
pub(super) fn cell_key(buffer: &mut Buffer, index: usize, ev: &KeyEvent) -> bool {
    let Some(redo) = shortcut(ev) else {
        return false;
    };
    let Some(book) = buffer.book.as_mut() else {
        return false;
    };
    let Some(field) = book.cells.get_mut(index).filter(|f| !f.is_composing()) else {
        return false;
    };
    if redo {
        field.redo();
    } else {
        field.undo();
    }
    book.completions = None;
    buffer.update_cell(index);
    true
}
