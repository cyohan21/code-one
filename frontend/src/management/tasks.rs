use super::*;
use rune::{FileDialogOptions, Key, Tx};
use std::path::Path;
#[cfg(target_os = "macos")]
use std::process::Command;

impl Management {
    pub(super) fn tasks_view(&self) -> El {
        let p = crate::appearance::palette();
        let tabs = row()
            .w_full()
            .gap(6.)
            .child(
                task_tab_button(
                    "To-do lists",
                    self.task_tab == TaskTab::Lists,
                    "tasks-tab-lists",
                )
                .on_press(|s: &mut Workspace| s.management.task_tab = TaskTab::Lists),
            )
            .child(
                task_tab_button("Focus", self.task_tab == TaskTab::Focus, "tasks-tab-focus")
                    .on_press(|s: &mut Workspace| s.management.task_tab = TaskTab::Focus),
            );
        let content = match self.task_tab {
            TaskTab::Lists => self.task_lists_view(),
            TaskTab::Focus => self.focus_settings_view(),
        };
        col()
            .w_full()
            .gap(12.)
            .child(
                text(format!("Today · {}", string(&self.snapshot, "date")))
                    .font(tok::type_::LABEL)
                    .color(p.text_secondary),
            )
            .child(tabs)
            .child(content)
    }

    fn task_lists_view(&self) -> El {
        let mut view = col().w_full().gap(10.);
        if !self.snapshot.is_null() {
            let create = row()
                .w_full()
                .center_y()
                .gap(8.)
                .child(
                    text_input(&self.task_list_name, tok::type_::BODY)
                        .key("todo-list-name")
                        .label("New to-do list")
                        .placeholder("Add a to-do list", crate::appearance::palette().text_secondary)
                        .single_line()
                        .align_y(rune::Align::Center)
                        .grow(1.)
                        .min_w(0.)
                        .h(36.)
                        .px(10.)
                        .color(crate::appearance::palette().text)
                        .fill(crate::appearance::palette().control_off)
                        .radius(5.)
                        .disabled(self.busy)
                        .on_edit(|s: &mut Workspace| &mut s.management.task_list_name),
                )
                .child(
                    button("Add list", "todo-list-create")
                        .disabled(self.busy || self.task_list_name.text.trim().is_empty())
                        .on_press(|s: &mut Workspace| {
                            send(s, json!({"action":"tasks.create_list","name":s.management.task_list_name.text.trim()}))
                        }),
                );
            view = view.child(create);
        }

        let lists = items(&self.snapshot, "lists");
        if lists.is_empty() && !self.snapshot.is_null() {
            view = view.child(card().child(title("No to-do lists yet")));
        }
        for list in lists {
            let id = string(list, "id").to_owned();
            let name = string(list, "name").to_owned();
            let selected = self.task_list == id;
            let select_id = id.clone();
            let mut card_view = card().child(
                row()
                    .w_full()
                    .center_y()
                    .gap(8.)
                    .child(text(name).font(tok::type_::BODY).grow(1.).min_w(0.))
                    .child(
                        button(
                            if selected { "Default" } else { "Make default" },
                            &format!("todo-select-{id}"),
                        )
                        .on_press(move |s: &mut Workspace| {
                            s.management.task_list = select_id.clone()
                        }),
                    )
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
                        .min_h(42.)
                        .center_y()
                        .gap(10.)
                        .px(10.)
                        .py(6.)
                        .radius(6.)
                        .fill(crate::appearance::palette().control_off)
                        .child(
                            button(status, &format!("todo-complete-{item_id}"))
                                .size(28., 28.)
                            .disabled(self.busy)
                                .on_press(move |s: &mut Workspace| {
                                    send(
                                        s,
                                        json!({"action":"tasks.complete","id":complete_id,"completed":!completed}),
                                    )
                                }),
                        )
                        .child(
                            text(item_title)
                                .grow(1.)
                                .min_w(0.)
                                .wrap()
                                .font(tok::type_::LABEL)
                                .color(if completed {
                                    crate::appearance::palette().text_secondary
                                } else {
                                    crate::appearance::palette().text
                                }),
                        )
                        .child(label(if repeat == "once" { "One-time" } else { "Daily" }))
                        .child(
                            button("×", &format!("todo-delete-{item_id}"))
                                .size(28., 28.)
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
                            button(
                                if self.task_repeat == "once" {
                                    "One-time"
                                } else {
                                    "Daily"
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
                                "Add task",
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

        view
    }

    fn focus_settings_view(&self) -> El {
        let focus = &self.snapshot["focus"];
        let selected = focus["lists"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .map(str::to_owned)
            .collect::<Vec<_>>();
        let mut card_view = card().child(
            row()
                .w_full()
                .center_y()
                .gap(8.)
                .child(title("Focus mode").grow(1.))
                .child(label(if focus["active"].as_bool().unwrap_or(false) {"Active"} else {"Unavailable"})),
        )
        .child(label("Focus unlocks when Code: One, browser extensions, and macOS app blocking are ready.").w_full().wrap_anywhere());
        let task_lists = items(&self.snapshot, "lists");
        card_view = card_view.child(label(if task_lists.is_empty() {
            "Create a to-do list first"
        } else {
            "Complete these lists"
        }));
        let mut lists_row = row().w_full().gap(6.).flex_wrap();
        for list in task_lists {
            let id = string(list, "id").to_owned();
            let name = string(list, "name").to_owned();
            let checked = selected.iter().any(|value| value == &id);
            let caption = if checked {
                format!("✓ {name}")
            } else {
                name.clone()
            };
            let lists = if checked {
                selected
                    .iter()
                    .filter(|value| *value != &id)
                    .cloned()
                    .collect::<Vec<_>>()
            } else {
                let mut values = selected.clone();
                values.push(id.clone());
                values
            };
            lists_row = lists_row.child(
                task_tab_button(&caption, checked, &format!("focus-list-{id}"))
                    .disabled(self.busy)
                    .on_press(move |s: &mut Workspace| save_focus(s, lists.clone())),
            );
        }
        card_view = card_view.child(lists_row).child(label("Websites"));
        let mut websites = row().w_full().gap(8.).flex_wrap();
        for (index, domain) in self.task_domains.iter().enumerate() {
            let value = domain.clone();
            websites = websites.child(
                row()
                    .key(format!("focus-website-{index}"))
                    .h(32.)
                    .gap(8.)
                    .center_y()
                    .px(10.)
                    .radius(16.)
                    .fill(crate::appearance::palette().control_off)
                    .child(text(domain.clone()).font(tok::type_::LABEL))
                    .child(
                        button("×", &format!("focus-remove-website-{index}"))
                            .size(22., 22.)
                            .on_press(move |s: &mut Workspace| {
                                s.management.task_domains.retain(|site| site != &value);
                                let lists = selected_focus_lists(s);
                                save_focus(s, lists);
                            }),
                    ),
            );
        }
        card_view = card_view.child(websites).child(
            row()
                .w_full()
                .gap(8.)
                .center_y()
                .child(
                    text_input(&self.task_domain_input, tok::type_::BODY)
                        .key("focus-website-url")
                        .label("Website URL")
                        .placeholder(
                            "Add a website URL",
                            crate::appearance::palette().text_secondary,
                        )
                        .single_line()
                        .align_y(rune::Align::Center)
                        .grow(1.)
                        .min_w(0.)
                        .min_h(36.)
                        .px(10.)
                        .color(crate::appearance::palette().text)
                        .fill(crate::appearance::palette().control_off)
                        .radius(5.)
                        .disabled(self.busy)
                        .on_edit(|s: &mut Workspace| &mut s.management.task_domain_input)
                        .on_input_key(|s: &mut Workspace, event, _| {
                            if event.key == Key::Enter {
                                add_website(s);
                                true
                            } else {
                                false
                            }
                        }),
                )
                .child(
                    button("Add website", "focus-add-website")
                        .disabled(self.busy || self.task_domain_input.text.trim().is_empty())
                        .on_press(add_website),
                ),
        );
        card_view = card_view.child(label("Apps"));
        let mut apps = col().w_full().gap(6.);
        for (index, app) in self.task_apps.iter().enumerate() {
            let id = app.id.clone();
            apps = apps.child(
                row()
                    .key(format!("focus-app-{index}"))
                    .w_full()
                    .min_h(40.)
                    .gap(8.)
                    .center_y()
                    .px(10.)
                    .radius(6.)
                    .fill(crate::appearance::palette().control_off)
                    .child(
                        text(app.name.clone())
                            .font(tok::type_::LABEL)
                            .grow(1.)
                            .min_w(0.),
                    )
                    .child(label(app.id.clone()).shrink())
                    .child(
                        button("×", &format!("focus-remove-app-{index}"))
                            .size(24., 24.)
                            .on_press(move |s: &mut Workspace| {
                                s.management.task_apps.retain(|item| item.id != id);
                                let lists = selected_focus_lists(s);
                                save_focus(s, lists);
                            }),
                    ),
            );
        }
        card_view = card_view.child(apps).child(
            button("Add app…", "focus-choose-app")
                .disabled(self.busy)
                .on_press_tx(|s: &mut Workspace, tx| pick_app(s, tx)),
        );
        card_view
    }
}

fn task_tab_button(label: &str, selected: bool, key: &str) -> El {
    let p = crate::appearance::palette();
    let c = &crate::appearance::kit().c;
    el().key(key)
        .role("button")
        .label(label)
        .focusable(true)
        .w_fit()
        .h(32.)
        .center()
        .px(12.)
        .radius(6.)
        .fill(if selected { p.control_off } else { p.bg })
        .hover(c.hover)
        .press(c.pressed)
        .child(
            text(label.to_owned())
                .font(tok::type_::LABEL)
                .color(if selected {
                    p.indicator
                } else {
                    p.text_secondary
                }),
        )
}

fn add_website(s: &mut Workspace) {
    let input = s.management.task_domain_input.text.trim();
    let Some(host) = normalize_website(input) else {
        s.management.error = "Enter a valid website URL, such as https://example.com.".into();
        return;
    };
    if !s.management.task_domains.contains(&host) {
        s.management.task_domains.push(host);
    }
    s.management.task_domain_input.clear();
    s.management.error.clear();
    let lists = selected_focus_lists(s);
    save_focus(s, lists);
}

fn normalize_website(input: &str) -> Option<String> {
    let candidate = if input.contains("://") {
        input.to_owned()
    } else {
        format!("https://{input}")
    };
    let url = url::Url::parse(&candidate).ok()?;
    if !matches!(url.scheme(), "http" | "https")
        || !url.username().is_empty()
        || url.password().is_some()
    {
        return None;
    }
    let host = url.host_str()?.trim_end_matches('.').to_ascii_lowercase();
    (!host.is_empty()).then_some(host)
}

fn selected_focus_lists(s: &Workspace) -> Vec<String> {
    s.management.snapshot["focus"]["lists"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .map(str::to_owned)
        .collect()
}

fn save_focus(s: &mut Workspace, lists: Vec<String>) {
    let domains = s.management.task_domains.clone();
    let apps = s
        .management
        .task_apps
        .iter()
        .map(|app| json!({"id":app.id,"name":app.name}))
        .collect::<Vec<_>>();
    send(
        s,
        json!({"action":"focus.save","enabled":false,"lists":lists,"domains":domains,"apps":apps}),
    );
}

fn pick_app(_s: &mut Workspace, tx: &mut Tx) {
    tx.pick_file(
        FileDialogOptions {
            title: "Choose an app to restrict".into(),
            ..Default::default()
        }
        .filter("Applications", &["app"]),
        |s: &mut Workspace, picked, _| {
            let app = match picked {
                Ok(Some(file)) => {
                    let Some(path) = file.path() else {
                        s.management.error =
                            "Choose apps from the desktop app's file picker.".into();
                        return;
                    };
                    match identify_app(path) {
                        Ok(app) => app,
                        Err(error) => {
                            s.management.error = error;
                            return;
                        }
                    }
                }
                Ok(None) => return,
                Err(error) => {
                    s.management.error = error.to_string();
                    return;
                }
            };
            if s.management
                .task_apps
                .iter()
                .any(|existing| existing.id == app.id)
            {
                return;
            }
            s.management.task_apps.push(app);
            s.management.error.clear();
            let lists = selected_focus_lists(s);
            save_focus(s, lists);
        },
    );
}

fn identify_app(path: &Path) -> Result<FocusApp, String> {
    let name = path
        .file_stem()
        .or_else(|| path.file_name())
        .map(|part| part.to_string_lossy().into_owned())
        .ok_or_else(|| "Could not read the selected app name.".to_owned())?;
    #[cfg(target_os = "macos")]
    let id = {
        let plist = path.join("Contents/Info.plist");
        let output = Command::new("/usr/libexec/PlistBuddy")
            .arg("-c")
            .arg("Print :CFBundleIdentifier")
            .arg(plist)
            .output()
            .map_err(|_| "Could not read this app's bundle identifier.".to_owned())?;
        if !output.status.success() {
            return Err("Choose a macOS app bundle (.app).".into());
        }
        String::from_utf8_lossy(&output.stdout).trim().to_owned()
    };
    #[cfg(not(target_os = "macos"))]
    let id = path.to_string_lossy().into_owned();
    if id.is_empty() {
        return Err("The selected app has no usable identifier.".into());
    }
    Ok(FocusApp { id, name })
}
