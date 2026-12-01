use crate::{Workspace, appearance::kit};
use code_one_protocol::pastes::{self, Attachment};
use rune::{El, ScrollSpec, TextStyle, col, icon, row, text};
use rune_kit::{ScrollBar, ScrollBarStyle};
use rune_theme_opencode::icons;

#[derive(Default)]
pub(super) struct Pastes {
    pub items: Vec<Attachment<String>>,
    pub prefix: String,
    preview: Option<String>,
}

impl Pastes {
    pub(super) fn restore(&mut self, items: Vec<Attachment<&str>>) {
        self.items = items
            .into_iter()
            .map(|item| Attachment {
                name: item.name.map(str::to_owned),
                body: item.body.to_owned(),
            })
            .collect();
        self.prefix = pastes::prefix(&self.items);
        self.preview = None;
    }
}

pub(super) fn long(body: &str) -> bool {
    body.len() > pastes::INLINE_LIMIT && body.chars().nth(pastes::INLINE_LIMIT).is_some()
}

pub(super) fn paste(s: &mut Workspace, body: &str) -> bool {
    if !long(body) {
        return false;
    }
    crate::composer::history::accept(s);
    if body.len() > pastes::MAX_ATTACHMENT_BYTES {
        s.status =
            "Text attachments can be up to 1 MiB each. The full draft can be up to 1.25 MiB."
                .into();
        return true;
    }
    let selected = s.composer.focus.abs_diff(s.composer.anchor);
    if attach(
        s,
        Attachment {
            name: None,
            body: body.to_owned(),
        },
        selected,
    ) {
        s.composer.insert("");
        s.composer_options = Default::default();
    }
    true
}

pub(super) fn file(s: &mut Workspace, name: &str, body: String) {
    crate::composer::history::accept(s);
    attach(
        s,
        Attachment {
            name: Some(name.to_owned()),
            body,
        },
        0,
    );
}

fn attach(s: &mut Workspace, item: Attachment<String>, replaced: usize) -> bool {
    let other_bytes = s.wire().len() - s.pasted.prefix.len() - replaced;
    if item.body.len() <= pastes::MAX_ATTACHMENT_BYTES
        && other_bytes + item.body.len() <= pastes::MAX_DRAFT_BYTES
    {
        s.pasted.items.push(item);
        let prefix = pastes::prefix(&s.pasted.items);
        if other_bytes + prefix.len() <= pastes::MAX_DRAFT_BYTES {
            s.pasted.prefix = prefix;
            return true;
        }
        s.pasted.items.pop();
    }
    s.status =
        "Text attachments can be up to 1 MiB each. The full draft can be up to 1.25 MiB.".into();
    false
}

pub(super) fn remove_button(label: &str, key: &str) -> El {
    let c = &kit().c;
    crate::shell::tool(&icons::CLOSE_SMALL, label, key)
        .size(22., 22.)
        .radius(11.)
        .fill(c.layer_02)
        .border(1., c.border_muted)
        .pin(None, Some(3.), Some(3.), None)
        .group_opacity(0., 1.)
        .focus_ring(1., -1., c.border_focus)
        .press_on_return()
}

fn card(body: &str, kind: &str, key: &str) -> El {
    let c = &kit().c;
    let excerpt = body
        .trim_start()
        .lines()
        .next()
        .unwrap_or("")
        .chars()
        .take(60)
        .collect::<String>();
    row()
        .key(key)
        .role("button")
        .focusable(true)
        .label(format!("Open {kind}: {excerpt}"))
        .h(48.)
        .min_w(0.)
        .px(7.)
        .center_y()
        .gap(8.)
        .radius(8.)
        .hover(c.hover)
        .press(c.pressed)
        .child(
            row()
                .size(32., 32.)
                .center()
                .radius(7.)
                .fill(c.bg_deep)
                .child(icon(&icons::FILE_DOCUMENT, 18.).color(c.icon_muted)),
        )
        .child(
            col()
                .grow(1.)
                .shrink()
                .min_w(0.)
                .gap(2.)
                .child(
                    text(excerpt)
                        .font(TextStyle::new(13., 540.))
                        .color(c.text_base)
                        .truncate_fade(),
                )
                .child(
                    text(kind.to_owned())
                        .font(TextStyle::new(12., 420.))
                        .color(c.text_muted),
                ),
        )
}

pub(super) fn tray(s: &Workspace) -> El {
    let c = &kit().c;
    let mut tray = row().w_full().pt(10.).px(12.).gap(6.).scroll_x();
    for (i, item) in s.pasted.items.iter().enumerate() {
        let (title, kind, label) = match &item.name {
            Some(name) => (name, "File", format!("Remove file: {name}")),
            None => (&item.body, "Pasted text", "Remove pasted text".into()),
        };
        let open = card(title, kind, &format!("open-paste-{i}"))
            .pr(27.)
            .grow(1.)
            .shrink()
            .on_press(move |s: &mut Workspace| {
                s.pasted.preview = s.pasted.items.get(i).map(|item| item.body.clone())
            });
        let remove = remove_button(&label, &format!("remove-paste-{i}")).on_press(
            move |s: &mut Workspace| {
                if i < s.pasted.items.len() {
                    s.pasted.items.remove(i);
                    s.pasted.prefix = pastes::prefix(&s.pasted.items);
                }
            },
        );
        tray = tray.child(
            row()
                .w(226.)
                .hover_group_focus()
                .center_y()
                .radius(9.)
                .fill(c.layer_02)
                .border(1., c.border_muted)
                .child(open)
                .child(remove),
        );
    }
    tray
}

pub(super) fn sent(body: &str, index: usize) -> El {
    sent_card(
        body,
        body,
        "Message text",
        &format!("open-long-message-{index}"),
    )
}

pub(super) fn sent_card(title: &str, body: &str, kind: &str, key: &str) -> El {
    let open = card(title, kind, key);
    let body = body.to_owned();
    col().w_full().items_end().pt(8.).child(
        open.w(226.)
            .fill(kit().c.layer_02)
            .on_press(move |s: &mut Workspace| s.pasted.preview = Some(body.clone())),
    )
}

pub(super) fn dialog(s: &Workspace, root: El) -> El {
    let Some(body) = &s.pasted.preview else {
        return root;
    };
    let mut layers = Vec::new();
    rune_kit::Dialog::new("text-attachment-preview", "Full text")
        .open(true)
        .width((s.window_width - 32.).clamp(240., 640.))
        .on_close(|s: &mut Workspace| s.pasted.preview = None)
        .child(
            col()
                .key("text-attachment-scroll")
                .w_full()
                .grow(1.)
                .shrink()
                .min_h(0.)
                .px(16.)
                .pb(14.)
                .scroll(ScrollSpec::default())
                .child(
                    text(body.clone())
                        .key("text-attachment-content")
                        .w_full()
                        .wrap_anywhere()
                        .selectable(true)
                        .font(rune::tok::type_::BODY)
                        .color(kit().c.text_base),
                )
                .scroll_bar_styled(ScrollBarStyle::from_kit(kit()).inside().always_visible()),
        )
        .build(kit(), &mut layers);
    root.children(layers)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn inline_boundary_and_restored_attachment() {
        let mut s = Workspace::default();
        assert!(!paste(&mut s, &"日".repeat(2000)));
        s.composer = rune::TextEdit::new("replace me");
        s.composer.set_selection(0, 7);
        let body = "日".repeat(2001);
        assert!(paste(&mut s, &body));
        assert_eq!(s.composer.text, " me");
        let wire = s.wire().into_owned();
        s.restore_wire("");
        s.restore_wire(&wire);
        assert_eq!(s.pasted.items.len(), 1);
        assert_eq!(s.pasted.items[0].body, body);
        assert_eq!(s.composer.text, " me");
        assert_eq!(pastes::message(&wire), format!("{body}\n\n me"));
    }
}
