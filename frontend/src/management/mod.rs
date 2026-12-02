//! Rune settings surfaces. The host supplies the selected project key, queues returned requests
//! through its authenticated command transport and forwards replies or {"error": "..."}.
mod schedules;
mod skill_library;
mod tasks;

use crate::Workspace;
use rune::{El, TextEdit, col, el, row, text, text_input, tok};
use serde_json::{Value, json};

#[derive(Clone)]
struct FocusApp {
    id: String,
    name: String,
}

#[derive(Default, PartialEq)]
enum TaskTab {
    #[default]
    Lists,
    Focus,
}

#[derive(Default, PartialEq)]
enum Page {
    #[default]
    Skills,
    Automations,
    Tasks,
}
#[derive(Default)]
pub struct Management {
    page: Page,
    project: Option<String>,
    snapshot: Value,
    busy: bool,
    error: String,
    confirm: Option<String>,
    name: TextEdit,
    path: TextEdit,
    schedule: schedules::Form,
    before: Option<i64>,
    result: Value,
    task_list_name: TextEdit,
    task_title: TextEdit,
    task_list: String,
    task_repeat: String,
    task_domains: Vec<String>,
    task_domain_input: TextEdit,
    task_apps: Vec<FocusApp>,
    task_tab: TaskTab,
}

impl Management {
    /// Call before opening a page, with the persistent id of the current project.
    pub fn set_project(&mut self, project: Option<String>) {
        if self.project != project {
            self.project = project;
            self.snapshot = Value::Null;
            self.schedule = Default::default();
            self.result = Value::Null;
            self.before = None;
            self.confirm = None;
        }
    }
    pub fn open_skills(&mut self) -> Value {
        self.page = Page::Skills;
        self.open()
    }
    pub fn open_automations(&mut self) -> Value {
        self.page = Page::Automations;
        self.open()
    }
    pub fn open_tasks(&mut self) -> Value {
        self.page = Page::Tasks;
        self.open()
    }
    fn open(&mut self) -> Value {
        self.snapshot = Value::Null;
        self.result = Value::Null;
        self.before = None;
        self.confirm = None;
        self.prepare(json!({"action":self.list_action()}))
    }
    fn list_action(&self) -> &'static str {
        match self.page {
            Page::Skills => "skills.list",
            Page::Automations => "automations.list",
            Page::Tasks => "tasks.list",
        }
    }
    fn prepare(&mut self, mut req: Value) -> Value {
        self.busy = true;
        self.error.clear();
        req["project"] = json!(self.project);
        req["before"] = json!(self.before);
        req
    }
    pub fn receive(&mut self, reply: Value) {
        if let Some(message) = reply["error"].as_str() {
            self.busy = false;
            self.error = message.to_owned();
            return;
        }
        let page = match self.page {
            Page::Skills => "skills",
            Page::Automations => "automations",
            Page::Tasks => "tasks",
        };
        if reply["page"] != page
            || reply["project"] != json!(self.project)
            || (self.page == Page::Automations && reply["before"] != json!(self.before))
        {
            return;
        }
        self.busy = false;
        self.error.clear();
        self.confirm = None;
        match reply["action"].as_str() {
            Some("skills.register") => {
                self.name.clear();
                self.path.clear();
            }
            Some("automations.create") => {
                self.schedule = Default::default();
            }
            Some("automations.result") => {
                self.result = reply["result"].clone();
            }
            Some("tasks.create_list") => self.task_list_name.clear(),
            Some("tasks.create_item") => self.task_title.clear(),
            _ => {}
        }
        if self.page == Page::Tasks {
            let focus = &reply["focus"];
            self.task_domains = focus["domains"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
                .map(str::to_owned)
                .collect();
            self.task_apps = focus["apps"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|app| {
                    if let Some(id) = app.as_str() {
                        Some(FocusApp {
                            id: id.to_owned(),
                            name: id.to_owned(),
                        })
                    } else {
                        Some(FocusApp {
                            id: app["id"].as_str()?.to_owned(),
                            name: app["name"].as_str()?.to_owned(),
                        })
                    }
                })
                .collect();
            if !items(&reply, "lists")
                .iter()
                .any(|list| string(list, "id") == self.task_list)
            {
                self.task_list = items(&reply, "lists")
                    .first()
                    .map(|list| string(list, "id").to_owned())
                    .unwrap_or_default();
            }
        }
        self.snapshot = reply;
    }
    pub fn view(&self, model_picker: Option<El>) -> El {
        let p = crate::appearance::palette();
        let title = match self.page {
            Page::Skills => "Skills",
            Page::Automations => "Automations",
            Page::Tasks => "Tasks",
        };
        let mut header = row()
            .w_full()
            .center_y()
            .gap(8.)
            .child(
                crate::settings::page_title(title)
                    .grow(1.)
                    .shrink()
                    .min_w(0.),
            )
            .children(if self.page == Page::Automations {
                model_picker
            } else {
                None
            });
        if self.page != Page::Tasks {
            header = header.child(
                button("Refresh", "management-refresh")
                    .disabled(self.busy)
                    .on_press(|s: &mut Workspace| {
                        send(s, json!({"action":s.management.list_action()}))
                    }),
            );
        }
        let mut scroll = col().w_full().gap(16.).child(header);
        if !self.error.is_empty() {
            scroll = scroll.child(text(self.error.clone()).role("alert").color(p.text));
        }
        if self.snapshot.is_null() && self.busy {
            scroll = scroll.child(label("Loading…"));
        }
        scroll = scroll.child(match self.page {
            Page::Skills => self.skills_view(),
            Page::Automations => self.schedules_view(),
            Page::Tasks => self.tasks_view(),
        });
        scroll
    }
}
fn send(s: &mut Workspace, req: Value) {
    if !s.management.busy {
        let req = s.management.prepare(req);
        s.management_request(req);
    }
}
fn button(label: &str, key: &str) -> El {
    let p = crate::appearance::palette();
    el().key(key)
        .role("button")
        .label(label)
        .focusable(true)
        .w_fit()
        .center()
        .h(32.)
        .px(10.)
        .radius(6.)
        .fill(p.control_off)
        .hover(crate::appearance::kit().c.hover)
        .press(crate::appearance::kit().c.pressed)
        .child(text(label.to_owned()).font(tok::type_::LABEL).color(p.text))
}
fn label(value: impl Into<String>) -> El {
    text(value.into())
        .font(tok::type_::LABEL)
        .color(crate::appearance::palette().text_secondary)
}
fn title(value: impl Into<String>) -> El {
    text(value.into())
        .font(tok::type_::BODY)
        .color(crate::appearance::palette().text)
}
fn card() -> El {
    col()
        .w_full()
        .padding(16.)
        .gap(12.)
        .radius(8.)
        .fill(crate::appearance::palette().card)
}
fn field(
    state: &TextEdit,
    key: &str,
    caption: &str,
    hint: &str,
    busy: bool,
    get: fn(&mut Management) -> &mut TextEdit,
) -> El {
    let p = crate::appearance::palette();
    col().w_full().gap(6.).child(label(caption)).child(
        text_input(state, tok::type_::BODY)
            .key(key)
            .label(caption)
            .placeholder(hint, p.text_secondary)
            .w_full()
            .min_h(36.)
            .px(10.)
            .py(8.)
            .color(p.text)
            .fill(p.control_off)
            .radius(5.)
            .disabled(busy)
            .on_edit(move |s: &mut Workspace| get(&mut s.management)),
    )
}
fn items<'a>(snapshot: &'a Value, key: &str) -> &'a [Value] {
    snapshot[key]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default()
}
fn string<'a>(item: &'a Value, key: &str) -> &'a str {
    item[key].as_str().unwrap_or_default()
}
fn confirm_action(m: &Management, id: &str, initial: &str, confirmed: &str, req: Value) -> El {
    let key = format!("{}-{id}", string(&req, "action"));
    if m.confirm.as_deref() == Some(&key) {
        return row()
            .gap(6.)
            .child(
                button("Cancel", &format!("{key}-cancel"))
                    .on_press(|s: &mut Workspace| s.management.confirm = None),
            )
            .child(
                button(confirmed, &format!("{key}-confirm"))
                    .disabled(m.busy)
                    .on_press(move |s: &mut Workspace| send(s, req.clone())),
            );
    }
    button(initial, &key)
        .disabled(m.busy)
        .on_press(move |s: &mut Workspace| s.management.confirm = Some(key.clone()))
}
