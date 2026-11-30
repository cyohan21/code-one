#!/usr/bin/env python3
"""Open a disposable copy through LaunchServices, verify its API and close that copy."""
import argparse
import ctypes
import gzip
import json
import os
from pathlib import Path
import platform
import shutil
import signal
import subprocess
import tempfile
import time
import urllib.request


def matching_processes(executables):
    # Match kernel-reported executable paths, never a display name or another installation.
    proc = ctypes.CDLL("/usr/lib/libproc.dylib")
    proc.proc_pidpath.argtypes = (ctypes.c_int, ctypes.c_void_p, ctypes.c_uint32)
    rows = subprocess.check_output(["/bin/ps", "-axo", "uid=,pid="], text=True).splitlines()
    matches = {}
    for row in rows:
        uid, pid = map(int, row.split())
        if uid != os.getuid():
            continue
        path = ctypes.create_string_buffer(4096)
        if proc.proc_pidpath(pid, path, len(path)) > 0:
            resolved = Path(os.fsdecode(path.value))
            if resolved in executables:
                matches[pid] = resolved.name
    return matches


def has_native_window(pid):
    script = """
    ObjC.import('CoreGraphics');
    function run(args) {
        const pid = Number(args[0]);
        const windows = ObjC.deepUnwrap(ObjC.castRefToObject($.CGWindowListCopyWindowInfo(16, 0)));
        return windows.some(w => w.kCGWindowOwnerPID === pid && w.kCGWindowLayer === 0 &&
            w.kCGWindowBounds.Width > 100 && w.kCGWindowBounds.Height > 100);
    }
    """
    result = subprocess.run(["/usr/bin/osascript", "-l", "JavaScript", "-e", script, str(pid)],
                            text=True, capture_output=True, timeout=5)
    return result.returncode == 0 and result.stdout.strip() == "true"


def call(connection, path, body=None):
    data = None if body is None else json.dumps(body).encode()
    request = urllib.request.Request(
        f"http://127.0.0.1:{connection['port']}{path}", data=data,
        headers={"Authorization": "Bearer " + connection["token"], "Content-Type": "application/json"},
    )
    with urllib.request.build_opener(urllib.request.ProxyHandler({})).open(request, timeout=2) as resp:
        return json.load(resp)


def check_preview(app, connection):
    assets = app / "Contents/Resources/preview"
    if not assets.is_dir():
        return
    origin = f"http://127.0.0.1:{connection['port']}/"
    opener = urllib.request.build_opener(urllib.request.ProxyHandler({}))
    with opener.open(origin, timeout=3) as response:
        assert response.read() == (assets / "index.html").read_bytes()
    wasm, = assets.glob("*.wasm")
    request = urllib.request.Request(origin + wasm.name, headers={"Accept-Encoding": "gzip"})
    with opener.open(request, timeout=10) as response:
        content = response.read()
        if response.headers.get("Content-Encoding") == "gzip":
            content = gzip.decompress(content)
        assert content == wasm.read_bytes()
    print("Served the packaged browser index and WebAssembly from the running app.")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("app", type=Path)
    args = parser.parse_args()
    if platform.system() != "Darwin":
        parser.error("LaunchServices verification requires macOS.")
    frontend = "code-one-frontend"
    backend = "code-one-backend"
    source = args.app.resolve(strict=True)
    with tempfile.TemporaryDirectory(prefix="code-one-finder-") as temp:
        root = Path(temp).resolve()
        app = root / "Code One.app"
        profile = root / "profile"
        profile.mkdir(mode=0o700)
        shutil.copytree(source, app)
        paths = {app / "Contents/MacOS" / name for name in (frontend, backend)}
        subprocess.run(["/usr/bin/codesign", "--verify", "--deep", "--strict", app], check=True)
        try:
            # The sample profile can neither use existing Codex credentials nor make a model request.
            subprocess.run(["/usr/bin/open", "-g", "-n", "--env", f"CODE_ONE_PROFILE={profile}",
                            "--env", "CODE_ONE_CODEX_BIN=/usr/bin/false", "--env", "CODE_ONE_PORT=0", app], check=True)
            deadline = time.monotonic() + 30
            while time.monotonic() < deadline:
                processes = matching_processes(paths)
                if set(processes.values()) == {frontend, backend}:
                    try:
                        connection = json.loads((profile / "connection.json").read_text())
                        hello = call(connection, "/api/hello")
                        listing = call(connection, "/api/command", {"action": "list", "archived": False})
                        pid = next(pid for pid, name in processes.items() if name == frontend)
                        if (hello.get("instance") and listing.get("kind") == "tasks" and listing["value"] == []
                                and has_native_window(pid)):
                            check_preview(app, connection)
                            print("LaunchServices opened a native window and started the bundled backend. Authenticated hello and empty inbox passed.")
                            return
                    except (OSError, ValueError, KeyError):
                        pass
                time.sleep(0.15)
            raise RuntimeError("The disposable app did not complete its API startup check.")
        finally:
            for sig in (signal.SIGTERM, signal.SIGKILL):
                for pid in matching_processes(paths):
                    try:
                        os.kill(pid, sig)
                    except ProcessLookupError:
                        pass
                deadline = time.monotonic() + 2
                while time.monotonic() < deadline and matching_processes(paths):
                    time.sleep(0.1)


if __name__ == "__main__":
    main()
