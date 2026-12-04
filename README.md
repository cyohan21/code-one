# Code: One, by Openly

Code: One is a native Rust workspace and editor. Its empty workspace opens with the animated Code: One wordmark and a short Openly credit. macOS builds use the bundled Code: One app icon.

## Screenshots

| Agent workspace | Code editor |
| --- | --- |
| [![Empty agent workspace with a new session prompt](docs/screenshots/blank-agent.png)](docs/screenshots/blank-agent.png) | [![Dark editor with a Python file open and the project tree on the left](docs/screenshots/editor.png)](docs/screenshots/editor.png) |
| **Light mode** | **Session activity** |
| [![The same Python file in the light editor theme](docs/screenshots/light-mode.png)](docs/screenshots/light-mode.png) | [![Activity page showing context usage, response tokens, and session totals](docs/screenshots/activity.png)](docs/screenshots/activity.png) |

## Run from a terminal

Install the pinned Rust toolchain from `rust-toolchain.toml`, then run:

```sh
cargo run --locked -p code-one-frontend
```

The desktop app starts or reconnects to its loopback Rust backend. Build and run it on the machine where you want to use the desktop UI. Set `CODE_ONE_PROFILE` to a private directory to keep its profile elsewhere.

Agent **Build** mode can edit, compile, run, and test inside the selected folder after command approval. Commands use the [Codex sandbox](https://openai.com/index/inside-the-codex-sandbox/), regardless of model provider: install a current Codex CLI with permission-profile support, or set `CODE_ONE_CODEX_BIN` to its executable. On macOS, Code: One also finds the helper bundled with ChatGPT or Codex. No Codex login is needed for sandboxing. Missing or unsupported sandbox enforcement stops the command.

Build allows the selected workspace, developer toolchain reads, network access for approved commands, and a separate cache under the app profile's `build-cache`. Personal credentials and app data are excluded. Both Build modes are disabled in the **Editor** layout; switching there from Build selects **Manual**. Use the Agent layout for implementation.

**Manual** is read-only. **Plan** can inspect the project and save approved Markdown, text, and SVG documents only under the selected provider's `code-one/plans/<session>` directory: `~/.codex`, `~/.claude`, `~/.gemini`, `~/.grok`, `~/.openai`, or `~/.ollama`. Project files remain read-only. Open **Plan files** in the session to preview documents and mockups or view their source. **Build: Unrestricted** is for broader computer access and requires local desktop confirmation.

## Build a macOS app

```sh
python3 scripts/package-macos.py
open "target/package/Code One.app"
```

The app bundle carries its Code: One icon, frontend, backend and browser preview when one has been built. Finder can launch it without Cargo. Follow the [native distribution guide](docs/native-distribution.md) for signing, notarization, Linux and Windows packages.

## Run the browser preview

For a browser build on macOS or Linux, install the pinned Rust toolchain's `wasm32-unknown-unknown` target, Trunk 0.22.2, wasm-bindgen 0.2.129 and WASI SDK 33. The SDK compiles Rune's C++ dependencies.

```sh
./scripts/build-web.sh --release
cargo run --locked -p code-one-backend
```

In **Settings → General**, choose **Open browser preview**. Alternatively, run `cargo run --locked -p code-one-backend -- --open` in another terminal with the same profile. The authenticated preview is served by the loopback backend. Use `CODE_ONE_DIST` to serve a different asset directory.

Full replacement requires visual and functional parity with the customized OpenCode Rune app. The [parity inventory](docs/parity.md) tracks the retained workflows and intentional removals. The [release qualification](docs/qualification.md) records verified platforms and the remaining cutover gates.
