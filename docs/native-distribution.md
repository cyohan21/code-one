# Native distribution

## macOS

From the repository root, run the packaging command with the pinned Rust toolchain, Python 3 and Xcode Command Line Tools installed.

```sh
python3 scripts/package-macos.py
open "target/package/Code One.app"
```

The release bundle includes the Rune frontend and its loopback Rust backend. Finder launches the frontend, which starts or reconnects to the service for your profile. Python and Cargo are build tools. The packaged app can launch without either. Individual features can require external programs, such as Codex or Jupyter.

Pass `--output /path/to/builds` to choose a destination or `--debug` to package a debug build. The script checks for unbundled dynamic libraries, signs the bundled backend and application ad hoc, and verifies the assembled signature. Each build targets its host architecture. The local signature is suitable for local testing. Distribution to other Macs requires a separate Developer ID signing and notarization process.

Run the native smoke test from a logged-in desktop session.

```sh
python3 scripts/smoke-macos.py "target/package/Code One.app"
```

The smoke test launches a private copy through LaunchServices, confirms that it owns a native window, checks the authenticated backend handshake and verifies an empty inbox. It closes the processes it started and removes the test profile. Its Codex adapter is disabled for the run.

## Linux

On a Linux build host, build the two binaries together and keep them in the same directory when packaging. The desktop requires a graphical session and the platform graphics and window-system libraries used by the pinned Rune revision.

```sh
cargo build --release --locked -p code-one-frontend -p code-one-backend
mkdir -p target/package
tar -C target/release -czf target/package/code-one-linux.tar.gz code-one-frontend code-one-backend
```

A Linux release still requires a launch test of the extracted binaries on the target distribution, including its folder picker, PTY and display server. Set `CODE_ONE_PROFILE` to a fresh private directory during that test.

## Windows

The backend workspace module currently depends on Unix directory descriptors and Rustix rename operations. Windows needs equivalent directory-grant and atomic-save implementations before packaging a working application.

The macOS release build and Finder smoke test have been exercised on Apple silicon. The Linux AArch64 frontend and backend passed a cross-target Rust check. Windows cross-checking currently reports Unix-only assumptions in editor filesystem access, Jupyter executable discovery and the host folder picker.
