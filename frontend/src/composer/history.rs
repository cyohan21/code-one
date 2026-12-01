//! Browsing changes the displayed edit buffer. The unsent draft continues to autosave
//! independently until the user accepts a preview or types into it.
use crate::Workspace;
use code_one_protocol::tasks::Command;
use rune::{El, Key, KeyEvent, TextEdit, Tx, text, text_input};

#[derive(Default)]
pub(crate) struct History {
    ticket: u64,
    session: Option<String>,
    project: Option<String>,
    folder: Option<(String, usize)>,
    draft: String,
    rows: Vec<String>,
    matches: Vec<usize>,
    at: usize,
    loaded: bool,
    focus_search: bool,
    focus_prompt: bool,
    accept_after_load: bool,
    search: Option<TextEdit>,
    preview: Option<TextEdit>,
    images: Vec<String>,
}
fn project(s: &Workspace) -> Option<String> {
    s.current
        .as_ref()
        .map_or_else(|| s.projects.selected(), |c| c.task.project.clone())
}
fn folder(s: &Workspace) -> Option<(String, usize)> {
    s.editor.grant().map(|(id, n)| (id.to_owned(), n))
}
pub(crate) fn previewing(s: &Workspace) -> bool {
    s.prompt_history.preview.is_some()
}
pub(crate) fn field(s: &Workspace) -> &TextEdit {
    s.prompt_history.preview.as_ref().unwrap_or(&s.composer)
}
pub(super) fn field_mut(s: &mut Workspace) -> &mut TextEdit {
    s.prompt_history.preview.as_mut().unwrap_or(&mut s.composer)
}
pub(super) fn active(s: &Workspace) -> bool {
    s.prompt_history.session.is_some()
}
fn reset(s: &mut Workspace) {
    let ticket = s.prompt_history.ticket;
    s.prompt_history = History {
        ticket,
        ..Default::default()
    };
}
pub(crate) fn accept(s: &mut Workspace) {
    if active(s) {
        if let Some(preview) = s.prompt_history.preview.take() {
            s.pasted.restore(vec![]);
            s.composer = preview;
            s.pictures.draft = std::mem::take(&mut s.prompt_history.images);
        }
        reset(s);
    }
}
fn valid(s: &mut Workspace) -> bool {
    let id = s.compose_id();
    s.settings.is_none()
        && s.navigation.is_none()
        && s.prompt_history.project == project(s)
        && s.prompt_history.folder == folder(s)
        && s.prompt_history.draft == s.wire()
        && s.prompt_history.session.as_deref() == Some(id.as_str())
}
pub(crate) fn tick(s: &mut Workspace, tx: &mut Tx) {
    if std::mem::take(&mut s.prompt_history.focus_prompt) {
        tx.focus("composer", false);
    }
    if !active(s) {
        return;
    }
    if !valid(s) {
        reset(s);
        return;
    }
    if std::mem::take(&mut s.prompt_history.focus_search) {
        tx.focus("prompt-history-search", false);
    }
}
fn show(h: &mut History, at_end: bool) {
    h.preview = h.matches.get(h.at).map(|&i| {
        let (text, ids) = code_one_protocol::images::split(&h.rows[i]);
        h.images = ids;
        let mut edit = TextEdit::new(text);
        edit.focused = h.search.is_none();
        edit.set_caret(if at_end { text.len() } else { 0 });
        edit
    });
}
fn filter(s: &mut Workspace) {
    let h = &mut s.prompt_history;
    let q = h
        .search
        .as_ref()
        .map(|e| e.text.trim().to_lowercase())
        .unwrap_or_default();
    h.matches = h
        .rows
        .iter()
        .enumerate()
        .filter(|(_, v)| q.is_empty() || v.to_lowercase().contains(&q))
        .map(|(i, _)| i)
        .collect();
    h.at = 0;
    show(h, h.search.is_some());
}
fn begin(s: &mut Workspace, search: bool) {
    let ticket = s.prompt_history.ticket.wrapping_add(1);
    let project = project(s);
    s.prompt_history = History {
        ticket,
        session: Some(s.compose_id()),
        project: project.clone(),
        folder: folder(s),
        draft: s.wire().into_owned(),
        search: search.then(TextEdit::default),
        focus_search: search,
        ..Default::default()
    };
    s.send_command(Command::PromptHistory { project, ticket }, false);
}
pub(crate) fn receive(s: &mut Workspace, ticket: u64, result: Result<Vec<String>, String>) {
    if !active(s) || ticket != s.prompt_history.ticket {
        return;
    }
    if !valid(s) {
        reset(s);
        return;
    }
    match result {
        Ok(rows) if !rows.is_empty() || s.prompt_history.search.is_some() => {
            s.prompt_history.rows = rows;
            s.prompt_history.loaded = true;
            filter(s);
            if s.prompt_history.accept_after_load {
                accept(s);
                s.prompt_history.focus_prompt = true;
            }
        }
        Ok(_) => reset(s),
        Err(e) => {
            s.status = e.into();
            reset(s);
        }
    }
}
pub(super) fn key(s: &mut Workspace, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if ev.mods.cmd || ev.mods.ctrl || ev.mods.alt {
        return false;
    }
    if ev.mods.shift && ev.key == Key::Up {
        if s.prompt_history.search.is_none() {
            begin(s, true);
        }
        return true;
    }
    if ev.mods.shift {
        return false;
    }
    let menu = s.prompt_history.search.is_some();
    if active(s) && ev.key == Key::Escape {
        reset(s);
        tx.focus("composer", false);
        return true;
    }
    if menu && matches!(ev.key, Key::Tab | Key::Enter) {
        if !s.prompt_history.loaded {
            s.prompt_history.accept_after_load = true;
            return true;
        }
        accept(s);
        tx.focus("composer", false);
        return true;
    }
    if !matches!(ev.key, Key::Up | Key::Down) {
        return false;
    }
    let edit = field(s);
    if !menu && (edit.anchor != edit.focus || edit.focus != 0 && edit.focus != edit.text.len()) {
        return false;
    }
    if !active(s) {
        if ev.key != Key::Up || !s.wire().is_empty() {
            return false;
        }
        begin(s, false);
        return true;
    }
    let h = &mut s.prompt_history;
    if !h.loaded || h.matches.is_empty() {
        return true;
    }
    if !menu && ev.key == Key::Down && h.at == 0 {
        reset(s);
        return true;
    }
    // The history search displays newest first. Plain Up walks backward in time.
    let older = (ev.key == Key::Up) != menu;
    h.at = if older {
        (h.at + 1).min(h.matches.len() - 1)
    } else {
        h.at.saturating_sub(1)
    };
    show(h, menu || !older);
    true
}
pub(super) fn menu(s: &Workspace) -> Option<El> {
    let h = &s.prompt_history;
    let query = h.search.as_ref()?;
    let p = &super::kit().c;
    let search = text_input(query, super::FONT)
        .key("prompt-history-search")
        .label("Search prompt history")
        .placeholder("Search prompt history", p.text_faint)
        .color(p.text_base)
        .w_full()
        .h(30.)
        .px(8.)
        .on_edit(|s: &mut Workspace| {
            s.prompt_history
                .search
                .as_mut()
                .expect("visible history search")
        })
        .on_input_key(key)
        .on_input_change(|s: &mut Workspace, _| filter(s));
    let mut menu = super::menu("prompt-form", 300.).child(search);
    if h.loaded && h.matches.is_empty() {
        menu = menu.child(
            text("No matching prompts")
                .font(super::FONT)
                .color(p.text_faint),
        );
    }
    for (at, &i) in h
        .matches
        .iter()
        .enumerate()
        .skip(h.at.saturating_sub(6))
        .take(8)
    {
        let (body, ids) = code_one_protocol::images::split(&h.rows[i]);
        let name = if body.is_empty() && !ids.is_empty() {
            "Image attachment"
        } else {
            body
        };
        let label = name
            .chars()
            .take(120)
            .map(|c| if c.is_whitespace() { ' ' } else { c })
            .collect::<String>();
        let mut row =
            super::option(&label, &format!("history-prompt-{at}")).preserve_focus_on_press(true);
        if h.at == at {
            row = row.fill(p.hover);
        }
        menu = menu.child(row.on_press_tx(move |s: &mut Workspace, tx| {
            s.prompt_history.at = at;
            show(&mut s.prompt_history, true);
            accept(s);
            tx.focus("composer", false);
        }));
    }
    Some(menu)
}

pub(crate) fn images(s: &Workspace) -> &[String] {
    if s.prompt_history.preview.is_some() {
        &s.prompt_history.images
    } else {
        &s.pictures.draft
    }
}
