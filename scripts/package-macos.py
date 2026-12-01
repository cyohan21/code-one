#!/usr/bin/env python3
"""Package the macOS app with local signing or an explicitly selected Developer ID."""
import argparse
import json
import os
from pathlib import Path
import platform
import plistlib
import re
import shutil
import subprocess
import tempfile

from native_build import BACKEND, FRONTEND, ROOT, build_executables
from notices import write_notices


IDENTIFIER = "com.openly.codeone"


def run(*args):
    subprocess.run(args, cwd=ROOT, check=True)


def build_icon(stage, resources):
    iconset = stage / "CodeOne.iconset"
    iconset.mkdir()
    master = stage / "colon.png"
    run("/usr/bin/sips", "-s", "format", "png", ROOT / "frontend/assets/code-one.svg", "--out", master)
    for points in (16, 32, 128, 256, 512):
        for scale, suffix in ((1, ""), (2, "@2x")):
            pixels = str(points * scale)
            run("/usr/bin/sips", "-z", pixels, pixels, master, "--out",
                iconset / f"icon_{points}x{points}{suffix}.png")
    run("/usr/bin/iconutil", "-c", "icns", iconset, "-o", resources / "CodeOne.icns")


def signing_flags(identity, parser):
    if identity is None:
        return ["--sign", "-", "--timestamp=none"]
    found = subprocess.check_output(["/usr/bin/security", "find-identity", "-v", "-p", "codesigning"], text=True)
    matches = [digest for digest, name in re.findall(r'([0-9A-Fa-f]{40}) "(Developer ID Application: [^"]+)"', found)
               if identity == name or identity.upper() == digest.upper()]
    if len(matches) != 1:
        parser.error("Choose a valid Developer ID Application identity in the current keychain.")
    return ["--sign", matches[0], "--options", "runtime", "--timestamp"]


def notarize(bundle, profile):
    archive = bundle.parent / "submission.zip"
    run("/usr/bin/ditto", "-c", "-k", "--keepParent", bundle, archive)
    result = json.loads(subprocess.check_output(
        ["/usr/bin/xcrun", "notarytool", "submit", archive, "--keychain-profile", profile,
         "--wait", "--output-format", "json"], text=True))
    if result.get("status") != "Accepted":
        raise RuntimeError(f"Apple notarization {result.get('id')} returned {result.get('status')}")
    run("/usr/bin/xcrun", "stapler", "staple", bundle)
    run("/usr/bin/xcrun", "stapler", "validate", bundle)
    run("/usr/sbin/spctl", "--assess", "--type", "execute", bundle)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--output", type=Path, help="output directory (default: Cargo target directory/package)")
    parser.add_argument("--debug", action="store_true", help="package an unoptimized debug build")
    parser.add_argument("--sign-identity", help="Developer ID Application common name or SHA-1 identity")
    parser.add_argument("--notary-profile", help="submit the signed app to Apple using this Keychain profile")
    args = parser.parse_args()
    if platform.system() != "Darwin":
        parser.error("Run this packaging step on macOS with Xcode Command Line Tools.")

    if args.notary_profile and not args.sign_identity:
        parser.error("--notary-profile requires --sign-identity")
    flags = signing_flags(args.sign_identity, parser)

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
        build_icon(stage, bundle / "Contents/Resources")
        plist = {
            "CFBundleDevelopmentRegion": "en",
            "CFBundleDisplayName": "Code: One",
            "CFBundleExecutable": FRONTEND,
            "CFBundleIdentifier": IDENTIFIER,
            "CFBundleIconFile": "CodeOne.icns",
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
        run("/usr/bin/codesign", "--force", *flags, binaries / BACKEND)
        run("/usr/bin/codesign", "--force", *flags, bundle)
        run("/usr/bin/codesign", "--verify", "--deep", "--strict", bundle)

        if args.notary_profile:
            notarize(bundle, args.notary_profile)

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
