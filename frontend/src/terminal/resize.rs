//! Resize the terminal without replacing its PTY or losing its restored panel height.
use super::{Terminal, Workspace};
use rune::{Cursor, El, Key, Phase, Tx, el};

const MIN_HEIGHT: f32 = 96.;
const EDITOR_SPACE: f32 = 120.;

impl Terminal {
    fn max_height(&self) -> f32 {
        (self.available_height - EDITOR_SPACE).max(MIN_HEIGHT)
    }
    pub(crate) fn panel_height(&self) -> f32 {
        let preferred = if self.height > 0. { self.height } else { 224. };
        preferred.clamp(MIN_HEIGHT, self.max_height())
    }
    pub(crate) fn measure_panel(&mut self, height: f32, tx: &mut Tx) {
        if (self.available_height - height).abs() > 0.5 {
            self.available_height = height;
        } else {
            tx.live_only();
        }
    }
    pub(crate) fn divider(&self) -> El {
        let p = crate::appearance::palette();
        let height = self.panel_height();
        el().key("terminal-divider")
            .role("separator")
            .label("Resize terminal panel")
            .help("Drag to resize terminal height")
            .focusable(true)
            .cursor(Cursor::ResizeRow)
            .w_full()
            .h(6.)
            .center_y()
            .hover(p.hover)
            .child(
                el().h(1.)
                    .w_full()
                    .fill(crate::appearance::kit().c.border_muted),
            )
            .on_key(|s: &mut Workspace, ev, _| {
                let delta = match ev.key {
                    Key::Up => 24.,
                    Key::Down => -24.,
                    _ => return false,
                };
                s.terminal.height =
                    (s.terminal.panel_height() + delta).clamp(MIN_HEIGHT, s.terminal.max_height());
                true
            })
            .on_drag(move |s: &mut Workspace, drag, _| match drag.phase {
                Phase::Down => drag.data = height,
                Phase::Move => {
                    s.terminal.height =
                        (drag.data - drag.dy).clamp(MIN_HEIGHT, s.terminal.max_height())
                }
                Phase::Up if drag.cancelled() => s.terminal.height = drag.data,
                Phase::Up => (),
            })
    }
}
