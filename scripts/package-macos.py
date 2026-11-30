#!/usr/bin/env python3
"""Build, ad-hoc sign and verify a local macOS app containing both Rust executables."""
import argparse
import json
import os
from pathlib import Path
import platform
import plistlib
import shutil
import subprocess
import tempfile

from notices import write_notices


ROOT = Path(__file__).resolve().parent.parent
IDENTIFIER = "com.openly.codeone"
FRONTEND = "code-one-frontend"
BACKEND = "code-one-backend"


def run(*args):
    subprocess.run(args, cwd=ROOT, check=True)


def build_executables(debug):
    flags = [] if debug else ["--release"]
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


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--output", type=Path, help="output directory (default: Cargo target directory/package)")
    parser.add_argument("--debug", action="store_true", help="package an unoptimized debug build")
    args = parser.parse_args()
    if platform.system() != "Darwin":
        parser.error("Run this packaging step on macOS with Xcode Command Line Tools.")

    metadata = json.loads(subprocess.check_output(
        ["cargo", "metadata", "--locked", "--format-version", "1", "--no-deps"], cwd=ROOT
    ))
    version = next(p["version"] for p in metadata["packages"] if p["name"] == FRONTEND)
    target = Path(metadata["target_directory"])
    output = (args.output or target / "package").resolve()
    output.mkdir(parents=True, exist_ok=True)
    destination = output / "Code One.app"

    # This command may replace only its own identifiable build output.
    if destination.is_symlink():
        parser.error(f"Refusing to replace an app symlink at {destination}")
    if destination.exists():
        try:
            with (destination / "Contents/Info.plist").open("rb") as file:
                current = plistlib.load(file)
        except (OSError, plistlib.InvalidFileException):
            parser.error(f"A different app already exists at {destination}")
        if current.get("CFBundleIdentifier") != IDENTIFIER or current.get("CodeOneLocalBuild") is not True:
            parser.error(f"A different app already exists at {destination}")

    products = build_executables(args.debug)
    with tempfile.TemporaryDirectory(prefix=".code-one-package-", dir=output) as temporary:
        stage = Path(temporary)
        bundle = stage / destination.name
        binaries = bundle / "Contents/MacOS"
        binaries.mkdir(parents=True)
        preview = ROOT / "dist"
        if (preview / "index.html").is_file():
            shutil.copytree(preview, bundle / "Contents/Resources/preview")
        host = subprocess.check_output(["rustc", "-vV"], cwd=ROOT, text=True)
        triple = next(row.removeprefix("host: ") for row in host.splitlines() if row.startswith("host: "))
        write_notices(bundle / "Contents/Resources/Third-party notices.txt", triple)
        plist = {
            "CFBundleDevelopmentRegion": "en",
            "CFBundleDisplayName": "Code: One",
            "CFBundleExecutable": FRONTEND,
            "CFBundleIdentifier": IDENTIFIER,
            "CFBundleInfoDictionaryVersion": "6.0",
            "CFBundleName": "Code One",
            "CFBundlePackageType": "APPL",
            "CFBundleShortVersionString": version,
            "CFBundleVersion": version,
            "CodeOneLocalBuild": True,
            "LSApplicationCategoryType": "public.app-category.developer-tools",
            "NSHighResolutionCapable": True,
        }
        with (bundle / "Contents/Info.plist").open("wb") as file:
            plistlib.dump(plist, file)
        for name in (FRONTEND, BACKEND):
            run("/usr/bin/lipo", products[name], "-verify_arch", platform.machine())
            shutil.copyfile(products[name], binaries / name)
            (binaries / name).chmod(0o755)
            linked = subprocess.check_output(["/usr/bin/otool", "-L", binaries / name], text=True)
            for line in linked.splitlines()[1:]:
                library = line.strip().split(" (compatibility version", 1)[0]
                if library and not library.startswith(("/usr/lib/", "/System/Library/")):
                    raise RuntimeError(f"{name} requires an unbundled library: {library}")
        run("/usr/bin/plutil", "-lint", bundle / "Contents/Info.plist")
        run("/usr/bin/codesign", "--force", "--sign", "-", "--timestamp=none", binaries / BACKEND)
        run("/usr/bin/codesign", "--force", "--sign", "-", "--timestamp=none", bundle)
        run("/usr/bin/codesign", "--verify", "--deep", "--strict", bundle)

        previous = stage / "previous.app"
        if destination.exists():
            os.rename(destination, previous)
        try:
            os.rename(bundle, destination)
        except OSError:
            if previous.exists():
                os.rename(previous, destination)
            raise
    print(destination)


if __name__ == "__main__":
    main()
