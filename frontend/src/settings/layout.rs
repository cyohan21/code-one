//! Rune's General preferences layout picker.
use crate::{Workspace, appearance::kit};
use rune::{El, TextStyle, col, row, text};
use rune_kit::Select;

pub(super) fn row_view(s: &Workspace, overlays: &mut Vec<El>) -> El {
    let k = kit();
    let select = Select::new("code-one-layout-choice", &["Agent", "Editor"])
        .label("Interface layout")
        .current(Some(if s.editor_layout { "Editor" } else { "Agent" }))
        .open(s.layout_menu)
        .on_toggle(|s: &mut Workspace| s.layout_menu = !s.layout_menu)
        .on_close(|s: &mut Workspace| s.layout_menu = false)
        .on_choose(|s: &mut Workspace, choice, tx| {
            s.layout_menu = false;
            s.settings = None;
            s.inbox_drawer = false;
            s.editor_layout = choice == "Editor";
            s.remember();
            tx.blur();
            if !s.editor_layout {
                tx.focus_when_shown("composer", false);
            } else if !(s.narrow_window && s.panel_open()) && s.editor.primary_source_visible() {
                tx.focus_when_shown("editor-source", false);
            }
            tx.instant();
        })
        .build(k, overlays);
    let compact = s.window_width < 640.
        || rune::memo::layout_with("general-layout-card", |r| r[2] <= 520.).unwrap_or(false);
    let copy = col()
        .grow(1.)
        .shrink()
        .min_w(0.)
        .gap(8.)
        .child(
            text("Interface layout")
                .font(TextStyle::new(13., 530.).lh(16.).tracking(-0.04))
                .color(k.c.text_base)
                .wrap(),
        )
        .child(
            text("Switch between the agent conversation and the file editor.")
                .font(TextStyle::new(13., 440.).lh(20.))
                .color(k.c.text_muted)
                .wrap()
                .my(-3.5),
        );
    let setting = if compact {
        col()
            .child(copy.w_full())
            .child(row().w_full().justify_end().child(select))
    } else {
        row().center_y().child(copy).child(select)
    };
    col()
        .key("general-layout-card")
        .w_full()
        .px(20.)
        .radius(8.)
        .fill(k.c.layer_01)
        .box_shadow(rune::Shadow {
            inset: true,
            spread: 0.5,
            color: k.c.border_muted,
            ..Default::default()
        })
        .child(
            setting
                .key("setting-code-one-layout")
                .w_full()
                .py(20.)
                .gap(16.),
        )
}
