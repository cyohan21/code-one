# Linux package qualification

On November 30, 2026, the x86_64 release archive from commit `31a98ff` launched its graphical frontend and bundled backend on Debian 12. The test exercised two display protocols, keyboard and pointer input, a native directory grant, a disk edit, the integrated terminal and the authenticated loopback API.

## Package and test environment

| Artifact | SHA-256, verified inside the guest |
| --- | --- |
| `code-one-linux-x86_64.tar.gz` | `a98091eb41ff6499c6a8fb78af733be64e55165b642d1ac11ac4ec1376187779` |
| Extracted frontend | `479e7a108c149440fc10e13e40e0f1dbd41b2789afd9cb0232d58b37629197e9` |
| Extracted backend | `70912ec30c9505d0e034c10a2708116f83dae9e3bad3bae5b9005feb84c68216` |

A disposable Lima 2.3 VM used Apple Virtualization, an ARM64 Debian 12 Bookworm kernel (`6.1.0-54-cloud-arm64`), Rosetta Linux x86_64 process translation and Debian's amd64 libraries (glibc 2.36). The guest had four virtual CPUs, 4 GiB of RAM and software graphics with Mesa 22.3.6. Each display run used its own private Code: One profile. The guest had no host project mounts or AI credentials. The checks used the executables extracted from the archive.

## Observed results

| Path | Evidence |
| --- | --- |
| X11 launch and keyboard | Xvfb and Openbox displayed a 1120 × 760 Code: One window. The new frontend started its sibling backend. Mouse and keyboard input placed a visible test string in the composer. Clicking **Switch to Editor** opened the folder prompt. |
| Native editor and GTK portal | **Open folder** displayed the desktop portal's folder chooser. Selecting a guest directory populated the explorer. Clicking `sample.txt` displayed its original text. Replacing it with keyboard input and pressing Ctrl+S wrote the exact replacement bytes to disk. |
| Integrated terminal | **Terminal → New terminal** opened the interactive shell in the selected directory. Typing `echo Linux-PTY-$((20+22))` produced a separate `Linux-PTY-42` output line on screen. |
| Authenticated API | With the fresh profile's loopback registration, the service returned a version 1 handshake and workspace bootstrap. A fixture task was created, listed, archived and found in the archive. The host folder-picker request opened Zenity. After selection, the service read, saved and renamed a file. The final bytes matched. A second PTY accepted a resize and shell input, returned the expected working directory and calculated result, and disappeared from the session list after close. |
| Native Wayland client | A nested Weston 10.0.1 compositor used its pixman renderer. The frontend launched with `WAYLAND_DISPLAY` set and `DISPLAY` unset. Its second backend independently answered the authenticated handshake. The client displayed the Agent and Editor layouts, responded to pointer clicks, and rendered the entered composer text. |

## Repeat a desktop smoke test

On a logged-in Debian desktop, keep the extracted binaries together. The X11 run used Xvfb, Openbox and xdotool; the Wayland run used Weston. The native folder picker used `xdg-desktop-portal` and its GTK backend. The service's folder-picker request used `zenity`.

```sh
run_dir=$(mktemp -d)
mkdir -m 700 "$run_dir/profile" "$run_dir/app" "$run_dir/workspace"
tar -xzf code-one-linux-x86_64.tar.gz -C "$run_dir/app"
printf '%s\n' original > "$run_dir/workspace/sample.txt"
CODE_ONE_PROFILE="$run_dir/profile" CODE_ONE_CODEX_BIN=/nonexistent/disabled \
    "$run_dir/app/code-one-frontend"
```

In the editor, choose the fixture workspace, change the file, press Ctrl+S and read the result back from disk. Start a terminal in the same workspace and check both its directory and its output. For a Wayland run, provide a working Wayland session and unset `DISPLAY` before launch.

Physical x86_64 hardware, hardware GPU drivers, high DPI, other distributions, installer integration and production-account services still require separate qualification. Timing under Rosetta and the virtual displays does not establish a performance baseline for physical Linux machines. The original `31a98ff` archive contained the native binaries and notices only.


## Portable browser preview

A subsequent Linux package of `fe83467` bundled a release web build from the same revision. The test launched the extracted desktop frontend from an unrelated working directory containing a decoy `dist/index.html`. Its backend returned the real packaged index, JavaScript, WebAssembly, imported snippets and web notices; all 13 uncompressed responses matched the files in the archive byte for byte. Requests with gzip negotiated the packaged JS and Wasm streams and decompressed to the expected bytes. A separate run verified both the explicit `CODE_ONE_DIST` override and the development fallback to the working directory's `dist`.

Clicking **Settings → General → Open browser preview** in the packaged Linux desktop opened Chromium 156 in the VM. It rendered Code: One, cleared the temporary connection fragment from the address, and displayed text typed into the composer.
