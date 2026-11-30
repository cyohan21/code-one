"""Render the local reference and the rebuilt desktop using disposable profiles."""
import argparse
import json
import os
from pathlib import Path
import subprocess
import tempfile


def render(binary, args, env, directory, screen, theme, action):
    directory.mkdir(parents=True, exist_ok=True)
    events = [{"t": 0.6, "type": "tap", "key": action}] if action else []
    script = directory / "input.json"
    script.write_text(json.dumps({"events": events}))
    frame = directory / f"{screen}-{theme}"
    subprocess.run([
        binary, *args, "--script", script, "--at", "1.4", "--realtime",
        "--theme", theme, "--size", "1200x800", "--scale", "1",
        "--snap", frame.with_suffix(".png"), "--tree", frame.with_suffix(".json"),
    ], env=env, capture_output=True, check=True, timeout=45)
    tree = json.loads(frame.with_suffix(".json").read_text())
    return {item["key"]: item for item in tree["elements"] if item.get("key")}


def compare(reference, candidate, pairs):
    for source, target in pairs:
        a, b = reference[source], candidate[target]
        error = max(abs(x - y) for x, y in zip(a["rect"], b["rect"]))
        if error > 1:
            raise ValueError(f"{source} bounds differ: {a['rect']} vs {b['rect']}")
        if source in ("titlebar", "composer") and a["fill"] != b["fill"]:
            raise ValueError(f"{source} fill differs: {a['fill']} vs {b['fill']}")


HOME = [
        ("draft", "workspace-panel"),
        ("titlebar", "titlebar"),
        ("titlebar-settings", "settings"),
        ("code-one-titlebar-wordmark", "code-one-titlebar-wordmark"),
        ("code-one-wordmark", "code-one-wordmark"),
        ("composer", "prompt-form"),
]
EDITOR = [
    ("editor-files-panel", "editor-files-panel"),
    ("code-one-open-folder", "editor-open-folder"),
    ("editor-agent-divider", "agent-divider"),
    ("editor-agent-panel", "editor-agent-panel"),
    ("composer", "prompt-form"),
]


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("reference", type=Path, help="Customized opencode-desktop binary")
    parser.add_argument("rebuild", type=Path, help="code-one-frontend next to code-one-backend")
    parser.add_argument("--output", type=Path, default=Path("target/parity"))
    args = parser.parse_args()
    reference, rebuild = args.reference.resolve(), args.rebuild.resolve()
    with tempfile.TemporaryDirectory(prefix="code-one-reference-") as scratch:
        root = Path(scratch)
        env = dict(os.environ, HOME=scratch, RUNE_DIRS_ROOT=scratch, OPENCODE_RUNE_HOME=scratch,
                   CODE_ONE_PROFILE=scratch, CODE_ONE_PORT="0", OPENCODE_BROWSER_MOCK_KEYCHAIN="1",
                   CODE_ONE_CODEX_BIN=str(root / "no-provider"), OLLAMA_HOST="http://127.0.0.1:1")
        for key in ("CONFIG", "DATA", "CACHE", "STATE"):
            env[f"XDG_{key}_HOME"] = str(root / key.lower())
        service = subprocess.Popen([rebuild.with_name("code-one-backend")], env=env,
                                   stdout=subprocess.PIPE, stderr=subprocess.DEVNULL)
        try:
            if not service.stdout.readline():
                raise RuntimeError("Disposable backend failed to start")
            for theme in ("dark", "light"):
                a = render(reference, ["--code-one-preview"], env, args.output / "reference", "home", theme, None)
                b = render(rebuild, [], env, args.output / "rebuild", "home", theme, None)
                compare(a, b, HOME)
                print(f"{theme} home matched six reference bounds and both surface fills.", flush=True)
            for screen, old_key, new_key in [("settings", "titlebar-settings", "settings"),
                                             ("editor", "switch-task-layout", "layout")]:
                a = render(reference, ["--code-one-preview"], env, args.output / "reference", screen, "dark", old_key)
                b = render(rebuild, [], env, args.output / "rebuild", screen, "dark", new_key)
                if screen == "editor":
                    compare(a, b, EDITOR)
                    print("Editor panels, divider, folder picker and agent composer matched.", flush=True)
        finally:
            service.terminate()
            service.wait(timeout=10)


if __name__ == "__main__":
    main()
