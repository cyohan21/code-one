//! Copy selected log text without sending an interrupt to the shell.
use super::{Key, KeyEvent, Tx, Workspace};

pub(super) fn changed(s: &mut Workspace, change: &rune::SelectionChange, _: &mut Tx) {
    let Some(tab) = s.terminal.active_mut() else {
        return;
    };
    let selecting = change.selection().is_some();
    if tab.selecting && !selecting {
        tab.viewport += 1;
        tab.revision = None;
    }
    tab.selecting = selecting;
}

pub(super) fn clear(s: &mut Workspace, tx: &mut Tx) {
    tx.clear_text_selection();
    if let Some(tab) = s.terminal.active_mut()
        && tab.selecting
    {
        tab.selecting = false;
        tab.viewport += 1;
        tab.revision = None;
    }
}

pub(super) fn key(s: &mut Workspace, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if matches!(ev.key, Key::Modifier { .. }) {
        return false;
    }
    let letter = match &ev.key {
        Key::Command(c) => Some(c.to_ascii_lowercase()),
        Key::Text(t) if t.len() == 1 => t.chars().next().map(|c| c.to_ascii_lowercase()),
        _ => None,
    };
    let selecting = s.terminal.active_mut().is_some_and(|t| t.selecting);
    if letter == Some('c') && (ev.mods.cmd || ev.mods.ctrl) && !ev.mods.alt {
        if selecting && let Some(selection) = tx.text_selection() {
            tx.copy(selection.text().to_owned());
            // Keep the highlight and its frozen output snapshot for repeated copying.
            return true;
        }
        // Ctrl+Shift+C is Copy even when there is no selection. Ctrl+C remains SIGINT.
        if ev.mods.ctrl && ev.mods.shift {
            return true;
        }
    }
    if (ev.mods.cmd && !ev.mods.ctrl || ev.mods.ctrl && ev.mods.shift)
        && letter == Some('a')
        && !ev.mods.alt
    {
        tx.select_all_text("terminal-screen");
        return true;
    }
    if selecting {
        clear(s, tx);
        if ev.key == Key::Escape {
            return true;
        }
    }
    s.terminal.key(ev)
}
