//! Keep the log beside the working file; only build entries near the viewport.
use crate::{Workspace, appearance::kit, session_export, shell::ghost};
use code_one_protocol::{response_usage::RunDetails, tasks::Command};
mod details;
use rune::{El, ScrollSpec, TextStyle, col, el, row, text};

#[derive(Default)]
pub(crate) struct Log {
    id: Option<String>,
    lines: Option<Vec<String>>,
    details: Option<RunDetails>,
}

pub(crate) fn summary(usage: &code_one_protocol::response_usage::ResponseUsage) -> Option<El> {
    let tokens = usage.total.map(|n| format!("{n} tokens"));
    let price = usage.usd_ticks.map(details::usd);
    let label = match (tokens, price) {
        (Some(count), Some(cost)) => format!("{count} · {cost}"),
        (Some(value), None) | (None, Some(value)) => value,
        _ => return None,
    };
    Some(
        ghost(&label, "response-usage")
            .label(format!("Last response: {label}. Open session details"))
            .on_press(open),
    )
}

pub(crate) fn open(s: &mut Workspace) {
    let id = s
        .current
        .as_ref()
        .filter(|c| !c.task.parked)
        .map(|c| c.task.id.clone());
    s.activity = Some(Log {
        id: id.clone(),
        details: None,
        lines: id.is_none().then(Vec::new),
    });
    if let Some(id) = id {
        s.request(Command::Activity { id });
    }
}

pub(crate) fn receive(s: &mut Workspace, id: &str, value: &str, details: Option<RunDetails>) {
    if let Some(log) = &mut s.activity
        && log.id.as_deref() == Some(id)
    {
        log.details = details;
        log.lines = Some(value.lines().map(str::to_owned).collect());
    }
}

pub(crate) fn refresh_if_visible(s: &mut Workspace, id: &str) {
    if s.activity.as_ref().and_then(|a| a.id.as_deref()) == Some(id) {
        s.request(Command::Activity { id: id.to_owned() });
    }
}

pub(crate) fn view(s: &Workspace, log: &Log) -> El {
    let c = &kit().c;
    let mut top = row()
        .w_full()
        .center_y()
        .gap(5.)
        .flex_wrap()
        .child(
            ghost("Back to task", "close-activity").on_press(|s: &mut Workspace| s.activity = None),
        )
        .child(el().grow(1.));
    if let Some(id) = &log.id {
        let export = id.clone();
        let refresh = id.clone();
        top = top
            .child(
                ghost("Refresh", "activity-refresh")
                    .on_press(move |s: &mut Workspace| refresh_if_visible(s, &refresh)),
            )
            .child(
                ghost("Save a copy", "activity-save")
                    .disabled(s.exporting)
                    .on_press_tx(move |s, tx| {
                        session_export::activity(s, tx, export.clone());
                    }),
            );
    }
    let mut body = col()
        .key("activity-log")
        .w_full()
        .grow(1.)
        .shrink()
        .min_h(0.)
        .padding(12.)
        .gap(9.)
        .child(top)
        .child(
            text("Activity")
                .font(TextStyle::new(21., 600.).lh(27.))
                .color(c.text_base),
        );
    if let Some(task) = &s.current {
        body = body.child(
            text(&task.task.title)
                .font(TextStyle::new(13., 420.))
                .color(c.text_muted)
                .truncate(),
        );
    }
    if let Some(latest) = &log.details {
        body = body.child(details::view(latest));
    }
    let count = match &log.lines {
        Some(lines) if !lines.is_empty() => lines.len(),
        Some(_) => {
            return body
                .child(text("Actions will appear here as the agent works.").color(c.text_muted));
        }
        None => {
            return body.child(
                text(if s.status.is_empty() {
                    "Loading activity…"
                } else {
                    &s.status
                })
                .color(c.text_muted),
            );
        }
    };
    let rows = col()
        .growth(rune::GrowthSpec::default())
        .key("activity-entries")
        .w_full()
        .gap(8.)
        .virtual_rows(
            count,
            60.,
            |_: &Workspace, i| i.to_string().into(),
            |s: &Workspace, i| {
                let Some(line) = s
                    .activity
                    .as_ref()
                    .and_then(|l| l.lines.as_ref())
                    .and_then(|lines| lines.get(i))
                else {
                    return el();
                };
                let c = &kit().c;
                let mut entry = col()
                    .w_full()
                    .padding(11.)
                    .radius(7.)
                    .fill(c.layer_01)
                    .gap(3.);
                let detail = if let Some((time, event)) = line.split_once("  ") {
                    entry = entry.child(
                        text(time)
                            .font(TextStyle::new(12., 440.))
                            .selectable(true)
                            .color(c.text_muted),
                    );
                    event
                } else {
                    line
                };
                entry.child(
                    text(detail)
                        .font(TextStyle::new(13., 440.))
                        .selectable(true)
                        .color(c.text_base),
                )
            },
        );
    body.child(
        col()
            .w_full()
            .grow(1.)
            .min_h(0.)
            .scroll(ScrollSpec::default())
            .child(rows),
    )
}
