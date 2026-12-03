use super::*;
use chrono::{DateTime, Local, NaiveDateTime, TimeZone};
use rune_kit::{Menu, MenuItem};

impl Management {
    fn task_status(&self, id: &str, completed: bool, overlays: &mut Vec<El>) -> El {
        let toggle_id = id.to_owned();
        let trigger = button(
            if completed { "✓" } else { "○" },
            &format!("todo-complete-{id}"),
        )
        .label(if completed {
            "Task status: Completed"
        } else {
            "Task status: Not completed"
        })
        .size(30., 30.)
        .disabled(self.busy)
        .on_press(move |s: &mut Workspace| {
            s.management.task_status_menu =
                if s.management.task_status_menu.as_deref() == Some(&toggle_id) {
                    None
                } else {
                    Some(toggle_id.clone())
                };
        });
        let mut menu = Menu::new(format!("todo-status-{id}"))
            .label("Task status")
            .trigger(trigger)
            .open(self.task_status_menu.as_deref() == Some(id))
            .on_close(|s: &mut Workspace| s.management.task_status_menu = None);
        for (caption, value) in [("Not completed", false), ("Completed", true)] {
            let id = id.to_owned();
            menu = menu.item(
                MenuItem::new(caption)
                    .checked(completed == value)
                    .disabled(self.busy)
                    .on_select(move |s: &mut Workspace| {
                        s.management.task_status_menu = None;
                        if completed != value {
                            send(
                                s,
                                json!({"action":"tasks.complete", "id":id, "completed":value}),
                            );
                        }
                    }),
            );
        }
        menu.build(crate::appearance::kit(), overlays)
    }

    pub(super) fn tasks_view(&self, overlays: &mut Vec<El>) -> El {
        let p = crate::appearance::palette();
        let mut tabs = row().w_full().gap(8.);
        for (caption, tab) in [
            ("Todo", TaskTab::Todo),
            ("Overdue", TaskTab::Overdue),
            ("Completed", TaskTab::Completed),
        ] {
            tabs = tabs.child(
                task_button(caption, self.task_tab == tab, caption).on_press(
                    move |s: &mut Workspace| {
                        s.management.task_tab = tab;
                        s.management.task_status_menu = None;
                    },
                ),
            );
        }
        let mut lists = row().w_full().gap(8.).flex_wrap();
        for list in items(&self.snapshot, "lists") {
            let id = string(list, "id").to_owned();
            lists = lists.child(
                task_button(
                    string(list, "name"),
                    self.task_list == id,
                    &format!("todo-list-{id}"),
                )
                .on_press(move |s: &mut Workspace| {
                    s.management.task_list = id.clone();
                    s.management.task_status_menu = None;
                    s.management.task_due_item = None;
                    s.management.task_due.clear();
                }),
            );
        }
        let mut view = col().w_full().gap(16.).child(tabs).child(lists);
        if self.task_tab == TaskTab::Todo {
            let create_list = row().w_full().center_y().gap(8.)
            .child(task_input(&self.task_list_name,"New list", "todo-list-name").on_edit(|s: &mut Workspace| &mut s.management.task_list_name))
            .child(button("Add list", "todo-list-create").disabled(self.busy || self.task_list_name.text.trim().is_empty())
                .on_press(|s: &mut Workspace| send(s,json!({"action":"tasks.create_list","name":s.management.task_list_name.text.trim()}))));
            view = view.child(create_list);
        }
        let Some(list) = items(&self.snapshot, "lists")
            .into_iter()
            .find(|list| string(list, "id") == self.task_list)
        else {
            return view.child(label("Add a list to get started."));
        };
        let list_id = self.task_list.clone();
        let deleting = self.confirm.as_deref() == Some(list_id.as_str());
        let delete_id = list_id.clone();
        if self.task_tab == TaskTab::Todo {
            view = view.child(
                row()
                    .w_full()
                    .center_y()
                    .gap(8.)
                    .child(title(string(list, "name")).grow(1.).min_w(0.))
                    .child(
                        button(
                            if deleting {
                                "Delete list and tasks"
                            } else {
                                "Delete list"
                            },
                            "todo-list-delete",
                        )
                        .disabled(self.busy)
                        .on_press(move |s: &mut Workspace| {
                            if s.management.confirm.as_deref() == Some(delete_id.as_str()) {
                                send(s, json!({"action":"tasks.delete_list","id":delete_id}));
                            } else {
                                s.management.confirm = Some(delete_id.clone());
                            }
                        }),
                    )
                    .children(if deleting {
                        Some(
                            button("Cancel", "todo-delete-cancel")
                                .on_press(|s: &mut Workspace| s.management.confirm = None),
                        )
                    } else {
                        None
                    }),
            );
        }
        if self.task_tab == TaskTab::Todo && self.task_due_item.is_none() {
            view = view.child(
                row()
                    .w_full()
                    .center_y()
                    .gap(8.)
                    .child(
                        task_input(&self.task_title, "Add a task…", "todo-item-title")
                            .on_edit(|s: &mut Workspace| &mut s.management.task_title),
                    )
                    .child(
                        button("Add task", "todo-item-create")
                            .disabled(self.busy || self.task_title.text.trim().is_empty())
                            .on_press(|s: &mut Workspace| create_task(s)),
                    ),
            );
        }
        if self.task_tab == TaskTab::Todo {
            view = view.child(
                row()
                    .w_full()
                    .center_y()
                    .gap(8.)
                    .child(
                        task_input(&self.task_due, "Due · YYYY-MM-DD HH:MM (local)", "todo-due")
                            .on_edit(|s: &mut Workspace| &mut s.management.task_due),
                    )
                    .children(self.task_due_item.as_ref().map(|id| {
                        let id = id.clone();
                        button("Set due date", "todo-set-due")
                            .disabled(self.busy)
                            .on_press(move |s: &mut Workspace| {
                                match local_deadline(&s.management.task_due.text) {
                                    Ok(due) => send(
                                        s,
                                        json!({"action":"tasks.set_due","id":id,"due_at":due}),
                                    ),
                                    Err(error) => s.management.error = error,
                                }
                            })
                    }))
                    .children(self.task_due_item.as_ref().map(|_| {
                        button("Cancel", "todo-due-cancel").on_press(|s: &mut Workspace| {
                            s.management.task_due_item = None;
                            s.management.task_due.clear();
                        })
                    })),
            );
        }
        let mut visible = 0;
        for item in items(list, "items") {
            let completed = item["completed"].as_bool().unwrap_or(false);
            let due = DateTime::parse_from_rfc3339(string(item, "due_at")).ok();
            let overdue = !completed
                && due.is_some_and(|d| d.timestamp_millis() < Local::now().timestamp_millis());
            let show = match self.task_tab {
                TaskTab::Todo => !completed,
                TaskTab::Overdue => overdue,
                TaskTab::Completed => completed,
            };
            if !show {
                continue;
            }
            visible += 1;
            let id = string(item, "id").to_owned();

            let due_id = id.clone();
            let due_value = due
                .map(|d| d.with_timezone(&Local).format("%Y-%m-%d %H:%M").to_string())
                .unwrap_or_default();
            let due_caption = due
                .map(|d| {
                    d.with_timezone(&Local)
                        .format("%b %-d · %-I:%M %p")
                        .to_string()
                })
                .unwrap_or_else(|| "Set due date".into());
            let (background, foreground) = if completed {
                (
                    crate::appearance::color("state-bg-success"),
                    crate::appearance::color("state-fg-success"),
                )
            } else if overdue {
                (
                    crate::appearance::color("task-overdue-bg"),
                    crate::appearance::color("task-overdue-fg"),
                )
            } else {
                (p.card, p.text)
            };
            let deadline = if self.task_tab == TaskTab::Todo {
                task_button(&due_caption, overdue, &format!("todo-due-{id}"))
                    .disabled(self.busy)
                    .on_press(move |s: &mut Workspace| {
                        s.management.task_due_item = Some(due_id.clone());
                        s.management.task_due = TextEdit::new(due_value.clone());
                    })
            } else {
                text(due_caption).font(tok::type_::LABEL).color(foreground)
            };
            view = view.child(
                row()
                    .key(format!("todo-row-{id}"))
                    .w_full()
                    .min_h(48.)
                    .center_y()
                    .gap(12.)
                    .px(10.)
                    .py(6.)
                    .radius(6.)
                    .fill(background)
                    .child(self.task_status(&id, completed, overlays))
                    .child(
                        text(string(item, "title").to_owned())
                            .font(tok::type_::BODY)
                            .color(foreground)
                            .grow(1.)
                            .min_w(0.)
                            .wrap(),
                    )
                    .child(deadline)
                    .child(
                        button("×", &format!("todo-delete-{id}"))
                            .label("Delete task")
                            .size(30., 30.)
                            .disabled(self.busy)
                            .on_press(move |s: &mut Workspace| {
                                send(s, json!({"action":"tasks.delete_item","id":id}))
                            }),
                    ),
            );
        }
        if visible == 0 {
            view = view.child(label(match self.task_tab {
                TaskTab::Todo => "No tasks to do.",
                TaskTab::Overdue => "No overdue tasks.",
                TaskTab::Completed => "No completed tasks.",
            }));
        }
        view
    }
}
fn task_input(state: &TextEdit, placeholder: &str, key: &str) -> El {
    let p = crate::appearance::palette();
    text_input(state, tok::type_::BODY)
        .key(key)
        .label(placeholder)
        .placeholder(placeholder, p.text_secondary)
        .single_line()
        .align_y(rune::Align::Center)
        .grow(1.)
        .min_w(0.)
        .h(36.)
        .px(10.)
        .color(p.text)
        .fill(p.control_off)
        .radius(6.)
}
fn task_button(caption: &str, selected: bool, key: &str) -> El {
    let p = crate::appearance::palette();
    el().key(key)
        .role("button")
        .label(caption)
        .focusable(true)
        .w_fit()
        .h(32.)
        .center()
        .px(12.)
        .radius(6.)
        .fill(if selected { p.control_off } else { p.bg })
        .hover(p.hover)
        .press(p.press)
        .child(
            text(caption.to_owned())
                .font(tok::type_::LABEL)
                .color(if selected { p.indicator } else { p.text }),
        )
}
fn local_deadline(value: &str) -> Result<Option<String>, String> {
    if value.trim().is_empty() {
        return Ok(None);
    }
    let date = NaiveDateTime::parse_from_str(value.trim(), "%Y-%m-%d %H:%M")
        .map_err(|_| "Use YYYY-MM-DD HH:MM for the due date and local time".to_owned())?;
    Local
        .from_local_datetime(&date)
        .single()
        .map(|v| Some(v.to_rfc3339()))
        .ok_or_else(|| {
            "Choose an unambiguous local time outside the daylight-saving transition".into()
        })
}
fn create_task(s: &mut Workspace) {
    match local_deadline(&s.management.task_due.text) {
        Ok(due) => send(
            s,
            json!({"action":"tasks.create_item","list":s.management.task_list,"title":s.management.task_title.text.trim(),"repeat":"once","due_at":due}),
        ),
        Err(error) => s.management.error = error,
    }
}
