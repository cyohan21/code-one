use crate::{Workspace, appearance::kit};
use code_one_protocol::tasks::{Command, ForkPoint, Reply};
use rune::{El, Key, ScrollSpec, TextEdit, Tx, col, row, text, text_input, tok};
use rune_kit::Dialog;

pub(super) struct Fork {
    source: String,
    query: TextEdit,
    rows: Vec<ForkPoint>,
    pages: Vec<i64>,
    more: bool,
    active: usize,
    loading: bool,
    attempt: Option<(i64, String)>,
    creating: bool,
    error: String,
}
pub(super) fn open(s: &mut Workspace, source: String, tx: &mut Tx) {
    s.session_menu = None;
    s.fork = Some(Fork {
        source,
        query: TextEdit::default(),
        rows: Vec::new(),
        pages: vec![],
        more: false,
        active: 0,
        loading: false,
        attempt: None,
        creating: false,
        error: String::new(),
    });
    tx.focus_when_shown("fork-query", false);
    list(s);
}
fn list(s: &mut Workspace) {
    let Some(f) = s.fork.as_mut() else {
        return;
    };
    f.rows.clear();
    f.more = false;
    f.active = 0;
    f.error.clear();
    if f.loading {
        return;
    }
    f.loading = true;
    let cmd = Command::ForkPoints {
        source: f.source.clone(),
        query: f.query.text.clone(),
        before: f.pages.last().copied(),
    };
    s.send_command(cmd, false);
}
fn select(s: &mut Workspace, point: i64) {
    let Some(f) = s.fork.as_mut() else {
        return;
    };
    if f.creating || !f.rows.iter().any(|r| r.sequence == point) {
        return;
    }
    let id = match &f.attempt {
        Some((p, id)) if *p == point => id.clone(),
        _ => uuid::Uuid::new_v4().to_string(),
    };
    f.attempt = Some((point, id.clone()));
    f.creating = true;
    f.error.clear();
    let cmd = Command::ForkSession {
        source: f.source.clone(),
        id,
        point,
    };
    s.send_command(cmd, false);
}
pub(super) fn receive(s: &mut Workspace, cmd: &Command, result: Result<Reply, String>) {
    let Some(f) = s.fork.as_mut() else {
        return;
    };
    match cmd {
        Command::ForkPoints {
            source,
            query,
            before,
        } if *source == f.source => {
            f.loading = false;
            if *query != f.query.text || *before != f.pages.last().copied() {
                list(s);
                return;
            }
            match result {
                Ok(Reply::ForkPoints { rows, more }) => {
                    f.rows = rows;
                    f.more = more;
                }
                Err(e) => f.error = e,
                _ => {}
            }
        }
        Command::ForkSession { source, id, point }
            if *source == f.source
                && f.attempt
                    .as_ref()
                    .is_some_and(|(p, i)| p == point && i == id) =>
        {
            f.creating = false;
            match result {
                Ok(Reply::Saved) => {
                    s.fork = None;
                    s.navigate(Some(id.clone()));
                    s.request(Command::List { archived: false });
                }
                Err(e) => f.error = e,
                _ => {}
            }
        }
        _ => {}
    }
}
pub(super) fn view(s: &Workspace, root: El) -> El {
    let Some(f) = &s.fork else {
        return root;
    };
    let p = &kit().c;
    let field = text_input(&f.query, tok::type_::BODY)
        .key("fork-query")
        .label("Search messages")
        .placeholder("Search messages", p.text_muted)
        .w_full()
        .h(36.)
        .px(8.)
        .color(p.text_base)
        .disabled(f.creating)
        .on_edit(|s: &mut Workspace| &mut s.fork.as_mut().expect("fork").query)
        .on_input_change(|s: &mut Workspace, _| {
            if let Some(f) = &mut s.fork {
                f.pages.clear();
            }
            list(s);
        })
        .on_input_key(|s: &mut Workspace, key, tx| {
            let Some(f) = &mut s.fork else {
                return false;
            };
            if f.query.is_composing() || f.creating {
                return false;
            }
            match key.key {
                Key::Up => f.active = f.active.saturating_sub(1),
                Key::Down => f.active = (f.active + 1).min(f.rows.len().saturating_sub(1)),
                Key::Enter => {
                    if let Some(row) = f.rows.get(f.active) {
                        let point = row.sequence;
                        select(s, point);
                    }
                    return true;
                }
                _ => return false,
            }
            if let Some(row) = f.rows.get(f.active) {
                tx.scroll_into_view_in("fork-scroll", format!("fork-point-{}", row.sequence));
            }
            true
        });
    let mut items = col()
        .key("fork-scroll")
        .w_full()
        .max_h(320.)
        .scroll(ScrollSpec::default())
        .gap(2.);
    for (i, point) in f.rows.iter().enumerate() {
        let seq = point.sequence;
        let mut entry = crate::composer::option(
            &point.preview.replace('\n', " "),
            &format!("fork-point-{seq}"),
        )
        .disabled(f.creating);
        if i == f.active {
            entry = entry.fill(p.hover);
        }
        items = items.child(entry.on_press(move |s: &mut Workspace| select(s, seq)));
    }
    let notice = if !f.error.is_empty() {
        &f.error
    } else if f.loading {
        "Loading messages…"
    } else if f.creating {
        "Creating fork…"
    } else if f.rows.is_empty() {
        "No matching messages"
    } else {
        ""
    };
    if !notice.is_empty() {
        items = items.child(
            text(notice.to_owned())
                .font(tok::type_::LABEL)
                .color(p.text_muted)
                .padding(8.),
        );
    }
    let mut buttons = row().w_full().justify_end().gap(8.);
    if !f.pages.is_empty() {
        buttons = buttons.child(
            crate::shell::button("Newer messages", "fork-newer")
                .disabled(f.creating)
                .on_press(|s: &mut Workspace| {
                    if let Some(f) = &mut s.fork {
                        f.pages.pop();
                    }
                    list(s);
                }),
        );
    }
    if f.more {
        buttons = buttons.child(
            crate::shell::button("Earlier messages", "fork-earlier")
                .disabled(f.creating)
                .on_press(|s: &mut Workspace| {
                    if let Some(f) = &mut s.fork
                        && let Some(last) = f.rows.last()
                    {
                        f.pages.push(last.sequence);
                    }
                    list(s);
                }),
        );
    }
    let mut layers = vec![];
    Dialog::new("fork-session", "Fork from message")
        .width(460.)
        .fit()
        .open(true)
        .on_close(|s: &mut Workspace| {
            if !s.fork.as_ref().is_some_and(|f| f.creating) {
                s.fork = None;
            }
        })
        .child(
            col()
                .w_full()
                .padding(12.)
                .gap(8.)
                .child(field)
                .child(items)
                .child(buttons),
        )
        .build(kit(), &mut layers);
    root.children(layers)
}
