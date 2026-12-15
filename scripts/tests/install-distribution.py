"""Run the actual user installer in a disposable private home. No remote downloads."""
import argparse
import json
import os
from pathlib import Path
import shutil
import signal
import subprocess
import sys
import tempfile
import time
from zipfile import ZipFile, ZipInfo

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "scripts"))
from install import digest, package_name

parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument("artifacts", type=Path)
parser.add_argument("--graphical", action="store_true", help="verify the real desktop opens its daemon")
parser.add_argument("--without-ipc", action="store_true", help="Only when the host blocks Unix sockets.")
args = parser.parse_args()
artifacts = args.artifacts.resolve(strict=True)

with tempfile.TemporaryDirectory(dir="/tmp") as tmp:
    home = Path(tmp).resolve(strict=True)
    state = home / ".pigeon"
    env = dict(os.environ, HOME=str(home), PIGEON_HOME=str(state), PIGEON_TEST_PROVIDER="1")
    cli = home / ".local/bin/pigeon"
    gui = home / ".local/bin/pigeon-desktop"

    def install(mode, path=artifacts, reject=False):
        cmd = [sys.executable, "-B", ROOT / "scripts/install.py", mode, "--from-dir", path]
        p = subprocess.run(cmd, env=env, capture_output=True, timeout=60)
        if reject:
            assert p.returncode != 0, (mode, p.stdout)
        else:
            assert p.returncode == 0, (mode, p.stderr)

    def owner(*args):
        result = subprocess.run([cli, "--json", *args], env=env, check=True,
                                capture_output=True, timeout=30)
        return json.loads(result.stdout)["data"]

    def stop_group(app):
        # Stop every process the launch started, then wait until the group is
        # gone so the temporary home can be removed without a race.
        for sig in (signal.SIGTERM, signal.SIGKILL):
            try:
                os.killpg(app.pid, sig)
            except ProcessLookupError:
                pass
            except PermissionError:
                # macOS answers EPERM once only exited members remain.
                if app.poll() is not None:
                    return
            deadline = time.monotonic() + 10
            while time.monotonic() < deadline:
                app.poll()
                try:
                    os.killpg(app.pid, 0)
                except ProcessLookupError:
                    return
                except PermissionError:
                    if app.poll() is not None:
                        return
                time.sleep(0.1)
        raise AssertionError("desktop processes did not exit")

    def desktop_smoke():
        # No pre-existing daemon: the installed webview must make its own
        # status request and start the correct sibling CLI.
        assert not (state / "daemon.sock").exists()
        def launched(command, label):
            output = home / "desktop-smoke.log"
            with output.open("wb") as log:
                # Own process group: the webview spawns helper processes that
                # outlive the launcher and keep writing caches into HOME.
                app = subprocess.Popen(command, env=env, stdout=log, stderr=subprocess.STDOUT,
                                       start_new_session=True)
                try:
                    deadline = time.monotonic() + 45
                    while time.monotonic() < deadline and app.poll() is None:
                        if (state / "daemon.sock").exists():
                            # Socket creation and readiness are distinct.
                            try:
                                if owner("status")["name"] == "Robin":
                                    return
                            except subprocess.CalledProcessError:
                                pass
                        time.sleep(0.25)
                    with output.open("rb") as captured:
                        captured.seek(max(0, output.stat().st_size - 4096))
                        tail = captured.read().decode(errors="replace")
                    raise AssertionError(
                        f"{label} did not initialize the owner daemon; "
                        f"exit={app.poll()}, socket_exists={(state / 'daemon.sock').exists()}\n{tail}"
                    )
                finally:
                    stop_group(app)

        launched([sys.executable, "-B", artifacts / "install.py", "desktop",
                  "--from-dir", artifacts, "--launch"], "installed desktop alias")
        owner("daemon", "stop")
        assert not (state / "daemon.sock").exists()
        # Finder's app target and the PATH alias must both start the same owner.
        launched([gui.resolve(strict=True)], "installed desktop executable")

    try:
        install("lean")
        assert cli.is_file() and not gui.exists()
        assert "pigeon" in subprocess.check_output([cli, "--help"], text=True, env=env)
        if not args.without_ipc:
            owner("name", "Robin")
            owner("send", "Retained during upgrades")
            room = owner("invite", "--name", "Package smoke")["id"]
            identity = owner("members", "--room", room)["mine"]
            assert len(identity) == 64
            shared = owner("send", "--room", room, "Shared history retained")
        state.mkdir(mode=0o700, exist_ok=True)
        marker = state / "test-marker"
        marker.write_bytes(b"persist")
        # Corrupt checksum before upgrade. Existing CLI and state must survive.
        bad = home / "bad"
        bad.mkdir()
        filename = package_name("lean")
        (bad / filename).write_bytes(b"tampered")
        shutil.copyfile(artifacts / (filename + ".sha256"), bad / (filename + ".sha256"))
        install("upgrade", bad, reject=True)
        assert cli.is_file() and marker.read_bytes() == b"persist"
        # A matching hash is necessary but does not make an archive layout safe.
        for path, mode in [("../outside", 0o100644), ("pigeon", 0o120777)]:
            with ZipFile(bad / filename, "w") as z:
                entry = ZipInfo(path)
                entry.external_attr = mode << 16
                z.writestr(entry, b"not a binary")
            (bad / (filename + ".sha256")).write_text(f"{digest(bad / filename)}  {filename}\n")
            install("upgrade", bad, reject=True)
            assert cli.is_file() and marker.read_bytes() == b"persist"
        install("upgrade")
        if (artifacts / package_name("desktop")).is_file():
            if args.graphical:
                desktop_smoke()
            else:
                install("desktop")
            assert cli.is_file() and gui.is_file()
            assert cli.resolve().parent == gui.resolve().parent
            assert (cli.resolve().parent / "pigeon-web/index.html").is_file()
        if not args.without_ipc:
            assert owner("tail")[-1]["text"] == "Retained during upgrades"
            assert owner("status")["name"] == "Robin"
            persisted = owner("members", "--room", room)
            assert persisted["id"] == room
            assert persisted["name"] == "Package smoke"
            assert persisted["mine"] == identity
            assert any(row["id"] == shared["id"] and row["author"] == identity
                       and row["text"] == "Shared history retained"
                       for row in owner("tail", "--room", room))
        install("uninstall")
        assert not cli.is_symlink() and not gui.is_symlink()
        assert not (state / "daemon.sock").exists()
        assert marker.read_bytes() == b"persist"
        # Never replace an unrelated tool of the same name.
        cli.write_bytes(b"external")
        install("lean", reject=True)
        assert cli.read_bytes() == b"external"
    finally:
        if cli.is_symlink() and cli.is_file() and not args.without_ipc:
            subprocess.run([cli, "daemon", "stop"], env=env, capture_output=True, timeout=15)

print("Verified extraction, upgrade, mismatch refusal, uninstall and collision handling.")
