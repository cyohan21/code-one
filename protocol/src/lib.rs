use serde::{Deserialize, Serialize};

pub const VERSION: u16 = 3;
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
pub mod mentions;
pub mod pastes;
pub mod tasks;

/// File types the desktop opens with the operating system's document association.
pub fn external_document(path: &str) -> bool {
    let Some(extension) = std::path::Path::new(path)
        .extension()
        .and_then(|v| v.to_str())
    else {
        return false;
    };
    const DOCUMENTS: &[&str] = &[
        "txt", "md", "markdown", "rst", "log", "csv", "tsv", "json", "ipynb", "xml", "yaml", "yml",
        "pdf", "rtf", "doc", "docx", "xls", "xlsx", "ppt", "pptx", "odt", "ods", "odp", "pages",
        "numbers", "key", "png", "jpg", "jpeg", "gif", "bmp", "tiff", "tif", "webp", "heic",
        "avif", "svg", "mp3", "m4a", "wav", "ogg", "flac", "mp4", "mov", "m4v", "webm", "ogv",
    ];
    DOCUMENTS.contains(&extension.to_ascii_lowercase().as_str())
}
pub mod images;
pub mod response_usage;

pub mod transcript;
