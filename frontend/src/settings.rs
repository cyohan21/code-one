use super::{Workspace, shell::button};
use code_one_protocol::tasks::Command;
use rune::{Cx, El, ScrollSpec, col, row, text, tok};

#[derive(Clone, Copy, PartialEq)]
pub enum Page {
    General,
    About,
    Editor,
    Projects,
    Usage,
    Connections,
    Skills,
    Automations,
    Archive,
}
impl Workspace {
    pub fn open_settings(&mut self, page: Page) {
        self.settings = Some(page);
        self.confirm_delete = None;
        self.management.set_project(
            self.current
                .as_ref()
                .and_then(|c| c.project.clone())
                .or_else(|| self.projects.selected()),
        );
        match page {
            Page::Skills => {
                let req = self.management.open_skills();
                self.management_request(req);
            }
            Page::Automations => {
                let req = self.management.open_automations();
                self.management_request(req);
            }
            Page::Archive => self.request(Command::List { archived: true }),
            Page::Connections => {
                let req = self.providers.connections_refresh();
                self.providers_request(req);
            }
            Page::Usage => {
                let req = self.providers.refresh();
                self.providers_request(req);
            }
            Page::Projects => {
                let req = self.projects.open();
                self.projects_request(req);
            }
            Page::General | Page::Editor | Page::About => {}
        }
    }
}
pub fn view(s: &Workspace, cx: &mut Cx<Workspace>) -> El {
    let p = tok::theme(true);
    let mut nav = col()
        .w(186.)
        .h_full()
        .gap(6.)
        .padding(12.)
        .fill(p.card)
        .child(button("Back", "back").on_press(|s: &mut Workspace| s.settings = None));
    for (label, page) in [
        ("General", Page::General),
        ("Editor", Page::Editor),
        ("Providers", Page::Connections),
        ("Usage", Page::Usage),
        ("Skills", Page::Skills),
        ("Projects", Page::Projects),
        ("Automations", Page::Automations),
        ("Archived sessions", Page::Archive),
        ("About", Page::About),
    ] {
        nav = nav
            .child(button(label, label).on_press(move |s: &mut Workspace| s.open_settings(page)));
    }
    let body = match s.settings {
        Some(Page::Editor) => s.editor.settings(cx),
        Some(Page::Skills) => s.management.view(cx),
        Some(Page::Automations) => col()
            .w_full()
            .h_full()
            .child(s.providers.chat_picker())
            .child(s.management.view(cx)),
        Some(Page::Projects) => s.projects.view(cx),
        Some(Page::Connections) => s.providers.connections_view(cx),
        Some(Page::Usage) => s.providers.view(cx),
        Some(Page::Archive) => archive(s),
        Some(Page::About) => col()
            .padding(20.)
            .gap(8.)
            .child(text("Code: One").font(tok::type_::TITLE).color(p.text))
            .child(
                text(format!("Version {} · by Openly", env!("CARGO_PKG_VERSION")))
                    .color(p.text_secondary),
            )
            .child(text("Built with Rune").color(p.text_secondary)),
        _ => col()
            .gap(14.)
            .padding(18.)
            .child(
                text("Interface layout")
                    .font(tok::type_::TITLE)
                    .color(p.text),
            )
            .child(
                button(
                    if s.editor_layout { "Editor" } else { "Agent" },
                    "setting-layout",
                )
                .on_press(|s: &mut Workspace| {
                    s.editor_layout = !s.editor_layout;
                    s.remember();
                }),
            ),
    };
    #[cfg(not(target_arch = "wasm32"))]
    let body = if s.settings == Some(Page::General) {
        let body = body.child(
            button("Open browser preview", "open-browser-preview").on_press(|s: &mut Workspace| {
                let Some((sender, wake)) = s.sender.clone().zip(s.wake.clone()) else {
                    return;
                };
                std::thread::spawn(move || {
                    if let Err(e) = crate::native::open_preview() {
                        let _ = sender.send(crate::Event::PreviewError(e.to_string()));
                        wake();
                    }
                });
            }),
        );
        if s.status.is_empty() {
            body
        } else {
            body.child(text(s.status.clone()).color(p.text_secondary))
        }
    } else {
        body
    };
    row()
        .w_full()
        .h_full()
        .fill(p.bg)
        .child(nav)
        .child(col().grow(1.).shrink().h_full().child(body))
}
fn archive(s: &Workspace) -> El {
    let p = tok::theme(true);
    let mut list = col()
        .padding(16.)
        .w_full()
        .gap(8.)
        .scroll(ScrollSpec::default())
        .child(
            text("Archived sessions")
                .font(tok::type_::TITLE)
                .color(p.text),
        );
    if s.archived.is_empty() {
        return list.child(text("No archived sessions").color(p.text_secondary));
    }
    if let Some(target) = s.confirm_delete.clone() {
        return list
            .child(text("Permanently delete the selected archived history?").color(p.text))
            .child(
                button("Cancel", "cancel-delete")
                    .on_press(|s: &mut Workspace| s.confirm_delete = None),
            )
            .child(button("Delete permanently", "confirm-delete").on_press(
                move |s: &mut Workspace| s.request(Command::DeleteArchived { id: target.clone() }),
            ));
    }
    list = list.child(
        row()
            .gap(8.)
            .child(
                button("Restore all", "restore-all")
                    .on_press(|s: &mut Workspace| s.request(Command::RestoreArchive { id: None })),
            )
            .child(
                button("Delete all", "delete-all")
                    .on_press(|s: &mut Workspace| s.confirm_delete = Some(None)),
            ),
    );
    for task in &s.archived {
        let restore = task.id.clone();
        let delete = task.id.clone();
        list = list.child(
            row()
                .w_full()
                .gap(8.)
                .child(text(task.title.clone()).color(p.text).grow(1.))
                .child(button("Restore", &format!("restore-{restore}")).on_press(
                    move |s: &mut Workspace| {
                        s.request(Command::RestoreArchive {
                            id: Some(restore.clone()),
                        })
                    },
                ))
                .child(button("Delete", &format!("delete-{delete}")).on_press(
                    move |s: &mut Workspace| s.confirm_delete = Some(Some(delete.clone())),
                )),
        );
    }
    list
}
