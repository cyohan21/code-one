//! File shortcuts bubble from the explorer, toolbar and find fields as well as source text.
use super::{Workspace, find, save, save_copy};
use rune::{Key, KeyEvent, Tx};

pub(super) fn shortcut(s: &mut Workspace, path: &str, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if ev.mods.alt || !(ev.mods.cmd || ev.mods.ctrl) {
        return false;
    }
    let letter = match &ev.key {
        Key::Command(c) => c.to_ascii_lowercase(),
        Key::Text(t) if t.len() == 1 => t.as_bytes()[0].to_ascii_lowercase() as char,
        _ => return false,
    };
    match letter {
        'f' if !ev.mods.shift => {
            let Some(buffer) = s.editor.files.get_mut(path).filter(|b| b.image.is_none()) else {
                return false;
            };
            find::open(buffer, tx);
            s.editor.explorer.comparison = None;
            true
        }
        's' => {
            if ev.mods.shift {
                save_copy::choose(s, path, tx);
            } else {
                save(s, path);
            }
            true
        }
        _ => false,
    }
}
