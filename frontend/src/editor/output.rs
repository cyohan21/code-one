//! Render inert MIME data. Interactive and browser-hosted notebook outputs open in JupyterLab.
use super::{
    Editor,
    buffer::{Book, multiline},
    view::small,
};
use base64::{Engine, engine::general_purpose::STANDARD};
use rune::{El, ImageLimits, SurfaceFit, TextStyle, el, text};
use rune_kit::Markdown;
use serde_json::Value;
pub(super) fn render(
    e: &Editor,
    book: &Book,
    cell: usize,
    index: usize,
    out: &Value,
) -> Option<El> {
    let data = &out["data"];
    let plain = |s: String| {
        (!s.is_empty()).then(|| {
            text(s)
                .color(crate::appearance::kit().c.text_base)
                .font(TextStyle::new(13., 430.).lh(19.).mono())
                .wrap()
        })
    };
    match out["output_type"].as_str() {
        Some("stream") => return plain(multiline(&out["text"])),
        Some("error") => {
            return plain(
                out["traceback"]
                    .as_array()
                    .map(|parts| {
                        parts
                            .iter()
                            .filter_map(Value::as_str)
                            .collect::<Vec<_>>()
                            .join("\n")
                    })
                    .unwrap_or_else(|| multiline(&out["traceback"])),
            );
        }
        _ => {}
    }
    for mime in ["image/png", "image/jpeg"] {
        if let Some(encoded) = data.get(mime) {
            if let Some(wake) = e.wake.clone() {
                let cache = e.images.get_or_init(|| rune::ImageCache::new(wake));
                let mut images = book.images.borrow_mut();
                let image = images.entry((cell, index)).or_insert_with(|| {
                    let data = multiline(encoded);
                    if data.len() > 12 * 1024 * 1024 {
                        return None;
                    }
                    let bytes = STANDARD
                        .decode(
                            data.bytes()
                                .filter(|b| !b.is_ascii_whitespace())
                                .collect::<Vec<_>>(),
                        )
                        .ok()?;
                    if !(bytes.starts_with(b"\x89PNG\r\n\x1a\n")
                        || bytes.starts_with(&[255, 216, 255]))
                    {
                        return None;
                    }
                    Some(
                        cache.load_scaled_with_limits(
                            bytes,
                            960.,
                            1.,
                            ImageLimits::new()
                                .with_max_pixels(16_000_000)
                                .with_max_alloc(64 * 1024 * 1024),
                        ),
                    )
                });
                if let Some(image) = image {
                    if image.error().is_some() {
                        return Some(small("Could not decode this notebook image."));
                    }
                    let height = out["metadata"][mime]["height"]
                        .as_u64()
                        .unwrap_or(240)
                        .clamp(24, 480);
                    return Some(
                        el().role("img")
                            .label("Notebook output image")
                            .w_full()
                            .h(height as f32)
                            .pixels_fit(image.pixels(), SurfaceFit::Fit),
                    );
                }
            }
            return Some(small("Open JupyterLab to view this image."));
        }
    }
    if let Some(md) = data.get("text/markdown") {
        return Some(Markdown::new(multiline(md)).build(crate::appearance::kit()));
    }
    if let Some(value) = data.get("application/json") {
        return plain(serde_json::to_string_pretty(value).ok()?);
    }
    if let Some(s) = data.get("text/plain") {
        return plain(multiline(s));
    }
    data.as_object()
        .filter(|m| !m.is_empty())
        .map(|_| small("Open JupyterLab to view this output."))
}
