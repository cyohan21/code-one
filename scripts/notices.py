"""Collect third-party notices from the exact sources resolved by Cargo."""
import json
from pathlib import Path
import subprocess
import sys

def write_notices(destination, target):
    metadata = json.loads(subprocess.check_output(
        ["cargo", "metadata", "--format-version=1", "--locked", "--filter-platform", target],
        cwd=Path(__file__).resolve().parent.parent))
    inventory = []
    notices = {}
    for pkg in sorted(metadata["packages"], key=lambda p: (p["name"], p["version"])):
        if pkg["id"] in metadata["workspace_members"]:
            continue
        root = Path(pkg["manifest_path"]).parent
        label = f"{pkg['name']} {pkg['version']}"
        inventory.append(f"{label}  {pkg['license'] or 'See package license file'}")
        files = {path for path in root.iterdir() if path.is_file() and
                 path.name.lower().startswith(("license", "licence", "copying", "notice"))}
        if pkg.get("license_file"):
            files.add(root / pkg["license_file"])
        if pkg["name"].startswith("rune") and "anomalyco/rune" in pkg["id"]:
            files.update(root.glob("assets/**/*LICENSE*.txt"))
            files.update(root.glob("assets/**/OFL.txt"))
            files.add(next(folder / "LICENSE" for folder in root.parents if (folder / ".git").exists()))
        for path in files:
            if path.is_file():
                content = path.read_text(errors="replace").strip()
                if content:
                    notices.setdefault(content, set()).add(label + " / " + path.name)
    destination = Path(destination)
    destination.parent.mkdir(parents=True, exist_ok=True)
    with destination.open("w", encoding="utf-8") as out:
        out.write("Code: One by Openly\n\nCargo dependency inventory\n\n")
        out.write("\n".join(inventory))
        for content, labels in sorted(notices.items(), key=lambda pair: (min(pair[1]), pair[0])):
            out.write("\n\n" + "\n".join(sorted(labels)) + "\n\n" + content + "\n")

if __name__ == "__main__":
    write_notices(sys.argv[1], sys.argv[2])
