"""Build and validate downloadable preview archives, never publish them."""
import argparse
import json
import os
from pathlib import Path
import platform
import shutil
import sys
import tempfile
from zipfile import ZIP_DEFLATED, ZipFile

from preview_install import CONFIG, debian, macos, require, sha, smoke, windows


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--desktop", required=True, type=Path)
    parser.add_argument("--cli", required=True, type=Path)
    parser.add_argument("--output", required=True, type=Path)
    parser.add_argument("--graphical", action="store_true")
    args = parser.parse_args()
    desktop, cli = args.desktop.absolute(), args.cli.absolute()
    os_id = {"darwin": "macos", "linux": "linux", "win32": "windows"}[sys.platform]
    arch = {"amd64": "x64", "x86_64": "x64", "arm64": "arm64", "aarch64": "arm64"}[
        platform.machine().lower()]
    version = CONFIG["version"]
    require(version == "0.9.0", "candidate version must match packaged version")
    require(not args.graphical or os_id == "linux", "graphical check is Linux-only")
    output = args.output.absolute()
    require(not output.exists(), "use a fresh output directory")
    output.mkdir(parents=True)
    builder, staged = {
        "linux": (debian, "preview.deb"),
        "macos": (macos, "preview.zip"),
        "windows": (windows, "preview.exe"),
    }[os_id]
    desktop_name = output / f"pigeon-desktop-v{version}-{os_id}-{arch}.{staged.split('.')[1]}"

    with tempfile.TemporaryDirectory(prefix="pigeon-candidate-") as tmp:
        tmp = Path(tmp)
        with builder(tmp, desktop) as installed:
            require(sha(installed) == sha(desktop), "installed executable differs")
            smoke(installed, cli, args.graphical)
        shutil.copyfile(tmp / staged, desktop_name)

    terminal_name = output / f"pigeon-terminal-v{version}-{os_id}-{arch}.zip"
    require(sha(cli), "expected terminal binary")
    with ZipFile(terminal_name, "x", compression=ZIP_DEFLATED) as archive:
        archive.write(cli, "pigeon.exe" if os_id == "windows" else "pigeon")
        archive.writestr(
            "README.txt",
            "Pigeon v0.9.0 unsigned candidate. Routes vary by OS.\n"
            "Read the install guide before using a candidate build.\n"
            "https://moneytosms.github.io/pigeon/guide/\n",
        )
    with ZipFile(terminal_name) as archive:
        require(archive.testzip() is None, "terminal archive failed ZIP integrity check")
    checksums = {p.name: sha(p) for p in (desktop_name, terminal_name)}
    (output / "SHA256SUMS").write_text(
        "".join(f"{digest}  {name}\n" for name, digest in checksums.items()), encoding="utf-8"
    )
    print(json.dumps({"revision": os.environ.get("GITHUB_SHA"), "files": checksums}, sort_keys=True))


if __name__ == "__main__":
    main()
