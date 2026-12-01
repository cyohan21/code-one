"""Render the local reference and the rebuilt desktop using disposable profiles."""
import argparse
import json
import os
from pathlib import Path
import sqlite3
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
    elements = {}
    for item in tree["elements"]:
        if item.get("key"):
            elements.setdefault(item["key"], item)
    return elements


def compare(reference, candidate, pairs, *, y_offset=0):
    for source, target in pairs:
        a, b = reference[source], candidate[target]
        left, top, width, height = a["rect"]
        expected = [left, top + y_offset, width, height]
        error = max(abs(x - y) for x, y in zip(expected, b["rect"]))
        if error > 1:
            raise ValueError(f"{source} bounds differ: {expected} vs {b['rect']}")
        if source in ("titlebar", "composer") and a["fill"] != b["fill"]:
            raise ValueError(f"{source} fill differs: {a['fill']} vs {b['fill']}")


HOME = [
    ("draft", "workspace-panel"),
    ("titlebar", "titlebar"),
    ("titlebar-settings", "settings"),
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


def seed_reference_chat(fixture, profile):
    session_id = "ses_fx0004aaaaaaaaaaaaaaaaaa"
    data = json.loads(fixture.read_text())
    session = next(s for s in data["sessions"] if s["id"] == session_id)
    project = next(p for p in data["projects"] if p["id"] == session["projectID"])
    with sqlite3.connect(profile / "code-one.sqlite") as db:
        db.execute("INSERT INTO task(id,title) VALUES(?,?)", (session_id, session["title"]))
        db.execute("INSERT INTO local_project VALUES(?,?)", (project["id"], project.get("name") or Path(project["canonical"]).name))
        db.execute("INSERT INTO task_project VALUES(?,?)", (session_id, project["id"]))
        for msg in data["messages"][session_id]:
            body = msg.get("text") or "".join(
                part["text"] for part in msg["content"] if part["type"] == "text")
            db.execute("INSERT INTO message(task_id,role,body) VALUES(?,?,?)",
                       (session_id, msg["type"], body))
    return session_id


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("reference", type=Path, help="Customized opencode-desktop binary")
    parser.add_argument("rebuild", type=Path, help="code-one-frontend next to code-one-backend")
    parser.add_argument("--output", type=Path, default=Path("target/parity"))
    parser.add_argument("--fixture", type=Path, help="Reference desktop fixture.json for the paired conversation")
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
                x, y, w, h = b["inbox-header"]["rect"]
                left, top, width, height = b["code-one-sidebar-wordmark"]["rect"]
                if abs(left + width / 2 - x - w / 2) > 1 or abs(top + height / 2 - y - h / 2) > 1:
                    raise ValueError("Wordmark is off-center in the sidebar header")
                print(f"{theme} home matched reference bounds and fills, with a centered sidebar title.", flush=True)
            if args.fixture:
                session = seed_reference_chat(args.fixture, root)
                for theme in ("dark", "light"):
                    a = render(reference, ["--code-one-preview"], env, args.output / "reference",
                               "session", theme, "ib-" + session)
                    b = render(rebuild, [], env, args.output / "rebuild",
                               "session", theme, "task-" + session)
                    compare(a, b, [("location-project", "location-project"), ("header-more", "session-menu-trigger"),
                                   ("bubble", "user-bubble"), ("b0", "b0"), ("composer", "prompt-form")])
                    print(f"{theme} conversation matched project, menu, messages and composer.", flush=True)
            for theme in ("dark", "light"):
                # Start on a new task so the layout button selects Editor in each pair.
                with sqlite3.connect(root / "code-one.sqlite") as db:
                    db.execute("UPDATE app_view SET selected=NULL, editor=0 WHERE slot=1")
                for screen, old_key, new_key in [("settings", "titlebar-settings", "settings"),
                                                 ("editor", "switch-task-layout", "layout")]:
                    a = render(reference, ["--code-one-preview"], env, args.output / "reference", screen, theme, old_key)
                    b = render(rebuild, [], env, args.output / "rebuild", screen, theme, new_key)
                    if screen == "settings":
                        compare(a, b, [("settings-back", "back"), ("settings-search", "settings-search-row"),
                                       ("settings-search-input", "settings-search"), ("settings-nav-general", "Preferences"),
                                       ("setting-code-one-layout", "setting-code-one-layout"),
                                       ("code-one-layout-choice-trigger", "code-one-layout-choice-trigger")], y_offset=16)
                        print(f"{theme} Settings controls matched with the extra 16-point title bar gap.", flush=True)
                    if screen == "editor":
                        compare(a, b, EDITOR)
                        print(f"{theme} Editor panels, divider, folder picker and agent composer matched.", flush=True)
        finally:
            service.terminate()
            service.wait(timeout=10)


if __name__ == "__main__":
    main()
