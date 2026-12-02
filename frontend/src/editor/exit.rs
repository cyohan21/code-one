//! Close/quit guards for dirty working copies.
use super::{
    Editor, Workspace, save,
    view::{button, small},
};
use rune::{El, Tx, col, row};
#[derive(Default)]
pub(super) struct Exit {
    pub(super) requested: Option<bool>, // true for app quit; false for current window
    saving: bool,
    discarding: bool,
    #[cfg(target_arch = "wasm32")]
    beforeunload: Option<wasm_bindgen::closure::Closure<dyn FnMut(web_sys::BeforeUnloadEvent)>>,
}
impl Editor {
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn defer_exit(&mut self, quit: bool) -> bool {
        if self.dirty() == 0 {
            return false;
        }
        self.exit.requested = Some(quit);
        self.exit.saving = false;
        true
    }
    pub(super) fn close_poll(&mut self, tx: &mut Tx) {
        #[cfg(target_arch = "wasm32")]
        self.unload_guard();
        if self.exit.discarding
            && self.dirty() == 0
            && let Some(quit) = self.exit.requested.take()
        {
            self.exit.discarding = false;
            finish(quit, tx);
        }
        if self.exit.saving && !self.pending_save() {
            self.exit.saving = false;
            if self.dirty() == 0
                && let Some(quit) = self.exit.requested.take()
            {
                finish(quit, tx);
            }
        }
    }
    pub(super) fn exit_dialog(&self) -> Option<El> {
        let quit = self.exit.requested?;
        let mut actions = row()
            .gap(6.)
            .child(
                button("Save all and close", "editor-exit-save")
                    .disabled(self.exit.saving)
                    .on_press(|s: &mut Workspace| {
                        let paths = s
                            .editor
                            .files
                            .iter()
                            .filter(|(_, b)| b.dirty)
                            .map(|(p, _)| p.clone())
                            .collect::<Vec<_>>();
                        s.editor.exit.saving = true;
                        for path in paths {
                            save(s, &path);
                        }
                    }),
            )
            .child(button("Discard and close", "editor-exit-discard").on_press(
                |s: &mut Workspace| {
                    let files = s
                        .editor
                        .files
                        .iter()
                        .filter(|(_, b)| b.dirty)
                        .map(|(k, _)| k.clone())
                        .collect::<Vec<_>>();
                    s.editor.exit.discarding = true;
                    for path in files {
                        s.editor
                            .request_action(&path, super::recovery::Action::Close);
                    }
                },
            ))
            .child(
                button("Keep editing", "editor-exit-cancel").on_press(|s: &mut Workspace| {
                    s.editor.exit.requested = None;
                    s.editor.exit.saving = false;
                    s.editor.exit.discarding = false;
                }),
            );
        if quit {
            actions = actions.child(
                button("Force quit", "editor-exit-force")
                    .help("Quit Code: One without saving unsaved files")
                    .on_press_tx(|s: &mut Workspace, tx| {
                        s.editor.exit.requested = None;
                        s.editor.exit.saving = false;
                        s.editor.exit.discarding = false;
                        finish(true, tx);
                    }),
            );
        }
        Some(
            col()
                .grow(1.)
                .w_full()
                .h_full()
                .center()
                .gap(12.)
                .child(small(&format!(
                    "Save changes to {} {} before closing?",
                    self.dirty(),
                    if self.dirty() == 1 { "file" } else { "files" }
                )))
                .child(small(&self.status).opacity(self.status.opacity()))
                .child(actions),
        )
    }
    #[cfg(target_arch = "wasm32")]
    fn unload_guard(&mut self) {
        use wasm_bindgen::{JsCast, closure::Closure};
        let Some(window) = web_sys::window() else {
            return;
        };
        match (self.dirty() > 0, self.exit.beforeunload.is_some()) {
            (true, false) => {
                let hook = Closure::wrap(Box::new(|event: web_sys::BeforeUnloadEvent| {
                    event.prevent_default();
                    event.set_return_value("Unsaved changes");
                }) as Box<dyn FnMut(_)>);
                if window
                    .add_event_listener_with_callback("beforeunload", hook.as_ref().unchecked_ref())
                    .is_ok()
                {
                    self.exit.beforeunload = Some(hook);
                }
            }
            (false, true) => {
                if let Some(hook) = self.exit.beforeunload.take() {
                    let _ = window.remove_event_listener_with_callback(
                        "beforeunload",
                        hook.as_ref().unchecked_ref(),
                    );
                }
            }
            _ => {}
        }
    }
}
fn finish(quit: bool, tx: &mut Tx) {
    if quit { tx.quit() } else { tx.close_window() }
}

#[cfg(target_arch = "wasm32")]
impl Drop for Exit {
    fn drop(&mut self) {
        use wasm_bindgen::JsCast;
        if let (Some(window), Some(hook)) = (web_sys::window(), self.beforeunload.take()) {
            let _ = window
                .remove_event_listener_with_callback("beforeunload", hook.as_ref().unchecked_ref());
        }
    }
}
