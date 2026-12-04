//! Restore tab positions after opening the session’s verified directory.
use super::{Editor, Workspace, open_file, recovery::Action, view::file_icon};
use rune::{El, ScrollPos, TextStyle, Tx, col, el, icon, row, text, time::Instant};
use rune_kit::{ScrollBar, ScrollBarStyle};
use rune_theme_opencode::icons;
use serde_json::{Value, json};
use std::{cell::Cell, collections::BTreeMap, rc::Rc, time::Duration};

pub(super) const TAB_STRIP: &str = "editor-tab-strip";
#[derive(Default)]
pub(super) struct SessionState {
    pub(super) lazy: BTreeMap<String, Value>,
    first: Option<String>,
    sent: Value,
    dirty_since: Option<Instant>,
    pub(super) tab_scroll: Rc<Cell<ScrollPos>>,
    pub(super) order: super::tab_order::Order,
}
impl SessionState {
    pub(super) fn saving_view(&self) -> bool {
        self.dirty_since.is_some()
    }
}
impl Editor {
    pub(super) fn restore_tabs(&mut self, previous: &Value) {
        self.session.sent = previous.clone();
        self.session.order.paths = previous["files"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|v| v["path"].as_str().map(str::to_owned))
            .collect();
        self.session.lazy = previous["files"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|v| Some((v["path"].as_str()?.to_owned(), v.clone())))
            .collect();
        self.session.first = previous["active"]
            .as_str()
            .filter(|p| self.session.lazy.contains_key(*p))
            .map(str::to_owned);
    }
    pub(super) fn recover_paths(&mut self, paths: &Value) {
        for path in paths
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
        {
            let tab = self.session.lazy.entry(path.into()).or_insert_with(||json!({"path":path,"scroll":[0,0],"caret":0,"anchor":0,"preview":path.ends_with(".ipynb")}));
            tab["recovered"] = json!(true);
            if self.session.first.is_none() {
                self.session.first = Some(path.into());
            }
        }
    }
    pub(super) fn select_remaining_tab(&mut self) {
        self.active = self.files.keys().next_back().cloned();
        if self.active.is_none() {
            self.session.first = self.session.lazy.keys().next_back().cloned();
        }
    }
    pub(super) fn recall_file(&mut self, path: &str) {
        if !self.session.order.paths.iter().any(|p| p == path) {
            self.session.order.paths.push(path.into());
        }
        let Some(view) = self.session.lazy.remove(path) else {
            return;
        };
        let Some(buf) = self.files.get_mut(path) else {
            return;
        };
        let bound = |v: &Value| {
            buf.edit
                .text
                .floor_char_boundary((v.as_u64().unwrap_or(0) as usize).min(buf.edit.text.len()))
        };
        buf.edit.anchor = bound(&view["anchor"]);
        buf.edit.focus = bound(&view["caret"]);
        if buf.preview != view["preview"].as_bool().unwrap_or(buf.preview) {
            let _ = buf.toggle();
        }
        let offset = |i: usize| view["scroll"][i].as_f64().unwrap_or_default() as f32;
        buf.viewport.scroll.set([offset(0), offset(1)]);
        buf.viewport.restore.set(true);
    }
    pub(super) fn view_tick(&mut self, tx: &mut Tx) -> Option<Value> {
        super::tab_order::tick(self, tx);
        if self.workspace.is_empty() {
            return None;
        }
        if let Some(path) = self.session.first.take()
            && self.active.is_none()
            && !self.pending.values().any(|r| r["op"] == "read")
        {
            return Some(self.track(json!({"op":"read","path":path})));
        }
        // Restored tabs arrive through a background read instead of the explorer's open action.
        if let Some(path) = self.active.as_ref()
            && self
                .files
                .get(path)
                .is_some_and(|b| b.preview && b.book.is_some())
            && !self.kernel_states.contains_key(path)
            && !self.busy(path, "kernelStatus")
        {
            return Some(self.track(json!({"op":"kernelStatus","path":path})));
        }
        if self
            .pending
            .values()
            .any(|r| r["op"] == "viewSet" || r["op"] == "read")
        {
            return None;
        }
        let active = &self.active;
        // Hidden image tabs retain their place and reload from their grant when selected.
        let side = self.explorer.side.as_ref();
        self.files.retain(|path, b| {
            if b.image.is_some() && Some(path) != active.as_ref() && Some(path) != side {
                self.session.lazy.insert(
                    path.clone(),
                    json!({"path":path,"preview":true,"scroll":[0,0],"caret":0,"anchor":0}),
                );
                return false;
            }
            true
        });
        let files = self.tab_paths().into_iter().filter_map(|path| {
            self.files.get(&path).map(|b| json!({"path":path,"scroll":b.viewport.scroll.get(),"caret":b.edit.focus,"anchor":b.edit.anchor,"preview":b.preview}))
                .or_else(|| self.session.lazy.get(&path).cloned())
        }).collect::<Vec<_>>();
        if files.len() > 64 {
            return None;
        }
        let layout = json!({"active":active,"files":files});
        if self.session.sent == layout {
            self.session.dirty_since = None;
            return None;
        }
        let since = self.session.dirty_since.get_or_insert_with(Instant::now);
        let elapsed = since.elapsed();
        if elapsed < Duration::from_millis(450) {
            tx.wake_after(Duration::from_millis(450) - elapsed);
            return None;
        }
        self.session.sent = layout.clone();
        self.session.dirty_since = None;
        Some(self.track(json!({"op":"viewSet","layout":layout})))
    }
    pub(super) fn tabs(&self) -> Option<El> {
        if self.files.is_empty() && self.session.lazy.is_empty() {
            return None;
        }
        let mut line = row().h(34.).px(6.).gap(4.).center_y();
        let paths = self.tab_paths();
        let c = &crate::appearance::kit().c;
        for path in &paths {
            let name = path.rsplit('/').next().unwrap_or(path);
            let selected = self.active.as_ref() == Some(path);
            let dirty = self.tab_dirty(path);
            let target = path.clone();
            let source = path.clone();
            let mut select = row()
                .key(format!("file-tab/{path}"))
                .role("button")
                .label(path)
                .help(path)
                .focusable(true)
                .h(26.)
                .pl(8.)
                .pr(3.)
                .gap(5.)
                .center_y()
                .radius(4.)
                .hover(c.hover)
                .drag_threshold(5.)
                .on_drag(move |s: &mut Workspace, drag, tx| {
                    super::tab_order::drag(s, &source, drag, tx)
                })
                .child(file_icon(path).a11y_hidden())
                .child(
                    text(if dirty {
                        format!("• {name}")
                    } else {
                        name.into()
                    })
                    .font(TextStyle::new(13., 500.).lh(16.))
                    .max_w(200.)
                    .truncate_fade()
                    .color(if selected { c.text_base } else { c.text_muted }),
                )
                .on_press(move |s: &mut Workspace| {
                    if s.editor.active.as_ref() != Some(&target) {
                        open_file(s, &target);
                    }
                });
            if selected {
                select = select.current(rune::Current::True);
            }
            let target = path.clone();
            let label = format!("Close {path}");
            let close = el()
                .key(format!("close-tab/{path}"))
                .role("button")
                .label(&label)
                .help(label)
                .focusable(true)
                .size(22., 24.)
                .radius(4.)
                .center()
                .hover(c.hover)
                .disabled(
                    self.busy(path, "save") || self.busy(path, "run") || self.busy(path, "read"),
                )
                .child(
                    icon(&icons::CLOSE_SMALL, 14.)
                        .color(c.icon_base)
                        .a11y_hidden(),
                )
                .on_press(move |s: &mut Workspace| close_tab(s, &target));
            let chip_key = format!("tab-chip/{path}");
            let mut chip = row()
                .key(&chip_key)
                .h(26.)
                .pr(2.)
                .center_y()
                .radius(5.)
                .fill(if selected { c.layer_03 } else { c.layer_02 })
                .child(select)
                .child(close);
            if let Some((target, after)) = &self.session.order.drop
                && target == path
            {
                chip = chip.child(el().size(2., 22.).fill(c.text_accent).a11y_hidden().pin(
                    (!after).then_some(-3.),
                    Some(2.),
                    after.then_some(-3.),
                    None,
                ));
            }
            if selected {
                chip = chip.child(el().absolute(0., 0.).a11y_hidden().on_mount(
                    move |_: &mut Workspace, tx| tx.scroll_into_view_in(TAB_STRIP, &chip_key),
                ));
            }
            line = line.child(chip);
        }
        let position = self.session.tab_scroll.clone();
        let strip = col()
            .key(TAB_STRIP)
            .w_full()
            .h(34.)
            .scroll_x()
            .on_scroll_offset(move |at| position.set(at))
            .on_wheel(|s: &mut Workspace, ev, tx| {
                let position = &s.editor.session.tab_scroll;
                let mut at = position.get();
                if at.max[0] <= 0. || ev.dy.abs() <= ev.dx.abs() || ev.mods.ctrl || ev.mods.cmd {
                    return false;
                }
                at.offset[0] = (at.offset[0] - ev.dy).clamp(0., at.max[0]);
                position.set(at);
                tx.scroll_to_x(TAB_STRIP, at.offset[0]);
                tx.live_only();
                true
            })
            .child(line)
            .scroll_bar_styled(
                ScrollBarStyle::native(c.border_muted, c.border_strong)
                    .horizontal()
                    .inside()
                    .webkit_parts(4., 0.5, 4.)
                    .always_visible(),
            );
        Some(strip)
    }
    fn tab_dirty(&self, path: &str) -> bool {
        self.files.get(path).is_some_and(|b| b.dirty)
            || self
                .session
                .lazy
                .get(path)
                .is_some_and(|v| v["recovered"] == true)
    }

    pub(super) fn forget_tab(&mut self, path: &str) {
        self.session.order.paths.retain(|p| p != path);
        self.session.lazy.remove(path);
        if self.session.first.as_deref() == Some(path) {
            self.session.first = self.session.lazy.keys().next_back().cloned();
        }
    }

    pub(super) fn move_tab_records(&mut self, map: impl Fn(&str) -> Option<String>) {
        self.session.order.paths = self
            .session
            .order
            .paths
            .iter()
            .filter_map(|p| map(p))
            .collect();
        for (path, mut view) in std::mem::take(&mut self.session.lazy) {
            if let Some(new) = map(&path) {
                view["path"] = json!(&new);
                self.session.lazy.insert(new, view);
            }
        }
    }
}

pub(super) fn close_tab(s: &mut Workspace, path: &str) {
    if s.editor.tab_dirty(path) {
        open_file(s, path);
        s.editor.discard = Some(path.to_owned());
    } else if s
        .editor
        .files
        .get(path)
        .is_some_and(|b| !b.draft.id.is_empty())
    {
        s.editor.request_action(path, Action::Close);
    } else {
        s.editor.close_file(path);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn restored_notebook_checks_its_kernel_once_including_after_failure() {
        let path = "saved.ipynb";
        let mut e = Editor {
            workspace: "grant".into(),
            active: Some(path.into()),
            ..Default::default()
        };
        e.files.insert(
            path.into(),
            super::super::Buffer::open(path, r#"{"nbformat":4,"cells":[]}"#, "r"),
        );
        let mut tx = Tx::default();
        let mut request = e.view_tick(&mut tx).expect("request kernel state");
        assert_eq!(request["op"], "kernelStatus");
        assert_eq!(request["path"], path);
        assert!(e.view_tick(&mut tx).is_none());
        request["error"] = json!("disconnected");
        e.receive(request);
        assert_eq!(e.kernel_states[path], "unknown");
        assert!(e.view_tick(&mut tx).is_none());
    }
}
