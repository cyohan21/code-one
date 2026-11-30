#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

#[cfg(not(target_arch = "wasm32"))]
fn trace_launch(start: rune::time::Instant) {
    let Some(path) = std::env::var_os("CODE_ONE_LAUNCH_TRACE") else {
        return;
    };
    std::thread::spawn(move || {
        // Only the benchmark process requests tracing. The interactive app never polls marks.
        for attempt in 0..400 {
            let marks = rune::marks::marks();
            if (marks.iter().any(|(name, _)| *name == "input.ready")
                && marks.iter().any(|(name, _)| *name == "workspace.connected"))
                || attempt == 399
            {
                let times = marks
                    .into_iter()
                    .map(|(name, at)| (name, at.saturating_duration_since(start).as_nanos() as u64))
                    .collect::<std::collections::BTreeMap<_, _>>();
                if let Ok(bytes) = serde_json::to_vec(&times) {
                    let _ = std::fs::write(path, bytes);
                }
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(25));
        }
    });
}
fn main() {
    #[cfg(not(target_arch = "wasm32"))]
    trace_launch(rune::time::Instant::now());
    #[cfg(not(target_arch = "wasm32"))]
    code_one_frontend::run_desktop();
    #[cfg(target_arch = "wasm32")]
    code_one_frontend::rune_app().run();
}
