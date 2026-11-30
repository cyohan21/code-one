use serde::{Deserialize, Serialize};

pub const VERSION: u16 = 2;
pub const HELLO: &str = "/api/hello";

#[derive(Serialize, Deserialize)]
pub struct Hello {
    pub version: u16,
    pub instance: String,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Connection {
    pub port: u16,
    pub token: String,
}

impl Connection {
    pub fn origin(&self) -> String {
        format!("http://127.0.0.1:{}", self.port)
    }
}

#[cfg(not(target_arch = "wasm32"))]
pub fn profile() -> std::io::Result<std::path::PathBuf> {
    if let Some(path) = std::env::var_os("CODE_ONE_PROFILE") {
        return Ok(path.into());
    }
    dirs::data_local_dir()
        .map(|root| root.join("Openly").join("Code One"))
        .ok_or_else(|| std::io::Error::other("Cannot locate the current user's application data"))
}
pub mod tasks;
