//! Left-hand sidebar widths are local to each layout and installation.
use crate::{
    Workspace,
    appearance::kit,
    appearance_preferences::{read_preference, save_preference},
};
use rune::{Cursor, El, Key, Phase, el};

pub(super) const EXPLORER_CONTENT_WIDTH: f32 = 209.;

#[derive(Clone, Copy)]
pub(super) enum Side {
    Inbox,
    Explorer,
}

impl Side {
    fn settings(self) -> (&'static str, &'static str, f32) {
        match self {
            Self::Inbox => ("inbox-width", "Resize session sidebar", 248.),
            Self::Explorer => (
                "explorer-width",
                "Resize file explorer",
                EXPLORER_CONTENT_WIDTH,
            ),
        }
    }

    pub fn load(self) -> f32 {
        let (key, _, default) = self.settings();
        read_preference(key)
            .and_then(|v| v.parse::<u16>().ok())
            .map_or(default, f32::from)
    }

    pub fn width(self, preferred: f32, available: f32) -> f32 {
        let width = if preferred > 0. {
            preferred
        } else {
            self.settings().2
        };
        self.clamp(width, available)
    }

    fn clamp(self, width: f32, available: f32) -> f32 {
        let min = match self {
            Self::Inbox => 176.,
            Self::Explorer => EXPLORER_CONTENT_WIDTH,
        };
        width.clamp(min, available.max(min))
    }

    fn update(self, s: &mut Workspace, width: f32) {
        match self {
            Self::Inbox => s.inbox_width = width,
            Self::Explorer => s.explorer_width = width,
        }
    }

    fn save(self, s: &mut Workspace, width: f32) {
        self.update(s, width);
        if let Err(error) = save_preference(self.settings().0, &(width.round() as u16).to_string())
        {
            s.status = error.into();
        }
    }

    pub fn divider(self, width: f32, max: f32) -> El {
        let (key, label, default) = self.settings();
        el().key(key)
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
                    Key::Home => default,
                    _ => return false,
                };
                self.save(s, self.width(desired, max));
                true
            })
            .on_drag(move |s: &mut Workspace, drag, _| {
                if drag.cancelled() {
                    self.update(s, s.resize_start);
                    return;
                }
                let resized = self.clamp(s.resize_start + drag.dx, max);
                match drag.phase {
                    Phase::Down => s.resize_start = width,
                    Phase::Move => self.update(s, resized),
                    Phase::Up => self.save(s, resized),
                }
            })
    }
}
