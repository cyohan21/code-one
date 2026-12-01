//! Session sidebar resizing and local width preference.
use crate::{
    Workspace,
    appearance::kit,
    appearance_preferences::{read_preference, save_preference},
};
use rune::{Cursor, El, Key, Phase, el};

const KEY: &str = "inbox-width";
const DEFAULT_WIDTH: f32 = 248.;
const MIN_WIDTH: f32 = 176.;

pub(super) fn load() -> f32 {
    read_preference(KEY)
        .and_then(|v| v.parse::<u16>().ok())
        .map_or(DEFAULT_WIDTH, f32::from)
}

pub(super) fn width(preferred: f32, available: f32) -> f32 {
    let desired = if preferred > 0. {
        preferred
    } else {
        DEFAULT_WIDTH
    };
    clamp(desired, available)
}

fn clamp(width: f32, available: f32) -> f32 {
    width.clamp(MIN_WIDTH, available.max(MIN_WIDTH))
}

fn save(s: &mut Workspace, width: f32) {
    s.inbox_width = width;
    if let Err(error) = save_preference(KEY, &(width.round() as u16).to_string()) {
        s.status = error.into();
    }
}

pub(super) fn divider(width: f32, max: f32) -> El {
    let label = "Resize session sidebar";
    el().key(KEY)
        .role("separator")
        .label(label)
        .help(label)
        .focusable(true)
        .cursor(Cursor::ResizeColumn)
        .w(7.)
        .pin(None, Some(0.), Some(0.), Some(0.))
        .center()
        .hover_group_focus()
        .child(
            el().w(2.)
                .h_full()
                .fill(kit().c.border_focus)
                .group_opacity(0., 1.),
        )
        .focus_ring(1., -1., kit().c.border_focus)
        .on_key(move |s: &mut Workspace, ev, _| {
            let desired = match ev.key {
                Key::Left => width - 16.,
                Key::Right => width + 16.,
                Key::Home => DEFAULT_WIDTH,
                _ => return false,
            };
            save(s, clamp(desired, max));
            true
        })
        .on_drag(move |s: &mut Workspace, drag, _| {
            if drag.cancelled() {
                s.inbox_width = s.resize_start;
                return;
            }
            let resized = clamp(s.resize_start + drag.dx, max);
            match drag.phase {
                Phase::Down => s.resize_start = width,
                Phase::Move => s.inbox_width = resized,
                Phase::Up => save(s, resized),
            }
        })
}
