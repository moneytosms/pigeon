"""Check release asset collection and the tag/version gate without CI."""
from pathlib import Path
import shutil
import sys
import tempfile

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "scripts"))
import importlib.util  # noqa: E402
from install import digest  # noqa: E402


def load(name):
    spec = importlib.util.spec_from_file_location(name.replace("-", "_"), ROOT / "scripts" / f"{name}.py")
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


assets = load("release-assets")
notes = load("release-notes")


def rejects(func, text):
    try:
        func()
    except ValueError as err:
        assert text in str(err), err
    else:
        raise AssertionError(f"expected rejection containing {text!r}")


with tempfile.TemporaryDirectory() as tmp:
    tmp = Path(tmp)
    built = tmp / "built"
    built.mkdir()
    for name in assets.expected():
        (built / name).write_bytes(name.encode())
        (built / (name + ".sha256")).write_text(f"{digest(built / name)}  {name}\n")
    out = assets.collect(built, tmp / "ok")
    assert len(out) == 12 * 2 + 3 and {"SHA256SUMS", "install.py", "install.sh"} <= set(out)
    sums = (tmp / "ok/SHA256SUMS").read_text().splitlines()
    assert len(sums) == 14 and all(len(line.split()[0]) == 64 for line in sums)

    # A tampered package, a missing target and a stray file all stop the release.
    victim = assets.expected()[0]
    (built / victim).write_bytes(b"tampered")
    rejects(lambda: assets.collect(built, tmp / "a"), "does not match")
    (built / victim).unlink()
    rejects(lambda: assets.collect(built, tmp / "b"), "missing")
    (built / victim).write_bytes(victim.encode())
    (built / "notes.txt").write_text("x")
    rejects(lambda: assets.collect(built, tmp / "c"), "unexpected")

    # The tag must match every shipped version and have a changelog entry.
    repo = tmp / "repo"
    for path in ["crates/cli/Cargo.toml", "apps/desktop/src-tauri/Cargo.toml",
                 "apps/desktop/src-tauri/tauri.conf.json", "apps/desktop/package.json"]:
        (repo / path).parent.mkdir(parents=True, exist_ok=True)
        shutil.copyfile(ROOT / path, repo / path)
    version = notes.versions(repo)["crates/cli/Cargo.toml"]
    (repo / "CHANGELOG.md").write_text(f"# Changelog\n\n## [{version}]\n\nShipped.\n\n## [0.0.1]\n\nOld.\n")
    assert notes.check(f"v{version}", repo) == "Shipped.\n"
    rejects(lambda: notes.check("v0.0.1", repo), "does not match")
    rejects(lambda: notes.check(version, repo), "tag must look like")
    (repo / "CHANGELOG.md").write_text("# Changelog\n")
    rejects(lambda: notes.check(f"v{version}", repo), "no entry")

# The checked-in tree itself must be releasable at its own version.
notes.check("v" + notes.versions(ROOT)["crates/cli/Cargo.toml"])
print("Verified release assets, checksums and the tag/version gate.")
