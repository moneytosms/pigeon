#!/usr/bin/env python3
"""Collect the exact release assets install.py expects and write SHA256SUMS.

Fails on a missing, unexpected or mismatched file so a partial build never
reaches a draft release.
"""
import argparse
from pathlib import Path
import shutil
import sys

from install import digest

ROOT = Path(__file__).resolve().parents[1]
FLAVORS = ("lean", "desktop")
TARGETS = ("linux-x64", "linux-arm64", "macos-x64", "macos-arm64")


def expected():
    zips = [f"pigeon-{flavor}-{target}.zip" for flavor in FLAVORS for target in TARGETS]
    native = [f"pigeon-desktop-{target}.{'dmg' if target.startswith('macos') else 'AppImage'}"
              for target in TARGETS]
    return sorted(zips + native)


def collect(built, out, scripts=ROOT / "scripts"):
    names = expected()
    present = sorted(p.name for p in built.iterdir())
    wanted = sorted(names + [n + ".sha256" for n in names])
    missing = sorted(set(wanted) - set(present))
    extra = sorted(set(present) - set(wanted))
    if missing or extra:
        raise ValueError(f"missing {missing or 'nothing'}, unexpected {extra or 'nothing'}")
    out.mkdir(parents=True, exist_ok=False)
    sums = []
    for name in names:
        package = built / name
        if package.is_symlink() or not package.is_file():
            raise ValueError(f"{name} is not a regular file")
        line = f"{digest(package)}  {name}"
        recorded = (built / (name + ".sha256")).read_text(encoding="ascii").strip()
        if recorded != line:
            raise ValueError(f"{name} does not match its .sha256 file")
        shutil.copyfile(package, out / name)
        (out / (name + ".sha256")).write_text(line + "\n", encoding="ascii")
        sums.append(line)
    for name in ("install.py", "install.sh"):
        shutil.copyfile(scripts / name, out / name)
        sums.append(f"{digest(out / name)}  {name}")
    (out / "SHA256SUMS").write_text("\n".join(sorted(sums, key=lambda l: l.split()[1])) + "\n",
                                    encoding="ascii")
    return sorted(p.name for p in out.iterdir())


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("built", type=Path, help="merged package artifacts from every runner")
    parser.add_argument("out", type=Path, help="new directory for the release assets")
    args = parser.parse_args()
    try:
        for name in collect(args.built, args.out):
            print(name)
    except (OSError, ValueError) as err:
        sys.exit(f"release assets rejected: {err}")
