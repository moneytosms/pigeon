#!/usr/bin/env python3
"""Install a user-owned Pigeon build from a published asset or a local CI directory."""
import argparse
import fcntl
import hashlib
import os
from pathlib import Path
import platform
import re
import shutil
import stat
import subprocess
import sys
import tempfile
import time
import urllib.request
from zipfile import BadZipFile, ZipFile

BASE = "https://github.com/moneytosms/pigeon/releases"
MAX = 256 * 1024 * 1024
MAC = sys.platform == "darwin"
APP = "Pigeon.app/Contents/MacOS"
MARKER = ".pigeon-install"
# Records which published tag is installed so `upgrade` can tell when it is
# already current. Absent for --from-dir installs, which always reinstall.
VERSION = ".pigeon-version"
TAG = re.compile(r"v[0-9]+\.[0-9]+\.[0-9]+")
DESKTOP = "pigeon-desktop"


def require(test, error):
    if not test:
        raise ValueError(error)


def package_name(flavor):
    platform_id = {"linux": "linux", "darwin": "macos"}.get(sys.platform)
    arch = {"x86_64": "x64", "amd64": "x64", "arm64": "arm64",
            "aarch64": "arm64"}.get(platform.machine().lower())
    require(platform_id and arch, "unsupported operating system or architecture")
    return f"pigeon-{flavor}-{platform_id}-{arch}.zip"


def digest(path):
    h = hashlib.sha256()
    with path.open("rb") as f:
        while chunk := f.read(1024 * 1024):
            h.update(chunk)
    return h.hexdigest()


def latest_tag():
    """Resolve the newest published release from GitHub's own redirect."""
    request = urllib.request.Request(f"{BASE}/latest", method="HEAD")
    with urllib.request.urlopen(request, timeout=45) as response:
        final = response.geturl()
    require(final.startswith(BASE + "/tag/"), "no published release found")
    tag = final[len(BASE + "/tag/"):]
    require(TAG.fullmatch(tag), "unexpected release tag")
    return tag


def installed_tag(current):
    marker = current / VERSION
    if marker.is_symlink() or not marker.is_file():
        return None
    tag = marker.read_text(encoding="ascii").strip()
    return tag if TAG.fullmatch(tag) else None


def get(args, name, target, limit):
    if args.from_dir:
        src = args.from_dir / name
        require(src.is_file() and not src.is_symlink() and src.stat().st_size <= limit,
                "missing or oversized package asset")
        shutil.copyfile(src, target)
        return
    suffix = "latest/download" if not args.version else f"download/{args.version}"
    with urllib.request.urlopen(f"{BASE}/{suffix}/{name}", timeout=45) as src:
        require(src.geturl().startswith("https://"), "insecure release redirect")
        with target.open("xb") as dst:
            while data := src.read(1024 * 1024):
                limit -= len(data)
                require(limit >= 0, "package asset is too large")
                dst.write(data)


def unpack(package, stage, flavor):
    prefix = APP + "/" if MAC and flavor == "desktop" else ""
    required = {prefix + "pigeon"}
    if flavor == "desktop":
        required.update((prefix + DESKTOP, prefix + "pigeon-web/index.html"))
        if MAC:
            required.update(("Pigeon.app/Contents/Info.plist", "Pigeon.app/Contents/Resources/Carrier.icns"))
    seen = set()
    with ZipFile(package) as source:
        require(len(source.filelist) <= 1024, "too many files")
        require(sum(x.file_size for x in source.filelist) <= MAX, "expanded package too large")
        for entry in source.filelist:
            name = entry.filename
            is_asset = (flavor == "desktop" and name.startswith(prefix + "pigeon-web/")
                        and re.fullmatch(r"[A-Za-z0-9./_-]+", name))
            require(name in required or is_asset, "unexpected file in archive")
            require(name not in seen and not set(name.split("/")) & {"", ".", ".."},
                    "duplicate or unsafe file path")
            require(stat.S_ISREG(entry.external_attr >> 16), "only regular files allowed")
            seen.add(name)
            out = stage / name
            out.parent.mkdir(mode=0o700, parents=True, exist_ok=True)
            with source.open(entry) as src, out.open("xb") as dst:
                shutil.copyfileobj(src, dst)
            out.chmod(0o700 if name in (prefix + "pigeon", prefix + DESKTOP) else 0o600)
    require(required <= seen, "package missing required files")
    (stage / MARKER).write_text(flavor, encoding="ascii")


def seal_app(stage):
    app = stage / "Pigeon.app"
    try:
        subprocess.run(["/usr/bin/codesign", "--verify", "--deep", str(app)],
                       check=True, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    except (OSError, subprocess.SubprocessError):
        try:
            subprocess.run(["/usr/bin/codesign", "--force", "--deep", "--sign", "-", str(app)],
                           check=True, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        except (OSError, subprocess.SubprocessError):
            print("Warning: system notifications may not work.", file=sys.stderr)


def private_directory(path):
    path.mkdir(mode=0o700, exist_ok=True)
    s = path.lstat()
    require(stat.S_ISDIR(s.st_mode) and s.st_uid == os.getuid() and not s.st_mode & 0o022,
            f"directory must be owned by you and not writable by others: {path}")


def bin_path(root, flavor):
    return root / APP if flavor == "desktop" and MAC else root


def stop(binary):
    # Only ask the bundled binary to stop its own owner daemon. Never kill a
    # process by name or PID, and never issue an auto-starting command here.
    socket = Path(os.environ.get("PIGEON_HOME", str(Path.home() / ".pigeon"))) / "daemon.sock"
    if socket.exists() or socket.is_symlink():
        require(binary.is_file() and not binary.is_symlink(), "invalid installed daemon")
        subprocess.run([binary, "daemon", "stop"], timeout=12, check=True,
                       stdout=subprocess.DEVNULL)
        until = time.monotonic() + 12
        while socket.exists():
            require(time.monotonic() < until, "daemon still running; installation unchanged")
            time.sleep(0.1)


def apply(args):
    home = Path.home()
    require(home.is_absolute() and not os.getuid() == 0, "install as a regular user")
    local = home / ".local"
    out = local / "bin"
    base = local / "opt" / "pigeon"
    current = base / "current"
    for folder in (local, out, base.parent, base):
        private_directory(folder)
    lock = os.open(base / "install.lock", os.O_CREAT | os.O_RDWR | os.O_NOFOLLOW, 0o600)
    with os.fdopen(lock, "r+"):
        fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
        old = None
        if current.is_symlink() or current.exists():
            require(current.is_dir() and not current.is_symlink(), "unexpected install location")
            manifest = current / MARKER
            require(manifest.is_file() and not manifest.is_symlink(), "not a managed installation")
            old = manifest.read_text(encoding="ascii")
            require(old in ("desktop", "lean"), "invalid installed layout")
        if args.mode == "uninstall" and not old:
            print("No managed installation found.")
            return
        if args.mode == "upgrade":
            require(old, "nothing installed; choose desktop or lean")
            args.mode = old
            if not args.from_dir and not args.version:
                # Pin the download to one tag so "latest" cannot move mid-install.
                args.version = latest_tag()
                if installed_tag(current) == args.version:
                    print(f"Pigeon {args.version} is already up to date.")
                    return False
        elif args.mode != "uninstall" and not args.from_dir and not args.version:
            args.version = latest_tag()

        def links(flavor):
            if not flavor or flavor == "uninstall":
                return {}
            folder = bin_path(current, flavor)
            result = {out / "pigeon": folder / "pigeon"}
            if flavor == "desktop":
                result[out / DESKTOP] = folder / DESKTOP
                if MAC:
                    result[home / "Applications/Pigeon.app"] = current / "Pigeon.app"
            return result

        prior, newer = links(old), links(args.mode)
        for path in set(prior) | set(newer):
            private_directory(path.parent)
            if path.exists() or path.is_symlink():
                require(path.is_symlink() and path in prior and Path(os.readlink(path)) == prior[path],
                        f"refusing to replace another installation: {path}")

        with tempfile.TemporaryDirectory(dir=base) as tmp:
            tmp = Path(tmp)
            stage = tmp / "new"
            backup = tmp / "old"
            if args.mode != "uninstall":
                name = package_name(args.mode)
                get(args, name + ".sha256", tmp / "checksum", 512)
                expected = (tmp / "checksum").read_text(encoding="ascii").strip()
                package = tmp / name
                get(args, name, package, MAX)
                require(expected == f"{digest(package)}  {name}", "SHA-256 verification failed")
                stage.mkdir(mode=0o700)
                unpack(package, stage, args.mode)
                if MAC and args.mode == "desktop":
                    seal_app(stage)
                if args.version:
                    (stage / VERSION).write_text(args.version + "\n", encoding="ascii")

            if old:
                stop(bin_path(current, old) / "pigeon")
                current.rename(backup)
            added = []
            try:
                for path in prior:
                    if path.is_symlink():
                        path.unlink()
                if args.mode != "uninstall":
                    stage.rename(current)
                    for path, destination in newer.items():
                        path.symlink_to(destination)
                        added.append(path)
            except BaseException:
                for path in added:
                    path.unlink()
                if current.exists():
                    current.rename(stage)
                if backup.exists():
                    backup.rename(current)
                for path, destination in prior.items():
                    if not path.is_symlink():
                        path.symlink_to(destination)
                raise
    if args.mode == "uninstall":
        print("Pigeon removed. Identity, rooms and history retained.")
    else:
        entry = DESKTOP if args.mode == "desktop" else "pigeon tui"
        release = f" {args.version}" if args.version else ""
        print(f"Installed {args.mode}{release}. Run ~/.local/bin/{entry}")
    return True


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--launch", action="store_true", help="open the desktop app or terminal after installation")
    parser.add_argument("mode", choices=("lean", "desktop", "upgrade", "uninstall", "check"),
                        help="check prints the newest published release tag and changes nothing")
    group = parser.add_mutually_exclusive_group()
    group.add_argument("--version", help="release tag, for example v1.0.0")
    group.add_argument("--from-dir", type=Path, help="directory containing the CI zip and checksum")
    args = parser.parse_args()
    if args.mode in ("uninstall", "check") and args.launch:
        parser.error(f"cannot launch while running {args.mode}")
    if args.mode == "check":
        if args.version or args.from_dir:
            parser.error("check takes no --version or --from-dir")
        try:
            print(latest_tag())
        except (OSError, ValueError) as err:
            sys.exit(f"Pigeon update check failed: {err}")
        return
    if args.version and not TAG.fullmatch(args.version):
        parser.error("invalid version")
    previous = os.umask(0o077)
    try:
        apply(args)
        if args.launch:
            os.umask(previous)
            binary = Path.home() / ".local" / "bin" / (DESKTOP if args.mode == "desktop" else "pigeon")
            os.execv(binary, [str(binary)] + (["tui"] if args.mode == "lean" else []))
    except (OSError, ValueError, BadZipFile, subprocess.SubprocessError) as err:
        sys.exit(f"Pigeon install failed: {err}")


if __name__ == "__main__":
    main()
