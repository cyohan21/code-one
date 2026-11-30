pub(crate) mod search;
pub(crate) mod shortcuts;
use super::{Workspace, shell::button};
use crate::appearance::kit;
use code_one_protocol::tasks::Command;
use rune::{Cx, El, ScrollSpec, TextStyle, col, el, icon, row, text, text_input, tok};
use rune_theme_opencode::icons as glyph;

#[derive(Clone, Copy, PartialEq)]
pub enum Page {
    General,
    Appearance,
    Shortcuts,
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
        self.shortcuts.leave_page();
        self.settings = Some(page);
        self.appearance.dismiss();
        self.settings_filter.clear();
        self.settings_menu = false;
        self.inbox_drawer = false;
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
            Page::General | Page::Appearance | Page::Shortcuts | Page::Editor | Page::About => {}
        }
    }
}
const PAGES: &[(&str, Page, &rune::Icon)] = &[
    ("Preferences", Page::General, &glyph::SLIDERS),
    ("Editor", Page::Editor, &glyph::SLIDERS),
    ("Appearance", Page::Appearance, &glyph::SLIDERS),
    ("Shortcuts", Page::Shortcuts, &glyph::KEYBOARD),
    ("Archived sessions", Page::Archive, &glyph::ARCHIVE),
    ("Providers", Page::Connections, &glyph::SERVER),
    ("Usage", Page::Usage, &glyph::INFO),
    ("Skills", Page::Skills, &glyph::CODE_LINES),
    ("Projects", Page::Projects, &glyph::FOLDER),
    ("Automations", Page::Automations, &glyph::TERMINAL),
    ("About", Page::About, &glyph::INFO),
];
pub fn view(s: &Workspace, cx: &mut Cx<Workspace>) -> El {
    let p = crate::appearance::palette();
    let page = s.settings.unwrap_or(Page::General);

    let current = PAGES.iter().find(|(_, p, _)| *p == page).unwrap().0;
    let back = nav_button("Back to app", "back", &glyph::ARROW_LEFT, false)
        .self_start()
        .pr(6.)
        .on_press(|s: &mut Workspace| s.settings = None);
    let search = row()
        .key("settings-search-row")
        .on_press_tx(|_: &mut Workspace, tx| tx.focus("settings-search", false))
        .w_full()
        .h(28.)
        .center_y()
        .gap(8.)
        .px(8.)
        .child(icon(&glyph::MAGNIFYING_GLASS, 14.).color(kit().c.icon_faint))
        .child(
            text_input(&s.settings_filter, TextStyle::new(13., 440.).lh(16.))
                .key("settings-search")
                .label("Search settings")
                .placeholder("Search", kit().c.text_faint)
                .color(p.text)
                .grow(1.)
                .shrink()
                .min_w(0.)
                .on_edit(|s: &mut Workspace| &mut s.settings_filter)
                .on_input_key(search::key)
                .on_focus_change(|s: &mut Workspace, focused, _| {
                    if focused {
                        s.shortcuts.cancel_recording();
                    }
                }),
        );
    let mut list = col().w_full().gap(4.);
    let query = s.settings_filter.text.trim().to_lowercase();
    let mut found = false;
    for search::Entry(destination, label, key, _) in search::entries(&query) {
        found = true;
        list = list.child(
            nav_button(
                label,
                &format!("search-{key}"),
                &glyph::MAGNIFYING_GLASS,
                false,
            )
            .on_press_tx(move |s: &mut Workspace, tx| {
                search::reveal(s, destination, Some(key), tx)
            }),
        );
    }
    for &(label, destination, glyph) in PAGES {
        if !label.to_lowercase().contains(&query)
            && !(destination == Page::Shortcuts
                && "keyboard shortcuts keybindings".contains(&query))
            && !(destination == Page::General && "general interface layout".contains(&query))
        {
            continue;
        }
        found = true;
        list = list.child(
            nav_button(label, label, glyph, page == destination)
                .on_press_tx(move |s: &mut Workspace, tx| search::reveal(s, destination, None, tx)),
        );
    }
    if !found {
        list = list.child(
            text("No matching settings")
                .padding(8.)
                .color(p.text_secondary),
        );
    }
    let nav = |list: El, search| {
        col()
            .w(232.)
            .gap(16.)
            .pt(50.)
            .pl(24.)
            .pr(8.)
            .child(back)
            .child(el().h(12.))
            .child(search)
            .child(list.pr(16.))
            .scroll(ScrollSpec::default())
    };
    let mut overlays = Vec::new();
    let body = match s.settings {
        Some(Page::Shortcuts) => shortcuts::view(s),
        Some(Page::Appearance) => s.appearance.view(&mut overlays),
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
            .gap(8.)
            .child(
                text("Preferences")
                    .font(TextStyle::new(16., 600.).lh(20.))
                    .color(p.text),
            )
            .child(
                text("Customize preferences and theme and default behavior")
                    .color(p.text_secondary),
            )
            .child(el().h(20.))
            .child(
                text("General")
                    .font(TextStyle::new(13., 530.).lh(20.))
                    .color(p.text),
            )
            .child(
                row()
                    .w_full()
                    .center_y()
                    .padding(16.)
                    .gap(10.)
                    .radius(8.)
                    .fill(kit().c.layer_01)
                    .child(
                        col()
                            .grow(1.)
                            .shrink()
                            .min_w(0.)
                            .gap(4.)
                            .child(text("Interface layout").color(p.text))
                            .child(
                                text("Switch between the agent conversation and the file editor.")
                                    .color(p.text_secondary),
                            ),
                    )
                    .child(
                        super::shell::ghost(
                            if s.editor_layout { "Editor" } else { "Agent" },
                            "setting-layout",
                        )
                        .on_press(|s: &mut Workspace| {
                            s.editor_layout = !s.editor_layout;
                            s.remember();
                        }),
                    ),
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
    let content = if s.compact_settings {
        let mut compact = col().w_full().h_full().padding(12.).gap(8.).child(
            row()
                .w_full()
                .center_y()
                .child(
                    nav_button("Back to app", "back", &glyph::ARROW_LEFT, false)
                        .on_press(|s: &mut Workspace| s.settings = None),
                )
                .child(el().grow(1.))
                .child(
                    super::shell::ghost(current, "settings-menu")
                        .on_press(|s: &mut Workspace| s.settings_menu = !s.settings_menu),
                ),
        );
        if s.settings_menu {
            compact = compact
                .child(search)
                .child(list.max_h(240.).scroll(ScrollSpec::default()));
        }
        compact.child(col().grow(1.).min_h(0.).w_full().child(body))
    } else {
        row()
            .w_full()
            .h_full()
            .px(16.)
            .gap(20.)
            .justify_center()
            .child(nav(list, search))
            .child(
                col()
                    .grow(1.)
                    .min_w(0.)
                    .shrink()
                    .max_w(728.)
                    .h_full()
                    .pt(48.)
                    .pr(12.)
                    .child(body),
            )
    };
    content
        .children(overlays)
        .fill(p.bg)
        .on_layout_tx(|s: &mut Workspace, r, tx| {
            let compact = r[2] < 800.;
            if s.compact_settings != compact {
                s.compact_settings = compact;
                s.settings_menu = false;
            } else {
                tx.live_only();
            }
        })
}

fn nav_button(label: &str, key: &str, glyph: &'static rune::Icon, selected: bool) -> El {
    let c = &kit().c;
    row()
        .key(key)
        .role("button")
        .label(label)
        .focusable(true)
        .h(28.)
        .px(8.)
        .gap(8.)
        .center_y()
        .radius(6.)
        .hover(c.hover)
        .press(c.pressed)
        .fill(if selected {
            c.pressed
        } else {
            rune::Color::TRANSPARENT
        })
        .child(icon(glyph, 14.).color(c.icon_muted))
        .child(
            text(label)
                .font(TextStyle::new(13., if selected { 530. } else { 440. }).lh(16.))
                .color(if selected { c.text_base } else { c.text_muted }),
        )
}
fn archive(s: &Workspace) -> El {
    let p = crate::appearance::palette();
    let mut list = col().padding(16.).w_full().h_full().gap(8.).child(
        row()
            .w_full()
            .center_y()
            .gap(8.)
            .child(
                text("Archived sessions")
                    .grow(1.)
                    .font(tok::type_::TITLE)
                    .color(p.text),
            )
            .child(
                super::shell::ghost("Refresh", "refresh-archive")
                    .on_press(|s: &mut Workspace| s.request(Command::List { archived: true })),
            ),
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
    let entries = col()
        .key("archive-entries")
        .w_full()
        .gap(4.)
        .growth(rune::GrowthSpec::default())
        .virtual_rows(
            s.archived.len(),
            36.,
            |s: &Workspace, i| {
                s.archived
                    .get(i)
                    .map(|t| t.id.clone())
                    .unwrap_or_default()
                    .into()
            },
            |s: &Workspace, i| {
                let Some(task) = s.archived.get(i) else {
                    return el();
                };
                let restore = task.id.clone();
                let delete = task.id.clone();
                row()
                    .w_full()
                    .h(36.)
                    .center_y()
                    .gap(8.)
                    .child(
                        text(task.title.clone())
                            .color(crate::appearance::palette().text)
                            .grow(1.)
                            .shrink()
                            .min_w(0.)
                            .truncate(),
                    )
                    .child(button("Restore", &format!("restore-{restore}")).on_press(
                        move |s: &mut Workspace| {
                            s.request(Command::RestoreArchive {
                                id: Some(restore.clone()),
                            })
                        },
                    ))
                    .child(button("Delete", &format!("delete-{delete}")).on_press(
                        move |s: &mut Workspace| s.confirm_delete = Some(Some(delete.clone())),
                    ))
            },
        );
    list.child(
        col()
            .grow(1.)
            .min_h(0.)
            .w_full()
            .scroll(ScrollSpec::default())
            .child(entries),
    )
}
