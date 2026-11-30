//! Read-only raster preview shared by the main and split editors.
use super::{
    Editor, Workspace,
    view::{button, small},
};
use base64::{Engine, engine::general_purpose::STANDARD};
use rune::{El, Image, ImageLimits, SurfaceFit, col, el, row};
use serde_json::Value;

pub(super) struct Preview {
    pixels: Image,
    width: u32,
    height: u32,
    detail: String,
    actual: bool,
}
impl Preview {
    pub(super) fn open(editor: &Editor, data: &Value) -> Result<Self, &'static str> {
        let wake = editor.wake.clone().ok_or("Image renderer unavailable")?;
        let encoded = data["image"].as_str().ok_or("Missing image data")?;
        if encoded.len() > 16 * 1024 * 1024 {
            return Err("Image exceeds the 12 MiB preview limit");
        }
        let bytes = STANDARD.decode(encoded).map_err(|_| "Invalid image data")?;
        let dimension = |key: &str| {
            data[key]
                .as_u64()
                .and_then(|n| u32::try_from(n).ok())
                .ok_or("Missing image dimensions")
        };
        let width = dimension("width")?;
        let height = dimension("height")?;
        let format = data["format"].as_str().unwrap_or("Image");
        let detail = format!("{format} · {width} × {height} px · {} bytes", bytes.len());
        // The editor displays one frame. Animation playback belongs to the system media viewer.
        let pixels = editor
            .images
            .get_or_init(|| rune::ImageCache::new(wake))
            .load_scaled_with_limits(
                bytes,
                8192.,
                1.,
                ImageLimits::new()
                    .with_max_pixels(16_000_000)
                    .with_max_alloc(64 * 1024 * 1024),
            );
        Ok(Self {
            pixels,
            width,
            height,
            detail,
            actual: false,
        })
    }
    pub(super) fn view(&self, path: &str, side: bool) -> El {
        let key = if side { "side-image" } else { "editor-image" };
        let file = path.to_owned();
        let mut bar = row().w_full().center_y().gap(6.).px(8.).py(4.);
        if !side {
            bar = bar.child(small(path).min_w(0.).grow(1.).truncate_fade());
        }
        bar = bar.child(small(&self.detail)).child(
            button(
                if self.actual {
                    "Fit to pane"
                } else {
                    "Actual size"
                },
                &format!("{key}-zoom"),
            )
            .on_press(move |s: &mut Workspace| {
                if let Some(image) = s.editor.files.get_mut(&file).and_then(|b| b.image.as_mut()) {
                    image.actual = !image.actual;
                }
            }),
        );
        if !side {
            let path = path.to_owned();
            bar = bar.child(
                button("Close", "editor-close-file")
                    .on_press(move |s: &mut Workspace| s.editor.close_file(&path)),
            );
        }
        let body = col().w_full().grow(1.).min_h(0.).min_w(0.);
        let content = if self.pixels.error().is_some() {
            body.center().child(small("Could not decode this image."))
        } else if !self.pixels.is_ready() {
            body.center().child(small("Loading image…"))
        } else {
            let image = el()
                .role("img")
                .label(format!("Image preview of {path}"))
                .pixels_fit(self.pixels.pixels(), SurfaceFit::Fit);
            if self.actual {
                body.scroll_xy().child(
                    image
                        .w(self.width as f32)
                        .h(self.height as f32)
                        .min_w(self.width as f32)
                        .min_h(self.height as f32),
                )
            } else {
                body.center().padding(12.).child(
                    image
                        .w_full()
                        .h_full()
                        .max_w(self.width as f32)
                        .max_h(self.height as f32),
                )
            }
        };
        col()
            .w_full()
            .grow(1.)
            .min_h(0.)
            .min_w(0.)
            .child(bar.scroll_x())
            .child(content)
    }
}
