#[cfg(not(target_arch = "wasm32"))]
mod native;
#[cfg(target_arch = "wasm32")]
mod web;
use rune::{AppSpec, Cx, El, col, text, tok};
use std::sync::mpsc::{self, Receiver};

#[derive(Default)]
pub struct Workspace {
    status: String,
    handshake: Option<Receiver<String>>,
}
fn setup(s: &mut Workspace, wake: rune::Waker) {
    let (reply, receive) = mpsc::channel();
    s.handshake = Some(receive);
    s.status = "Connecting…".into();
    #[cfg(not(target_arch = "wasm32"))]
    std::thread::spawn(move || {
        let result = native::connect()
            .map(|_| "Connected".to_string())
            .unwrap_or_else(|e| e.to_string());
        let _ = reply.send(result);
        wake();
    });
    #[cfg(target_arch = "wasm32")]
    wasm_bindgen_futures::spawn_local(async move {
        let result = web::connect()
            .await
            .map(|_| "Connected".to_string())
            .unwrap_or_else(|error| error);
        let _ = reply.send(result);
        wake();
    });
}

fn view(s: &Workspace, _: &mut Cx<Workspace>) -> El {
    let palette = tok::theme(true);
    col()
        .w_full()
        .h_full()
        .center()
        .gap(12.)
        .fill(palette.bg)
        .child(
            text("Code: One")
                .font(tok::type_::TITLE)
                .color(palette.text),
        )
        .child(
            text(s.status.clone())
                .font(tok::type_::BODY)
                .color(palette.text_secondary),
        )
}

pub fn app() -> AppSpec<Workspace> {
    AppSpec {
        setup: Some(setup),
        poll: Some(|s, _, _| {
            if let Some(status) = s.handshake.as_ref().and_then(|rx| rx.try_recv().ok()) {
                s.status = status;
                s.handshake = None;
                true
            } else {
                false
            }
        }),
        ..AppSpec::new("Code: One", (1120., 760.), Workspace::default, view)
    }
}
