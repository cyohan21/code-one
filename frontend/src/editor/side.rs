//! The secondary editor uses the same working copy, save checks and undo history as the main tab.
use super::inline::Surface;
use super::{
    Editor, Workspace, request, save,
    view::{button, code_style, small, tone},
};
use rune::{El, col, row, text_input};
use serde_json::json;

pub(super) fn open(s: &mut Workspace, path: &str) {
    s.editor.explorer.history = None;
    s.editor.explorer.side = Some(path.to_owned());
    if !s.editor.files.contains_key(path) {
        request(s, json!({"op":"read","path":path,"side":true}));
    }
}

pub(super) fn view(e: &Editor, main: El) -> El {
    if let Some((path, history)) = &e.explorer.history {
        let pane = col()
            .grow(1.)
            .w(0.)
            .min_w(0.)
            .h_full()
            .border_sides([0., 0., 0., 1.], tone("border-border-base"))
            .child(
                row()
                    .h(34.)
                    .gap(5.)
                    .w_full()
                    .px(8.)
                    .child(
                        small(&format!("Timeline · {path}"))
                            .grow(1.)
                            .truncate_fade(),
                    )
                    .child(
                        button("Close", "explorer-timeline-close")
                            .on_press(|s: &mut Workspace| s.editor.explorer.history = None),
                    ),
            )
            .child(
                col()
                    .w_full()
                    .min_h(0.)
                    .grow(1.)
                    .padding(8.)
                    .scroll(rune::ScrollSpec::default())
                    .child(
                        rune::text(history.clone())
                            .font(code_style())
                            .color(tone("text-text-base"))
                            .wrap()
                            .selectable(true),
                    ),
            );
        return row()
            .grow(1.)
            .h_full()
            .min_w(0.)
            .child(main.w(0.).grow(1.))
            .child(pane);
    }
    let Some(path) = &e.explorer.side else {
        return main;
    };
    let heading = row()
        .h(34.)
        .w_full()
        .px(8.)
        .gap(6.)
        .center_y()
        .child(small(path).grow(1.).min_w(0.).truncate_fade())
        .child(
            button("Close", "explorer-side-close")
                .label("Close side editor")
                .on_press(|s: &mut Workspace| s.editor.explorer.side = None),
        );
    let mut side = col()
        .grow(1.)
        .w(0.)
        .min_w(0.)
        .h_full()
        .border_sides([0., 0., 0., 1.], tone("border-border-base"))
        .child(heading);
    if let Some(image) = e.files.get(path).and_then(|b| b.image.as_ref()) {
        side = side.child(image.view(path, true));
    } else if let Some(buf) = e.files.get(path) {
        if let Some(selection) = super::selection::button(buf, true) {
            side = side.child(selection);
        }
        let edit = path.clone();
        let change = edit.clone();
        let blur = edit.clone();
        let keys = edit.clone();
        let saving = edit.clone();
        let field = text_input(&buf.edit, code_style())
            .key("explorer-side-source")
            .label(format!("Edit {path} in side editor"))
            .w_full()
            .min_h(buf.viewport.height())
            .min_w(buf.viewport.width(code_style()))
            .padding(10.)
            .wrap()
            .by_line()
            .spellcheck(false)
            .color(tone("text-text-base"))
            .spans(if buf.viewport.large() {
                buf.viewport.paint(path, &buf.edit.text)
            } else {
                buf.syntax.clone()
            })
            .on_edit(move |s: &mut Workspace| s.editor.files.get_mut(&edit).unwrap().editing())
            .on_input_change(move |s: &mut Workspace, _| {
                if let Some(b) = s.editor.files.get_mut(&change) {
                    b.note_change();
                    b.changed();
                    s.editor.inline.edited(Surface::Side);
                }
            })
            .on_focus_change(move |s: &mut Workspace, focused, _| {
                if focused {
                    s.editor.selection_file = Some(blur.clone());
                }
                if !focused && let Some(b) = s.editor.files.get_mut(&blur) {
                    b.finish_burst();
                    s.editor.inline.blurred(Surface::Side);
                }
            })
            .on_key_preview(move |s: &mut Workspace, ev, tx| {
                super::view::shortcut(s, &keys, Surface::Side, ev, tx)
            });
        side = side
            .child(
                row()
                    .w_full()
                    .px(8.)
                    .gap(5.)
                    .child(
                        small(if buf.dirty {
                            "Unsaved changes"
                        } else {
                            "Editing"
                        })
                        .grow(1.),
                    )
                    .child(
                        button("Save", "explorer-side-save")
                            .disabled(!buf.dirty || e.busy(path, "save"))
                            .on_press(move |s: &mut Workspace| save(s, &saving)),
                    ),
            )
            .child(
                col()
                    .key("explorer-side-scroll")
                    .w_full()
                    .min_h(0.)
                    .grow(1.)
                    .scroll_xy()
                    .child(
                        e.inline
                            .preview(col().w_full().child(field), path, Surface::Side, buf),
                    ),
            );
    } else {
        side = side.child(small("Opening file…"));
    }
    row()
        .grow(1.)
        .h_full()
        .min_w(0.)
        .child(main.w(0.).grow(1.))
        .child(side)
}
