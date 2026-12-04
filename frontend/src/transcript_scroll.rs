//! Shared jump-to-latest control for the agent view and editor's agent panel.
use crate::{Workspace, appearance::kit};
use code_one_protocol::tasks::Command;
use rune::{El, Tx, row};
use rune_theme_opencode::icons::ARROW_DOWN_TO_LINE;

#[derive(Default)]
pub(crate) struct Scroll {
    away: bool,
    pending: Option<String>,
}

pub(crate) fn at_bottom(s: &mut Workspace, at: bool) -> bool {
    std::mem::replace(&mut s.transcript_scroll.away, !at) == at
}

pub(crate) fn button(s: &Workspace) -> Option<El> {
    let task = s.current.as_ref()?;
    if !s.transcript_scroll.away && task.newer.is_none() {
        return None;
    }
    let k = kit();
    Some(
        row()
            .key("jump-to-latest-dock")
            .pin(Some(0.), Some(-28.), Some(0.), None)
            .center()
            .child(
                crate::shell::tool(
                    &ARROW_DOWN_TO_LINE,
                    "Scroll to latest message",
                    "jump-to-latest",
                )
                .size(32., 32.)
                .radius(16.)
                .fill(k.c.layer_03)
                .border(1., k.c.border_muted)
                .disabled(s.busy)
                .on_press_tx(jump),
            ),
    )
}

fn jump(s: &mut Workspace, tx: &mut Tx) {
    let Some(task) = s.current.as_ref() else {
        return;
    };
    let paged = task.newer.is_some();
    let id = task.task.id.clone();
    s.transcript_find.reset();
    if paged {
        s.transcript_scroll.pending = Some(id.clone());
        s.request(Command::History {
            id,
            anchor: i64::MAX,
            older: true,
        });
    } else {
        tx.scroll_to_bottom("transcript-scroll");
    }
}

/// A history fetch must mount the actual latest page before starting its glide.
pub(crate) fn reveal(s: &mut Workspace, tx: &mut Tx) {
    let animated = s
        .transcript_scroll
        .pending
        .take()
        .as_deref()
        .is_some_and(|id| s.current.as_ref().is_some_and(|c| c.task.id == id));
    if animated {
        tx.scroll_to_bottom("transcript-scroll");
    } else {
        tx.scroll_to_bottom_instant("transcript-scroll");
    }
}
