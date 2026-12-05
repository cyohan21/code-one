//! Explorer selection is independent of the document currently being edited.
use super::{Editor, Workspace};
use rune::{Drag, El, ElementInfo, Key, KeyEvent, Phase, ScrollPos, Tx, el};
use std::{cell::Cell, collections::BTreeSet, rc::Rc, time::Duration};

pub(super) const SCROLL: &str = "explorer-selection-scroll";

#[derive(Default)]
pub(super) struct Selection {
    pub paths: BTreeSet<String>,
    pub scroll: Rc<Cell<ScrollPos>>,
    pub viewport: [f32; 4],
    sweep: BTreeSet<String>,
    press: Option<Press>,
    marquee: Option<([f32; 2], [f32; 2])>,
    generation: u64,
}
struct Press {
    source: String,
    additive: bool,
    focus: Option<String>,
}

impl Selection {
    pub fn only(&mut self, path: &str) {
        self.paths.clear();
        if !path.is_empty() {
            self.paths.insert(path.into());
        }
    }
    pub fn roots(&self, context: &str) -> Vec<String> {
        let paths = if self.paths.contains(context) {
            self.paths.iter().cloned().collect::<Vec<_>>()
        } else {
            vec![context.into()]
        };
        paths
            .iter()
            .filter(|p| {
                !p.is_empty()
                    && !paths
                        .iter()
                        .any(|parent| parent != *p && p.starts_with(&format!("{parent}/")))
            })
            .cloned()
            .collect()
    }
    pub fn overlay(&self) -> Option<El> {
        let (a, b) = self.marquee?;
        if a[0] == b[0] || a[1] == b[1] {
            return None;
        }
        let accent = crate::appearance::kit().c.text_accent;
        Some(
            el().key("explorer-selection-box")
                .absolute(a[0].min(b[0]), a[1].min(b[1]))
                .size((a[0] - b[0]).abs(), (a[1] - b[1]).abs())
                .fill(accent.alpha(0.12))
                .border(1., accent.alpha(0.7))
                .inert()
                .a11y_hidden(),
        )
    }
}

fn rows(nodes: &[ElementInfo]) -> impl Iterator<Item = (&str, [f32; 4])> {
    nodes
        .iter()
        .filter(|n| n.focusable && !n.exiting)
        .filter_map(|n| {
            let key = n.key.as_deref()?;
            key.strip_prefix("entry/")
                .or_else(|| key.strip_prefix("filtered/"))
                .map(|path| (path, n.rect))
        })
}

fn begin(s: &mut Workspace, source: &str, tx: &mut Tx) -> bool {
    let selection = &mut s.editor.tree_selection;
    let additive = tx.mods().primary();
    selection.generation = selection.generation.wrapping_add(1);
    selection.sweep = selection.paths.clone();
    selection.press = Some(Press {
        source: source.into(),
        additive,
        focus: s.editor.selected.clone(),
    });
    tx.focus("editor-tree", false);
    additive
}

pub(super) fn click(s: &mut Workspace, path: &str, tx: &mut Tx) -> bool {
    let selection = &mut s.editor.tree_selection;
    // Read the modifier at pointer-down, before a quick release can change it.
    // Accessibility/keyboard activation has no pointer-down and uses its own modifiers.
    let additive = selection
        .press
        .take()
        .filter(|p| p.source == path)
        .map_or_else(|| tx.mods().primary(), |p| p.additive);
    selection.generation = selection.generation.wrapping_add(1);
    if additive && path.is_empty() {
        tx.focus("editor-tree", false);
        return true;
    }
    s.editor.selected = (!path.is_empty()).then(|| path.into());
    if additive {
        if !path.is_empty() && !selection.paths.remove(path) {
            selection.paths.insert(path.into());
        } else {
            s.editor.selected = selection.paths.iter().next_back().cloned();
        }
        tx.focus("editor-tree", false);
        true
    } else {
        selection.only(path);
        false
    }
}

fn cancel(s: &mut Workspace) {
    let selection = &mut s.editor.tree_selection;
    if let Some(press) = selection.press.take() {
        selection.paths.clone_from(&selection.sweep);
        s.editor.selected = press.focus;
    }
    selection.marquee = None;
    selection.generation = selection.generation.wrapping_add(1);
    s.editor.drop_dir = None;
}

fn edge(s: &Workspace, g: &Drag, tx: &mut Tx) {
    if g.phase != Phase::Move {
        return;
    }
    let selection = &s.editor.tree_selection;
    let scroll = selection.scroll.get();
    let y = g.window_point()[1] - selection.viewport[1];
    let step = if y < 16. {
        -12.
    } else if y > selection.viewport[3] - 16. {
        12.
    } else {
        0.
    };
    let next = (scroll.offset[1] + step).clamp(0., scroll.max[1]);
    if next != scroll.offset[1] {
        tx.scroll_to_instant(SCROLL, 0., next);
        tx.drag_repeat_after(Duration::from_millis(30));
    }
}

pub(super) fn drag(s: &mut Workspace, source: &str, g: &mut Drag, tx: &mut Tx) {
    if g.phase == Phase::Down {
        g.data = if begin(s, source, tx) { 1. } else { 0. };
        return;
    }
    if g.cancelled() {
        cancel(s);
        return;
    }
    // Down/Up without crossing the threshold is a click, never a move or sweep.
    if g.phase == Phase::Move {
        if g.data == 0. {
            if !s.editor.tree_selection.paths.contains(source) {
                s.editor.tree_selection.only(source);
                s.editor.selected = Some(source.into());
            }
            g.data = 3.;
        } else if g.data == 1. {
            g.data = 2.;
        }
    }
    if g.data == 3. {
        if g.phase == Phase::Up {
            s.editor.tree_selection.press = None;
        }
        super::drag::drag(s, source, g, tx);
        return;
    }
    if g.data != 2. {
        return;
    }
    edge(s, g, tx);
    let point = g.window_point();
    let source = source.to_owned();
    let generation = s.editor.tree_selection.generation;
    let workspace = s.editor.workspace.clone();
    if g.phase == Phase::Up {
        s.editor.tree_selection.press = None;
    }
    tx.read_elements(move |s: &mut Workspace, nodes, tx| {
        if s.editor.workspace != workspace || s.editor.tree_selection.generation != generation {
            return;
        }
        let rows = rows(nodes).collect::<Vec<_>>();
        let from = rows.iter().position(|(path, _)| *path == source);
        let to = rows
            .iter()
            .enumerate()
            .min_by(|(_, (_, a)), (_, (_, b))| {
                (point[1] - a[1] - a[3] / 2.)
                    .abs()
                    .total_cmp(&(point[1] - b[1] - b[3] / 2.).abs())
            })
            .map(|(i, _)| i);
        if let (Some(from), Some(to)) = (from, to) {
            let mut paths = s.editor.tree_selection.sweep.clone();
            paths.extend(
                rows[from.min(to)..=from.max(to)]
                    .iter()
                    .map(|(p, _)| p.to_string()),
            );
            s.editor.tree_selection.paths = paths;
            s.editor.selected = Some(rows[to].0.into());
        } else {
            tx.live_only();
        }
    });
}

pub(super) fn marquee(s: &mut Workspace, g: &mut Drag, tx: &mut Tx) {
    if g.phase == Phase::Down {
        g.data = if begin(s, "", tx) { 1. } else { 0. };
        let start = [
            g.start_x,
            g.start_y + s.editor.tree_selection.scroll.get().offset[1],
        ];
        s.editor.tree_selection.marquee = Some((start, start));
        return;
    }
    if g.cancelled() {
        cancel(s);
        return;
    }
    if g.phase == Phase::Move {
        g.data = if g.data == 1. || g.data == 2. { 2. } else { 3. };
    }
    if g.data < 2. {
        return;
    }
    let scroll = s.editor.tree_selection.scroll.get().offset[1];
    let a = s
        .editor
        .tree_selection
        .marquee
        .map_or([g.start_x, g.start_y + scroll], |(a, _)| a);
    let b = [g.x.clamp(0., g.w), g.y.clamp(0., g.h) + scroll];
    s.editor.tree_selection.marquee = Some((a, b));
    let additive = g.data == 2.;
    let generation = s.editor.tree_selection.generation;
    let workspace = s.editor.workspace.clone();
    edge(s, g, tx);
    if g.phase == Phase::Up {
        s.editor.tree_selection.marquee = None;
        s.editor.tree_selection.press = None;
    }
    tx.read_elements(move |s: &mut Workspace, nodes, tx| {
        if s.editor.workspace != workspace || s.editor.tree_selection.generation != generation {
            return;
        }
        let Some(view) = nodes.iter().find(|n| n.key.as_deref() == Some(SCROLL)) else {
            return;
        };
        let y = view.rect[1] - s.editor.tree_selection.scroll.get().offset[1];
        let bounds = [
            view.rect[0] + a[0].min(b[0]),
            y + a[1].min(b[1]),
            (a[0] - b[0]).abs(),
            (a[1] - b[1]).abs(),
        ];
        let mut paths = if additive {
            s.editor.tree_selection.sweep.clone()
        } else {
            BTreeSet::new()
        };
        let mut last = None;
        for (path, r) in rows(nodes) {
            if r[0] < bounds[0] + bounds[2]
                && r[0] + r[2] > bounds[0]
                && r[1] < bounds[1] + bounds[3]
                && r[1] + r[3] > bounds[1]
            {
                paths.insert(path.into());
                last = Some(path.into());
            }
        }
        if paths == s.editor.tree_selection.paths {
            tx.live_only();
        }
        s.editor.tree_selection.paths = paths;
        s.editor.selected =
            last.or_else(|| s.editor.tree_selection.paths.iter().next_back().cloned());
    });
}

pub(super) fn background(s: &mut Workspace, tx: &mut Tx) {
    click(s, "", tx);
    tx.focus("editor-tree", false);
}

pub(super) fn key(s: &mut Workspace, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if s.editor.explorer.form.is_some()
        || s.editor.explorer.filter.focused
        || s.editor.target.is_some()
    {
        return false;
    }
    if ev.key == Key::Escape && s.editor.tree_selection.press.is_some() {
        cancel(s);
        tx.cancel_pointer();
        return true;
    }
    if ev.edit_command() != Some('a') || ev.mods.alt || ev.mods.shift {
        return false;
    }
    s.editor.tree_selection.generation = s.editor.tree_selection.generation.wrapping_add(1);
    tx.read_elements(|s: &mut Workspace, nodes, _| {
        s.editor.tree_selection.paths = rows(nodes).map(|(p, _)| p.to_owned()).collect();
        s.editor.selected = rows(nodes).last().map(|(p, _)| p.to_owned());
    });
    true
}

impl Editor {
    pub(super) fn selected_paths(&self, context: &str) -> Vec<String> {
        if self.tree_selection.paths.contains(context) {
            self.tree_selection.paths.iter().cloned().collect()
        } else {
            vec![context.into()]
        }
    }
}
