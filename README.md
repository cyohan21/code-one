# Code: One

Code: One has a native Rune frontend and a loopback Rust backend. From the workspace root, build both with `cargo build --workspace --locked` and start the native app with `cargo run -p code-one-frontend`. It starts or reconnects to the backend for the current profile. Set `CODE_ONE_PROFILE` to a private directory to use a separate profile.

For the browser, install the wasm32-unknown-unknown Rust target and Trunk, then run `trunk build`. Serve the generated dist directory by starting the backend from the workspace root, or set `CODE_ONE_DIST` to its absolute path. With the backend running, `cargo run -p code-one-backend -- --open` opens the authorized preview. Connections stay on loopback. Each service restart issues a new browser credential.

Build a locally signed macOS app bundle and run its Finder launch check using the [native distribution guide](docs/native-distribution.md).
