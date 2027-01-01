"""Measure two local compilers on exactly the same joined lock and instance page."""

import argparse
import json
import re
import shutil
import subprocess
import tempfile
import time
from pathlib import Path


HERE = Path(__file__).resolve().parent


def run(root, command, *args, refused=False):
    result = subprocess.run(
        [command, *args], cwd=root, capture_output=True, timeout=120
    )
    if refused:
        if result.returncode != 1 or result.stdout or not result.stderr:
            raise AssertionError(
                (args, result.returncode, result.stdout[:240], result.stderr[:240])
            )
    elif result.returncode:
        raise AssertionError((args, result.stderr[:600]))
    return result.stdout


def measure(root, compiler, args):
    # macOS time reports the maximum resident set of this command in bytes.
    start = time.monotonic_ns()
    result = subprocess.run(
        ["/usr/bin/time", "-l", compiler, *args],
        cwd=root,
        capture_output=True,
        timeout=120,
    )
    ms = (time.monotonic_ns() - start) / 1e6
    memory = re.search(rb"(\d+)\s+maximum resident set size", result.stderr)
    if result.returncode or not memory:
        raise AssertionError((args, result.stderr[:600]))
    return result.stdout, round(ms, 2), int(memory[1])


def compare(root, before, after):
    shutil.copytree(HERE / "src", root / "src")
    shutil.copyfile(HERE / "semaprax.toml", root / "semaprax.toml")
    (root / "vendor").mkdir()
    path = root / "vendor/pipeline.json"
    subject = ("package", "subject", HERE / "provider.spx", "--version")
    original = run(root, before, *subject, "1.0.0")
    path.write_bytes(original)
    run(root, before, "lock", ".", "--write")
    lock_path = root / "semaprax.lock"
    lock = lock_path.read_bytes()
    if json.loads(lock)["schema"] != "semaprax.program-lock.v1":
        raise AssertionError("expected joined lock")
    for args in [
        ("lock", ".", "--verify"),
        ("package", "instances", ".", "gc.map", "--page-size", "1"),
    ]:
        expected = None
        for label, compiler in [
            ("before", before),
            ("after", after),
            ("after", after),
            ("before", before),
        ]:
            data, ms, rss = measure(root, compiler, args)
            if expected is not None and data != expected:
                raise AssertionError("command output changed")
            expected = data
            if args[0] == "package":
                page = json.loads(data)
                if (
                    page["schema"] != "semaprax.program-instances.v1"
                    or not page["instances"][0]["entry"]
                ):
                    raise AssertionError("missing joined instance")
            print(args[0], label, ms, rss, flush=True)
    inspect = ("package", "inspect", ".", "--provider", "acme.pipeline", "--json")
    report = json.loads(run(root, after, *inspect))
    if report["lock_digest"] != json.loads(lock)["digest"] or not any(
        e["id"] == "gc.map" for e in report["exports"]
    ):
        raise AssertionError("wrong joined provider")
    if path.read_bytes() != original:
        raise AssertionError("subject changed")
    path.write_bytes(run(root, before, *subject, "1.0.1"))
    run(root, after, "lock", ".", "--verify", refused=True)
    run(root, after, *inspect, refused=True)
    path.write_bytes(original[:-1] + b"!")
    run(root, after, *inspect, refused=True)
    if lock_path.read_bytes() != lock:
        raise AssertionError("lock changed")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("before", type=Path)
    parser.add_argument("after", type=Path)
    args = parser.parse_args()
    with tempfile.TemporaryDirectory(prefix="pipeline-lock-") as directory:
        compare(
            Path(directory).resolve(),
            args.before.resolve(strict=True),
            args.after.resolve(strict=True),
        )
