//! Only composer-selected data already inside the service message can become a native picture.
use super::*;
use base64::{
    Engine,
    engine::general_purpose::{STANDARD, STANDARD_NO_PAD},
};
use code_one_protocol::images::{MAX_IMAGE, MAX_IMAGES};
use image::{ImageFormat, ImageReader};
use std::io::Cursor;

pub(super) struct Photo {
    pub id: String,
    name: String,
    mime: &'static str,
    bytes: Vec<u8>,
}

impl Photo {
    pub fn save(&self, db: &Connection, task: &str) -> Result<()> {
        db.execute(
            "INSERT INTO chat_image(id,owner,name,mime,data) VALUES(?1,?2,?3,?4,?5)",
            params![self.id, task, self.name, self.mime, self.bytes],
        )
        .map_err(e)?;
        Ok(())
    }
}

pub(super) fn collect(c: &mut Copy<'_>, key: &str, files: &[Value]) -> Vec<Photo> {
    let mut photos = Vec::new();
    for (n, file) in files.iter().enumerate() {
        if photos.len() == MAX_IMAGES {
            *c.report
                .skipped
                .entry("user-files-beyond-image-limit".into())
                .or_default() += files.len() - n;
            break;
        }
        match parse(c.source, key, n, file) {
            Ok(photo) => photos.push(photo),
            Err(reason) => c.skip(reason),
        }
    }
    photos
}

fn parse(
    source: &str,
    message: &str,
    index: usize,
    file: &Value,
) -> std::result::Result<Photo, &'static str> {
    let unsupported = "user-file-without-supported-inline-image";
    let invalid = "invalid-inline-user-image";
    if file
        .get("type")
        .and_then(Value::as_str)
        .is_some_and(|t| t != "file")
        || !file["mention"].is_null()
        || !(file["source"].is_null() || file["source"]["type"] == "inline")
        || !file["source"]["uri"].is_null()
    {
        return Err(unsupported);
    }
    let declared = file["mime"].as_str();
    let (mime, data) = if let Some(uri) = file["uri"].as_str() {
        let (prefix, data) = uri
            .strip_prefix("data:")
            .and_then(|u| u.split_once(','))
            .ok_or(unsupported)?;
        let media = prefix.strip_suffix(";base64").ok_or(unsupported)?;
        if declared.is_some_and(|m| m != media) {
            return Err(invalid);
        }
        (media, data)
    } else {
        (
            declared.ok_or(unsupported)?,
            file["data"].as_str().ok_or(unsupported)?,
        )
    };
    let (mime, fmt, extension) = match mime {
        "image/png" => ("image/png", ImageFormat::Png, "png"),
        "image/jpeg" => ("image/jpeg", ImageFormat::Jpeg, "jpg"),
        "image/gif" => ("image/gif", ImageFormat::Gif, "gif"),
        "image/webp" => ("image/webp", ImageFormat::WebP, "webp"),
        _ => return Err(unsupported),
    };
    if data.len() > MAX_IMAGE.div_ceil(3) * 4 {
        return Err(invalid);
    }
    let codec = if data.ends_with('=') {
        STANDARD
    } else {
        STANDARD_NO_PAD
    };
    let bytes = codec.decode(data).map_err(|_| invalid)?;
    if bytes.len() > MAX_IMAGE || image::guess_format(&bytes).ok() != Some(fmt) {
        return Err(invalid);
    }
    let reader = || ImageReader::with_format(Cursor::new(&bytes), fmt);
    let (w, h) = reader().into_dimensions().map_err(|_| invalid)?;
    if w == 0 || h == 0 || w.max(h) > 8192 || u64::from(w) * u64::from(h) > 16_000_000 {
        return Err(invalid);
    }
    let mut limits = image::Limits::default();
    limits.max_alloc = Some(128 * 1024 * 1024);
    limits.max_image_width = Some(8192);
    limits.max_image_height = Some(8192);
    let mut decoder = reader();
    decoder.limits(limits);
    decoder.decode().map_err(|_| invalid)?;
    let name = file["name"]
        .as_str()
        .and_then(|n| n.rsplit(['/', '\\']).next())
        .filter(|n| !n.trim().is_empty() && n.len() <= 255 && !n.chars().any(char::is_control))
        .map(str::to_owned)
        .unwrap_or_else(|| format!("Image {}.{extension}", index + 1));
    let identity = serde_json::to_vec(&("code-one/legacy-user-image", source, message, index))
        .expect("strings and integers serialize");
    let hash = Sha256::digest(identity);
    let id = uuid::Builder::from_custom_bytes(hash[..16].try_into().unwrap())
        .into_uuid()
        .to_string();
    Ok(Photo {
        id,
        name,
        mime,
        bytes,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn decodes_each_accepted_raster_and_preserves_original_bytes() {
        for (mime, format) in [
            ("image/png", ImageFormat::Png),
            ("image/jpeg", ImageFormat::Jpeg),
            ("image/gif", ImageFormat::Gif),
            ("image/webp", ImageFormat::WebP),
        ] {
            let mut file = Cursor::new(Vec::new());
            image::DynamicImage::new_rgb8(3, 2)
                .write_to(&mut file, format)
                .unwrap();
            let expected = file.into_inner();
            let data = STANDARD_NO_PAD.encode(&expected);
            let saved = parse("fixture", "message", 0, &json!({"mime":mime,"data":data})).unwrap();
            assert_eq!(saved.bytes, expected);
            assert_eq!(saved.mime, mime);
        }
    }
}
