#!/usr/bin/env python3
"""Repack a staged VODKA Windows portable release for x86-64 Linux."""

import argparse
import gzip
import io
import os
from pathlib import Path
import re
import stat
import tarfile
import tempfile


# Keep this list in sync with scripts/build-release.ps1. Never archive an
# entire installation, which can contain saves, prefixes and downloaded DLLs.
REQUIRED = (
    "vodka.exe", "LICENSE", "README.md", "CHANGELOG.md",
    "licenses/D3D12MA-LICENSE.txt", "licenses/D3D12MA-NOTICES.txt",
    "licenses/VI-Ultrawide-CREDITS.txt",
    "linux/common.sh", "linux/run.sh", "linux/setup.sh",
    "linux/README.md",
)
SHADER = re.compile(r"[0-9a-f]{16}\.(compute|pixel|vertex|mesh)\.(dxil|views|interface)")
SHADOW = "191ecaed66eea3b1.compute.dxil"
ENTRY = b"""#!/bin/sh
set -eu
launcher=$(realpath -- "$0")
exec python3 -B "${launcher%/*}/linux/launcher.py" "$@"
"""


def checked(path: Path, *, directory: bool = False) -> Path:
    info = path.lstat()
    # Windows junctions can redirect a whole directory without being symlinks.
    if os.name == "nt" and info.st_file_attributes & stat.FILE_ATTRIBUTE_REPARSE_POINT:
        raise ValueError(f"Cannot package a link or reparse point: {path}")
    if directory:
        if not stat.S_ISDIR(info.st_mode):
            raise ValueError(f"Expected a directory: {path}")
    elif not stat.S_ISREG(info.st_mode) or not info.st_size:
        raise ValueError(f"Expected a nonempty regular file: {path}")
    return path


def payload(root: Path) -> dict[str, Path]:
    checked(root, directory=True)
    for folder in ("linux", "licenses", "shader-replace"):
        checked(root / folder, directory=True)
    shaders = root / "shader-replace"
    names = [p.name for p in shaders.iterdir() if SHADER.fullmatch(p.name)]
    if not any(name.endswith(".dxil") for name in names):
        raise ValueError(f"No compiled replacement shaders in {shaders}")
    if SHADOW in names:
        checked(shaders / "nvidia-od", directory=True)
        names.append(f"nvidia-od/{SHADOW}")
    files = {name: checked(root / name) for name in REQUIRED}
    for name in sorted(names):
        files[f"shader-replace/{name}"] = checked(shaders / name)
    # This file is Linux-only. Keep the Windows updater payload unchanged.
    files["linux/launcher.py"] = checked(Path(__file__).with_name("launcher.py"))
    return files


def write_archive(archive: tarfile.TarFile, files: dict[str, Path]) -> None:
    # TarInfo defaults to uid/gid and mtime zero. Synthesize modes even on
    # Windows, where extracting the portable ZIP loses Unix execute bits.
    for folder in sorted({f"vodka/{name}".rsplit("/", 1)[0] for name in files}):
        item = tarfile.TarInfo(folder)
        item.type = tarfile.DIRTYPE
        item.mode = 0o755
        archive.addfile(item)
    for name in ["vodka-launcher", *files]:
        item = tarfile.TarInfo(f"vodka/{name}")
        if name == "vodka-launcher" or name.endswith((".sh", ".py")):
            script = ENTRY if name == "vodka-launcher" else files[name].read_bytes()
            script = script.replace(b"\r\n", b"\n")
            item.size = len(script)
            item.mode = 0o755
            archive.addfile(item, io.BytesIO(script))
        else:
            with files[name].open("rb") as stream:
                item.size = os.fstat(stream.fileno()).st_size
                item.mode = 0o644
                archive.addfile(item, stream)


def package(root: Path, output: Path) -> None:
    files = payload(root)
    if root.resolve() in output.resolve().parents:
        raise ValueError("Choose an archive path outside the portable directory")
    staging = tempfile.NamedTemporaryFile(dir=output.parent, delete=False)
    temp = Path(staging.name)
    try:
        # Suppress the staging filename and timestamp in the gzip header.
        with staging as stream, gzip.GzipFile(
            filename="", mode="wb", fileobj=stream, mtime=0, compresslevel=6
        ) as compressed, tarfile.open(
            fileobj=compressed, mode="w", format=tarfile.USTAR_FORMAT
        ) as archive:
            write_archive(archive, files)
        temp.replace(output)
    finally:
        temp.unlink(missing_ok=True)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("portable", type=Path, help="extracted vodka-win64.zip directory")
    parser.add_argument("output", type=Path, help="destination .tar.gz file")
    args = parser.parse_args()
    try:
        package(args.portable, args.output)
    except (OSError, ValueError, tarfile.TarError) as error:
        parser.error(str(error))
