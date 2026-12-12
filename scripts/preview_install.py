"""Package the built preview, test the installed copy, then discard it.

No signing, uploads, credential access, system installation or public relay.
Only pass binaries you have built and trust. Native CI uses debug builds.
"""

import argparse
from contextlib import contextmanager
from hashlib import sha256
import json
import os
from pathlib import Path
import plistlib
import re
import shutil
import struct
import subprocess
import sys
import tempfile
import time


ROOT = Path(__file__).resolve().parents[1]
NATIVE = ROOT / "apps/desktop/src-tauri"
CONFIG = json.loads((NATIVE / "tauri.conf.json").read_text(encoding="utf-8"))
NAME = "pigeon-desktop-preview"
PRODUCT = "Pigeon Preview"
VERSION = CONFIG["version"]
ICON = NATIVE / "icons/carrier.png"


def require(condition, message):
    if not condition:
        raise RuntimeError(message)


def sha(path):
    require(not path.is_symlink() and path.is_file(), "expected a regular file")
    with path.open("rb") as source:
        digest = sha256()
        while block := source.read(1024 * 1024):
            digest.update(block)
        return digest.hexdigest()


def copy(source, dest):
    sha(source)
    dest.parent.mkdir(parents=True, exist_ok=True)
    with source.open("rb") as src, dest.open("xb") as out:
        shutil.copyfileobj(src, out)
    dest.chmod(0o755)


def run(*args, timeout=120):
    subprocess.run(args, check=True, timeout=timeout, stdin=subprocess.DEVNULL)


def apple_payload(app, binary):
    content = app / "Contents"
    copy(binary, content / "MacOS" / NAME)
    (content / "Resources").mkdir()
    png = ICON.read_bytes()
    require(png[:8] == b"\x89PNG\r\n\x1a\n" and
            struct.unpack(">II", png[16:24]) == (256, 256), "expected 256px carrier")
    icon = struct.pack(">4sI4sI", b"icns", len(png)+16, b"ic08", len(png)+8) + png
    (content / "Resources/Carrier.icns").write_bytes(icon)
    (content / "Info.plist").write_bytes(plistlib.dumps({
        "CFBundleExecutable": NAME, "CFBundleIdentifier": CONFIG["identifier"],
        "CFBundleName": PRODUCT, "CFBundleDisplayName": PRODUCT,
        "CFBundlePackageType": "APPL", "CFBundleIconFile": "Carrier.icns",
        "CFBundleShortVersionString": VERSION, "CFBundleVersion": VERSION,
        "NSHighResolutionCapable": True,
    }))


@contextmanager
def macos(work, binary):
    # Native drag-to-install layout. Do not mount disks or change /Applications.
    app = work / (PRODUCT + ".app")
    apple_payload(app, binary)
    archive = work / "preview.zip"
    run("/usr/bin/ditto", "-c", "-k", "--keepParent", app, archive)
    dest = work / "Test Applications"
    dest.mkdir()
    run("/usr/bin/ditto", "-x", "-k", archive, dest)
    installed = dest / app.name
    run("/usr/bin/plutil", "-lint", installed / "Contents/Info.plist")
    try:
        yield installed / "Contents/MacOS" / NAME
    finally:
        shutil.rmtree(installed)
        require(not installed.exists(), "app remained in test directory")


@contextmanager
def debian(work, binary):
    # Use a new private package database and never run package maintainer scripts.
    payload = work / "payload"
    copy(binary, payload / "usr/bin" / NAME)
    control = payload / "DEBIAN"
    control.mkdir()
    arch = subprocess.check_output(["dpkg", "--print-architecture"], text=True).strip()
    require(arch in {"amd64", "arm64"}, "unsupported Debian preview architecture")
    (control / "control").write_text(
        f"Package: {NAME}\nVersion: {VERSION}\nArchitecture: {arch}\n"
        "Maintainer: Pigeon Preview <preview@example.invalid>\n"
        "Description: Disposable Pigeon desktop packaging check\n"
        "Depends: libwebkit2gtk-4.1-0, libgtk-3-0t64 | libgtk-3-0\n",
        encoding="utf-8",
    )
    launch = payload / "usr/share/applications" / (NAME + ".desktop")
    launch.parent.mkdir(parents=True)
    launch.write_text(
        f"[Desktop Entry]\nType=Application\nName={PRODUCT}\nExec={NAME}\n"
        f"Icon={NAME}\nCategories=Network;Chat;\nTerminal=false\n", encoding="utf-8",
    )
    icon = payload / "usr/share/icons/hicolor/256x256/apps" / (NAME + ".png")
    icon.parent.mkdir(parents=True)
    shutil.copyfile(ICON, icon)
    package = work / "preview.deb"
    run("dpkg-deb", "-Zgzip", "-z1", "--build", payload, package)
    dest = work / "test install"
    admin = dest / "var/lib/dpkg"
    (admin / "updates").mkdir(parents=True)
    (admin / "status").touch()
    dpkg = ["dpkg", "--force-not-root", "--no-triggers", f"--root={dest}",
            f"--admindir={admin}", f"--log={work}/dpkg.log"]
    run(*dpkg, "--unpack", package)
    try:
        for src in (launch, icon):
            require(sha(src) == sha(dest / src.relative_to(payload)), "resource mismatch")
        yield dest / "usr/bin" / NAME
    finally:
        run(*dpkg, "--purge", NAME)
        require(not (dest / "usr/bin" / NAME).exists(), "package remained installed")


@contextmanager
def windows(work, binary):
    # Inno Setup ships on the Windows 2025 runner. Never bootstrap an installer
    # from the network. No elevation, autostart, shortcuts or uninstall registry.
    tool = Path(os.environ["ProgramFiles(x86)"]) / "Inno Setup 6/ISCC.exe"
    require(tool.is_file(), "Inno Setup 6 required in Program Files (x86)")
    copy(binary, work / (NAME + ".exe"))
    config = work / "preview.iss"
    config.write_text(
        f"""[Setup]
AppName={PRODUCT}
AppVersion={VERSION}
AppId=PigeonTemporaryPackageTest
DefaultDirName={{localappdata}}\\Programs\\PigeonTemporaryPackageTest
PrivilegesRequired=lowest
UsePreviousAppDir=no
DisableProgramGroupPage=yes
CreateUninstallRegKey=no
Uninstallable=yes
CloseApplications=no
RestartApplications=no
OutputDir=.
OutputBaseFilename=preview
Compression=zip/1
[Files]
Source: "{NAME}.exe"; DestDir: "{{app}}"; Flags: ignoreversion
""", encoding="ascii",
    )
    run(tool, "/Q", config)
    dest = work / "test install"
    flags = ["/VERYSILENT", "/SUPPRESSMSGBOXES", "/NORESTART"]
    run(work / "preview.exe", *flags, f"/DIR={dest}")
    installed = dest / (NAME + ".exe")
    try:
        yield installed
    finally:
        run(dest / "unins000.exe", *flags)
        until = time.monotonic() + 10
        while installed.exists() and time.monotonic() < until:
            time.sleep(0.1)
        require(not installed.exists(), "installed binary survived uninstall")


def smoke(binary, cli, graphical):
    check = [sys.executable, "-B", ROOT / "scripts/native-smoke.py", cli, binary]
    if sys.platform != "win32":
        run(*check, "--headless")
        if graphical:
            require(not os.environ.get("WEBKIT_DISABLE_SANDBOX_THIS_IS_DANGEROUS"),
                    "keep WebKit sandbox enabled")
            run("xvfb-run", "-a", "-s", "-screen 0 1440x900x24 -nolisten tcp",
                "dbus-run-session", "--", "env", "-u", "WAYLAND_DISPLAY",
                "GDK_BACKEND=x11", "LIBGL_ALWAYS_SOFTWARE=1", "PIGEON_PRIVATE_XVFB=1",
                *check, "--paired", timeout=180)
    # Runs before any webview logic. This is not a Windows GUI result.
    for flags in (
        ["--unsupported-preview-option"],
        ["--paired", "--relay"],
        ["--paired", "--relay", "http://127.0.0.1:1"],
        ["--paired", "--relay", "https://127.0.0.1:1/not-an-origin"],
    ):
        refused = subprocess.run([binary, *flags], input=b"", capture_output=True, timeout=15)
        require(refused.returncode == 2 and not refused.stdout,
                "installed preview accepted an invalid launch option")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("desktop", type=Path)
    parser.add_argument("--cli", type=Path)
    parser.add_argument("--graphical", action="store_true")
    args = parser.parse_args()
    require(CONFIG["productName"] == PRODUCT and re.fullmatch(r"\d+\.\d+\.\d+", VERSION),
            "check package metadata")
    require(sys.platform == "win32" or args.cli, "pass the local CLI with --cli")
    require(not args.graphical or sys.platform == "linux", "Xvfb is Linux-only")
    package = {"linux": debian, "darwin": macos, "win32": windows}[sys.platform]
    desktop = args.desktop.absolute()
    expected = sha(desktop)
    with tempfile.TemporaryDirectory(prefix="pigeon-package-") as tmp:
        with package(Path(tmp), desktop) as installed:
            require(sha(installed) == expected, "installed file differs from build")
            smoke(installed, args.cli, args.graphical)
    print(f"{sys.platform}: preview packaging, installed entry point and removal passed")


if __name__ == "__main__":
    main()
