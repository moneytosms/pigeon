#!/usr/bin/env python3
"""Check a release tag against the checked-in versions and print its changelog entry."""
import argparse
import json
from pathlib import Path
import re
import sys

ROOT = Path(__file__).resolve().parents[1]
TAG = re.compile(r"v([0-9]+\.[0-9]+\.[0-9]+)")


def cargo_version(text):
    """Read `version` from the [package] table; tomllib is 3.11+ and this runs on 3.9."""
    section = re.search(r"^\[package\][ \t]*\n(.*?)(?=^\[|\Z)", text, re.M | re.S)
    match = section and re.search(r'^version[ \t]*=[ \t]*"([^"]+)"', section.group(1), re.M)
    if not match:
        raise KeyError("version")
    return match.group(1)


def versions(root):
    """Every place a shipped version is declared. They must all agree."""
    cargo = lambda path: cargo_version((root / path).read_text())
    return {
        "crates/cli/Cargo.toml": cargo("crates/cli/Cargo.toml"),
        "apps/desktop/src-tauri/Cargo.toml": cargo("apps/desktop/src-tauri/Cargo.toml"),
        "apps/desktop/src-tauri/tauri.conf.json":
            json.loads((root / "apps/desktop/src-tauri/tauri.conf.json").read_text())["version"],
        "apps/desktop/package.json":
            json.loads((root / "apps/desktop/package.json").read_text())["version"],
    }


def notes(changelog, version):
    """Return the body under `## [version]`, up to the next release heading."""
    match = re.search(rf"^## \[{re.escape(version)}\][^\n]*\n(.*?)(?=^## \[|\Z)",
                      changelog, re.M | re.S)
    if not match or not match.group(1).strip():
        raise ValueError(f"CHANGELOG.md has no entry for {version}")
    return match.group(1).strip() + "\n"


def check(tag, root=ROOT):
    match = TAG.fullmatch(tag)
    if not match:
        raise ValueError(f"tag must look like v1.2.3, got {tag!r}")
    version = match.group(1)
    found = versions(root)
    wrong = {path: v for path, v in found.items() if v != version}
    if wrong:
        detail = ", ".join(f"{path} is {v}" for path, v in sorted(wrong.items()))
        raise ValueError(f"{tag} does not match the checked-in version: {detail}")
    return notes((root / "CHANGELOG.md").read_text(), version)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("tag", nargs="?", help="release tag; defaults to v plus the CLI version")
    args = parser.parse_args()
    tag = args.tag or "v" + versions(ROOT)["crates/cli/Cargo.toml"]
    try:
        sys.stdout.write(check(tag))
    except (OSError, ValueError, KeyError) as err:
        sys.exit(f"release check failed: {err}")
