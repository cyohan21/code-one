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
