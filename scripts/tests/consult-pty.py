"""Exercise the real interactive review in a disposable test directory."""
import os
from pathlib import Path
import pty
import select
import subprocess
import sys
import time
import tempfile

def prepare(directory):
    sample = Path(directory) / "sample.mjs"
    sample.write_text('import test from "node:test"; test("secret marker", () => {});')
    reporter = Path(sys.argv[2]).with_name("consult-reporter.mjs")
    subprocess.run([sys.argv[1], "--test", "--test-reporter=" + str(reporter), sample.name],
                   check=True, timeout=4, cwd=directory, env={"LANG": "C"}, capture_output=True)
    return Path(directory) / ".pigeon-checks-v1"


def review(reply, mutate=False):
    master, slave = pty.openpty()
    args = [sys.argv[1], sys.argv[2], "--recorded"]
    with subprocess.Popen(args, cwd=record.parent, stdin=slave, stdout=slave, stderr=slave, env={"LANG": "C"}) as child:
        os.close(slave)
        text = b""
        deadline = time.monotonic() + 4

        def until(needle):
            nonlocal text
            while needle not in text:
                remaining = deadline - time.monotonic()
                assert remaining > 0 and select.select([master], [], [], remaining)[0], text
                text += os.read(master, 4096)
                assert len(text) < 4096

        try:
            until(b"60 seconds.")
            os.write(master, reply + b"\n")
            if mutate:
                until(b"Reviewing locally.")
                record.write_bytes(original.replace(b" 1 0 0", b" 0 1 0"))
            until(b"Current worker state is unknown." if reply == b"approve" and not mutate else b"Nothing was sent.")
            status = child.wait(timeout=2)
            assert b"secret marker" not in text
            return status, text
        finally:
            if child.poll() is None:
                child.kill()
            os.close(master)


with tempfile.TemporaryDirectory() as directory:
    record = prepare(directory)
    original = record.read_bytes()
    assert review(b"decline")[0] == 1
    assert review(b"cancel")[0] == 1
    status, output = review(b"approve")
    assert status == 0 and b"recorded run passed" in output
    assert record.read_bytes() == original
    status, output = review(b"approve", mutate=True)
    assert status == 2 and b"Private numeric rule:" not in output
