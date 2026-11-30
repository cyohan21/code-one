//! Projects settings. The native folder picker runs in the host. This surface sends stable
//! project/folder IDs and cannot grant a filesystem location by typing or pasting a path.
mod dialog;
mod folders;
use crate::Workspace;
use rune::{El, ScrollSpec, TextEdit, col, el, row, text, text_input, tok};
use serde_json::{Value, json};

#[derive(Default)]
pub struct Projects {
    snapshot: Value,
    expanded: Option<String>,
    dialog: Option<dialog::Mode>,
    pending: Vec<(String, String)>,
    name: TextEdit,
    editing: Option<String>,
    choosing: bool,
    pub(crate) moving: Option<String>,
    rename: TextEdit,
    confirm: Option<String>,
    busy: bool,
    error: String,
}
impl Projects {
    pub fn open(&mut self) -> Value {
        self.busy = true;
        self.error.clear();
        json!({"action":"projects.list"})
    }
    pub fn selected(&self) -> Option<String> {
        self.snapshot["selected"].as_str().map(str::to_owned)
    }
    pub fn name_for(&self, id: Option<&str>) -> Option<&str> {
        let id = id?;
        entries(&self.snapshot, "projects")
            .iter()
            .find(|p| p["id"] == id)?
            .get("name")?
            .as_str()
    }
    pub(super) fn selector(&self, project: Option<&str>) -> El {
        let label = self.name_for(project).unwrap_or("Personal tasks");
        let mut picker = col().w_fit().shrink().min_w(0.).child(
            crate::location::trigger("project-selection", "Choose project")
                .child(crate::shell::project_badge(label))
                .child(crate::location::caption(label))
                .child(
                    rune::icon(&rune_theme_opencode::icons::CHEVRON_DOWN, 16.)
                        .color(crate::appearance::kit().c.icon_muted),
                )
                .label("Choose project")
                .on_press(|s: &mut Workspace| s.projects.choosing = !s.projects.choosing),
        );
        if self.choosing {
            let mut menu = crate::composer::menu("project-selection", 240.)
                .max_h(260.)
                .scroll(ScrollSpec::default())
                .role("menu")
                .modal(true, |s: &mut Workspace| s.projects.choosing = false)
                .focus_return("project-selection");
            for (id, name) in std::iter::once((None, "Personal tasks")).chain(
                entries(&self.snapshot, "projects")
                    .iter()
                    .filter_map(|p| Some((Some(p["id"].as_str()?), p["name"].as_str()?))),
            ) {
                let selected = project == id;
                let key = format!("choose-project-{}", id.unwrap_or("personal"));
                let id = id.map(str::to_owned);
                menu = menu.child(
                    crate::composer::option(name, &key)
                        .disabled(selected || self.busy)
                        .on_press(move |s: &mut Workspace| {
                            s.projects.choosing = false;
                            send(s, json!({"action":"projects.select","project":id}));
                        }),
                );
            }
            picker = picker.child(menu.child(
                crate::composer::option("Manage projects…", "manage-projects").on_press(
                    |s: &mut Workspace| {
                        s.projects.choosing = false;
                        Projects::manage(s);
                    },
                ),
            ));
        }
        picker
    }
    pub(super) fn primary_path(&self, project: Option<&str>) -> Option<&str> {
        let id = project?;
        let project = entries(&self.snapshot, "projects")
            .iter()
            .find(|p| p["id"] == id)?;
        let primary = entries(project, "folders").first()?;
        (primary["approved"] == true && primary["enabled"] == true)
            .then(|| primary["path"].as_str())
            .flatten()
    }
    pub fn receive(&mut self, mut reply: Value) {
        self.busy = false;
        if let Some(error) = reply["error"].as_str() {
            self.error = error.into();
            return;
        }
        self.error.clear();
        if reply["action"] == "projects.pick_source" {
            if let (Some(id), Some(path)) = (reply["id"].as_str(), reply["path"].as_str())
                && !self.pending.iter().any(|(_, p)| p == path)
            {
                self.pending.push((id.into(), path.into()));
            }
            return;
        }
        self.confirm = None;
        match reply["action"].as_str() {
            Some("projects.create") => {
                self.name.clear();
                self.dismiss();
            }
            Some("projects.move_session") => self.moving = None,
            Some("projects.delete" | "projects.select") => self.dismiss(),
            _ => {}
        }
        if let Some(id) = &self.editing
            && let Some(p) = entries(&reply, "projects")
                .iter()
                .find(|p| p["id"].as_str() == Some(id))
            && matches!(
                reply["action"].as_str(),
                Some("projects.create" | "projects.rename")
            )
        {
            self.rename = TextEdit::new(string(p, "name"));
        }
        let explicit = matches!(
            reply["action"].as_str(),
            Some("projects.select" | "projects.create")
        );
        let previous = if !self.snapshot.is_null() {
            Some(self.snapshot["selected"].clone())
        } else {
            None
        };
        #[cfg(target_arch = "wasm32")]
        let previous = previous.or_else(|| {
            let raw = web_sys::window()?
                .session_storage()
                .ok()??
                .get_item("workspace.project")
                .ok()??;
            serde_json::from_str(&raw).ok()
        });
        if !explicit && let Some(project) = previous {
            let exists = entries(&reply, "projects")
                .iter()
                .any(|p| p["id"] == project);
            reply["selected"] = if exists { project } else { Value::Null };
        }
        #[cfg(target_arch = "wasm32")]
        if let Some(store) = web_sys::window().and_then(|w| w.session_storage().ok().flatten()) {
            let _ = store.set_item("workspace.project", &reply["selected"].to_string());
        }
        if explicit || self.snapshot.is_null() {
            self.expanded = reply["selected"].as_str().map(str::to_owned);
        } else if self
            .expanded
            .as_deref()
            .is_some_and(|id| !entries(&reply, "projects").iter().any(|p| p["id"] == id))
        {
            self.expanded = None;
        }
        self.snapshot = reply;
    }
    fn view(&self) -> El {
        let mut content = col().w_full().gap(12.).child(
            button("New project", "manage-new-project")
                .disabled(self.busy)
                .on_press_tx(Self::begin_create),
        );
        if self.snapshot.is_null() && self.busy {
            content = content.child(label("Loading…"));
        }
        let current = self.snapshot["selected"].as_str();
        content = content.child(
            card().child(title("Personal tasks")).child(
                button(
                    if current.is_none() {
                        "Selected"
                    } else {
                        "Select personal tasks"
                    },
                    "project-personal",
                )
                .disabled(self.busy || current.is_none())
                .on_press(|s: &mut Workspace| {
                    send(s, json!({"action":"projects.select","project":Value::Null}))
                }),
            ),
        );
        let projects = entries(&self.snapshot, "projects");
        let editing = |p: &&Value| p["id"].as_str() == self.editing.as_deref();
        for p in projects
            .iter()
            .filter(editing)
            .chain(projects.iter().filter(|p| !editing(p)))
        {
            let id = string(p, "id").to_owned();
            let selected = current == Some(&id);
            let mut info = row()
                .w_full()
                .gap(8.)
                .center_y()
                .child(title(string(p, "name")).grow(1.))
                .child(
                    button(
                        if selected { "Selected" } else { "Select" },
                        &format!("project-select-{id}"),
                    )
                    .disabled(self.busy || selected)
                    .on_press({
                        let id = id.clone();
                        move |s: &mut Workspace| {
                            send(s, json!({"action":"projects.select","project":id}))
                        }
                    }),
                );
            let editing = self.editing.as_deref() == Some(&id);
            if !editing {
                let name = string(p, "name").to_owned();
                let project = id.clone();
                info = info.child(
                    button("Edit", &format!("project-edit-{id}"))
                        .disabled(self.busy)
                        .on_press(move |s: &mut Workspace| {
                            s.projects.editing = Some(project.clone());
                            s.projects.rename = TextEdit::new(&name);
                            s.projects.confirm = None;
                        }),
                );
            }
            let n = p["tasks"].as_i64().unwrap_or(0);
            let f = entries(p, "folders").len();
            let item = card().child(info).child(label(format!(
                "{n} {} • {f} {}",
                if n == 1 { "task" } else { "tasks" },
                if f == 1 { "folder" } else { "folders" }
            )));

            content = content.child(item);
        }
        content
    }
    fn details(&self, p: &Value, skills: &[String]) -> El {
        let id = string(p, "id");
        let save_id = id.to_owned();
        let name = row().w_full().center_y().gap(8.)
            .child(input(&self.rename, "project-rename", "Edit project name", "Name", self.busy, |p| &mut p.rename).grow(1.).shrink().min_w(0.))
            .child(button("Save name", &format!("rename-{id}"))
                .disabled(self.busy || self.rename.text.trim().is_empty() || self.rename.text.trim()==string(p,"name"))
                .on_press(move |s: &mut Workspace| send(s,json!({"action":"projects.rename","project":save_id,"name":s.projects.rename.text.trim()}))));
        let mut folders = card().child(
            row()
                .w_full()
                .center_y()
                .gap(8.)
                .child(title("Source folders").grow(1.))
                .child(action(
                    self,
                    "Add folder",
                    format!("project-pick-{id}"),
                    json!({"action":"projects.pick_folder","project":id}),
                )),
        );
        for (i, folder) in entries(p, "folders").iter().enumerate() {
            let fid = string(folder, "id");
            let approved = folder["approved"].as_bool().unwrap_or(false);
            let enabled = folder["enabled"].as_bool().unwrap_or(false);
            let role = if i == 0 {
                "Primary folder"
            } else {
                "Additional folder"
            };
            let status = if !approved {
                "Choose folder to grant access"
            } else if enabled {
                "Access enabled"
            } else {
                "Access disabled"
            };
            let mut controls = row().w_full().flex_wrap().gap(6.);
            if approved {
                controls=controls.child(action(self,if enabled{"Disable"}else{"Enable"},format!("folder-enable-{fid}"),json!({"action":"projects.folder.enable","project":id,"folder":fid,"enabled":!enabled})));
            }
            if i > 0 {
                controls = controls.child(action(
                    self,
                    "Make primary",
                    format!("folder-primary-{fid}"),
                    json!({"action":"projects.folder.primary","project":id,"folder":fid}),
                ));
            }
            controls = controls.child(action(
                self,
                "Remove folder",
                format!("folder-remove-{fid}"),
                json!({"action":"projects.folder.remove","project":id,"folder":fid}),
            ));
            folders = folders.child(
                col()
                    .w_full()
                    .gap(6.)
                    .child(title(string(folder, "path")).w_full().wrap())
                    .child(label(format!("{role} • {status}")))
                    .child(controls),
            );
        }
        let mut inherited = card().child(title("Inherited skills"));
        if skills.is_empty() {
            inherited = inherited.child(
                button("Register a skill", "folder-register-skill").on_press(
                    |s: &mut Workspace| {
                        s.projects.dismiss();
                        s.open_settings(crate::settings::Page::Skills);
                    },
                ),
            );
        }
        for name in skills {
            let attached = entries(p, "skills")
                .iter()
                .any(|v| v.as_str() == Some(name));
            let caption = if attached { "Detach" } else { "Attach" };
            inherited = inherited.child(row().w_full().gap(8.).center_y()
                .child(title(name).grow(1.).shrink().min_w(0.).truncate())
                .child(action(self,caption,format!("folder-skill-{id}-{name}"),json!({"action":"projects.skill","project":id,"name":name,"enabled":!attached}))
                    .label(format!("{caption} {name}"))));
        }
        let target = id.to_owned();
        let new_session = button("New session here", &format!("new-session-in-{id}"))
            .disabled(self.busy)
            .on_press(move |s: &mut Workspace| {
                if s.projects.selected().as_deref() == Some(&target) {
                    s.projects.dismiss();
                    s.navigate(None);
                } else {
                    send(s, json!({"action":"projects.select","project":target}));
                }
            });
        let mut view = col()
            .w_full()
            .gap(14.)
            .child(
                col()
                    .w_full()
                    .gap(6.)
                    .child(title("Project name"))
                    .child(name),
            )
            .child(folders)
            .child(inherited);
        let key = format!("project-delete-{id}");
        let mut footer = row().w_full().center_y().flex_wrap().gap(8.);
        if self.confirm.as_deref() == Some(id) {
            view = view.child(label(
                "Remove this project and its folder grants? Its tasks and files are kept.",
            ));
            footer = footer
                .child(
                    button("Cancel", &format!("{key}-cancel"))
                        .on_press(|s: &mut Workspace| s.projects.confirm = None),
                )
                .child(action(
                    self,
                    "Remove project",
                    format!("{key}-confirm"),
                    json!({"action":"projects.delete","project":id}),
                ));
        } else {
            footer = footer
                .child(
                    crate::shell::ghost("Remove project", &key)
                        .disabled(self.busy)
                        .on_press({
                            let id = id.to_owned();
                            move |s: &mut Workspace| s.projects.confirm = Some(id.clone())
                        }),
                )
                .child(el().grow(1.))
                .child(new_session)
                .child(
                    crate::shell::button("Done", &format!("project-done-{id}"))
                        .disabled(self.busy)
                        .on_press(|s: &mut Workspace| {
                            s.projects.dismiss();
                        }),
                );
        }
        view.child(footer)
    }
}
fn send(s: &mut Workspace, q: Value) {
    if !s.projects.busy {
        if matches!(
            q["action"].as_str(),
            Some("projects.select" | "projects.create")
        ) && s.current.is_none()
            && s.draft_dirty()
        {
            s.compose_id();
        }
        s.projects.busy = true;
        s.projects.error.clear();
        s.projects_request(q);
    }
}
fn action(s: &Projects, caption: &str, key: String, q: Value) -> El {
    button(caption, &key)
        .disabled(s.busy)
        .on_press(move |s: &mut Workspace| send(s, q.clone()))
}
fn button(caption: &str, key: &str) -> El {
    let p = crate::appearance::palette();
    el().key(key)
        .label(caption)
        .role("button")
        .focusable(true)
        .w_fit()
        .center()
        .h(32.)
        .px(10.)
        .radius(6.)
        .fill(p.control_off)
        .child(
            text(caption.to_owned())
                .font(tok::type_::LABEL)
                .color(p.text),
        )
}
fn title(s: &str) -> El {
    text(s.to_owned())
        .font(tok::type_::BODY)
        .color(crate::appearance::palette().text)
}
fn label(s: impl Into<String>) -> El {
    text(s.into())
        .font(tok::type_::LABEL)
        .color(crate::appearance::palette().text_secondary)
}
fn card() -> El {
    col()
        .w_full()
        .gap(12.)
        .padding(16.)
        .radius(8.)
        .fill(crate::appearance::palette().card)
}
fn input(
    v: &TextEdit,
    key: &str,
    caption: &str,
    hint: &str,
    busy: bool,
    get: fn(&mut Projects) -> &mut TextEdit,
) -> El {
    let p = crate::appearance::palette();
    text_input(v, tok::type_::BODY)
        .key(key)
        .label(caption)
        .placeholder(hint, p.text_secondary)
        .w_full()
        .h(36.)
        .px(10.)
        .py(8.)
        .fill(p.control_off)
        .radius(5.)
        .color(p.text)
        .disabled(busy)
        .on_edit(move |s: &mut Workspace| get(&mut s.projects))
}
fn entries<'a>(v: &'a Value, key: &str) -> &'a [Value] {
    v[key].as_array().map(Vec::as_slice).unwrap_or_default()
}
fn string<'a>(v: &'a Value, key: &str) -> &'a str {
    v[key].as_str().unwrap_or_default()
}
