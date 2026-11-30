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

Both binaries were cross-linked for x86_64 using Debian Bookworm’s libxkbcommon and a glibc 2.36 target. The two ELF executables and the archive contents were verified. Both crates also passed an AArch64 Linux Rust check. A Linux release still needs a launch test of the extracted binaries on the target distribution, including its folder picker, PTY and display server. Set `CODE_ONE_PROFILE` to a fresh private directory during that test.

## Windows

On a Windows build host with the pinned Rust toolchain and its C build tools, run these commands in PowerShell.

```powershell
cargo build --release --locked -p code-one-frontend -p code-one-backend
New-Item -ItemType Directory -Force target/package | Out-Null
Compress-Archive -Force -Path target/release/code-one-frontend.exe,target/release/code-one-backend.exe -DestinationPath target/package/code-one-windows.zip
```

The GNU x86_64 release cross-build produced a GUI frontend and a separate backend. Both PE32+ executables, their import tables, and the compressed archive were checked. A Windows runtime test is still needed before release. In a private test profile, launch `code-one-frontend.exe`, choose a directory, open a text file, create and move a new file, and exercise the terminal and folder picker.

Windows workspace reads and creates use checked directory handles. Existing-file replacement and moving an entry to the Recycle Bin return an explicit unsupported result. These operations need a verified Windows implementation that preserves concurrent edits and directory grants.
