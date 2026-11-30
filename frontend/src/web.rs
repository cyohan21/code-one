use code_one_protocol::{HELLO, Hello, VERSION};
use gloo_net::http::Request;
use wasm_bindgen::JsValue;

pub fn token() -> Result<String, String> {
    let window = web_sys::window().ok_or("Browser window unavailable")?;
    let location = window.location();
    let store = window
        .session_storage()
        .ok()
        .flatten()
        .ok_or("Browser session storage unavailable")?;
    let hash = location.hash().unwrap_or_default();
    if let Some(value) = hash.strip_prefix("#connect=") {
        let path = location.pathname().map_err(|_| "Invalid location")?;
        window
            .history()
            .and_then(|history| history.replace_state_with_url(&JsValue::NULL, "", Some(&path)))
            .map_err(|_| "Cannot clear connection link")?;
        store
            .set_item("connection", value)
            .map_err(|_| "Cannot save connection")?;
    }
    store
        .get_item("connection")
        .ok()
        .flatten()
        .ok_or("Open the browser preview from Code: One.".into())
}

pub async fn connect() -> Result<(), String> {
    let response = Request::get(HELLO)
        .header("Authorization", &format!("Bearer {}", token()?))
        .send()
        .await
        .map_err(|e| e.to_string())?;
    if !response.ok() {
        return Err("Open the browser preview again to reconnect.".into());
    }
    let info: Hello = response.json().await.map_err(|e| e.to_string())?;
    if info.version != VERSION {
        return Err("Backend version mismatch. Reload after updating.".into());
    }
    Ok(())
}

#[wasm_bindgen::prelude::wasm_bindgen(start)]
pub fn start() {
    rune::run(super::app());
}

pub async fn command(
    cmd: &code_one_protocol::tasks::Command,
) -> Result<code_one_protocol::tasks::Reply, String> {
    let response = Request::post(code_one_protocol::tasks::COMMAND)
        .header("Authorization", &format!("Bearer {}", token()?))
        .json(cmd)
        .map_err(|e| e.to_string())?
        .send()
        .await
        .map_err(|e| e.to_string())?;
    if !response.ok() {
        return Err(response
            .text()
            .await
            .unwrap_or_else(|_| "Request failed".into()));
    }
    response.json().await.map_err(|e| e.to_string())
}

/// A browser tab initially follows the desktop view, then owns its navigation and panel.
pub(crate) fn remember_view(cmd: &code_one_protocol::tasks::Command) -> Result<(), String> {
    let store = web_sys::window()
        .and_then(|w| w.session_storage().ok().flatten())
        .ok_or("Browser session storage unavailable")?;
    store
        .set_item(
            "workspace.view",
            &serde_json::to_string(cmd).map_err(|e| e.to_string())?,
        )
        .map_err(|_| "Cannot remember this tab's view.".into())
}
pub(crate) fn restore_view() -> Option<code_one_protocol::tasks::Command> {
    let json = web_sys::window()?
        .session_storage()
        .ok()??
        .get_item("workspace.view")
        .ok()??;
    serde_json::from_str(&json).ok()
}

/// This guard is independent of the file editor's dirty buffers.
#[derive(Default)]
pub(crate) struct DraftExit(
    Option<wasm_bindgen::closure::Closure<dyn FnMut(web_sys::BeforeUnloadEvent)>>,
);
impl DraftExit {
    pub(crate) fn update(&mut self, dirty: bool) {
        use wasm_bindgen::{JsCast, closure::Closure};
        let Some(window) = web_sys::window() else {
            return;
        };
        if dirty && self.0.is_none() {
            let hook = Closure::wrap(Box::new(|e: web_sys::BeforeUnloadEvent| {
                e.prevent_default();
                e.set_return_value("");
            }) as Box<dyn FnMut(_)>);
            if window
                .add_event_listener_with_callback("beforeunload", hook.as_ref().unchecked_ref())
                .is_ok()
            {
                self.0 = Some(hook);
            }
        } else if !dirty && let Some(hook) = self.0.take() {
            let _ = window
                .remove_event_listener_with_callback("beforeunload", hook.as_ref().unchecked_ref());
        }
    }
}
impl Drop for DraftExit {
    fn drop(&mut self) {
        self.update(false);
    }
}
