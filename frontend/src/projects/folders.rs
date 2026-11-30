//! The inbox and project editor use the same project identity as the agent.
use super::*;
use crate::{appearance::kit, shell};
use rune_kit::Dialog;
use rune_theme_opencode::icons as glyph;

impl Projects {
    pub(crate) fn sidebar(&self) -> El {
        let folders = entries(&self.snapshot, "projects");
        let mut list = col().w_full().gap(2.).child(
            row()
                .w_full()
                .center_y()
                .child(shell::section("Projects").grow(1.))
                .child(
                    shell::tool_button("New project", "new-session-folder")
                        .size(36., 36.)
                        .hover_group()
                        .child(
                            rune::icon(&glyph::PLUS, 20.)
                                .color(kit().c.icon_muted)
                                .group_color(kit().c.icon_base),
                        )
                        .disabled(self.busy)
                        .on_press_tx(Projects::begin_create),
                ),
        );
        if folders.is_empty() {
            return list;
        }
        for (id, name) in std::iter::once((None, "All sessions")).chain(
            folders
                .iter()
                .map(|p| (p["id"].as_str(), string(p, "name"))),
        ) {
            let selected = self.snapshot["selected"].as_str() == id;
            let key = id.unwrap_or("all");
            let target = id.map(str::to_owned);
            let folder = shell::inbox_action(&glyph::FOLDER, name, &format!("inbox-folder-{key}"))
                .fill(if selected {
                    kit().c.pressed
                } else {
                    rune::Color::TRANSPARENT
                })
                .grow(1.)
                .shrink()
                .min_w(0.)
                .disabled(self.busy)
                .on_press(move |s: &mut Workspace| {
                    if s.projects.selected() != target {
                        send(s, json!({"action":"projects.select","project":target}));
                    }
                });
            let mut item = row().w_full().gap(4.).center_y().child(folder);
            if let Some(id) = id {
                let id = id.to_owned();
                let name = name.to_owned();
                item = item.child(
                    shell::tool(
                        &glyph::EDIT,
                        &format!("Edit {name}"),
                        &format!("edit-folder-{id}"),
                    )
                    .size(24., 24.)
                    .on_press(move |s: &mut Workspace| {
                        Projects::manage(s);
                        s.projects.editing = Some(id.clone());
                        s.projects.rename = TextEdit::new(&name);
                    }),
                );
            }
            list = list.child(item);
        }
        list
    }
    pub(crate) fn begin_move(s: &mut Workspace, id: &str) {
        s.projects.moving = Some(id.to_owned());
        let request = s.projects.open();
        s.projects_request(request);
    }
    pub(crate) fn move_dialog(&self, s: &Workspace, overlays: &mut Vec<El>) {
        let Some(task) = self
            .moving
            .as_ref()
            .and_then(|id| s.tasks.iter().find(|t| t.id == *id))
        else {
            return;
        };
        let mut options = col().w_full().gap(6.).padding(12.);
        for (target, name) in std::iter::once((None, "Personal tasks")).chain(
            entries(&self.snapshot, "projects")
                .iter()
                .map(|p| (p["id"].as_str(), string(p, "name"))),
        ) {
            let current = task.project.as_deref() == target;
            options = options.child(
                action(
                    self,
                    name,
                    format!("move-folder-{}", target.unwrap_or("personal")),
                    json!({"action":"projects.move_session","task":task.id,"project":target}),
                )
                .disabled(current || self.busy),
            );
        }
        if !self.error.is_empty() {
            options = options.child(label(&self.error).role("alert").wrap());
        }
        Dialog::new("move-session-folder", "Move session to project")
            .width(360.)
            .fit()
            .open(true)
            .on_close(|s: &mut Workspace| s.projects.moving = None)
            .child(
                col()
                    .w_full()
                    .max_h(360.)
                    .scroll(ScrollSpec::default())
                    .child(options),
            )
            .build(kit(), overlays);
    }
}
