"""Exercise two real paired windows on the wrapper's disposable X display."""

from contextlib import ExitStack
import os
import re
import subprocess as sp
import time


def controls(png, role):
    """Find flat control interiors in scoped window pixels, not display coordinates."""
    import struct

    width, height = struct.unpack(">II", png[16:24])
    rgb = sp.run(["convert", "png:-", "-depth", "8", "rgb:-"], input=png,
                 stdout=sp.PIPE, timeout=5, check=True).stdout
    if len(rgb) != width * height * 3:
        raise RuntimeError("unexpected paired window dimensions")
    # Match the dark preview's action, raised and input fills. Look only for
    # long solid runs: icons and individual glyphs cannot qualify as a control.
    colors = {"primary": "525dbb", "secondary": "303541", "field": "17191f",
              "composer": "303541"}
    minimum = {"primary": 80, "secondary": 80, "field": 320, "composer": 600}
    pattern = re.compile(b"(?:" + re.escape(bytes.fromhex(colors[role])) +
                         b"){" + str(minimum[role]).encode() + b",}")
    points = []
    for y in range(height):
        row = rgb[y * width * 3:(y + 1) * width * 3]
        match = pattern.search(row)
        if match and (not points or y - points[-1][1] > 36):
            points.append(((match.start() + match.end()) // 6, y + 15))
    return points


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

    def pixels(window):
        return sp.run(["import", "-silent", "-window", window, "png:-"],
                      stdout=sp.PIPE, check=True, timeout=5).stdout

    def click(window, role, index=0, minimum=1):
        focus(window)
        xdo("mousemove", "--window", window, "12", "12")
        time.sleep(0.2)  # let hover transitions finish
        for _ in range(12):
            found = controls(pixels(window), role)
            if index < len(found) and len(found) >= minimum:
                x, y = found[index]
                xdo("mousemove", "--window", window, str(x), str(y), "click", "1")
                time.sleep(0.15)
                return
            time.sleep(0.15)
        raise RuntimeError(f"missing control: {role} {index}, found {len(found)}")

    def wait_for(window, *words):
        focus(window)
        end = time.monotonic() + 18
        while time.monotonic() < end:
            # Sparse OCR may split a small status label across several lines.
            text = re.sub("[^a-z]", "", text_from_png(pixels(window)))
            if all(word in text for word in words):
                print("Native paired stage:", *words, flush=True)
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
        click(guest, "secondary")
        wait_for(guest, "invite", "pin")
        click(host, "primary")
        wait_for(host, "invite", "guest")
        click(host, "primary")
        click(host, "field", minimum=2)
        copy_field(rb"[0-9a-f]{876}", "invite")
        click(guest, "field")
        key("ctrl+v")
        click(host, "field", 1)
        owner = copy_field(rb"[0-9a-f]{64}", "host pin")
        click(guest, "field", 1)
        key("ctrl+v")
        click(guest, "primary")
        wait_for(guest, "approval")
        click(guest, "field")
        copy_field(rb"[0-9a-f]{64}", "guest pin", previous=owner)
        wait_for(host, "verify", "guest")
        click(host, "field")
        key("ctrl+v")
        click(host, "primary")

        # Only the *other* participant's window can satisfy each assertion.
        wait_for(host, "conversation")
        click(host, "composer")
        xdo("type", "--delay", "55", "Pineapple orchard")
        key("shift+Return")
        xdo("type", "--delay", "55", "Blueberry harvest")
        # Verify a single unsent draft containing the line break. A premature
        # send on Shift+Enter would leave only the second line in this field.
        copy_field(rb"Pineapple orchard\r?\nBlueberry harvest", "multiline draft")
        key("Return")
        wait_for(guest, "pineapple", "blueberry")
        click(guest, "composer")
        xdo("type", "--delay", "55", "Watermelon garden")
        key("Return")
        wait_for(host, "watermelon", "delivered")
        wait_for(guest, "delivered")
    print("Paired native windows: approve, exchange and verify receipts passed")
