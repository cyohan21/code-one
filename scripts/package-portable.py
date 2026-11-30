#!/usr/bin/env python3
"""Build and verify a portable Linux tarball or Windows ZIP from a locked Cargo tree."""
import argparse
import gzip
import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess
import tarfile
import tempfile
import zipfile

from native_build import ROOT, build_executables
from notices import write_notices


def digest(file):
    hasher = hashlib.sha256()
    for chunk in iter(lambda: file.read(1024 * 1024), b""):
        hasher.update(chunk)
    return hasher.hexdigest()


def collect_preview(directory, files, stage):
    index = directory / "index.html"
    if not index.is_file():
        raise ValueError(f"Missing {index}. Build the browser preview before packaging.")
    html = index.read_text(encoding="utf-8")
    for extension in ("js", "wasm"):
        if not any(p.name in html for p in directory.glob(f"*.{extension}")):
            raise ValueError(f"{index} does not reference a built .{extension} in {directory}")
    for path in sorted(directory.rglob("*")):
        relative = path.relative_to(directory)
        if any(part.startswith(".") for part in relative.parts):
            continue
        if path.is_symlink():
            raise ValueError(f"Preview build output contains a symlink: {path}")
        if path.is_file():
            files["preview/" + relative.as_posix()] = path
    if "preview/third-party-notices.txt" not in files:
        notices = stage / "web-notices.txt"
        write_notices(notices, "wasm32-unknown-unknown")
        files["preview/third-party-notices.txt"] = notices


def source_timestamp():
    override = os.environ.get("SOURCE_DATE_EPOCH")
    if override is not None:
        return int(override)
    try:
        return int(subprocess.check_output(
            ["git", "log", "-1", "--format=%ct"], cwd=ROOT, stderr=subprocess.DEVNULL))
    except (OSError, ValueError, subprocess.CalledProcessError):
        return int((ROOT / "Cargo.lock").stat().st_mtime)


def make_archive(archive, files, executables, windows):
    # Normalize timestamps, owner and modes so identical inputs yield identical archive bytes.
    if windows:
        with zipfile.ZipFile(archive, "w", compression=zipfile.ZIP_DEFLATED) as out:
            for name, path in sorted(files.items()):
                entry = zipfile.ZipInfo(name)
                entry.create_system = 3
                entry.external_attr = (0o100755 if name in executables else 0o100644) << 16
                entry.compress_type = zipfile.ZIP_DEFLATED
                with path.open("rb") as src, out.open(entry, "w") as dst:
                    shutil.copyfileobj(src, dst)
    else:
        timestamp = source_timestamp()
        with archive.open("wb") as raw, gzip.GzipFile(
            filename="", mode="wb", fileobj=raw, mtime=0, compresslevel=6
        ) as gz, tarfile.open(fileobj=gz, mode="w|") as out:
            for name, path in sorted(files.items()):
                entry = tarfile.TarInfo(name)
                entry.mtime = timestamp
                entry.mode = 0o755 if name in executables else 0o644
                entry.size = path.stat().st_size
                with path.open("rb") as src:
                    out.addfile(entry, src)


def verify_archive(archive, files, executables, windows):
    def verify_file(name, stream):
        with stream, files[name].open("rb") as original:
            if digest(stream) != digest(original):
                raise ValueError(f"Packaged bytes differ for {name}")

    if windows:
        with zipfile.ZipFile(archive) as bundle:
            if bundle.namelist() != sorted(files):
                raise ValueError("Unexpected ZIP inventory")
            for name in sorted(files):
                verify_file(name, bundle.open(name))  # A complete read also verifies its CRC.
    else:
        with gzip.open(archive, "rb") as gz, tarfile.open(fileobj=gz, mode="r|") as bundle:
            names = []
            for member in bundle:
                names.append(member.name)
                if not member.isfile() or member.mode != (0o755 if member.name in executables else 0o644):
                    raise ValueError(f"Unexpected tar entry or mode for {member.name}")
                verify_file(member.name, bundle.extractfile(member))
            if names != sorted(files):
                raise ValueError("Unexpected tar inventory")
            while gz.read(1024 * 1024):
                pass  # Read the gzip trailer and verify its CRC.


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--target", help="Rust target triple (default: rustc host)")
    parser.add_argument("--output", type=Path, help="archive directory (default: target/package)")
    parser.add_argument("--preview", type=Path, help="required preview build directory (default: use dist/ when built)")
    parser.add_argument("--extra-notice", type=Path, action="append", default=[],
                        help="additional native runtime/toolchain license file; repeat as needed")
    args = parser.parse_args()
    version = subprocess.check_output(["rustc", "-vV"], cwd=ROOT, text=True)
    target = args.target or next(line[6:] for line in version.splitlines() if line.startswith("host: "))
    windows = "-windows-" in target
    if not windows and "-linux-" not in target:
        parser.error("Choose a Linux or Windows target. macOS uses package-macos.py.")
    metadata = json.loads(subprocess.check_output(
        ["cargo", "metadata", "--locked", "--format-version=1", "--no-deps"], cwd=ROOT))
    output = (args.output or Path(metadata["target_directory"]) / "package").resolve()
    output.mkdir(parents=True, exist_ok=True)
    arch = target.split("-")[0]
    name = f"code-one-windows-{arch}-dev.zip" if windows else f"code-one-linux-{arch}.tar.gz"
    preview_arg = args.preview or os.environ.get("CODE_ONE_DIST")
    preview = Path(preview_arg).resolve() if preview_arg else ROOT / "dist"
    sysroot = subprocess.check_output(["rustc", "--print", "sysroot"], cwd=ROOT, text=True).strip()
    stdlib = Path(sysroot) / "share/doc/rust/COPYRIGHT-library.html"
    if not stdlib.is_file():
        parser.error("Install the pinned toolchain's rust-docs component for its standard-library notices.")
    with tempfile.TemporaryDirectory(prefix=".code-one-portable-", dir=output) as temp:
        stage = Path(temp)
        files = {"Rust standard library notices.html": stdlib}
        if preview_arg or (preview / "index.html").is_file():
            collect_preview(preview, files, stage)
        else:
            print("Packaging native binaries without a browser preview (dist/index.html is absent).")
        for path in args.extra_notice:
            key = "licenses/" + path.name
            if key in files or not path.is_file():
                parser.error(f"Duplicate notice filename or missing notice: {path}")
            files[key] = path.resolve()
        notices = stage / "Third-party notices.txt"
        write_notices(notices, target)
        files[notices.name] = notices
        products = build_executables(target=target)
        executables = {path.name for path in products.values()}
        files.update((path.name, path) for path in products.values())
        archive = stage / name
        make_archive(archive, files, executables, windows)
        verify_archive(archive, files, executables, windows)
        archive.replace(output / name)
    with (output / name).open("rb") as result:
        print(f"{output / name}  sha256={digest(result)}")


if __name__ == "__main__":
    main()
