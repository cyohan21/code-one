//! Bounded raster transport for the editor. Read only through the selected directory grant.
use super::{Workspace, invalid};
use base64::{Engine, engine::general_purpose::STANDARD};
use serde_json::{Value, json};
use std::{
    io::{self, Read},
    path::Path,
};

impl Workspace {
    pub(crate) fn image_preview(&self, root: usize, path: &str) -> io::Result<Option<Value>> {
        let extension = Path::new(path)
            .extension()
            .and_then(|s| s.to_str())
            .unwrap_or_default();
        if !["png", "jpg", "jpeg", "gif", "webp"]
            .iter()
            .any(|v| extension.eq_ignore_ascii_case(v))
        {
            return Ok(None);
        }
        let mut file = match self.copy_source(root, path) {
            Ok(file) => file,
            // A removed text document with an image-like name may have a saved recovery draft.
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(e),
        };
        let mut bytes = Vec::with_capacity(16);
        (&mut file).take(16).read_to_end(&mut bytes)?;
        let Ok(kind) = imagesize::image_type(&bytes) else {
            return Ok(None); // Preserve ordinary text editing for a misnamed text file.
        };
        const MAX_BYTES: u64 = 12 * 1024 * 1024;
        let size = file.metadata()?.len();
        if size > MAX_BYTES {
            return Err(invalid("Image exceeds the 12 MiB preview limit"));
        }
        file.take(MAX_BYTES + 1 - bytes.len() as u64)
            .read_to_end(&mut bytes)?;
        if bytes.len() as u64 > MAX_BYTES {
            return Err(invalid("Image exceeds the 12 MiB preview limit"));
        }
        let size = imagesize::blob_size(&bytes)
            .map_err(|_| invalid("Cannot read the image dimensions"))?;
        if size.width == 0
            || size.height == 0
            || size.width.max(size.height) > 8192
            || size.width.saturating_mul(size.height) > 16_000_000
        {
            return Err(invalid(
                "Image exceeds the preview dimensions (8192 px per side, 16 megapixels)",
            ));
        }
        let format = match kind {
            imagesize::ImageType::Png => "PNG",
            imagesize::ImageType::Jpeg => "JPEG",
            imagesize::ImageType::Gif => "GIF",
            imagesize::ImageType::Webp => "WebP",
            _ => return Ok(None),
        };
        Ok(Some(
            json!({"image":STANDARD.encode(&bytes),"format":format,"width":size.width,"height":size.height,"bytes":bytes.len()}),
        ))
    }
}
