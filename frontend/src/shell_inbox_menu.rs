use crate::{Workspace, appearance::kit};
use code_one_protocol::tasks::{Command, InboxEdit};
use rune::{El, TextEdit, Tx, col, el, row, text_input, tok};
use rune_kit::{Dialog, Menu, MenuItem, context_menu};

pub(super) fn layer(s: &Workspace, root: El) -> El {
    let mut overlays = Vec::new();
    if let Some((id, point)) = &s.session_menu
        && let Some(task) = s.tasks.iter().find(|task| &task.id == id)
    {
        let to_move = id.clone();
        let rename = id.clone();
        let pin = id.clone();
        let read = id.clone();
        let copy = id.clone();
        let copy_title = id.clone();
        let export = id.clone();
        let fork = id.clone();
        let archive = id.clone();
        let delete = id.clone();
        let pinned = task.pinned;
        let unread = task.unread;
        let menu = if let Some(point) = point {
            context_menu("session-menu", el(), Some(*point))
        } else {
            Menu::new("session-menu").open(true)
        };
        let menu = if let Some(project) = &task.project {
            let project = project.clone();
            menu.item(MenuItem::new("Copy project ID").on_select_tx(
                move |s: &mut Workspace, tx: &mut Tx| {
                    tx.copy(&project);
                    s.session_menu = None;
                },
            ))
        } else {
            menu
        };
        menu.item(
            MenuItem::new(if pinned { "Unpin" } else { "Pin" }).on_select(
                move |s: &mut Workspace| {
                    edit(s, &pin, InboxEdit::Pin(!pinned));
                },
            ),
        )
        .item(
            MenuItem::new("Move to project…")
                .key("session-move-folder")
                .on_select(move |s: &mut Workspace| {
                    s.session_menu = None;
                    crate::projects::Projects::begin_move(s, &to_move);
                }),
        )
        .item(
            MenuItem::new("Rename…").on_select_tx(move |s: &mut Workspace, tx: &mut Tx| {
                begin_rename(s, &rename, tx);
            }),
        )
        .item(
            MenuItem::new(if unread {
                "Mark as read"
            } else {
                "Mark as unread"
            })
            .on_select(move |s: &mut Workspace| {
                edit(s, &read, InboxEdit::Unread(!unread));
            }),
        )
        .item(MenuItem::new("Copy session ID").on_select_tx(
            move |s: &mut Workspace, tx: &mut Tx| {
                tx.copy(&copy);
                s.session_menu = None;
            },
        ))
        .item(
            MenuItem::new("Copy title").on_select_tx(move |s: &mut Workspace, tx: &mut Tx| {
                if let Some(task) = s.tasks.iter().find(|task| task.id == copy_title) {
                    tx.copy(&task.title);
                }
                s.session_menu = None;
            }),
        )
        .item(
            MenuItem::new("Fork from message…")
                .disabled(
                    task.parked
                        || s.current
                            .as_ref()
                            .is_some_and(|c| c.task.id == *id && c.last_user.is_none()),
                )
                .on_select_tx(move |s: &mut Workspace, tx| crate::fork::open(s, fork.clone(), tx)),
        )
        .item(MenuItem::new("Export…").disabled(s.exporting).on_select_tx(
            move |s: &mut Workspace, tx: &mut Tx| {
                s.session_menu = None;
                crate::session_export::start(s, tx, export.clone());
            },
        ))
        .item(
            MenuItem::new("Archive").on_select(move |s: &mut Workspace| {
                s.session_menu = None;
                s.archive(archive.clone());
            }),
        )
        .item(
            MenuItem::new("Delete…")
                .key("session-delete-item")
                .disabled(task.parked)
                .on_select_tx(move |s: &mut Workspace, tx| {
                    crate::session_delete::ask(s, &delete, tx)
                }),
        )
        .on_close(|s: &mut Workspace| s.session_menu = None)
        .build(kit(), &mut overlays);
    }
    if s.rename_session.is_some() {
        let field = text_input(&s.session_name, tok::type_::BODY)
            .key("rename-field")
            .label("Session name")
            .w_full()
            .h(36.)
            .padding(8.)
            .fill(kit().c.bg_deep)
            .color(kit().c.text_base)
            .radius(6.)
            .on_edit(|s: &mut Workspace| &mut s.session_name)
            .on_submit(|s: &mut Workspace, _| save_name(s));
        let actions = row()
            .w_full()
            .justify_end()
            .gap(8.)
            .child(
                super::ghost("Cancel", "rename-cancel")
                    .on_press(|s: &mut Workspace| s.rename_session = None),
            )
            .child(
                super::button("Save", "rename-save")
                    .disabled(!valid_name(s))
                    .on_press(save_name),
            );
        Dialog::new("rename-session", "Rename session")
            .width(400.)
            .fit()
            .open(true)
            .on_close(|s: &mut Workspace| s.rename_session = None)
            .child(
                col()
                    .w_full()
                    .padding(16.)
                    .gap(12.)
                    .child(field)
                    .child(actions),
            )
            .build(kit(), &mut overlays);
    }
    s.projects.project_dialog(s, &mut overlays);
    s.projects.move_dialog(s, &mut overlays);
    crate::session_delete::layer(s, &mut overlays);
    root.children(overlays)
}

pub(super) fn begin_rename(s: &mut Workspace, id: &str, tx: &mut Tx) {
    let Some(task) = s.tasks.iter().find(|t| t.id == id) else {
        return;
    };
    s.session_menu = None;
    s.rename_session = Some(task.id.clone());
    s.session_name = TextEdit::new(&task.title);
    s.session_name.set_selection(0, task.title.len());
    tx.focus_when_shown("rename-field", true);
    tx.select_all_text("rename-field");
}

fn edit(s: &mut Workspace, id: &str, edit: InboxEdit) {
    s.session_menu = None;
    s.request(Command::Organize {
        id: id.into(),
        edit,
    });
}

fn valid_name(s: &Workspace) -> bool {
    let name = s.session_name.text.trim();
    !name.is_empty() && name.chars().count() <= 512
}

fn save_name(s: &mut Workspace) {
    if valid_name(s)
        && let Some(id) = s.rename_session.take()
    {
        edit(
            s,
            &id,
            InboxEdit::Rename(s.session_name.text.trim().to_owned()),
        );
    }
}
