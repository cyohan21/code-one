use super::{MAX_DRAFT, Workspace};
use crate::Event;
use rune::{FileDialogOptions, FileHandle, Tx};

#[derive(PartialEq)]
struct Destination {
    task: String,
    last_user: Option<i64>,
    project: Option<String>,
}

impl Destination {
    fn current(s: &mut Workspace) -> Self {
        Self {
            task: s.compose_id(),
            last_user: s.current.as_ref().and_then(|t| t.last_user),
            project: s.projects.selected(),
        }
    }
}

pub(crate) struct PickedText {
    destination: Destination,
    content: Result<Picked, String>,
}

enum Picked {
    Text(String),
    Image(String, Vec<u8>),
}
impl PickedText {
    pub(crate) fn apply(self, s: &mut Workspace) {
        s.pictures.reading = s.pictures.reading.saturating_sub(1);
        if self.destination != Destination::current(s) {
            return;
        }
        match self.content {
            Ok(Picked::Image(name, bytes)) => crate::pictures::upload(s, &name, &bytes),
            Ok(Picked::Text(block)) => s.append_context(Ok(block)),
            Err(e) => s.status = e,
        }
    }
}

impl Workspace {
    pub(crate) fn attach_workspace_text(&mut self, name: &str, text: &str) {
        self.append_context(block(name, text));
    }
    fn append_context(&mut self, block: Result<String, String>) {
        match block {
            Ok(block) if block.len() + self.composer.text.len() <= MAX_DRAFT => {
                let end = self.composer.text.len();
                self.composer.set_selection(end, end);
                self.composer.insert(&block);
            }
            Ok(_) => self.status = "The file and prompt exceed the 256 KiB draft limit.".into(),
            Err(error) => self.status = error,
        }
    }
}

pub(super) fn block(name: &str, text: &str) -> Result<String, String> {
    if text.contains('\0') {
        return Err("Choose a UTF-8 text file to add to the prompt.".into());
    }
    if text.len() > MAX_DRAFT {
        return Err("This file exceeds the 256 KiB draft limit.".into());
    }
    let mut block = format!("\n\nFile: {name}\n\n");
    for line in text.split_inclusive('\n') {
        block.push_str("    ");
        block.push_str(line);
    }
    block.push_str("\n\n");
    Ok(block)
}

pub(super) fn pick(s: &mut Workspace, tx: &mut Tx) {
    let destination = Destination::current(s);
    tx.pick_file(
        FileDialogOptions {
            title: "Attach text or an image".into(),
            ..Default::default()
        },
        move |s: &mut Workspace, answer, tx| {
            let file = match answer {
                Ok(Some(file)) => file,
                Ok(None) => return,
                Err(error) => {
                    s.status = error.to_string();
                    return;
                }
            };
            if destination != Destination::current(s) {
                return;
            }
            let Some(finish) = callback(s, destination) else {
                return;
            };
            tx.focus("composer", false);
            #[cfg(not(target_arch = "wasm32"))]
            std::thread::spawn(move || finish(read(&file)));
            #[cfg(target_arch = "wasm32")]
            wasm_bindgen_futures::spawn_local(async move {
                finish(read(&file).await);
            });
        },
    );
}

#[cfg(not(target_arch = "wasm32"))]
fn read(file: &FileHandle) -> Result<Picked, String> {
    use std::io::Read;
    if let Some(path) = file.path()
        && !path.is_file()
    {
        return Err("Choose a regular file.".into());
    }
    let mut bytes = Vec::new();
    let limit = limit(file.name());
    file.reader()
        .and_then(|r| r.take(limit as u64 + 1).read_to_end(&mut bytes))
        .map_err(|e| format!("Could not read {}: {e}", file.name()))?;
    from_bytes(file.name(), bytes)
}

#[cfg(target_arch = "wasm32")]
async fn read(file: &FileHandle) -> Result<Picked, String> {
    use wasm_bindgen::JsCast;
    use wasm_bindgen_futures::JsFuture;
    let js = file
        .js_file()
        .ok_or("The browser could not open this file.")?;
    let blob = match js.dyn_into::<web_sys::Blob>() {
        Ok(blob) => blob,
        Err(js) => {
            let handle = js
                .dyn_into::<web_sys::FileSystemFileHandle>()
                .map_err(|_| "The browser could not open this file.")?;
            JsFuture::from(handle.get_file())
                .await
                .map_err(|_| "The browser could not read this file.")?
                .dyn_into::<web_sys::Blob>()
                .map_err(|_| "The selected item is not a file.")?
        }
    };
    if blob.size() > limit(file.name()) as f64 {
        return Err("The selected file exceeds the attachment size limit.".into());
    }
    let bytes = JsFuture::from(blob.array_buffer())
        .await
        .map_err(|_| "Could not read the file.")?;
    let bytes = web_sys::js_sys::Uint8Array::new(&bytes).to_vec();
    from_bytes(file.name(), bytes)
}

fn limit(name: &str) -> usize {
    let ext = name
        .rsplit_once('.')
        .map(|(_, e)| e.to_ascii_lowercase())
        .unwrap_or_default();
    if matches!(ext.as_str(), "png" | "webp" | "jpg" | "jpeg" | "gif") {
        code_one_protocol::images::MAX_IMAGE
    } else {
        MAX_DRAFT
    }
}
fn from_bytes(name: &str, bytes: Vec<u8>) -> Result<Picked, String> {
    if bytes.len() > limit(name) {
        return Err("The selected file exceeds the attachment size limit.".into());
    }
    if limit(name) > MAX_DRAFT {
        return Ok(Picked::Image(name.into(), bytes));
    }
    let text = std::str::from_utf8(&bytes)
        .map_err(|_| "Choose a UTF-8 text, PNG, JPEG, GIF or WebP file.")?;
    block(name, text).map(Picked::Text)
}

fn callback(
    s: &mut Workspace,
    destination: Destination,
) -> Option<impl FnOnce(Result<Picked, String>) + Send + 'static> {
    let sender = s.sender.clone()?;
    let wake = s.wake.clone()?;
    s.pictures.reading += 1;
    Some(move |content| {
        let _ = sender.send(Event::FileContext(PickedText {
            destination,
            content,
        }));
        wake();
    })
}
pub(crate) fn paste_files(s: &mut Workspace, c: &rune::ClipboardContent) -> bool {
    if c.files().len().max(c.web_files().len()) > code_one_protocol::images::MAX_IMAGES {
        s.status = "Paste up to eight files at a time.".into();
        return true;
    }
    let mut handled = false;
    #[cfg(not(target_arch = "wasm32"))]
    for file in c.files().iter().filter(|p| {
        p.file_name()
            .and_then(|n| n.to_str())
            .is_some_and(|n| limit(n) > MAX_DRAFT)
    }) {
        use std::io::Read;
        let destination = Destination::current(s);
        let Some(finish) = callback(s, destination) else {
            break;
        };
        let path = file.clone();
        std::thread::spawn(move || {
            finish((|| {
                let name = path
                    .file_name()
                    .and_then(|n| n.to_str())
                    .ok_or("Invalid file name")?;
                if !path.is_file() {
                    return Err("Choose a regular image file.".into());
                }
                let mut bytes = Vec::new();
                std::fs::File::open(&path)
                    .and_then(|f| f.take(limit(name) as u64 + 1).read_to_end(&mut bytes))
                    .map_err(|e| e.to_string())?;
                from_bytes(name, bytes)
            })())
        });
        handled = true;
    }
    #[cfg(target_arch = "wasm32")]
    for file in c.web_files().iter().filter(|f| limit(f.name()) > MAX_DRAFT) {
        let destination = Destination::current(s);
        let Some(finish) = callback(s, destination) else {
            break;
        };
        let file = file.clone();
        wasm_bindgen_futures::spawn_local(async move {
            let out = file
                .read(code_one_protocol::images::MAX_IMAGE)
                .await
                .ok_or_else(|| "Could not read the pasted image (4 MiB limit).".to_string())
                .and_then(|b| from_bytes(file.name(), b));
            finish(out);
        });
        handled = true;
    }
    handled
}
