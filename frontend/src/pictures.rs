use crate::Workspace;
use base64::{Engine, engine::general_purpose::STANDARD};
use code_one_protocol::{
    images::{self, Picture},
    tasks::{Command, Reply},
};
use rune::{El, Image, ImageCache, ImageLimits, SurfaceFit, TextEdit, Tx, col, el, row, text};
use std::collections::{HashMap, HashSet};

#[derive(Default)]
pub(super) struct Pictures {
    pub draft: Vec<String>,
    pub reading: usize,
    pending: HashSet<String>,
    uploading: HashSet<(String, String)>,
    loaded: HashMap<String, Result<(Image, String), String>>,
    cache: Option<ImageCache>,
}
impl Pictures {
    pub(super) fn set_waker(&mut self, wake: rune::Waker) {
        self.cache = Some(ImageCache::new(wake));
    }
}
impl Workspace {
    pub(super) fn wire(&self) -> std::borrow::Cow<'_, str> {
        if self.pasted.prefix.is_empty() {
            return images::wire(&self.composer.text, &self.pictures.draft);
        }
        if self.composer.text.is_empty() {
            return images::wire(&self.pasted.prefix, &self.pictures.draft);
        }
        let mut wire = images::wire(&self.pasted.prefix, &self.pictures.draft).into_owned();
        wire.push_str(&self.composer.text);
        wire.into()
    }
    pub(super) fn restore_wire(&mut self, wire: &str) {
        let (text, ids) = images::split(wire);
        let (caption, items) = code_one_protocol::pastes::split(text);
        self.pasted.restore(items);
        self.composer = TextEdit::new(caption);
        self.pictures.draft = ids;
    }
}
pub(super) fn upload(s: &mut Workspace, name: &str, bytes: &[u8]) {
    if bytes.is_empty() || bytes.len() > images::MAX_IMAGE {
        s.status = "Choose an image up to 4 MiB.".into();
        return;
    }
    let task = s.compose_id();
    if s.pictures.draft.len()
        + s.pictures
            .uploading
            .iter()
            .filter(|(id, _)| id == &task)
            .count()
        >= images::MAX_IMAGES
    {
        s.status = "Attach up to eight images.".into();
        return;
    }
    let id = uuid::Uuid::new_v4().to_string();
    s.pictures.uploading.insert((task.clone(), id.clone()));
    let picture = Picture {
        id,
        name: name.into(),
        mime: String::new(),
        data: STANDARD.encode(bytes),
    };
    s.send_command(Command::PutPicture { task, picture }, false);
}
pub(super) fn paste(s: &mut Workspace, c: &rune::ClipboardContent, _: &mut Tx) -> bool {
    if crate::composer::paste_files(s, c) {
        return true;
    }
    let Some(img) = c.image() else {
        return crate::pasted_text::paste(s, c.text());
    };
    upload(s, "Pasted image.png", img.png());
    true
}
pub(super) fn uploading_for(s: &Workspace, id: &str) -> bool {
    s.pictures.reading > 0 || s.pictures.uploading.iter().any(|(task, _)| task == id)
}
pub(super) fn uploading(s: &mut Workspace) -> bool {
    if s.pictures.reading > 0 {
        return true;
    }
    if s.pictures.uploading.is_empty() {
        return false;
    }
    let id = s.compose_id();
    s.pictures.uploading.iter().any(|(task, _)| task == &id)
}
pub(super) fn receive(s: &mut Workspace, cmd: &Command, r: Result<Reply, String>) {
    match cmd {
        Command::PutPicture { task, picture } => {
            s.pictures
                .uploading
                .remove(&(task.clone(), picture.id.clone()));
            if &s.compose_id() != task {
                return;
            }
            match r {
                Ok(Reply::PictureSaved) => s.pictures.draft.push(picture.id.clone()),
                Err(e) => s.status = e.into(),
                _ => {}
            }
        }
        Command::GetPicture { id } => {
            s.pictures.pending.remove(id);
            let parsed = (|| {
                let Reply::Picture(p) = r? else {
                    return Err("Invalid image response".to_owned());
                };
                let bytes = STANDARD
                    .decode(p.data)
                    .map_err(|_| "Failed to read image")?;
                let img = s
                    .pictures
                    .cache
                    .as_ref()
                    .ok_or("Image renderer unavailable")?
                    .load_scaled_with_limits(
                        bytes,
                        240.,
                        2.,
                        ImageLimits::new()
                            .with_max_pixels(16_000_000)
                            .with_max_alloc(64 * 1024 * 1024),
                    );
                Ok((img, p.name))
            })();
            s.pictures.loaded.insert(id.clone(), parsed);
        }
        _ => {}
    }
}
pub(super) fn refresh(s: &mut Workspace) {
    let mut ids = crate::composer::history::images(s).to_vec();
    if let Some(c) = &s.current {
        for m in &c.messages {
            if m.role == "user" {
                ids.extend(images::split(&m.text).1);
            }
        }
    }
    s.pictures.loaded.retain(|id, _| ids.contains(id));
    if !s.pictures.pending.is_empty() {
        return;
    }
    if let Some(id) = ids
        .into_iter()
        .find(|id| !s.pictures.loaded.contains_key(id))
    {
        s.pictures.pending.insert(id.clone());
        s.send_command(Command::GetPicture { id }, false);
    }
}
pub(super) fn gallery(s: &Workspace, ids: &[String], editable: bool) -> El {
    let p = crate::appearance::palette();
    let mut tray = row().gap(6.).scroll_x();
    for id in ids {
        let (image, name) = match s.pictures.loaded.get(id) {
            Some(Ok((image, name))) => (Some(image), name.as_str()),
            Some(Err(e)) => (None, e.as_str()),
            None => (None, "Loading image…"),
        };
        let mut item = col()
            .w(if editable { 108. } else { 172. })
            .min_w(0.)
            .gap(3.)
            .padding(4.);
        if let Some(img) = image
            && img.is_ready()
        {
            item = item.child(
                el().role("img")
                    .label(format!("Attached image: {name}"))
                    .w_full()
                    .h(if editable { 58. } else { 108. })
                    .pixels_fit(img.pixels(), SurfaceFit::Fit),
            );
        }
        item = item.child(
            text(if image.is_some_and(|i| i.error().is_some()) {
                "Could not decode image"
            } else {
                name
            })
            .font(rune::tok::type_::LABEL)
            .color(p.text_secondary)
            .truncate_fade(),
        );
        if editable {
            let id = id.clone();
            item = item.hover_group_focus().min_h(30.).child(
                crate::pasted_text::remove_button(
                    &format!("Remove image: {name}"),
                    &format!("remove-image-{id}"),
                )
                .on_press(move |s: &mut Workspace| s.pictures.draft.retain(|v| v != &id)),
            );
        }
        tray = tray.child(item);
    }
    tray
}
