use rune::FileHandle;

pub(super) fn load(
    file: FileHandle,
    limit: usize,
    done: impl FnOnce(Result<Vec<u8>, String>) + Send + 'static,
) {
    #[cfg(not(target_arch = "wasm32"))]
    std::thread::spawn(move || done(read(&file, limit)));
    #[cfg(target_arch = "wasm32")]
    wasm_bindgen_futures::spawn_local(async move { done(read(&file, limit).await) });
}

#[cfg(not(target_arch = "wasm32"))]
fn read(file: &FileHandle, limit: usize) -> Result<Vec<u8>, String> {
    use std::io::Read;
    if let Some(path) = file.path()
        && !path.is_file()
    {
        return Err("Choose a regular file.".into());
    }
    let mut bytes = Vec::new();
    file.reader()
        .and_then(|r| r.take(limit as u64 + 1).read_to_end(&mut bytes))
        .map_err(|e| format!("Could not read {}: {e}", file.name()))?;
    if bytes.len() > limit {
        return Err(format!(
            "The selected file exceeds the {} MiB limit.",
            limit / (1024 * 1024)
        ));
    }
    Ok(bytes)
}

#[cfg(target_arch = "wasm32")]
async fn read(file: &FileHandle, limit: usize) -> Result<Vec<u8>, String> {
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
    if blob.size() > limit as f64 {
        return Err(format!(
            "The selected file exceeds the {} MiB limit.",
            limit / (1024 * 1024)
        ));
    }
    let bytes = JsFuture::from(blob.array_buffer())
        .await
        .map_err(|_| "Could not read the file.")?;
    let bytes = web_sys::js_sys::Uint8Array::new(&bytes).to_vec();
    Ok(bytes)
}
