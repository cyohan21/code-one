use super::*;
use crate::{appearance::kit, shell};
use rune::{Tx, icon};
use rune_kit::Dialog;
use rune_theme_opencode::icons as glyph;

#[derive(Clone, Copy)]
pub(super) enum Mode {
    Create,
    Manage,
}

pub(super) enum AfterTitle {
    Close,
    NewSession,
    RegisterSkill,
}

impl Projects {
    pub(super) fn edit(&mut self, id: &str, name: &str, tx: &mut Tx) {
        self.editing = Some(id.to_owned());
        self.rename = TextEdit::new(name);
        self.saved_title = name.to_owned();
        self.attempted_title = None;
        self.after_title = None;
        self.confirm = None;
        tx.focus_when_shown("project-rename", true);
    }

    pub(super) fn finish_title(s: &mut Workspace, after: AfterTitle) {
        if !s.projects.busy {
            s.projects.attempted_title = None; // Allow an explicit retry after a failed write.
        }
        s.projects.after_title = Some(after);
        Self::save_title(s);
    }

    pub(crate) fn save_title(s: &mut Workspace) -> bool {
        let p = &mut s.projects;
        let Some(id) = p.editing.as_deref() else {
            return false;
        };
        if p.busy {
            return false;
        }
        let title = p.rename.text.trim();
        if title.is_empty() || title.len() > 256 {
            if p.after_title.take().is_some() {
                p.error = "Enter a project name of up to 256 bytes.".into();
                return true;
            }
            return false;
        }
        if title != p.saved_title {
            if p.attempted_title.as_deref() == Some(title) {
                return false;
            }
            let request = json!({"action":"projects.rename","project":id,"name":title});
            p.attempted_title = Some(title.to_owned());
            send(s, request);
            return true;
        }
        let Some(after) = p.after_title.take() else {
            return false;
        };
        let id = id.to_owned();
        p.dismiss();
        match after {
            AfterTitle::Close => {}
            AfterTitle::RegisterSkill => s.open_settings(crate::settings::Page::Skills),
            AfterTitle::NewSession if s.projects.selected().as_deref() == Some(&id) => {
                s.navigate(None)
            }
            AfterTitle::NewSession => send(s, json!({"action":"projects.select","project":id})),
        }
        true
    }

    pub(super) fn dismiss(&mut self) {
        self.dialog = None;
        self.name.clear();
        self.pending.clear();
        self.editing = None;
        self.attempted_title = None;
        self.after_title = None;
        self.confirm = None;
        self.error.clear();
    }

    pub(crate) fn manage(s: &mut Workspace) {
        s.projects.dismiss();
        s.projects.dialog = Some(Mode::Manage);
        let request = s.projects.open();
        s.projects_request(request);
    }

    pub(super) fn begin_create(s: &mut Workspace, tx: &mut Tx) {
        s.projects.dismiss();
        s.projects.dialog = Some(Mode::Create);
        tx.focus_when_shown("project-name", true);
    }

    fn create(s: &mut Workspace) {
        if !s.projects.name.text.trim().is_empty() {
            let sources: Vec<_> = s.projects.pending.iter().map(|(id, _)| id).collect();
            let request = json!({"action":"projects.create","name":s.projects.name.text.trim(),"sources":sources});
            send(s, request);
        }
    }

    fn create_form(&self) -> El {
        let mut sources = col()
            .w_full()
            .gap(6.)
            .padding(12.)
            .radius(8.)
            .fill(kit().c.layer_02);
        for (id, path) in &self.pending {
            let id = id.clone();
            sources = sources.child(
                row()
                    .w_full()
                    .gap(8.)
                    .center_y()
                    .child(icon(&glyph::FOLDER, 16.).color(kit().c.icon_muted))
                    .child(
                        label(path)
                            .grow(1.)
                            .shrink()
                            .min_w(0.)
                            .truncate()
                            .help(path),
                    )
                    .child(
                        shell::tool(
                            kit().glyph.close,
                            &format!("Remove {path}"),
                            &format!("remove-{id}"),
                        )
                        .disabled(self.busy)
                        .on_press(move |s: &mut Workspace| {
                            s.projects.pending.retain(|(key, _)| key != &id)
                        }),
                    ),
            );
        }
        sources = sources.child(
            col()
                .w_full()
                .padding(10.)
                .gap(8.)
                .center()
                .child(label("Add a folder on this computer"))
                .child(
                    shell::ghost("Add folder", "project-add-source")
                        .disabled(self.busy)
                        .on_press(|s: &mut Workspace| {
                            send(s, json!({"action":"projects.pick_source"}))
                        }),
                ),
        );
        col()
            .w_full()
            .gap(14.)
            .child(
                row()
                    .w_full()
                    .center_y()
                    .px(10.)
                    .gap(6.)
                    .radius(7.)
                    .fill(crate::appearance::palette().control_off)
                    .child(icon(&glyph::FOLDER, 16.).color(kit().c.icon_muted))
                    .child(
                        input(
                            &self.name,
                            "project-name",
                            "Project name",
                            "Project name",
                            self.busy,
                            |p| &mut p.name,
                        )
                        .grow(1.)
                        .shrink()
                        .min_w(0.)
                        .on_submit(|s: &mut Workspace, _| Self::create(s)),
                    ),
            )
            .child(
                col()
                    .w_full()
                    .gap(6.)
                    .child(title("Source folders"))
                    .child(sources),
            )
            .child(
                row()
                    .w_full()
                    .gap(8.)
                    .justify_end()
                    .child(
                        shell::ghost("Cancel", "project-cancel")
                            .disabled(self.busy)
                            .on_press(|s: &mut Workspace| s.projects.dismiss()),
                    )
                    .child(
                        shell::button("Create project", "project-create")
                            .disabled(self.busy || self.name.text.trim().is_empty())
                            .on_press(Self::create),
                    ),
            )
    }

    pub(crate) fn project_dialog(&self, s: &Workspace, overlays: &mut Vec<El>) {
        let Some(mode) = self.dialog else { return };
        let (caption, content) = match mode {
            Mode::Create => ("Create project", self.create_form()),
            Mode::Manage => match entries(&self.snapshot, "projects")
                .iter()
                .find(|p| p["id"].as_str() == self.editing.as_deref())
            {
                Some(project) => ("Edit project", self.details(project, &s.skill_names)),
                None => ("Projects", self.view()),
            },
        };
        let mut body = col()
            .w_full()
            .shrink()
            .min_h(0.)
            .max_h(520.)
            .scroll(ScrollSpec::default())
            .padding(16.)
            .gap(8.)
            .child(content);
        if !self.error.is_empty() {
            body = body.child(label(&self.error).role("alert").wrap());
        }
        Dialog::new("project-popup", caption)
            .width(520.)
            .fit()
            .open(true)
            .close_disabled(self.busy && self.editing.is_none())
            .on_close(|s: &mut Workspace| {
                let title = s.projects.rename.text.trim();
                if s.projects.editing.is_some() && !title.is_empty() && title.len() <= 256 {
                    Self::finish_title(s, AfterTitle::Close);
                } else {
                    s.projects.dismiss();
                }
            })
            .child(body)
            .build(kit(), overlays);
    }
}
