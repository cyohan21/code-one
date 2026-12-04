//! Composer commands enter the same routes as their corresponding buttons.
use crate::appearance::kit;
use crate::{Workspace, settings::Page};
use rune::{El, Key, KeyEvent, ScrollSpec, TextEdit, Tx, col, row, text, text_input, tok};

#[derive(Clone, Copy)]
enum Action {
    Settings(Page),
    Projects,
    New,
    Export,
    Import,
    Find,
    Fork,
    Selection,
    Delete,
    Open,
    Terminal,
    Model,
    Agent,
    Tasks,
}
const COMMANDS: &[(&str, Action)] = &[
    ("/new", Action::New),
    ("/import", Action::Import),
    ("/export", Action::Export),
    ("/fork", Action::Fork),
    ("/find", Action::Find),
    ("/open", Action::Open),
    ("/terminal", Action::Terminal),
    ("/model", Action::Model),
    ("/connect", Action::Settings(Page::Connections)),
    ("/agent", Action::Agent),
    ("/automation", Action::Settings(Page::Automations)),
    ("/tasks", Action::Tasks),
    ("/skills", Action::Settings(Page::Skills)),
    ("/projects", Action::Projects),
    ("/usage", Action::Settings(Page::Usage)),
    ("/settings", Action::Settings(Page::General)),
    ("/archive", Action::Settings(Page::Archive)),
];
fn available(s: &Workspace, a: Action) -> bool {
    match a {
        Action::Import => s.connected && !s.importing,
        Action::Export | Action::Find => !s.starting(),
        Action::Fork => s
            .current
            .as_ref()
            .is_some_and(|c| !c.task.parked && c.last_user.is_some()),
        _ => true,
    }
}
pub(super) fn names(s: &Workspace) -> impl Iterator<Item = &'static str> + '_ {
    COMMANDS
        .iter()
        .filter_map(|&(name, action)| available(s, action).then_some(name))
}
pub(super) fn submit(s: &mut Workspace, tx: &mut Tx) {
    super::history::accept(s);
    if s.saved_alternative.is_some() || super::mentions::pending(s) {
        return;
    }
    if (!s.pictures.draft.is_empty() || !s.pasted.items.is_empty())
        && !matches!(s.composer.text.trim(), "/fork" | "/find")
    {
        s.create();
        return;
    }
    let word = s.composer.text.trim();
    let Some(&(_, action)) = COMMANDS.iter().find(|&&(name, _)| name == word) else {
        s.create();
        return;
    };
    if !available(s, action) {
        s.status = "Open a session with a sent message to use this command.".into();
        return;
    }
    s.composer.clear();
    s.cancel_new_send();
    run(s, action, tx);
}
fn run(s: &mut Workspace, action: Action, tx: &mut Tx) {
    s.command_palette = None;
    match action {
        Action::Settings(page) => s.open_settings(page),
        Action::Tasks => s.open_settings(Page::Tasks),
        Action::Projects => crate::projects::Projects::manage(s),
        Action::New => s.navigate(None),
        Action::Find => {
            s.settings = None;
            s.activity = None;
            if s.editor_layout {
                s.show_panel(true);
                s.remember();
            }
            crate::transcript_find::open(s, tx);
        }
        Action::Fork => {
            if let Some(c) = &s.current {
                crate::fork::open(s, c.task.id.clone(), tx);
            }
        }
        Action::Delete => {
            if let Some(id) = s.current.as_ref().map(|c| c.task.id.clone()) {
                crate::session_delete::ask(s, &id, tx);
            }
        }
        Action::Selection => {
            crate::editor::selection::attach(s, tx);
        }
        Action::Import => crate::session_import::pick(s, tx),
        Action::Export => {
            if let Some(c) = s.current.as_ref() {
                crate::session_export::start(s, tx, c.task.id.clone());
            }
        }
        Action::Open => {
            s.settings = None;
            s.activity = None;
            crate::editor::quick_open(s, tx);
        }
        Action::Terminal => {
            s.settings = None;
            s.activity = None;
            s.editor_layout = true;
            if s.narrow_window {
                s.show_panel(false);
            }
            s.terminal_panel = true;
            s.remember();
        }
        Action::Agent | Action::Model => {
            s.settings = None;
            s.activity = None;
            if s.editor_layout {
                s.show_panel(true);
                s.remember();
            }
            if matches!(action, Action::Agent) {
                s.permissions.choose_mode();
            } else {
                s.providers.choose_model();
            }
        }
    }
}

pub(crate) fn shortcut(s: &mut Workspace, event: &KeyEvent, tx: &mut Tx) -> bool {
    if crate::editor::close_shortcut(s, event, tx) {
        return true;
    }
    use crate::settings::shortcuts::Global;
    if s.settings == Some(Page::Shortcuts) && s.shortcuts.record(event) {
        return true;
    }
    if crate::settings::search::shortcut(s, event, tx) {
        return true;
    }
    if !s.editor_layout && crate::transcript_find::shortcut(s, event, tx) {
        return true;
    }
    match s.shortcuts.action(event) {
        Some(Global::Selection) => return crate::editor::selection::attach(s, tx),
        Some(Global::Palette) => {
            s.command_palette = Some((TextEdit::default(), 0));
            tx.focus_when_shown("command-search", true);
        }
        Some(Global::Settings) => s.open_settings(Page::General),
        Some(Global::Open) => run(s, Action::Open, tx),
        Some(Global::New) => run(s, Action::New, tx),
        None => return false,
    }
    true
}

fn matches(s: &Workspace) -> Vec<(&'static str, Action)> {
    let Some((field, _)) = &s.command_palette else {
        return vec![];
    };
    let search = field.text.trim().trim_start_matches('/').to_lowercase();
    let selection = crate::editor::selection::available(s)
        .then_some(("Add selection to chat", Action::Selection));
    selection
        .into_iter()
        .chain(
            s.current
                .as_ref()
                .filter(|c| !c.task.parked)
                .map(|_| ("Delete session…", Action::Delete)),
        )
        .chain(COMMANDS.iter().copied())
        .filter(|(name, action)| {
            name.to_ascii_lowercase().contains(&search) && available(s, *action)
        })
        .collect()
}
pub(crate) fn palette(s: &Workspace, root: El) -> El {
    let Some((field, index)) = &s.command_palette else {
        return root;
    };
    let commands = matches(s);
    let active = (*index).min(commands.len().saturating_sub(1));
    let c = &kit().c;
    let input = text_input(field, tok::type_::BODY)
        .key("command-search")
        .label("Search commands")
        .placeholder("Search commands", c.text_muted)
        .h(36.)
        .w_full()
        .px(8.)
        .color(c.text_base)
        .on_edit(|s: &mut Workspace| &mut s.command_palette.as_mut().unwrap().0)
        .on_input_change(|s: &mut Workspace, _| {
            if let Some((_, index)) = &mut s.command_palette {
                *index = 0;
            }
        })
        .on_input_key(|s: &mut Workspace, ev, tx| {
            let count = matches(s).len();
            let Some((field, i)) = &mut s.command_palette else {
                return false;
            };
            if field.is_composing() {
                return false;
            }
            match ev.key {
                Key::Up => *i = i.saturating_sub(1),
                Key::Down => *i = (*i + 1).min(count.saturating_sub(1)),
                Key::Enter => {
                    let at = *i;
                    if let Some(&(_, action)) = matches(s).get(at) {
                        run(s, action, tx);
                    }
                }
                _ => return false,
            }
            true
        });
    let mut list = col()
        .w_full()
        .max_h(420.)
        .scroll(ScrollSpec::default())
        .gap(2.);
    if commands.is_empty() {
        list = list.child(text("No matching commands").padding(8.).color(c.text_muted));
    }
    for (i, (name, action)) in commands.into_iter().enumerate() {
        list = list.child(
            row()
                .key(format!("command-{name}"))
                .role("button")
                .label(name)
                .focusable(true)
                .h(28.)
                .w_full()
                .px(8.)
                .center_y()
                .radius(5.)
                .hover(c.hover)
                .fill(if i == active {
                    c.pressed
                } else {
                    rune::Color::TRANSPARENT
                })
                .child(text(name).color(c.text_base))
                .on_press_tx(move |s, tx| run(s, action, tx)),
        );
    }
    let mut overlays = vec![];
    rune_kit::Dialog::new("command-palette", "Commands")
        .open(true)
        .width(440.)
        .fit()
        .on_close(|s: &mut Workspace| s.command_palette = None)
        .child(col().w_full().padding(12.).gap(8.).child(input).child(list))
        .build(kit(), &mut overlays);
    root.children(overlays)
}
