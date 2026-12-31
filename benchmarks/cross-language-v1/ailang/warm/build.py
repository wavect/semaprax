"""Build each native fixture once. Use an empty, private output directory."""

import argparse
import hashlib
import json
from pathlib import Path
import subprocess
import time

CASES = ("scan", "records", "lists")
HERE = Path(__file__).resolve().parent


def digest(path):
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--compiler", type=Path, required=True)
    parser.add_argument("--out", type=Path, required=True)
    args = parser.parse_args()
    compiler = args.compiler.resolve(strict=True)
    out = args.out.resolve(strict=True)
    identity = digest(compiler)
    for name in CASES:
        src = HERE / (name + ".spx")
        target = out / name
        info = out / (name + ".build.json")
        source = digest(src)
        if info.exists():
            old = json.loads(info.read_bytes())
            if (old["compiler"], old["source"], old["binary"]) != (
                identity,
                source,
                digest(target),
            ):
                raise ValueError(f"{name}: use a fresh directory")
            continue
        if target.exists() or target.is_symlink():
            raise ValueError("unexpected build target")
        begin = time.monotonic_ns()
        subprocess.run(
            [compiler, "build", src, "--target", "native", "-o", target],
            stdin=subprocess.DEVNULL,
            timeout=60,
            check=True,
        )
        elapsed = time.monotonic_ns() - begin
        if source != digest(src) or identity != digest(compiler):
            raise ValueError("build input drift")
        with info.open("x") as stream:
            json.dump(
                dict(
                    compiler=identity,
                    source=source,
                    binary=digest(target),
                    build_ns=elapsed,
                ),
                stream,
                sort_keys=True,
            )
        print(name, elapsed)


if __name__ == "__main__":
    main()
