//! Export the complete stored transcript independently of the visible history page.
use super::{Event, Workspace};
use code_one_protocol::tasks::{Command, Reply};

fn bytes(reply: Reply) -> Result<Vec<u8>, String> {
    match reply {
        Reply::SessionExport(document) => {
            serde_json::to_vec_pretty(&document).map_err(|e| e.to_string())
        }
        Reply::Activity { text, .. } => Ok(text.into_bytes()),
        _ => Err("Unexpected export response".into()),
    }
}

pub fn start(s: &mut Workspace, tx: &mut rune::Tx, id: String) {
    save(
        s,
        tx,
        format!("session-{id}.json"),
        "Export session",
        Command::ExportSession { id },
    );
}

pub fn activity(s: &mut Workspace, tx: &mut rune::Tx, id: String) {
    save(
        s,
        tx,
        format!("activity-{id}.log"),
        "Save activity log",
        Command::Activity { id },
    );
}

fn save(s: &mut Workspace, _tx: &mut rune::Tx, name: String, _title: &str, command: Command) {
    if s.exporting {
        return;
    }
    let (Some(sender), Some(wake)) = (s.sender.clone(), s.wake.clone()) else {
        return;
    };
    s.exporting = true;
    let finish = move |result| {
        let _ = sender.send(Event::ExportResult(result));
        wake();
    };
    #[cfg(not(target_arch = "wasm32"))]
    _tx.save_file(
        rune::FileDialogOptions {
            title: _title.into(),
            file_name: Some(name),
            ..Default::default()
        },
        move |_: &mut Workspace, picked, _| match picked {
            Ok(Some(path)) => {
                std::thread::spawn(move || {
                    let result = super::native::command(&command)
                        .map_err(|e| e.to_string())
                        .and_then(bytes)
                        .and_then(|data| {
                            use std::io::Write;
                            let parent = path.parent().ok_or("Missing export directory")?;
                            let mut staged = tempfile::NamedTempFile::new_in(parent)
                                .map_err(|e| e.to_string())?;
                            staged
                                .write_all(&data)
                                .and_then(|()| staged.as_file().sync_all())
                                .map_err(|e| e.to_string())?;
                            staged.persist(path).map_err(|e| e.to_string())?;
                            Ok(())
                        });
                    finish(result);
                });
            }
            Ok(None) => finish(Ok(())),
            Err(e) => finish(Err(e.to_string())),
        },
    );
    #[cfg(target_arch = "wasm32")]
    wasm_bindgen_futures::spawn_local(async move {
        let result = super::web::command(&command)
            .await
            .and_then(bytes)
            .and_then(|data| download(&name, &data));
        finish(result);
    });
}

#[cfg(target_arch = "wasm32")]
pub(crate) fn download(name: &str, data: &[u8]) -> Result<(), String> {
    use wasm_bindgen::JsCast;
    use web_sys::{Blob, HtmlAnchorElement, Url, js_sys};
    let failed = |_| "Could not download the file".to_owned();
    let document = web_sys::window()
        .and_then(|w| w.document())
        .ok_or("Browser document unavailable")?;
    let link: HtmlAnchorElement = document
        .create_element("a")
        .map_err(failed)?
        .unchecked_into();
    let parts = js_sys::Array::new();
    parts.push(&js_sys::Uint8Array::from(data));
    let blob = Blob::new_with_u8_array_sequence(&parts).map_err(failed)?;
    let url = Url::create_object_url_with_blob(&blob).map_err(failed)?;
    link.set_href(&url);
    link.set_download(name);
    link.click();
    let _ = Url::revoke_object_url(&url);
    Ok(())
}
