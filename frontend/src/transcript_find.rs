use crate::{Workspace, appearance::kit};
use code_one_protocol::{
    tasks::{Command, Reply},
    transcript::Match,
};
use rune::{El, Key, KeyEvent, TextEdit, Tx, col, row, text, text_input, tok};
use rune_theme_opencode::icons as glyph;
use std::time::Duration;

#[derive(Default)]
pub(crate) struct Find {
    task: Option<String>,
    input: TextEdit,
    ticket: u64,
    due: Option<f64>,
    hit: Option<Match>,
    status: String,
    jump: bool,
    center_at: Option<f64>,
    pub(crate) viewport_height: f32,
    focus_on_layout: bool,
}
impl Find {
    pub(crate) fn reset(&mut self) {
        let ticket = self.ticket.wrapping_add(1);
        *self = Self {
            ticket,
            ..Default::default()
        };
    }
    pub(crate) fn range_for_row(&self, row: usize) -> Option<std::ops::Range<usize>> {
        let hit = self.hit.as_ref().filter(|_| row == 0)?;
        Some(hit.at.offset..hit.at.offset + hit.found.len())
    }
    pub(crate) fn shown(&self, s: &Workspace) -> bool {
        self.task.is_some()
            && self.task.as_deref() == s.current.as_ref().map(|c| c.task.id.as_str())
    }
}
pub(crate) fn open(s: &mut Workspace, tx: &mut Tx) {
    if let Some(c) = s.current.as_ref().filter(|c| !c.task.parked) {
        if s.transcript_find.task.as_ref() != Some(&c.task.id) {
            s.transcript_find.reset();
            s.transcript_find.task = Some(c.task.id.clone());
            s.transcript_find.focus_on_layout = true;
        }
        tx.focus_when_shown("transcript-query", true);
        tx.select_all_text("transcript-query");
    }
}
fn close(s: &mut Workspace, tx: &mut Tx) {
    s.transcript_find.reset();
    tx.focus_when_shown("composer", false);
}
pub(crate) fn shortcut(s: &mut Workspace, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if s.settings.is_some()
        || s.activity.is_some()
        || s.fork.is_some()
        || s.session_menu.is_some()
        || s.rename_session.is_some()
        || s.command_palette.is_some()
        || s.starting()
    {
        return false;
    }
    let is_find = matches!(&ev.key, Key::Command('f' | 'F'))
        || matches!(&ev.key,Key::Text(k) if k.eq_ignore_ascii_case("f"));
    if ev.mods.primary() && !ev.mods.shift && !ev.mods.alt && is_find {
        open(s, tx);
        return true;
    }
    if ev.key == Key::Escape && s.transcript_find.shown(s) {
        close(s, tx);
        return true;
    }
    false
}
fn search(s: &mut Workspace, reverse: bool) {
    let f = &mut s.transcript_find;
    let Some(id) = f.task.clone() else { return };
    if f.input.text.is_empty() {
        return;
    }
    f.due = None;
    f.ticket = f.ticket.wrapping_add(1);
    f.status = "Searching…".into();
    let request = Command::FindText {
        id,
        query: f.input.text.clone(),
        ticket: f.ticket,
        after: f.hit.as_ref().map(|m| m.at),
        reverse,
    };
    s.send_command(request, false);
}
fn edited(s: &mut Workspace) {
    let f = &mut s.transcript_find;
    f.ticket = f.ticket.wrapping_add(1);
    f.hit = None;
    f.status.clear();
    f.center_at = None;
    f.jump = false;
    f.due = (!f.input.text.is_empty()).then_some(s.now + 0.12);
}
pub(crate) fn tick(s: &mut Workspace, tx: &mut Tx) {
    if !s.transcript_find.shown(s) || s.settings.is_some() {
        return;
    }
    if s.transcript_find.jump {
        tx.scroll_to_y("transcript-scroll", 0.);
        s.transcript_find.center_at = Some(s.now + 0.04);
        s.transcript_find.jump = false;
    }
    if let Some(due) = s.transcript_find.center_at {
        if due <= s.now {
            let tool_output = s
                .current
                .as_ref()
                .and_then(|c| c.messages.first())
                .is_some_and(|m| m.role == "tool");
            // Tool results scroll inside their own bounded viewport. Center the
            // inline highlight there, rather than below that viewport's edge.
            let height = if tool_output {
                s.transcript_find.viewport_height.min(180.)
            } else {
                s.transcript_find.viewport_height
            };
            tx.scroll_key_center_at("transcript-active-match", height * 0.5);
            s.transcript_find.center_at = None;
        } else {
            tx.wake_after(Duration::from_secs_f64(due - s.now));
        }
    }
    if let Some(due) = s.transcript_find.due {
        if due <= s.now {
            search(s, false)
        } else {
            tx.wake_after(Duration::from_secs_f64(due - s.now))
        }
    }
}
pub(crate) fn receive(s: &mut Workspace, id: &str, ticket: u64, reply: Result<Reply, String>) {
    if !s.transcript_find.shown(s)
        || s.transcript_find.task.as_deref() != Some(id)
        || s.transcript_find.ticket != ticket
    {
        return;
    }
    let f = &mut s.transcript_find;
    match reply {
        Ok(Reply::TextMatch(Some((hit, page)))) => {
            if let Some(c) = &mut s.current {
                c.older = page.older;
                c.newer = page.newer;
                c.messages = page.messages;
            }
            f.status = if hit.wrapped {
                "Wrapped".into()
            } else {
                String::new()
            };
            f.hit = Some(hit);
            f.jump = true;
        }
        Ok(Reply::TextMatch(None)) => {
            f.hit = None;
            f.status = "No matches".into();
        }
        Err(error) => f.status = error,
        _ => f.status = "Could not read the search result".into(),
    }
}
pub(crate) fn bar(s: &Workspace) -> Option<El> {
    let f = &s.transcript_find;
    if !f.shown(s) {
        return None;
    }
    let c = &kit().c;
    let field = text_input(&f.input, tok::type_::BODY)
        .key("transcript-query")
        .label("Find in conversation")
        .on_layout_tx(|s: &mut Workspace, _, tx| {
            if std::mem::take(&mut s.transcript_find.focus_on_layout) {
                tx.focus("transcript-query", true);
                tx.select_all_text("transcript-query");
            }
        })
        .placeholder("Find in conversation", c.text_faint)
        .single_line()
        .color(c.text_base)
        .min_w(30.)
        .grow(1.)
        .shrink()
        .on_edit(|s: &mut Workspace| &mut s.transcript_find.input)
        .on_input_change(|s: &mut Workspace, _| edited(s))
        .on_input_key(|s: &mut Workspace, e, tx| {
            if e.key == Key::Enter {
                search(s, e.mods.shift);
                true
            } else if e.key == Key::Escape {
                close(s, tx);
                true
            } else {
                false
            }
        });
    let control = |label: &str, key: &str, graphic: El| {
        row()
            .key(key)
            .role("button")
            .label(label)
            .help(label)
            .focusable(true)
            .preserve_focus_on_press(true)
            .size(20., 20.)
            .center()
            .radius(4.)
            .hover(c.hover)
            .press(c.pressed)
            .child(graphic)
    };
    let arrow = || rune::icon(&glyph::CHEVRON_DOWN, 16.).color(c.icon_muted);
    let no_hit = f.hit.is_none();
    let mut bar = col()
        .w_full()
        .px(16.)
        .items_end()
        .gap(3.)
        .child(
            row()
                .key("find-bar")
                .w(240.)
                .h(28.)
                .pl(8.)
                .pr(4.)
                .gap(4.)
                .center_y()
                .radius(6.)
                .border(1., c.border_muted)
                .fill(c.bg_base)
                .child(rune::icon(&glyph::MAGNIFYING_GLASS, 16.).color(c.icon_muted))
                .child(field)
                .child(
                    control(
                        "Previous match",
                        "find-previous",
                        arrow().rotate(std::f32::consts::PI),
                    )
                    .disabled(no_hit)
                    .on_press(|s: &mut Workspace| search(s, true)),
                )
                .child(
                    control("Next match", "find-next", arrow())
                        .disabled(no_hit)
                        .on_press(|s: &mut Workspace| search(s, false)),
                )
                .child(
                    control(
                        "Close find",
                        "find-close",
                        rune::icon(&glyph::XMARK_SMALL, 16.).color(c.icon_muted),
                    )
                    .on_press_tx(close),
                ),
        )
        .children((!f.status.is_empty()).then(|| text(&f.status).color(c.text_muted)));
    if let Some(hit) = &f.hit {
        let flat = |t: &str| t.replace(['\n', '\r'], " ");
        bar = bar.child(
            row()
                .max_w(400.)
                .key("find-excerpt")
                .child(
                    text(flat(&hit.before))
                        .shrink()
                        .truncate()
                        .color(c.text_muted),
                )
                .child(
                    text(flat(&hit.found))
                        .key("matched-text")
                        .shrink()
                        .truncate()
                        .fill(c.layer_03)
                        .color(c.text_accent),
                )
                .child(
                    text(flat(&hit.after))
                        .shrink()
                        .truncate()
                        .color(c.text_muted),
                ),
        );
    }
    Some(bar)
}
