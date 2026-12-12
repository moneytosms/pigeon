"""Exercise the opt-in snapshot pipeline with a fresh synthetic local room."""

import argparse
import os
from pathlib import Path
import re
import subprocess as sp
import tempfile
import time


def require(check, reason):
    if not check:
        raise RuntimeError(reason)


def text_from_png(image):
    """Inspect synthetic pixels entirely in memory. Never save a screenshot."""
    gray = sp.run(
        ["convert", "png:-", "-negate", "-colorspace", "Gray", "-resize", "250%", "png:-"],
        input=image, stdout=sp.PIPE, check=True, timeout=6,
    )
    output = sp.run(
        ["tesseract", "stdin", "stdout", "-l", "eng", "--psm", "11"],
        input=gray.stdout, stdout=sp.PIPE, check=True, timeout=6,
    )
    return output.stdout.decode("utf-8").casefold()


def check_window(app):
    # Only query a visible window belonging to this exact process. No root grabs.
    found = sp.run(
        ["xdotool", "search", "--sync", "--all", "--onlyvisible",
         "--pid", str(app.pid), "--name", "^Pigeon"],
        stdout=sp.PIPE, timeout=20, check=True,
    )
    window = found.stdout.decode().splitlines()[0]
    require(window.isdecimal(), "invalid X11 window ID")

    def wait_for_text(filtered):
        end = time.monotonic() + 25
        while time.monotonic() < end:
            require(app.poll() is None, "desktop exited before it rendered")
            image = sp.run(
                ["import", "-silent", "-window", window, "png:-"],
                stdout=sp.PIPE, check=True, timeout=5,
            )
            text = text_from_png(image.stdout)
            require("blackberry" not in text, "a different channel was rendered")
            if "pineapple" in text and ("watermelon" in text) != filtered:
                return
            time.sleep(0.3)
        raise RuntimeError("expected synthetic rows were not visible in the viewer")

    wait_for_text(False)
    sp.run(["xdotool", "windowfocus", "--sync", window], check=True, timeout=5)
    sp.run(["xdotool", "key", "ctrl+f"], check=True, timeout=5)
    # Use a prefix so the search field alone cannot satisfy the OCR check.
    sp.run(["xdotool", "type", "--delay", "70", "pine"], check=True, timeout=5)
    wait_for_text(True)
    sp.run(["xdotool", "key", "Escape"], check=True, timeout=5)
    wait_for_text(False)


def run(args, root):
    graphical = args.graphical
    # Do not put state or graphical settings in the runner's normal profile.
    for key in ["HOME", "XDG_CACHE_HOME", "XDG_DATA_HOME", "XDG_CONFIG_HOME", "XDG_RUNTIME_DIR"]:
        path = root / key
        path.mkdir(mode=0o700)
        os.environ[key] = str(path)
    database = root / "room"
    result = sp.run(
        [args.cli, "local", database],
        input=b"Pineapple orchard\nWatermelon garden\n/switch backend\nBlackberry harvest\n/quit\n",
        stdout=sp.PIPE, timeout=10, check=True,
    )
    room = re.match(rb"Room ([a-f0-9]{32})\n", result.stdout)
    require(room is not None, "missing local room ID")
    if not graphical:
        bad = sp.run(
            [args.desktop, "--check-snapshot"], input=b'{}', stdout=sp.PIPE,
            stderr=sp.PIPE, timeout=12,
        )
        require(bad.returncode == 2 and not bad.stdout, "invalid pipe was not rejected")
    # A real OS pipe, not a saved transcript. Close our copy promptly.
    with sp.Popen(
        [args.cli, "snapshot", database, room.group(1).decode(), "general"],
        stdout=sp.PIPE,
    ) as sender:
        try:
            flag = "--snapshot" if graphical else "--check-snapshot"
            app = sp.Popen([args.desktop, flag], stdin=sender.stdout, stdout=sp.DEVNULL)
            sender.stdout.close()
            try:
                require(sender.wait(timeout=12) == 0, "snapshot sender failed")
                if graphical:
                    check_window(app)
                else:
                    require(app.wait(timeout=12) == 0, "native validation failed")
            finally:
                stop(app)
        finally:
            stop(sender)
    print("Native window, scoped text and keyboard filter passed" if graphical
          else "CLI to native snapshot validation passed (no window)")


def stop(child):
    if child.poll() is None:
        child.terminate()
        try:
            child.wait(timeout=4)
        except sp.TimeoutExpired:
            child.kill()
            child.wait()


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("cli")
    parser.add_argument("desktop")
    mode = parser.add_mutually_exclusive_group(required=True)
    mode.add_argument("--headless", action="store_true")
    mode.add_argument("--graphical", action="store_true")
    mode.add_argument("--paired", action="store_true")
    args = parser.parse_args()
    if args.graphical or args.paired:
        require(os.environ.get("GDK_BACKEND") == "x11" and os.environ.get("DISPLAY")
                and os.environ.get("XAUTHORITY") and not os.environ.get("WAYLAND_DISPLAY"),
                "use the dedicated Xvfb wrapper")
        require(not os.environ.get("WEBKIT_DISABLE_SANDBOX_THIS_IS_DANGEROUS"),
                "WebKit sandbox must remain enabled")
    with tempfile.TemporaryDirectory(prefix="pigeon-native-") as directory:
        if args.paired:
            from native_pair import check_pair
            check_pair(args.desktop, Path(directory), text_from_png, stop)
        else:
            run(args, Path(directory))
