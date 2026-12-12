"""Exercise two real paired windows on the wrapper's disposable X display."""

from contextlib import ExitStack
import os
import re
import subprocess as sp
import time


def check_pair(desktop, root, text_from_png, stop):
    """Use only the isolated Xvfb clipboard. Never log pixels, codes or pins."""
    if os.environ.get("PIGEON_PRIVATE_XVFB") != "1":
        raise RuntimeError("paired checks require the private Xvfb wrapper")

    def xdo(*args, timeout=5):
        return sp.run(["xdotool", *args], stdout=sp.PIPE, check=True, timeout=timeout).stdout.strip()

    def focus(window):
        xdo("windowraise", window, "windowfocus", "--sync", window)

    def key(*keys):
        xdo("key", "--delay", "90", *keys)

    def wait_for(window, *words):
        focus(window)
        end = time.monotonic() + 18
        while time.monotonic() < end:
            image = sp.run(
                ["import", "-silent", "-window", window, "png:-"],
                stdout=sp.PIPE, check=True, timeout=5,
            )
            # Sparse OCR may split a small status label across several lines.
            text = re.sub("[^a-z]", "", text_from_png(image.stdout))
            if all(word in text for word in words):
                return
            time.sleep(0.25)
        raise RuntimeError("paired window missing expected state: " + ", ".join(words))

    def copy_field(pattern, label, previous=None):
        # The actual keyboard copy must work, not just a JS value read.
        for _ in range(12):
            key("ctrl+a", "ctrl+c")
            time.sleep(0.12)
            selected = sp.run(
                ["xclip", "-selection", "clipboard", "-out"],
                stdout=sp.PIPE, stderr=sp.DEVNULL, timeout=3,
            )
            if not selected.returncode and selected.stdout != previous and re.fullmatch(pattern, selected.stdout):
                return selected.stdout
        raise RuntimeError("could not select the " + label)

    with ExitStack() as stack:
        def launch(role):
            env = os.environ.copy()
            for name in ("HOME", "XDG_CONFIG_HOME", "XDG_CACHE_HOME", "XDG_DATA_HOME",
                         "XDG_RUNTIME_DIR", "TMPDIR"):
                path = root / (role + "-" + name)
                path.mkdir(mode=0o700)
                env[name] = str(path)
            app = sp.Popen([desktop, "--paired"], env=env, stdin=sp.DEVNULL,
                           stdout=sp.DEVNULL, stderr=sp.DEVNULL)
            stack.callback(stop, app)
            window = xdo("search", "--sync", "--all", "--onlyvisible", "--pid",
                         str(app.pid), "--name", "^Pigeon", timeout=25).splitlines()[0]
            if not window.isdigit():
                raise RuntimeError("unexpected paired window ID")
            wait_for(window, "private", "room")
            return window

        host = launch("host")
        guest = launch("guest")
        key("Tab", "Return")
        wait_for(guest, "invite", "pin")
        focus(host)
        key("Return")
        wait_for(host, "invite", "guest")
        key("Return")
        copy_field(rb"[0-9a-f]{876}", "invite")
        focus(guest)
        key("ctrl+v", "Tab")
        focus(host)
        key("Tab")
        owner = copy_field(rb"[0-9a-f]{64}", "host pin")
        focus(guest)
        key("ctrl+v", "Return")
        wait_for(guest, "approval")
        copy_field(rb"[0-9a-f]{64}", "guest pin", previous=owner)
        wait_for(host, "verify", "guest")
        key("ctrl+v", "Return")

        # Only the *other* participant's window can satisfy each assertion.
        wait_for(host, "conversation")
        xdo("type", "--delay", "55", "Pineapple orchard")
        key("Return")
        wait_for(guest, "pineapple")
        xdo("type", "--delay", "55", "Watermelon garden")
        key("Return")
        wait_for(host, "watermelon", "delivered")
        wait_for(guest, "delivered")
    print("Paired native windows: approve, exchange and verify receipts passed")
