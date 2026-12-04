//! Inline explorer naming shares the existing safe file operations.
use super::{Editor, Workspace, join};
use crate::editor::view::{button, file_icon, small, tone};
use rune::{El, Key, TextStyle, col, icon, row, text_input};
use rune_theme_opencode::file_icons;
use serde_json::json;

fn submit(s: &mut Workspace) {
    let Some(form) = &mut s.editor.explorer.form else {
        return;
    };
    if form.ticket.is_some() {
        return;
    }
    let name = form.input.text.trim();
    if name.is_empty() || name.contains(['/', '\\']) || matches!(name, "." | "..") {
        form.error = "Enter a single file or folder name.".into();
        return;
    }
    let target = join(&form.parent, name);
    let op = if form.action == "rename" {
        "move"
    } else {
        form.action
    };
    if op == "move" && !s.editor.pending.is_empty() {
        form.error = "Wait for the current file operation to finish.".into();
        return;
    }
    let source = form.source.clone();
    let req = s
        .editor
        .track(json!({"op":op,"path":source,"target":target}));
    let form = s.editor.explorer.form.as_mut().unwrap();
    form.error.clear();
    form.ticket = req["ticket"].as_str().map(str::to_owned);
    s.editor_request(req);
}

fn input(e: &Editor) -> El {
    let form = e.explorer.form.as_ref().unwrap();
    text_input(&form.input, TextStyle::new(12., 500.).lh(16.))
        .key("explorer-name")
        .label(if form.action == "newFolder" {
            "Folder name"
        } else {
            "File name"
        })
        .placeholder(
            if form.action == "newFolder" {
                "Folder name"
            } else {
                "File name"
            },
            tone("text-text-muted"),
        )
        .single_line()
        .grow(1.)
        .min_w(0.)
        .h(26.)
        .px(4.)
        .color(tone("text-text-base"))
        .fill(tone("background-bg-base"))
        .border(
            1.,
            tone(if form.error.is_empty() {
                "border-border-focus"
            } else {
                "state-fg-danger"
            }),
        )
        .read_only(form.ticket.is_some())
        .reveal_caret_on_focus(true)
        .on_edit(|s: &mut Workspace| &mut s.editor.explorer.form.as_mut().unwrap().input)
        .on_input_change(|s: &mut Workspace, _| {
            if let Some(form) = &mut s.editor.explorer.form {
                form.error.clear();
            }
        })
        .on_key_preview(|s: &mut Workspace, ev, _| match ev.key {
            Key::Escape => {
                if s.editor
                    .explorer
                    .form
                    .as_ref()
                    .is_some_and(|f| f.ticket.is_none())
                {
                    s.editor.explorer.form = None;
                }
                true
            }
            Key::Enter
                if s.editor
                    .explorer
                    .form
                    .as_ref()
                    .is_some_and(|f| !f.input.is_composing()) =>
            {
                submit(s);
                true
            }
            _ => false,
        })
}

fn error(e: &Editor) -> Option<El> {
    let error = &e.explorer.form.as_ref()?.error;
    (!error.is_empty()).then(|| small(error).w_full().wrap().color(tone("state-fg-danger")))
}

pub(in crate::editor) fn inline_form(
    e: &Editor,
    dir: &str,
    depth: usize,
    width: f32,
) -> Option<El> {
    let form = e.explorer.form.as_ref()?;
    if form.action == "rename" || form.parent != dir {
        return None;
    }
    let folder = form.action == "newFolder";
    let indent = (depth as f32 * 12.).min((width - 80.).max(0.));
    let badge = if folder {
        icon(file_icons::folder(&form.input.text, false), 16.).color(tone("icon-icon-base"))
    } else {
        file_icon(&form.input.text)
    };
    Some(
        col()
            .key("explorer-create-row")
            .w_full()
            .gap(3.)
            .pl(indent + if folder { 16. } else { 2. })
            .pr(2.)
            .child(
                row()
                    .w_full()
                    .h(28.)
                    .center()
                    .gap(3.)
                    .child(badge.a11y_hidden())
                    .child(input(e)),
            )
            .children(error(e).map(|error| error.pl(19.))),
    )
}

pub(in crate::editor) fn form(e: &Editor) -> Option<El> {
    let form = e.explorer.form.as_ref()?;
    if form.action != "rename" {
        return None;
    }
    Some(
        col()
            .w_full()
            .gap(4.)
            .padding(8.)
            .child(small("Rename"))
            .child(row().w_full().child(input(e)))
            .children(error(e))
            .child(
                row()
                    .w_full()
                    .center()
                    .gap(4.)
                    .child(
                        button("Rename", "explorer-confirm-name")
                            .disabled(form.ticket.is_some())
                            .on_press(submit),
                    )
                    .child(
                        button("Cancel", "explorer-cancel-name")
                            .disabled(form.ticket.is_some())
                            .on_press(|s: &mut Workspace| s.editor.explorer.form = None),
                    ),
            ),
    )
}
