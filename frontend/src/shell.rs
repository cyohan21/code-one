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
    let bar = row()
        .child(
            button("⚙", "settings")
                .label("Settings")
                .on_press(|s: &mut Workspace| s.open_settings(crate::settings::Page::General)),
        )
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
    let mut inbox = col()
        .w(216.)
        .h_full()
        .padding(10.)
        .gap(7.)
        .fill(p.card)
        .child(button("New task", "new").on_press(|s: &mut Workspace| s.navigate(None)));
    for item in &s.tasks {
        let id = item.id.clone();
        let archive = id.clone();
        inbox = inbox.child(
            row()
                .w_full()
                .gap(4.)
                .child(
                    button(&item.title, &format!("task-{}", item.id))
                        .grow(1.)
                        .on_press(move |s: &mut Workspace| s.navigate(Some(id.clone()))),
                )
                .child(
                    button("⌑", &format!("archive-{}", item.id))
                        .label("Archive task")
                        .on_press(move |s: &mut Workspace| {
                            s.request(code_one_protocol::tasks::Command::Archive {
                                id: archive.clone(),
                            })
                        }),
                ),
        );
    }
    let field = text_input(&s.composer, tok::type_::BODY)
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
    let compose = col().w_full().gap(6.).child(field).child(
        button("Send", "send")
            .disabled(!s.connected || s.busy || s.composer.text.trim().is_empty() || s.running())
            .on_press(Workspace::create),
    );
    let mut body = col().grow(1.).h_full().padding(18.).gap(12.).fill(p.bg);
    if s.editor_layout {
        body = body.child(
            text("Editor")
                .font(tok::type_::LABEL)
                .color(p.text_secondary),
        );
    }
    if let Some(task) = &s.current {
        let mut messages = col().w_full().gap(10.);
        for m in &task.messages {
            messages = messages.child(
                text(m.text.clone())
                    .w_full()
                    .font(tok::type_::BODY)
                    .color(p.text),
            );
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
        body = body
            .center()
            .child(text("Code: One").font(tok::type_::TITLE).color(p.text))
            .child(compose);
    }
    if s.running() {
        if let Some(run) = &s.run {
            let id = run.id.clone();
            body = body
                .child(
                    text(if run.text.is_empty() {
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
    col()
        .w_full()
        .h_full()
        .fill(p.bg)
        .child(bar)
        .child(row().w_full().grow(1.).shrink().child(inbox).child(body))
}
