# Native distribution

## macOS

From the repository root, run the packaging command with the pinned Rust toolchain, Python 3 and Xcode Command Line Tools installed.

```sh
python3 scripts/package-macos.py
open "target/package/Code One.app"
```

The release bundle includes the Rune frontend and its loopback Rust backend. Finder launches the frontend, which starts or reconnects to the service for your profile. Python and Cargo are build tools. The packaged app can launch without either. Individual features can require external programs, such as Codex or Jupyter.

Pass `--output /path/to/builds` to choose a destination or `--debug` to package a debug build. The script checks for unbundled dynamic libraries, signs the bundled backend and application ad hoc, and verifies the assembled signature. Each build targets its host architecture. The local signature is suitable for local testing. Distribution to other Macs requires a separate Developer ID signing and notarization process.

The release bundle and Finder smoke test were verified on Apple silicon. Run the native smoke test from a logged-in desktop session.

```sh
python3 scripts/smoke-macos.py "target/package/Code One.app"
```

The smoke test launches a private copy through LaunchServices, confirms that it owns a native window, checks the authenticated backend handshake and verifies an empty inbox. When built preview assets are present, it also fetches the packaged index and WebAssembly through that backend and compares them with the bundled files. It closes the processes it started and removes the test profile. Its Codex adapter is disabled for the run.

## Linux

On a Linux build host, build the two binaries together and keep them in the same directory when packaging. The desktop requires a graphical session and the platform graphics and window-system libraries used by the pinned Rune revision.

```sh
cargo build --release --locked -p code-one-frontend -p code-one-backend
mkdir -p target/package
tar -C target/release -czf target/package/code-one-linux.tar.gz code-one-frontend code-one-backend
```

The x86_64 package was built for glibc 2.36 and exercised on Debian Bookworm under X11 and Wayland. The desktop tests covered the native folder picker, editor save, authenticated service and PTY. Both crates also passed an AArch64 Linux Rust check. See [Linux package qualification](linux-qualification.md) for the exact artifact, execution environment and remaining physical-hardware coverage.

## Windows

On a Windows build host with the pinned Rust toolchain and its C build tools, run these commands in PowerShell.

```powershell
cargo build --release --locked -p code-one-frontend -p code-one-backend
New-Item -ItemType Directory -Force target/package | Out-Null
Compress-Archive -Force -Path target/release/code-one-frontend.exe,target/release/code-one-backend.exe -DestinationPath target/package/code-one-windows.zip
```

The GNU x86_64 release cross-build produced a GUI frontend and a separate backend. Both PE32+ executables, their import tables, and the compressed archive were checked. A Windows runtime test is still needed before release. In a private test profile, launch `code-one-frontend.exe`, choose a directory, open a text file, create and move a new file, and exercise the terminal and folder picker.

Windows workspace saves stage and flush a sibling file, then use the Windows replacement API with a backup of the displaced entry. Under Wine 11, the Windows backend saved a changed revision, preserved the other name of a hard-linked file, returned the current disk text on a stale save, and refused to replace a file held by an external writer.

On local fixed drives the backend requests recycling through Windows Shell and checks the original handle's destination. Wine 11 returned `E_NOTIMPL` when queuing the Shell operation and the disposable file remained intact. To qualify Windows Explorer recycling, run the following on a disposable Windows desktop profile, then restore the printed filename from the Recycle Bin.

```powershell
cargo test --locked -p code-one-backend --lib recycle_disposable_file -- --ignored --nocapture
```
