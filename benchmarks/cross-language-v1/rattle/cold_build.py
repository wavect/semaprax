"""Measure one fresh build per project at a repaired revision. Execute only frozen fixtures."""

import argparse
import hashlib
import json
from pathlib import Path
import shutil
import subprocess
import tempfile
import time
from edit_matrix import fixture, change, PROJECT


def run(exe):
    rows = []
    with tempfile.TemporaryDirectory() as work:
        root = Path(work)
        for callers in [1, 0, 100]:
            project, path = fixture(root, callers)
            if project == PROJECT:
                project = root / "calculator"
                project.mkdir()
                shutil.copyfile(PROJECT / "semaprax.toml", project / "semaprax.toml")
                shutil.copytree(PROJECT / "src", project / "src")
            target = root / f"result{callers}"
            src = project / path
            src.write_text(change(src.read_text(), "repaired"))
            subprocess.run([exe, "fmt", project], check=True, capture_output=True, timeout=20)
            start = time.monotonic_ns()
            build = subprocess.run(
                [exe, "build", project, "--target", "native", "--output", target],
                capture_output=True,
                timeout=60,
            )
            ready = time.monotonic_ns()
            if build.returncode:
                raise RuntimeError(build.stderr[:500])
            result = subprocess.run([target], capture_output=True, timeout=10)
            checked = time.monotonic_ns()
            expected = 42 * max(callers, 1)
            if not (
                result.returncode == 0
                and result.stdout == f"{expected}\n".encode()
                and not result.stderr
            ):
                raise ValueError((expected, result))
            rows.append(
                dict(
                    project=project.name,
                    expected=expected,
                    ready_us=(ready - start) // 1000,
                    checked_us=(checked - start) // 1000,
                    sha256=hashlib.sha256(target.read_bytes()).hexdigest(),
                )
            )
    return rows


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("--compiler", required=True, type=Path)
    print(json.dumps(run(parser.parse_args().compiler.resolve(strict=True)), indent=2))
