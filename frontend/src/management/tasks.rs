use super::*;

impl Management {
    pub(super) fn tasks_view(&self) -> El {
        let mut view = col().w_full().gap(12.);
        if !self.snapshot.is_null() {
            view = view.child(label(format!("Today · {}", string(&self.snapshot, "date"))));
        }

        view = view.child(
            card()
                .child(title("New task list"))
                .child(
                    text_input(&self.task_list_name, tok::type_::BODY)
                        .key("todo-list-name")
                        .label("Task list name")
                        .placeholder("Daily tasks", crate::appearance::palette().text_secondary)
                        .w_full()
                        .min_h(36.)
                        .px(10.)
                        .py(8.)
                        .color(crate::appearance::palette().text)
                        .fill(crate::appearance::palette().control_off)
                        .radius(5.)
                        .disabled(self.busy)
                        .on_edit(|s: &mut Workspace| &mut s.management.task_list_name),
                )
                .child(
                    button("Create list", "todo-list-create")
                        .disabled(self.busy || self.task_list_name.text.trim().is_empty())
                        .on_press(|s: &mut Workspace| {
                            send(
                                s,
                                json!({
                                    "action":"tasks.create_list",
                                    "name":s.management.task_list_name.text.trim()
                                }),
                            )
                        }),
                ),
        );

        let lists = items(&self.snapshot, "lists");
        if lists.is_empty() && !self.snapshot.is_null() {
            view = view.child(label("No task lists yet."));
        }
        for list in lists {
            let id = string(list, "id").to_owned();
            let name = string(list, "name").to_owned();
            let selected = self.task_list == id;
            let caption = if selected {
                format!("✓ {name}")
            } else {
                name.clone()
            };
            let select_id = id.clone();
            let mut card_view = card().child(
                row()
                    .w_full()
                    .center_y()
                    .gap(8.)
                    .child(
                        button(&caption, &format!("todo-select-{id}"))
                            .grow(1.)
                            .min_w(0.)
                            .on_press(move |s: &mut Workspace| {
                                s.management.task_list = select_id.clone();
                            }),
                    )
                    .child(label(if selected {
                        "Selected for new tasks"
                    } else {
                        ""
                    }))
                    .child(
                        button("Archive", &format!("todo-archive-{id}"))
                            .disabled(self.busy)
                            .on_press(move |s: &mut Workspace| {
                                send(s, json!({"action":"tasks.archive_list","id":id}))
                            }),
                    ),
            );

            for item in items(list, "items") {
                let item_id = string(item, "id").to_owned();
                let complete_id = item_id.clone();
                let item_title = string(item, "title").to_owned();
                let completed = item["completed"].as_bool().unwrap_or(false);
                let repeat = string(item, "repeat");
                let status = if completed { "✓" } else { "○" };
                card_view = card_view.child(
                    row()
                        .w_full()
                        .center_y()
                        .gap(8.)
                        .child(
                            button(
                                if self.task_repeat == "once" {
                                    "Repeat: once"
                                } else {
                                    "Repeat: daily"
                                },
                                "todo-repeat-toggle",
                            )
                            .disabled(self.busy)
                            .on_press(|s: &mut Workspace| {
                                s.management.task_repeat = if s.management.task_repeat == "once" {
                                    "daily"
                                } else {
                                    "once"
                                }
                                .into();
                            }),
                        )
                        .child(
                            button(status, &format!("todo-complete-{item_id}"))
                                .disabled(self.busy)
                                .on_press(move |s: &mut Workspace| {
                                    send(
                                        s,
                                        json!({"action":"tasks.complete","id":complete_id,"completed":!completed}),
                                    )
                                }),
                        )
                        .child(title(item_title).grow(1.).min_w(0.))
                        .child(label(if repeat == "once" { "One-time" } else { "Daily" }))
                        .child(
                            button("×", &format!("todo-delete-{item_id}"))
                                .disabled(self.busy)
                                .on_press(move |s: &mut Workspace| {
                                    send(s, json!({"action":"tasks.delete_item","id":item_id}))
                                }),
                        ),
                );
            }
            if selected {
                card_view = card_view.child(
                    row()
                        .w_full()
                        .center_y()
                        .gap(8.)
                        .child(
                            text_input(&self.task_title, tok::type_::BODY)
                                .key("todo-item-title")
                                .label("New task")
                                .placeholder(
                                    "What needs to get done?",
                                    crate::appearance::palette().text_secondary,
                                )
                                .grow(1.)
                                .min_w(0.)
                                .min_h(36.)
                                .px(10.)
                                .color(crate::appearance::palette().text)
                                .fill(crate::appearance::palette().control_off)
                                .radius(5.)
                                .disabled(self.busy)
                                .on_edit(|s: &mut Workspace| &mut s.management.task_title),
                        )
                        .child(
                            button(
                                if self.task_repeat == "once" {
                                    "Add one-time task"
                                } else {
                                    "Add daily task"
                                },
                                "todo-item-create",
                            )
                            .disabled(self.busy || self.task_title.text.trim().is_empty())
                            .on_press(move |s: &mut Workspace| {
                                send(
                                    s,
                                    json!({
                                        "action":"tasks.create_item",
                                        "list":s.management.task_list,
                                        "title":s.management.task_title.text.trim(),
                                        "repeat":if s.management.task_repeat == "once" {"once"} else {"daily"}
                                    }),
                                )
                            }),
                        ),
                );
            }
            view = view.child(card_view);
        }

        view.child(self.focus_settings_view())
    }

    fn focus_settings_view(&self) -> El {
        let focus = &self.snapshot["focus"];
        let selected = focus["lists"].as_array().cloned().unwrap_or_default();
        let mut card_view = card()
            .child(title("Focus mode"))
            .child(
                label(
                    "Focus stays unavailable until all three restriction paths are ready: Code: One browser, supported browser extensions, and macOS app restrictions.",
                )
                .w_full()
                .wrap_anywhere(),
            );
        for list in items(&self.snapshot, "lists") {
            let id = string(list, "id").to_owned();
            let name = string(list, "name").to_owned();
            let checked = selected.iter().any(|v| v.as_str() == Some(&id));
            let caption = if checked {
                format!("✓ {name}")
            } else {
                format!("○ {name}")
            };
            let lists = if checked {
                selected
                    .iter()
                    .filter_map(Value::as_str)
                    .filter(|value| *value != id)
                    .map(str::to_owned)
                    .collect::<Vec<_>>()
            } else {
                let mut values = selected
                    .iter()
                    .filter_map(Value::as_str)
                    .map(str::to_owned)
                    .collect::<Vec<_>>();
                values.push(id.clone());
                values
            };
            card_view = card_view.child(
                button(&caption, &format!("focus-list-{id}"))
                .disabled(self.busy)
                .on_press(move |s: &mut Workspace| {
                    send(
                        s,
                        json!({
                            "action":"focus.save",
                            "enabled":false,
                            "lists":lists,
                            "domains":s.management.task_domains.text.split(',').map(str::trim).filter(|v|!v.is_empty()).collect::<Vec<_>>(),
                            "apps":s.management.task_apps.text.split(',').map(str::trim).filter(|v|!v.is_empty()).collect::<Vec<_>>()
                        }),
                    )
                }),
            );
        }
        card_view = card_view
            .child(label("Websites to block · comma-separated domains"))
            .child(
                text_input(&self.task_domains, tok::type_::BODY)
                    .key("focus-domains")
                    .label("Websites to block")
                    .placeholder("social.example, video.example", crate::appearance::palette().text_secondary)
                    .w_full()
                    .min_h(36.)
                    .px(10.)
                    .color(crate::appearance::palette().text)
                    .fill(crate::appearance::palette().control_off)
                    .radius(5.)
                    .on_edit(|s: &mut Workspace| &mut s.management.task_domains),
            )
            .child(label("Apps to restrict · app names or bundle IDs"))
            .child(
                text_input(&self.task_apps, tok::type_::BODY)
                    .key("focus-apps")
                    .label("Apps to restrict")
                    .placeholder("com.example.App", crate::appearance::palette().text_secondary)
                    .w_full()
                    .min_h(36.)
                    .px(10.)
                    .color(crate::appearance::palette().text)
                    .fill(crate::appearance::palette().control_off)
                    .radius(5.)
                    .on_edit(|s: &mut Workspace| &mut s.management.task_apps),
            )
            .child(
                button("Save focus settings", "focus-save-settings")
                    .disabled(self.busy)
                    .on_press(move |s: &mut Workspace| {
                        let domains = s.management.task_domains.text.clone();
                        let apps = s.management.task_apps.text.clone();
                        send(
                            s,
                            json!({
                                "action":"focus.save",
                                "enabled":false,
                                "lists":selected,
                                "domains":domains.split(',').map(str::trim).filter(|s|!s.is_empty()).collect::<Vec<_>>(),
                                "apps":apps.split(',').map(str::trim).filter(|s|!s.is_empty()).collect::<Vec<_>>()
                            }),
                        )
                    }),
            );
        card_view
    }
}
