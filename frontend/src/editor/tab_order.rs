//! Tab ordering is view metadata: dragging never changes the file or its working copy.
use super::{Editor, Workspace, session::TAB_STRIP};
use rune::{Drag, Phase, Tx};
use std::{collections::BTreeSet, time::Duration};

#[derive(Default)]
pub(super) struct Order {
    pub(super) paths: Vec<String>,
    pub(super) drop: Option<(String, bool)>,
    dragging: Option<(String, [f32; 2])>,
}

impl Editor {
    pub(super) fn tab_paths(&self) -> Vec<String> {
        let mut remaining = self
            .files
            .keys()
            .chain(self.session.lazy.keys())
            .map(String::as_str)
            .collect::<BTreeSet<_>>();
        let mut paths = self
            .session
            .order
            .paths
            .iter()
            .filter_map(|p| remaining.take(p.as_str()))
            .map(str::to_owned)
            .collect::<Vec<_>>();
        paths.extend(remaining.into_iter().map(str::to_owned));
        paths
    }
}

pub(super) fn drag(s: &mut Workspace, source: &str, drag: &Drag, tx: &mut Tx) {
    let order = &mut s.editor.session.order;
    if drag.cancelled() {
        order.dragging = None;
        order.drop = None;
        return;
    }
    let point = drag.window_point();
    if drag.phase == Phase::Up {
        order.dragging = None;
        target(source.to_owned(), point, true, tx);
    } else {
        order.dragging = Some((source.to_owned(), point));
        target(source.to_owned(), point, false, tx);
    }
}

pub(super) fn tick(editor: &Editor, tx: &mut Tx) {
    if let Some((source, point)) = &editor.session.order.dragging {
        target(source.clone(), *point, false, tx);
    }
}

fn target(source: String, [x, y]: [f32; 2], released: bool, tx: &mut Tx) {
    tx.read_elements(move |s: &mut Workspace, nodes, tx| {
        let Some(strip) = nodes.iter().find(|n| n.key.as_deref() == Some(TAB_STRIP)) else {
            return;
        };
        let [left, top, width, height] = strip.rect;
        let inside = x >= left && x < left + width && y >= top && y < top + height;
        let mut tabs = nodes
            .iter()
            .filter_map(|n| {
                let path = n.key.as_deref()?.strip_prefix("tab-chip/")?;
                (path != source).then_some((path, n.rect))
            })
            .collect::<Vec<_>>();
        tabs.sort_by(|a, b| a.1[0].total_cmp(&b.1[0]));
        let drop = inside
            .then(|| {
                tabs.iter()
                    .find(|(_, r)| x < r[0] + r[2] / 2.)
                    .map(|(p, _)| ((*p).to_owned(), false))
                    .or_else(|| tabs.last().map(|(p, _)| ((*p).to_owned(), true)))
            })
            .flatten();
        if released {
            s.editor.session.order.drop = None;
            if let Some((dest, after)) = drop {
                let mut paths = s.editor.tab_paths();
                if let Some(from) = paths.iter().position(|p| p == &source) {
                    let path = paths.remove(from);
                    if let Some(to) = paths.iter().position(|p| p == &dest) {
                        paths.insert(to + usize::from(after), path);
                        s.editor.session.order.paths = paths;
                    }
                }
            }
        } else {
            s.editor.session.order.drop = drop;
            // Keep scrolling while held at either edge, including without further pointer motion.
            let mut position = s.editor.session.tab_scroll.get();
            let step = if x < left + 28. {
                -12.
            } else if x > left + width - 28. {
                12.
            } else {
                0.
            };
            let next = (position.offset[0] + step).clamp(0., position.max[0]);
            if inside && next != position.offset[0] {
                position.offset[0] = next;
                s.editor.session.tab_scroll.set(position);
                tx.scroll_to_x(TAB_STRIP, next);
                tx.wake_after(Duration::from_millis(16));
            }
        }
    });
}
