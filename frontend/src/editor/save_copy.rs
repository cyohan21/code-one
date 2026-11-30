//! Export today's working copy to the file selected by the person using the editor.
use super::Workspace;
use rune::{FileDialogOptions, Tx};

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
                s.editor.status = e.to_string();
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
        #[cfg(target_arch = "wasm32")]
        wasm_bindgen_futures::spawn_local(async move {
            finish(
                handle
                    .write(content.as_bytes())
                    .await
                    .map_err(|e| e.to_string()),
            );
        });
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
