//! Export today's working copy to the file selected by the person using the editor.
use super::Workspace;
#[cfg(not(target_arch = "wasm32"))]
use rune::FileDialogOptions;
use rune::Tx;

#[cfg(not(target_arch = "wasm32"))]
pub(super) fn choose(s: &mut Workspace, path: &str, tx: &mut Tx) {
    if s.editor.copy_result.is_some() {
        return;
    }
    let workspace = s.editor.workspace.clone();
    let path = path.to_owned();
    let options = FileDialogOptions {
        title: "Save a copy".into(),
        file_name: Some(path.rsplit('/').next().unwrap_or(&path).into()),
        ..Default::default()
    };
    tx.pick_save_file(options, move |s: &mut Workspace, result, _| {
        let handle = match result {
            Ok(Some(h)) => h,
            Ok(None) => return,
            Err(e) => {
                s.editor.status = e.to_string().into();
                return;
            }
        };
        if s.editor.workspace != workspace {
            return;
        }
        let Some(buf) = s.editor.files.get(&path) else {
            return;
        };
        let content = buf.edit.text.clone();
        let name = handle.name().to_owned();
        let (sender, receiver) = std::sync::mpsc::channel();
        s.editor.copy_result = Some(receiver);
        let wake = s.editor.wake.clone();
        let finish = move |res: Result<(), String>| {
            let _ = sender.send(res.map(|_| format!("Saved copy as {name}")));
            if let Some(wake) = wake {
                wake();
            }
        };
        #[cfg(not(target_arch = "wasm32"))]
        {
            let original = std::path::Path::new(&s.editor.primary_path).join(path);
            std::thread::spawn(move || {
                finish(
                    handle
                        .path()
                        .ok_or_else(|| "No destination selected.".to_owned())
                        .and_then(|dest| {
                            write_copy(&original, dest, content.as_bytes())
                                .map_err(|e| e.to_string())
                        }),
                )
            });
        }
    });
}

#[cfg(not(target_arch = "wasm32"))]
fn write_copy(
    original: &std::path::Path,
    dest: &std::path::Path,
    bytes: &[u8],
) -> std::io::Result<()> {
    use std::{
        fs,
        io::{self, Write},
    };
    if let Ok(metadata) = fs::symlink_metadata(dest) {
        if !metadata.is_file() || metadata.permissions().readonly() {
            return Err(io::Error::other(
                "Choose a writable regular file for the copy.",
            ));
        }
        if let (Ok(source), Ok(to)) = (original.canonicalize(), dest.canonicalize())
            && source == to
        {
            return Err(io::Error::other("Choose a different file for the copy."));
        }
    }
    let mut staged = tempfile::NamedTempFile::new_in(
        dest.parent()
            .ok_or_else(|| io::Error::other("Missing destination folder"))?,
    )?;
    staged.write_all(bytes)?;
    if let Ok(permissions) = fs::metadata(dest).map(|m| m.permissions()) {
        staged.as_file().set_permissions(permissions)?;
    }
    staged.as_file().sync_all()?;
    staged.persist(dest)?;
    Ok(())
}

#[cfg(target_arch = "wasm32")]
pub(super) fn choose(s: &mut Workspace, path: &str, _: &mut Tx) {
    use wasm_bindgen::{JsCast, JsValue};
    use wasm_bindgen_futures::JsFuture;
    use web_sys::{
        FileSystemFileHandle, FileSystemWritableFileStream,
        js_sys::{Function, Object, Promise, Reflect},
    };
    if s.editor.copy_result.is_some() {
        return;
    }
    let Some(buf) = s.editor.files.get(path) else {
        return;
    };
    let name = path.rsplit('/').next().unwrap_or(path).to_owned();
    let Some(window) = web_sys::window() else {
        return;
    };
    let picker = Reflect::get(&window, &"showSaveFilePicker".into())
        .ok()
        .and_then(|v| v.dyn_into::<Function>().ok());
    let Some(picker) = picker else {
        s.editor.status = match crate::session_export::download(&name, buf.edit.text.as_bytes()) {
            Ok(()) => format!("Downloaded copy of {name}"),
            Err(e) => e,
        }
        .into();
        return;
    };
    let opts = Object::new();
    let _ = Reflect::set(&opts, &"suggestedName".into(), &name.clone().into());
    // Invoke during the button gesture, before the browser yields user activation.
    let promise = match picker
        .call1(&window, &opts)
        .and_then(|v| v.dyn_into::<Promise>())
    {
        Ok(p) => p,
        Err(_) => {
            s.editor.status = "Could not open the save picker.".into();
            return;
        }
    };
    let content = buf.edit.text.clone();
    let (sender, rx) = std::sync::mpsc::channel();
    s.editor.copy_result = Some(rx);
    let wake = s.editor.wake.clone();
    wasm_bindgen_futures::spawn_local(async move {
        let save = async {
            let destination: FileSystemFileHandle = JsFuture::from(promise).await?.dyn_into()?;
            let stream: FileSystemWritableFileStream =
                JsFuture::from(destination.create_writable())
                    .await?
                    .dyn_into()?;
            let write = async { JsFuture::from(stream.write_with_str(&content)?).await }.await;
            if let Err(e) = write {
                let _ = JsFuture::from(stream.abort()).await;
                return Err(e);
            }
            JsFuture::from(stream.close()).await?;
            Ok::<_, JsValue>(format!("Saved copy as {}", destination.name()))
        }
        .await
        .map_err(|e| {
            if Reflect::get(&e, &"name".into())
                .ok()
                .and_then(|v| v.as_string())
                .as_deref()
                == Some("AbortError")
            {
                "Save cancelled".to_owned()
            } else {
                "The browser could not save the selected file.".to_owned()
            }
        });
        let _ = sender.send(save);
        if let Some(wake) = wake {
            wake();
        }
    });
}
