"""Run with python3 test_publish_archive.py VERIFIER --scratch DIR."""

import argparse
import gzip
import hashlib
import io
import os
from pathlib import Path
import subprocess
import sys
import tarfile
import tempfile

ADAPTER = Path(__file__).with_name("publish_archive.py")


def check(verifier, work):
    archive = work / "release.tar.gz"
    report = work / "report"
    body = io.BytesIO()
    with tarfile.open(fileobj=body, mode="w", format=tarfile.USTAR_FORMAT) as tar:
        entry = tarfile.TarInfo("release.txt")
        entry.size = 3
        tar.addfile(entry, io.BytesIO(b"ok\n"))
    valid = gzip.compress(body.getvalue(), compresslevel=0, mtime=0)
    report.write_bytes(b"previous")

    def invoke(data, *, binary=verifier, target=report, pin=None, success=False):
        archive.write_bytes(data)
        before = set(work.iterdir())
        result = subprocess.run(
            [sys.executable, ADAPTER, binary, archive,
             pin or hashlib.sha256(data).hexdigest(), str(len(data)), target],
            capture_output=True, timeout=30,
        )
        assert (result.returncode == 0) == success, result
        assert not result.stdout and set(work.iterdir()) == before, result
        assert archive.read_bytes() == data

    invoke(valid, success=True)
    published = report.read_bytes()
    assert published and published != b"previous"
    for data in (gzip.compress(b"not a tar", mtime=0), b""):
        invoke(data)
        assert report.read_bytes() == published
    invoke(valid, pin="0" * 64)
    assert report.read_bytes() == published

    # Exercise host failures independently of the verifier's own output policy.
    stub = work / "stub"
    for script in ("exit 0", "echo partial; exit 1"):
        stub.write_text("#!/bin/sh\n" + script + "\n")
        stub.chmod(0o700)
        invoke(valid, binary=stub)
        assert report.read_bytes() == published
    stub.write_text("#!/bin/sh\necho unexpected\n")
    link = work / "link"
    link.symlink_to(report)
    alias = work / "alias"
    os.link(archive, alias)
    for target in (link, alias, archive, stub):
        invoke(valid, binary=stub, target=target)
    assert link.is_symlink() and alias.samefile(archive)
    assert report.read_bytes() == published


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("verifier", type=Path)
    parser.add_argument("--scratch", type=Path, required=True)
    args = parser.parse_args()
    with tempfile.TemporaryDirectory(dir=args.scratch.resolve()) as directory:
        check(args.verifier.resolve(), Path(directory))
