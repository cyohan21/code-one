//! Image bytes travel separately from text so prompt and history size limits continue to apply.
use serde::{Deserialize, Serialize};
pub const MAX_IMAGE: usize = 4 * 1024 * 1024;
pub const MAX_IMAGES: usize = 8;
#[derive(Clone, Serialize, Deserialize)]
pub struct Picture {
    pub id: String,
    pub name: String,
    pub mime: String,
    pub data: String,
}
impl Picture {
    pub fn url(&self) -> String {
        format!("data:{};base64,{}", self.mime, self.data)
    }
}
pub fn marker(id: &str) -> String {
    format!("[[image:{id}]]")
}
/// Only complete, explicitly embedded leading references count. Ordinary text and remote URLs never load.
pub fn split(mut wire: &str) -> (&str, Vec<String>) {
    let original = wire;
    let mut ids = vec![];
    while let Some(rest) = wire.strip_prefix("[[image:") {
        let Some((id, tail)) = rest.split_once("]]") else {
            return (original, vec![]);
        };
        if ids.len() == MAX_IMAGES
            || id.len() != 36
            || !id.bytes().enumerate().all(|(i, b)| {
                if matches!(i, 8 | 13 | 18 | 23) {
                    b == b'-'
                } else {
                    b.is_ascii_hexdigit()
                }
            })
        {
            return (original, vec![]);
        }
        ids.push(id.to_owned());
        wire = tail;
    }
    if ids.is_empty() {
        return (original, ids);
    }
    match wire.strip_prefix('\n') {
        Some(text) => (text, ids),
        None => (original, vec![]),
    }
}
pub fn wire<'a>(text: &'a str, ids: &[String]) -> std::borrow::Cow<'a, str> {
    if ids.is_empty() {
        return text.into();
    }
    let marker = ids.iter().map(|id| marker(id)).collect::<String>();
    format!("{marker}\n{text}").into()
}
