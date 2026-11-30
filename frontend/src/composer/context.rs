use super::{MAX_DRAFT, Workspace};
use crate::Event;
use rune::{FileDialogOptions, FileHandle, Tx};

#[derive(PartialEq)]
struct Destination {
    task: Option<String>,
    last_user: Option<i64>,
    project: Option<String>,
}

impl Destination {
    fn current(s: &Workspace) -> Self {
        Self {
            task: s.current.as_ref().map(|t| t.task.id.clone()),
            last_user: s.current.as_ref().and_then(|t| t.last_user),
            project: s.projects.selected(),
        }
    }
}

pub(crate) struct PickedText {
    destination: Destination,
    content: Result<String, String>,
}

impl PickedText {
    pub(crate) fn apply(self, s: &mut Workspace) {
        if self.destination != Destination::current(s) || s.navigation.is_some() {
            return;
        }
        s.append_context(self.content);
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
            title: "Add a text file to the prompt".into(),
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
            let (Some(sender), Some(wake)) = (s.sender.clone(), s.wake.clone()) else {
                return;
            };
            tx.focus("composer", false);
            let finish = move |content| {
                let _ = sender.send(Event::FileContext(PickedText {
                    destination,
                    content,
                }));
                wake();
            };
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
fn read(file: &FileHandle) -> Result<String, String> {
    use std::io::Read;
    if let Some(path) = file.path()
        && !path.is_file()
    {
        return Err("Choose a regular text file.".into());
    }
    let mut text = String::new();
    file.reader()
        .and_then(|r| r.take(MAX_DRAFT as u64 + 1).read_to_string(&mut text))
        .map_err(|e| format!("Could not read {} as UTF-8 text: {e}", file.name()))?;
    block(file.name(), &text)
}

#[cfg(target_arch = "wasm32")]
async fn read(file: &FileHandle) -> Result<String, String> {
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
    if blob.size() > MAX_DRAFT as f64 {
        return Err("This file exceeds the 256 KiB draft limit.".into());
    }
    let bytes = JsFuture::from(blob.array_buffer())
        .await
        .map_err(|_| "Could not read the file.")?;
    let bytes = web_sys::js_sys::Uint8Array::new(&bytes).to_vec();
    let text = std::str::from_utf8(&bytes)
        .map_err(|_| "Choose a UTF-8 text file to add to the prompt.")?;
    block(file.name(), text)
}
