"""Make unsigned, checksum-verifiable Linux and macOS artifacts. Never publish here."""
import argparse
import json
from pathlib import Path
import plistlib
import re
import struct
from zipfile import ZipFile, ZIP_DEFLATED

from install import APP, MAC, DESKTOP, digest, package_name, require

ROOT = Path(__file__).resolve().parents[1]


def build(flavor, args):
    name = package_name(flavor)
    package = args.output / name
    prefix = APP + "/" if flavor == "desktop" and MAC else ""

    with ZipFile(package, "x", compression=ZIP_DEFLATED) as archive:
        def add(file, location):
            require(file.is_file() and not file.is_symlink(), f"invalid source {file}")
            archive.write(file, prefix + location)

        add(args.cli, "pigeon")
        if flavor == "desktop":
            add(args.desktop, DESKTOP)
            require((args.web / "index.html").is_file(), "missing browser UI")
            for asset in sorted(args.web.rglob("*")):
                require(not asset.is_symlink(), "unexpected link in browser bundle")
                if asset.is_file():
                    add(asset, "pigeon-web/" + asset.relative_to(args.web).as_posix())
            if MAC:
                native = ROOT / "apps/desktop/src-tauri"
                config = json.loads((native / "tauri.conf.json").read_text())
                png = (native / "icons/carrier.png").read_bytes()
                icon = struct.pack(">4sI4sI", b"icns", len(png)+16, b"ic08", len(png)+8) + png
                meta = {"CFBundleExecutable": DESKTOP, "CFBundleIdentifier": config["identifier"],
                        "CFBundleName": "Pigeon", "CFBundleDisplayName": "Pigeon",
                        "CFBundlePackageType": "APPL", "CFBundleIconFile": "Carrier.icns",
                        "CFBundleShortVersionString": config["version"], "CFBundleVersion": config["version"],
                        "NSHighResolutionCapable": True}
                for path, data in [("Info.plist", plistlib.dumps(meta)), ("Resources/Carrier.icns", icon)]:
                    from zipfile import ZipInfo
                    info = ZipInfo("Pigeon.app/Contents/" + path)
                    info.external_attr = 0o100644 << 16
                    archive.writestr(info, data)

    checksum = digest(package)
    (args.output / (name + ".sha256")).write_text(f"{checksum}  {name}\n", encoding="ascii")
    print("Packaged", name)
    return {"archive": name, "sha256": checksum}


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--cli", type=Path, required=True)
    parser.add_argument("--desktop", type=Path)
    parser.add_argument("--web", type=Path)
    parser.add_argument("--revision", help="Exact Git commit checked out for the build")
    args = parser.parse_args()
    if bool(args.desktop) != bool(args.web):
        parser.error("pass both --desktop and --web")
    if args.revision and (not re.fullmatch(r"[0-9a-f]{40}", args.revision) or not int(args.revision, 16)):
        parser.error("--revision must be a nonzero full Git SHA")
    args.output.mkdir(parents=True, exist_ok=True)
    packages = {"lean": build("lean", args)}
    if args.desktop:
        packages["desktop"] = build("desktop", args)
    if args.revision:
        manifest = {"version": 1, "revision": args.revision, "packages": packages}
        with (args.output / "candidate-build.json").open("x", encoding="utf-8") as output:
            json.dump(manifest, output, indent=2, sort_keys=True)
            output.write("\n")
