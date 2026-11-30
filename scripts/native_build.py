"""Locate the native binaries emitted for one locked Cargo build."""
import json
from pathlib import Path
import subprocess

ROOT = Path(__file__).resolve().parent.parent
FRONTEND = "code-one-frontend"
BACKEND = "code-one-backend"


def build_executables(debug=False, target=None):
    flags = [] if debug else ["--release"]
    if target:
        flags.extend(["--target", target])
    command = ["cargo", "build", "--locked", "--message-format=json-render-diagnostics",
               *flags, "-p", FRONTEND, "-p", BACKEND]
    found = {}
    with subprocess.Popen(command, cwd=ROOT, stdout=subprocess.PIPE, text=True) as child:
        for line in child.stdout:
            message = json.loads(line)
            if message.get("reason") == "compiler-artifact" and message.get("executable"):
                name = message["target"]["name"]
                if name in (FRONTEND, BACKEND):
                    found[name] = Path(message["executable"])
        if child.wait() != 0:
            raise subprocess.CalledProcessError(child.returncode, command)
    if set(found) != {FRONTEND, BACKEND}:
        raise RuntimeError("Cargo did not produce both native executables")
    return found
