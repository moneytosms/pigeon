"""Check how install.py resolves published releases, without network access."""
import io
import os
from pathlib import Path
import sys
import tempfile
from types import SimpleNamespace
from contextlib import redirect_stderr, redirect_stdout

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "scripts"))
import install  # noqa: E402

BASE = install.BASE


class Response:
    def __init__(self, url):
        self.url = url

    def geturl(self):
        return self.url

    def __enter__(self):
        return self

    def __exit__(self, *exc):
        return False


def serve(final):
    seen = []

    def urlopen(request, timeout):
        url = request.full_url if hasattr(request, "full_url") else request
        seen.append((getattr(request, "method", "GET"), url))
        if url == f"{BASE}/latest":
            return Response(final)
        raise ConnectionAbortedError(url)
    install.urllib.request.urlopen = urlopen
    return seen


def expect_error(func, text):
    try:
        func()
    except (ValueError, OSError) as err:
        assert text in str(err), err
    else:
        raise AssertionError(f"expected failure containing {text!r}")


# GitHub answers /releases/latest with a redirect to the tag page.
serve(f"{BASE}/tag/v0.9.0")
assert install.latest_tag() == "v0.9.0"
serve(f"{BASE}")  # no release published yet
expect_error(install.latest_tag, "no published release")
serve(f"{BASE}/tag/v0.9.0-rc1")
expect_error(install.latest_tag, "unexpected release tag")
serve("https://example.invalid/tag/v0.9.0")
expect_error(install.latest_tag, "no published release")

with tempfile.TemporaryDirectory() as tmp:
    home = Path(tmp).resolve()
    os.environ["HOME"] = str(home)
    os.umask(0o077)
    current = home / ".local/opt/pigeon/current"
    current.mkdir(parents=True, mode=0o700)
    for folder in (home / ".local", home / ".local/opt", home / ".local/opt/pigeon"):
        folder.chmod(0o700)
    (current / install.MARKER).write_text("lean", encoding="ascii")
    (current / install.VERSION).write_text("v0.9.0\n", encoding="ascii")
    (home / ".local/bin").mkdir(mode=0o700)
    (home / ".local/bin/pigeon").symlink_to(current / "pigeon")

    def args(**kw):
        return SimpleNamespace(mode="upgrade", version=None, from_dir=None, **kw)

    # Already current: nothing is downloaded and nothing changes.
    seen = serve(f"{BASE}/tag/v0.9.0")
    out = io.StringIO()
    with redirect_stdout(out):
        assert install.apply(args()) is False
    assert "already up to date" in out.getvalue()
    assert seen == [("HEAD", f"{BASE}/latest")], seen
    assert (current / install.VERSION).read_text() == "v0.9.0\n"

    # A newer tag is pinned for every download in this run.
    seen = serve(f"{BASE}/tag/v0.9.1")
    expect_error(lambda: install.apply(args()), "download/v0.9.1/")
    assert seen[1][1].startswith(f"{BASE}/download/v0.9.1/pigeon-lean-"), seen
    assert (current / install.MARKER).read_text() == "lean"

    # An explicit --version never consults "latest".
    seen = serve(f"{BASE}/tag/v0.9.1")
    expect_error(lambda: install.apply(SimpleNamespace(mode="upgrade", version="v0.9.0", from_dir=None)),
                 "download/v0.9.0/")
    assert all(url != f"{BASE}/latest" for _, url in seen), seen

# `check` prints the newest tag, touches nothing and takes no other options.
def run_main(*argv):
    old = sys.argv
    sys.argv = ["install.py", *argv]
    out = io.StringIO()
    try:
        with redirect_stdout(out):
            install.main()
    except SystemExit as stop:
        return out.getvalue(), stop.code
    finally:
        sys.argv = old
    return out.getvalue(), 0


seen = serve(f"{BASE}/tag/v0.9.4")
assert run_main("check") == ("v0.9.4\n", 0)
assert seen == [("HEAD", f"{BASE}/latest")], seen
serve(f"{BASE}")
out, code = run_main("check")
assert out == "" and "no published release" in str(code), code
for extra in (["--version", "v0.9.0"], ["--from-dir", "/tmp"], ["--launch"]):
    with redirect_stderr(io.StringIO()):
        _, code = run_main("check", *extra)
    assert code == 2, extra

print("Verified release resolution, up-to-date upgrade, tag pinning and check.")
