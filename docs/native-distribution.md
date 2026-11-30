# Native distribution

## macOS

From the repository root, run the packaging command with the pinned Rust toolchain, Python 3 and Xcode Command Line Tools installed.

```sh
python3 scripts/package-macos.py
open "target/package/Code One.app"
```

The release bundle includes the Rune frontend and its loopback Rust backend. Finder launches the frontend, which starts or reconnects to the service for your profile. Python and Cargo are build tools. The packaged app can launch without either. Individual features can require external programs, such as Codex or Jupyter.

Pass `--output /path/to/builds` to choose a destination or `--debug` to package a debug build. The script checks for unbundled dynamic libraries, signs the bundled backend and application ad hoc, and verifies the assembled signature. Each build targets its host architecture. The local signature is suitable for local testing. For distribution, pass `--sign-identity` with a valid Developer ID Application identity. Adding `--notary-profile` submits the staged archive to Apple using an existing Keychain profile, waits for acceptance, and verifies the stapled app before replacing the previous build. The default command stays local. [Apple’s notarization workflow](https://developer.apple.com/documentation/security/customizing-the-notarization-workflow)

The release bundle and Finder smoke test were verified on Apple silicon. Run the native smoke test from a logged-in desktop session.

```sh
python3 scripts/smoke-macos.py "target/package/Code One.app"
```

The smoke test launches a private copy through LaunchServices, confirms that it owns a native window, checks the authenticated backend handshake and verifies an empty inbox. When built preview assets are present, it also fetches the packaged index and WebAssembly through that backend and compares them with the bundled files. It closes the processes it started and removes the test profile. Its Codex adapter is disabled for the run.

## Portable Linux and Windows builds

From the checkout you want to ship, package with the pinned Rust toolchain, its `rust-docs` component, Python 3 and a working native linker. The script builds both executables with Cargo's release profile and lockfile. With no target argument it packages the current Linux or Windows toolchain's host. For a cross-build, install the matching Rust target and configure the target linker and any platform SDK or C libraries first.

```sh
./scripts/build-web.sh --release
python3 scripts/package-portable.py --preview dist --output target/package
```

The web build uses the prerequisites in the [README](../README.md). On Windows, build the preview on a supported web-build host from the same revision, copy its complete `dist` directory, and run `py -3 scripts/package-portable.py --preview dist --output target/package` in PowerShell. Pass `--target x86_64-unknown-linux-gnu` or `--target x86_64-pc-windows-gnu` to select these cross-builds explicitly. Pass `--extra-notice PATH` once per additional runtime or linker license you redistribute. The archive includes the Cargo and bundled font notices, the Rust standard-library notices and the web dependency notices.

An explicit `--preview` requires a built preview. Without that flag, packaging includes `CODE_ONE_DIST` when set, or the repository's `dist` when built. Each archive is verified against its build inputs before replacing the previous file. Archive ordering and permissions are normalized. Linux tar members use the revision timestamp so successive releases have distinguishable modification times, including for translated executables. Set `SOURCE_DATE_EPOCH` to fix this timestamp explicitly. For an exported source tree without Git history, the fallback is the modification time of `Cargo.lock`. Packaging the same build files and source timestamp yields the same archive bytes.

Extract the whole archive to one directory, then launch `code-one-frontend` on Linux or `code-one-frontend.exe` on Windows. **Settings → General → Open browser preview** uses the extracted `preview` directory next to the backend, including when the app was launched from another working directory. `CODE_ONE_DIST` overrides that path. Development binaries without packaged preview assets look in the working directory's `dist`.

## Linux

The x86_64 package was built for glibc 2.36 and exercised on Debian Bookworm under X11 and Wayland. The desktop tests covered the native folder picker, editor save, authenticated service and PTY. Both crates also passed an AArch64 Linux Rust check. See [Linux package qualification](linux-qualification.md) for the exact artifact, execution environment and remaining physical-hardware coverage.

## Windows

The GNU x86_64 release cross-build produced a GUI frontend and a separate backend. Under Wine 11 on Apple silicon, the extracted `fe83467` frontend opened a 1120 × 760 window, presented its first frame and started the backend in a disposable profile. Win32 mouse and keyboard messages targeted that window. A window capture showed the typed composer text, and the backend confirmed the layout switched to Editor. The backend answered the authenticated handshake and served every packaged preview resource from an unrelated working directory. Wine's missing DirectComposition API selected Rune's CPU renderer. Native Windows presentation, Explorer integration, driver behavior and performance still need a Windows desktop run.

Windows workspace saves stage and flush a sibling file, then use the Windows replacement API with a backup of the displaced entry. Under Wine 11, the Windows backend saved a changed revision, preserved the other name of a hard-linked file, returned the current disk text on a stale save, and refused to replace a file held by an external writer.

Windows Build: Unrestricted requires a native permission dialog to arm a task and another for each proposed action. Both dialogs default to No. Approved executable commands run in a kill-on-close Job Object with a 30-second limit and up to 32 KiB on each output stream. Under Wine 11 the Windows backend rejected browser approval and replay, ran a benign command, enforced both limits, and terminated a leftover child process. The native dialog opened with No focused and returned a denial when dismissed.

On local fixed drives the backend requests recycling through Windows Shell and checks the original handle's destination. Wine 11 returned `E_NOTIMPL` when queuing the Shell operation and the disposable file remained intact. To qualify Windows Explorer recycling, run the following on a disposable Windows desktop profile, then restore the printed filename from the Recycle Bin.

```powershell
cargo test --locked -p code-one-backend --lib recycle_disposable_file -- --ignored --nocapture
```
