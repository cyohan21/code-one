use super::Workspace;
use crate::Event;
use code_one_protocol::pastes::{MAX_ATTACHMENT_BYTES, MAX_DRAFT_BYTES, push_file_text};
use rune::{FileDialogOptions, Tx};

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
    Text(String, String),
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
            Ok(Picked::Text(name, body)) => crate::pasted_text::file(s, &name, body),
            Err(e) => s.status = e.into(),
        }
    }
}

impl Workspace {
    pub(crate) fn attach_workspace_text(&mut self, name: &str, text: &str) {
        if text.contains('\0') {
            self.status = "Choose a UTF-8 text file to add to the prompt.".into();
        } else {
            crate::pasted_text::file(self, name, text.to_owned());
        }
    }
}

pub(super) fn block(name: &str, text: &str) -> Result<String, String> {
    if text.contains('\0') {
        return Err("Choose a UTF-8 text file to add to the prompt.".into());
    }
    if text.len() > MAX_ATTACHMENT_BYTES {
        return Err("This file exceeds the 1 MiB text attachment limit.".into());
    }
    let mut block = format!("\n\nFile: {name}\n\n");
    let mut budget = MAX_DRAFT_BYTES.saturating_sub(block.len() + text.len() + 2);
    push_file_text(&mut block, text, &mut budget);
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
                    s.status = error.to_string().into();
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
            let name = file.name().to_owned();
            crate::picked_file::load(file, limit(&name), move |r| {
                finish(r.and_then(|bytes| from_bytes(&name, bytes)));
            });
        },
    );
}

fn limit(name: &str) -> usize {
    let ext = name
        .rsplit_once('.')
        .map(|(_, e)| e.to_ascii_lowercase())
        .unwrap_or_default();
    if matches!(ext.as_str(), "png" | "webp" | "jpg" | "jpeg" | "gif") {
        code_one_protocol::images::MAX_IMAGE
    } else {
        MAX_ATTACHMENT_BYTES
    }
}
fn from_bytes(name: &str, bytes: Vec<u8>) -> Result<Picked, String> {
    if bytes.len() > limit(name) {
        return Err("The selected file exceeds the attachment size limit.".into());
    }
    if limit(name) > MAX_ATTACHMENT_BYTES {
        return Ok(Picked::Image(name.into(), bytes));
    }
    let text = std::str::from_utf8(&bytes)
        .map_err(|_| "Choose a UTF-8 text, PNG, JPEG, GIF or WebP file.")?;
    if text.contains('\0') {
        return Err("Choose a UTF-8 text file to add to the prompt.".into());
    }
    Ok(Picked::Text(name.to_owned(), text.to_owned()))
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
            .is_some_and(|n| limit(n) > MAX_ATTACHMENT_BYTES)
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
    for file in c
        .web_files()
        .iter()
        .filter(|f| limit(f.name()) > MAX_ATTACHMENT_BYTES)
    {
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
