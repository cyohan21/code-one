#[path = "shell_brand.rs"]
mod brand;
#[path = "shell_icons.rs"]
mod icons;
use super::Workspace;

use rune::{Cx, El, ScrollSpec, col, el, row, text, text_input, tok};

pub(super) fn button(label: &str, key: &str) -> El {
    let p = tok::theme(true);
    el().key(key)
        .role("button")
        .label(label)
        .focusable(true)
        .center()
        .px(12.)
        .h(32.)
        .radius(6.)
        .fill(p.control_off)
        .child(text(label.to_owned()).font(tok::type_::LABEL).color(p.text))
}

pub fn view(s: &Workspace, _cx: &mut Cx<Workspace>) -> El {
    let p = tok::theme(true);
    if s.settings.is_some() {
        return crate::settings::view(s, _cx);
    }
    let switch = if s.editor_layout {
        "Switch to Agent"
    } else {
        "Switch to Editor"
    };
    let mut bar = row()
        .child(
            icons::control(&icons::SETTINGS, "Settings", "settings")
                .on_press(|s: &mut Workspace| s.open_settings(crate::settings::Page::General)),
        )
        .child(usage_ring(s))
        .w_full()
        .center_y()
        .gap(8.)
        .padding(9.)
        .child(
            text("Code: One")
                .font(tok::type_::LABEL)
                .color(p.text)
                .grow(1.),
        )
        .child(button(switch, "layout").on_press(|s: &mut Workspace| {
            s.editor_layout = !s.editor_layout;
            s.remember();
        }));
    if s.editor_layout {
        bar = bar.child(
            button(
                if s.terminal_panel {
                    "Hide terminal"
                } else {
                    "Terminal"
                },
                "toggle-terminal",
            )
            .on_press(|s: &mut Workspace| s.terminal_panel = !s.terminal_panel),
        );
        bar = bar.child(
            icons::control(
                &icons::PANEL,
                if s.agent_panel {
                    "Hide agent"
                } else {
                    "Show agent"
                },
                "toggle-agent",
            )
            .on_press(|s: &mut Workspace| {
                s.agent_panel = !s.agent_panel;
                s.remember();
            }),
        );
    }
    let project = s.projects.selected_name().unwrap_or("All sessions");
    bar = bar.child(
        button(project, "project-selection")
            .on_press(|s: &mut Workspace| s.open_settings(crate::settings::Page::Projects)),
    );
    if let Some(task) = &s.current {
        let id = task.task.id.clone();
        bar = bar.child(
            button("Activity", "activity").on_press(move |s: &mut Workspace| {
                s.request(code_one_protocol::tasks::Command::Activity { id: id.clone() })
            }),
        );
    }
    if let Some((_, log)) = &s.activity {
        return col()
            .w_full()
            .h_full()
            .fill(p.bg)
            .child(bar)
            .child(
                button("Close activity", "close-activity")
                    .on_press(|s: &mut Workspace| s.activity = None),
            )
            .child(
                col()
                    .w_full()
                    .grow(1.)
                    .padding(18.)
                    .scroll(ScrollSpec::default())
                    .child(
                        text(log.clone())
                            .w_full()
                            .font(tok::type_::BODY)
                            .color(p.text),
                    ),
            );
    }
    let surface = if s.editor_layout {
        let mut primary = col().grow(1.).shrink().h_full().child(
            col()
                .grow(1.)
                .shrink()
                .min_h(0.)
                .w_full()
                .child(s.editor.view(_cx)),
        );
        if s.terminal_panel {
            primary = primary.child(col().h(224.).w_full().child(s.terminal.view(_cx)));
        }
        let mut content = row().grow(1.).shrink().w_full().child(primary);
        if s.agent_panel {
            let width = if s.panel_width > 0. {
                s.panel_width
            } else {
                350.
            };
            let separator = el()
                .key("agent-divider")
                .role("separator")
                .label("Resize agent panel")
                .w(6.)
                .h_full()
                .fill(p.control_off)
                .on_drag(move |s: &mut Workspace, drag, _| match drag.phase {
                    rune::Phase::Down => s.resize_start = width,
                    rune::Phase::Move => {
                        s.panel_width = (s.resize_start - drag.dx).clamp(220., 700.)
                    }
                    rune::Phase::Up => s.remember(),
                });
            content = content
                .child(separator)
                .child(col().w(width).h_full().child(conversation(s, _cx)));
        }
        content
    } else {
        row()
            .w_full()
            .grow(1.)
            .shrink()
            .child(inbox(s))
            .child(conversation(s, _cx))
    };
    col().w_full().h_full().fill(p.bg).child(bar).child(surface)
}

fn inbox(s: &Workspace) -> El {
    let p = tok::theme(true);
    let mut inbox = col()
        .w(216.)
        .h_full()
        .padding(10.)
        .gap(7.)
        .fill(p.card)
        .child(button("New task", "new").on_press(|s: &mut Workspace| s.navigate(None)));
    let mut items = col()
        .w_full()
        .gap(4.)
        .scroll(ScrollSpec::default())
        .grow(1.);
    let selected = s.projects.selected();
    let filtered = s
        .tasks
        .iter()
        .filter(|task| selected.is_none() || task.project == selected);
    let count = filtered.clone().count();
    let offset = s.inbox_offset.min(count.saturating_sub(1) / 40 * 40);
    for item in filtered.skip(offset).take(40) {
        let id = item.id.clone();
        let archive = id.clone();
        items = items.child(
            row()
                .w_full()
                .hover_group()
                .gap(4.)
                .child(
                    button(&item.title, &format!("task-{}", item.id))
                        .grow(1.)
                        .on_press(move |s: &mut Workspace| s.navigate(Some(id.clone()))),
                )
                .child(
                    icons::control(
                        &icons::ARCHIVE,
                        "Archive task",
                        &format!("archive-{}", item.id),
                    )
                    .group_opacity(0., 1.)
                    .on_press(move |s: &mut Workspace| s.archive(archive.clone())),
                ),
        );
    }
    inbox = inbox.child(items);
    if offset > 0 {
        inbox = inbox.child(
            button("Newer sessions", "newer-sessions")
                .on_press(move |s: &mut Workspace| s.inbox_offset = offset.saturating_sub(40)),
        );
    }
    if offset + 40 < count {
        inbox = inbox.child(
            button("Older sessions", "older-sessions")
                .on_press(move |s: &mut Workspace| s.inbox_offset = offset + 40),
        );
    }
    inbox
}

fn conversation_message(role: &str, source: &str) -> El {
    let p = tok::theme(true);
    let author = match role {
        "user" => "You",
        "assistant" => "Assistant",
        "system" => "System",
        "tool" => "Tool",
        other => other,
    };
    let content = if role == "assistant" {
        rune_kit::Markdown::new(source)
            .selectable(true)
            .scroll_wide(true)
            .tasks_read_only()
            .build(&rune_kit::Kit::neutral(true))
    } else {
        text(source.to_owned())
            .selectable(true)
            .w_full()
            .font(tok::type_::BODY)
            .color(p.text)
    };
    col()
        .w_full()
        .gap(4.)
        .child(
            text(author.to_owned())
                .font(tok::type_::LABEL)
                .color(p.text_secondary),
        )
        .child(content)
}

fn conversation(s: &Workspace, _cx: &mut Cx<Workspace>) -> El {
    let p = tok::theme(true);
    let field = text_input(&s.composer, tok::type_::BODY)
        .spans(crate::composer::spans(s))
        .key("composer")
        .label("Task prompt")
        .placeholder("Ask anything…", p.text_secondary)
        .h(52.)
        .w_full()
        .padding(12.)
        .color(p.text)
        .fill(p.card)
        .radius(8.)
        .on_edit(|s: &mut Workspace| &mut s.composer)
        .on_submit(|s: &mut Workspace, _| s.create());
    let mut compose = col()
        .w_full()
        .max_w(740.)
        .padding(8.)
        .gap(4.)
        .fill(p.card)
        .radius(12.)
        .child(field);
    if s.saved_alternative.is_some() {
        compose = compose
            .child(
                text("Another client saved a different draft.")
                    .role("alert")
                    .color(p.text),
            )
            .child(
                row()
                    .gap(6.)
                    .child(
                        button("Use my draft", "draft-keep-local")
                            .on_press(|s: &mut Workspace| s.resolve_draft(true)),
                    )
                    .child(
                        button("Use saved draft", "draft-keep-saved")
                            .on_press(|s: &mut Workspace| s.resolve_draft(false)),
                    ),
            );
    }
    if let Some(popup) = crate::composer::popup(s) {
        compose = compose.child(popup);
    }
    let mut toolbar = row()
        .w_full()
        .center_y()
        .gap(6.)
        .child(s.permissions.mode_view(_cx))
        .child(s.providers.chat_picker());
    if s.current.is_none() {
        toolbar = toolbar.child(
            icons::control(
                &rune_kit::glyphs::FOLDER_OPEN,
                "Start in folder",
                "start-in-folder",
            )
            .on_press(|s: &mut Workspace| {
                s.projects_request(serde_json::json!({"action":"projects.start_in_folder"}))
            }),
        );
    }
    let toolbar = toolbar.child(el().grow(1.)).child(
        icons::control(&icons::SEND, "Send", "send")
            .fill(p.control_off)
            .disabled(
                !s.connected
                    || s.busy
                    || s.saved_alternative.is_some()
                    || s.composer.text.trim().is_empty()
                    || s.running(),
            )
            .on_press(Workspace::create),
    );
    let compose = compose.child(s.permissions.review_view(_cx)).child(toolbar);
    let mut body = col()
        .grow(1.)
        .shrink()
        .h_full()
        .padding(18.)
        .gap(16.)
        .fill(p.bg);
    if let Some(task) = &s.current {
        let mut messages = col().w_full().gap(10.);
        if let Some(anchor) = task.older {
            let id = task.task.id.clone();
            messages = messages.child(button("Earlier messages", "older-messages").on_press(
                move |s: &mut Workspace| {
                    s.request(code_one_protocol::tasks::Command::History {
                        id: id.clone(),
                        anchor,
                        older: true,
                    })
                },
            ));
        }
        messages = messages.child(
            col()
                .key(format!(
                    "transcript-{}-{:?}-{:?}",
                    task.task.id, task.older, task.newer
                ))
                .w_full()
                .gap(10.)
                .growth(rune::GrowthSpec::default())
                .virtual_rows(
                    task.messages.len(),
                    80.,
                    |_: &Workspace, index| index.to_string().into(),
                    |s: &Workspace, index| {
                        let Some(message) = s.current.as_ref().and_then(|c| c.messages.get(index))
                        else {
                            return el();
                        };
                        rune::memo(
                            format!("transcript-row-{index}"),
                            (&message.role, &message.text),
                            || conversation_message(&message.role, &message.text),
                        )
                    },
                ),
        );
        if let Some(anchor) = task.newer {
            let id = task.task.id.clone();
            messages = messages.child(button("Later messages", "newer-messages").on_press(
                move |s: &mut Workspace| {
                    s.request(code_one_protocol::tasks::Command::History {
                        id: id.clone(),
                        anchor,
                        older: false,
                    })
                },
            ));
        }
        body = body
            .child(
                text(task.task.title.clone())
                    .font(tok::type_::TITLE)
                    .color(p.text),
            )
            .child(
                col()
                    .grow(1.)
                    .shrink()
                    .w_full()
                    .scroll(ScrollSpec { stick_bottom: true })
                    .child(messages),
            )
            .child(compose);
    } else {
        body = body.center().child(brand::wordmark()).child(compose);
    }
    if s.current.is_none() && !s.unread.is_empty() {
        let mut runs = col()
            .w_full()
            .max_w(740.)
            .gap(4.)
            .child(text("Automation results").color(p.text_secondary));
        for run in &s.unread {
            let id = run.id.clone();
            runs = runs.child(button(&run.title, &format!("unread-{id}")).on_press(
                move |s: &mut Workspace| {
                    s.settings = Some(crate::settings::Page::Automations);
                    let _ = s.management.open_automations();
                    s.management_request(
                        serde_json::json!({"action":"automations.result","id":id}),
                    );
                },
            ));
        }
        body = body.child(runs);
    }
    if s.running() {
        if let Some(run) = &s.run {
            let id = run.id.clone();
            body = body
                .child(
                    text(if run.state == "awaiting_approval" {
                        "Waiting for your approval…".into()
                    } else if run.text.is_empty() {
                        "Working…".into()
                    } else {
                        run.text.clone()
                    })
                    .color(p.text_secondary),
                )
                .child(
                    button("Stop", "stop-run").on_press(move |s: &mut Workspace| {
                        s.request(code_one_protocol::tasks::Command::CancelRun { id: id.clone() })
                    }),
                );
        }
    } else if let Some(run) = &s.run
        && s.current.as_ref().is_some_and(|c| c.task.id == run.task)
        && !run.error.is_empty()
    {
        body = body.child(text(run.error.clone()).color(p.text_secondary));
    }
    if !s.status.is_empty() {
        body = body.child(
            text(s.status.clone())
                .font(tok::type_::LABEL)
                .color(p.text_secondary),
        );
    }
    body
}

fn usage_ring(s: &Workspace) -> El {
    use rune::{LineCap, Shape, canvas};
    let p = tok::theme(true);
    let left = s.providers.remaining();
    let path = |fraction: f32| {
        (0..=48)
            .map(|step| {
                let angle = std::f32::consts::TAU * fraction * step as f32 / 48.;
                [10. + 8. * angle.sin(), 10. - 8. * angle.cos()]
            })
            .collect::<Vec<_>>()
    };
    let mut ring = Shape::new().stroke_with(path(1.), true, 2., LineCap::Round, p.control_off);
    if let Some(n) = left.filter(|&v| v > 0) {
        ring = ring.stroke_with(
            path(n as f32 / 100.),
            false,
            2.,
            LineCap::Round,
            if n <= 10 {
                rune::Color::p3(0.9, 0.27, 0.27)
            } else {
                p.text
            },
        );
    }
    let label = left
        .map(|v| format!("Usage: {v}% remaining"))
        .unwrap_or_else(|| "Usage: limits unavailable".into());
    el().key("usage")
        .role("button")
        .label(label)
        .focusable(true)
        .size(30., 30.)
        .center()
        .child(canvas(ring).size(20., 20.))
        .on_press(|s: &mut Workspace| s.open_settings(crate::settings::Page::Usage))
}
