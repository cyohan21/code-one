//! Search across the settings controls that the current application exposes.
use super::{Page, Workspace};
use rune::{Key, KeyEvent, Tx};

#[derive(Clone, Copy)]
pub(super) struct Entry(
    pub Page,
    pub &'static str,
    pub &'static str,
    pub(super) &'static str,
);
use Page::*;
const ENTRIES: &[Entry] = &[
    Entry(
        General,
        "Interface layout",
        "code-one-layout-choice-trigger",
        "agent editor appearance",
    ),
    Entry(
        Appearance,
        "Color scheme",
        "color-scheme-trigger",
        "dark light theme system",
    ),
    Entry(
        Appearance,
        "Reduce motion",
        "reduce-motion-trigger",
        "animation accessibility",
    ),
    Entry(
        Editor,
        "Inline suggestions",
        "editor-inline-models",
        "completion autocomplete ollama model",
    ),
    Entry(
        Projects,
        "Create session folder",
        "project-name",
        "new directory folder project",
    ),
    Entry(Skills, "Register skill", "skill-name", "add save path"),
    Entry(
        Automations,
        "New automation",
        "schedule-new",
        "schedule cron recurring",
    ),
    Entry(
        Usage,
        "Refresh usage",
        "refresh-usage",
        "quota limits reset subscription",
    ),
    Entry(
        Connections,
        "Provider connections",
        "provider-connections-refresh",
        "connect login models",
    ),
    Entry(Archive, "Restore all", "restore-all", "archived sessions"),
];

pub(super) fn entries(query: &str) -> impl Iterator<Item = Entry> + '_ {
    ENTRIES
        .iter()
        .copied()
        .filter(move |Entry(_, title, _, words)| {
            let label = title.to_lowercase();
            !query.is_empty()
                && query
                    .split_whitespace()
                    .all(|word| label.contains(word) || words.contains(word))
        })
}

pub(super) fn reveal(s: &mut Workspace, page: Page, target: Option<&str>, tx: &mut Tx) {
    let query = std::mem::take(&mut s.settings_filter);
    s.open_settings(page);
    s.settings_filter = query;
    if let Some(key) = target {
        tx.scroll_center(key);
        tx.focus_when_shown(key, true);
    }
}

pub(crate) fn shortcut(s: &mut Workspace, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if s.settings.is_none() || s.command_palette.is_some() || s.confirm_delete.is_some() {
        return false;
    }
    if ev.is_command('f') && !ev.mods.shift && !ev.mods.alt {
        if s.compact_settings {
            s.settings_menu = true;
        }
        tx.focus_when_shown("settings-search", true);
        tx.select_all_text("settings-search");
        return true;
    }
    false
}

pub(super) fn key(s: &mut Workspace, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if ev.key == Key::Escape {
        if s.settings_filter.text.is_empty() {
            s.settings = None;
        } else {
            s.settings_filter.clear();
        }
        return true;
    }
    if ev.key == Key::Enter {
        let query = s.settings_filter.text.trim().to_lowercase();
        if let Some(Entry(page, _, key, _)) = entries(&query).next() {
            reveal(s, page, Some(key), tx);
            return true;
        }
        if !query.is_empty()
            && let Some((_, page, _)) = super::PAGES
                .iter()
                .find(|(title, _, _)| title.to_lowercase().contains(&query))
        {
            reveal(s, *page, None, tx);
            return true;
        }
    }
    false
}
