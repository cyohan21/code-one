use super::*;
use rune::{Cx, El, TextStyle, col, el, row, text, tok};

const MAXIMIZE: rune::Icon = rune::Icon {
    name: "terminal-maximize",
    view: 20.,
    body: r#"<path d="M7 3H3V7M13 3H17V7M17 13V17H13M7 17H3V13" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"/>"#,
};

impl Terminal {
    pub fn view(&self, _: &mut Cx<Workspace>) -> El {
        let p = crate::appearance::palette();
        let mut tabs = col()
            .w(120.)
            .min_w(80.)
            .shrink()
            .grow(1.)
            .min_h(0.)
            .gap(2.)
            .scroll(rune::ScrollSpec::default());
        for tab in &self.tabs {
            let id = tab.id.clone();
            let close_id = id.clone();
            let active = self.active == id;
            tabs = tabs.child(
                row()
                    .key(format!("terminal-tab-{id}"))
                    .w_full()
                    .center_y()
                    .min_h(28.)
                    .gap(4.)
                    .px(4.)
                    .radius(6.)
                    .fill(if active { p.control_off } else { p.bg })
                    .hover(p.hover)
                    .hover_group_focus()
                    .child(
                        control(
                            &format!("Terminal {}", tab.number),
                            &format!("terminal-select-{id}"),
                        )
                        .grow(1.)
                        .min_w(0.)
                        .on_press_tx(move |s: &mut Workspace, tx| {
                            selection::clear(s, tx);
                            s.terminal.active = id.clone();
                            s.terminal.blink_at = 0.;
                            s.terminal.status.clear();
                            tx.focus_when_shown("terminal-screen", false);
                        }),
                    )
                    .child(
                        action("×", "Close terminal", &format!("terminal-close-{close_id}"))
                            .group_opacity(0., 1.)
                            .disabled(self.busy(&close_id, "close"))
                            .on_press(move |s: &mut Workspace| {
                                if let Some(tab) = s.terminal.tabs.iter().find(|t| t.id == close_id)
                                {
                                    let workspace = tab.workspace.clone();
                                    let req = s.terminal.request(
                                        "close",
                                        &close_id,
                                        &workspace,
                                        json!({}),
                                    );
                                    s.terminal_request(req);
                                }
                            }),
                    ),
            );
        }
        let header = row()
            .w_full()
            .center_y()
            .gap(4.)
            .justify_end()
            .child(
                action("+", "New terminal", "terminal-new")
                    .disabled(self.busy("", "open") || self.busy("", "list"))
                    .on_press_tx(|s: &mut Workspace, tx| {
                        open(s, "");
                        tx.focus_when_shown("terminal-screen", false);
                    }),
            )
            .child(
                icon_action(
                    &MAXIMIZE,
                    if self.maximized {
                        "Restore terminal size"
                    } else {
                        "Maximize terminal"
                    },
                    "terminal-maximize",
                )
                .on_press(|s: &mut Workspace| s.terminal.maximized = !s.terminal.maximized),
            )
            .child(
                el().key("terminal-hide")
                    .role("button")
                    .label("Hide terminal panel")
                    .focusable(true)
                    .size(28., 26.)
                    .center()
                    .radius(5.)
                    .hover(p.hover)
                    .press(p.press)
                    .child(rune::icon(&rune_theme_opencode::icons::CHEVRON_DOWN, 16.).color(p.text))
                    .on_press(|s: &mut Workspace| s.terminal_panel = false),
            );
        let mut pane = col().grow(1.).min_w(0.).min_h(0.).w_full();
        if let Some(tab) = self.tabs.iter().find(|t| t.id == self.active) {
            let live = el()
                .key("terminal-screen")
                .selection_group(true)
                .on_selection_change(selection::changed)
                .role("textbox")
                .label("Interactive terminal")
                .focusable(true)
                .w_full()
                .grow(1.)
                .min_h(0.)
                .px(6.)
                .pt(4.)
                .fill(p.bg)
                .child(
                    text(&tab.screen)
                        .key("terminal-output")
                        .selectable(true)
                        .selection_color(crate::appearance::kit().c.text_accent.alpha(0.3))
                        .font(TextStyle::new(12., 400.).lh(16.).mono())
                        .color(p.text),
                )
                .children(
                    tab.cursor
                        .filter(|(row, _)| {
                            self.cursor_on
                                && !tab.selecting
                                && !tab.cursor_hidden
                                && !tab.exited
                                && tab.scroll == 0
                                && *row < tab.rows
                        })
                        .map(|(row, col)| {
                            let advance =
                                rune::text::advance("M", TextStyle::new(12., 400.).lh(16.).mono());
                            el().key("terminal-cursor")
                                .a11y_hidden()
                                .absolute(
                                    6. + col.min(tab.cols.saturating_sub(1)) as f32 * advance,
                                    5. + row as f32 * 16.,
                                )
                                .size(2., 14.)
                                .fill(p.text)
                        }),
                )
                .on_layout_tx(|s: &mut Workspace, rect, _| {
                    let char_width =
                        rune::text::advance("M", TextStyle::new(12., 400.).lh(16.).mono());
                    if let Some(tab) = s.terminal.active_mut() {
                        tab.desired = (
                            (((rect[3] - 4.) / 16.).floor() as u16).clamp(2, 200),
                            (((rect[2] - 12.) / char_width).floor() as u16).clamp(8, 500),
                        );
                    }
                })
                .on_press_tx(|_: &mut Workspace, tx| tx.focus("terminal-screen", false))
                .on_key_preview(selection::key)
                .on_paste(|s: &mut Workspace, paste, tx| {
                    selection::clear(s, tx);
                    s.terminal.queue(paste);
                })
                .on_wheel(|s: &mut Workspace, ev, tx| {
                    if ev.mods.ctrl || ev.mods.cmd || ev.dy == 0. {
                        return false;
                    }
                    selection::clear(s, tx);
                    if let Some(tab) = s.terminal.active_mut() {
                        tab.wheel += ev.dy;
                        let lines = (tab.wheel / 16.).trunc() as i32;
                        tab.wheel -= lines as f32 * 16.;
                        if lines != 0 {
                            tab.scroll = (tab.scroll as i64 + lines as i64)
                                .clamp(0, tab.history as i64)
                                as usize;
                            tab.viewport += 1;
                            tab.revision = None;
                        }
                    }
                    true
                });
            pane = pane.child(live);
            if !tab.status.is_empty() {
                pane = pane.child(
                    text(&tab.status)
                        .font(tok::type_::LABEL)
                        .color(p.text_secondary),
                );
            }
        } else {
            pane = pane.child(
                text(if self.busy("", "open") {
                    "Opening terminal…"
                } else {
                    "No terminals open"
                })
                .font(tok::type_::LABEL)
                .color(p.text_secondary),
            );
        }
        if !self.status.is_empty() {
            pane = pane.child(
                text(&self.status)
                    .font(tok::type_::LABEL)
                    .color(p.text_secondary),
            );
        }
        row()
            .grow(1.)
            .min_w(0.)
            .min_h(0.)
            .w_full()
            .px(6.)
            .pb(6.)
            .gap(6.)
            .child(pane)
            .child(
                col()
                    .w(120.)
                    .min_w(80.)
                    .shrink()
                    .h_full()
                    .min_h(0.)
                    .gap(4.)
                    .child(header)
                    .child(tabs),
            )
    }
}
fn control(label: &str, key: &str) -> El {
    let p = crate::appearance::palette();
    el().key(key)
        .role("button")
        .label(label)
        .focusable(true)
        .center()
        .h(26.)
        .px(7.)
        .radius(5.)
        .press(p.press)
        .child(text(label.to_owned()).font(tok::type_::LABEL).color(p.text))
}
fn action(symbol: &str, label: &str, key: &str) -> El {
    let p = crate::appearance::palette();
    el().key(key)
        .role("button")
        .label(label)
        .focusable(true)
        .center()
        .size(28., 26.)
        .radius(5.)
        .hover(p.hover)
        .press(p.press)
        .child(
            text(symbol.to_owned())
                .font(TextStyle::new(20., 400.).lh(24.))
                .color(p.text),
        )
}

fn icon_action(glyph: &'static rune::Icon, label: &str, key: &str) -> El {
    let p = crate::appearance::palette();
    el().key(key)
        .role("button")
        .label(label)
        .focusable(true)
        .center()
        .size(28., 26.)
        .radius(5.)
        .hover(p.hover)
        .press(p.press)
        .child(rune::icon(glyph, 18.).color(p.text))
}

const REOPEN: rune::Icon = rune::Icon {
    name: "terminal-reopen",
    view: 20.,
    body: r#"<path d="M5 12L10 7L15 12" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"/>"#,
};
pub(crate) fn reopen_button() -> El {
    let p = crate::appearance::palette();
    el().key("terminal-reopen")
        .role("button")
        .label("Show terminal panel")
        .focusable(true)
        .size(28., 28.)
        .center()
        .radius(6.)
        .fill(p.control_off)
        .hover(p.hover)
        .press(p.press)
        .child(rune::icon(&REOPEN, 16.).color(p.text))
        .on_press_tx(|s: &mut Workspace, tx| super::toggle(s, tx))
}
