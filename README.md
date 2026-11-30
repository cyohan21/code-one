# Code: One

To run the packaged macOS build from this local checkout, open `target/package/Code One.app` in Finder or run `open "target/package/Code One.app"`. It includes the frontend, backend and browser preview. In **Settings → Preferences**, choose **Open browser preview** to open an authenticated tab.

Code: One has a native Rune frontend and a loopback Rust backend. From the workspace root, build both with `cargo build --workspace --locked` and start the native app with `cargo run -p code-one-frontend`. It starts or reconnects to the backend for the current profile. Set `CODE_ONE_PROFILE` to a private directory to use a separate profile.

For a browser build on macOS or Linux, install the pinned Rust toolchain's `wasm32-unknown-unknown` target. Put Trunk 0.22.2 and wasm-bindgen 0.2.129 on your PATH and point `WASI_SDK_PATH` to WASI SDK 33. The SDK compiles Rune's C++ dependencies. From the repo root, run `./scripts/build-web.sh --release` to produce `dist/`. Run `cargo run -p code-one-backend` in one terminal, then `cargo run -p code-one-backend -- --open` in another terminal with the same profile to open the authenticated preview. Use `CODE_ONE_DIST` for a different asset directory. Reopen the preview after restarting the service.

Build a local macOS app, portable Linux tarball or Windows ZIP using the [native distribution guide](docs/native-distribution.md).

If you build the web preview before packaging, the native packages include it. Open **Settings → General → Open browser preview** in the running app to use the same local profile in your browser.

Full replacement requires visual and functional parity with the customized OpenCode Rune app. The [parity inventory](docs/parity.md) tracks the retained workflows and intentional removals. The [release qualification](docs/qualification.md) records verified platforms and the remaining cutover gates.
