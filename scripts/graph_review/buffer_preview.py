"""Check a saved UTF-8 snapshot and an unsaved buffer on a private stdin channel."""

import argparse
import json
from pathlib import Path
import struct
import subprocess
import sys
import tempfile

sys.path.insert(0, str(Path(__file__).resolve().parent))
import preview_edit as preview
import review
from regression import require


LIMIT = 256 * 1024


def read_pair(stream):
    header = stream.read(12)
    require(len(header) == 12 and header[:4] == b"SPX1", "invalid header")
    lengths = struct.unpack(">II", header[4:])
    pair = []
    for n in lengths:
        require(0 < n <= review.MAX_SOURCE, "invalid source size")
        data = stream.read(n)
        require(len(data) == n, "truncated source")
        data.decode("utf-8")
        pair.append(data)
    require(not stream.read(1), "unexpected input")
    return pair


def response(compiler, scratch, profile, stream):
    require(
        scratch.is_absolute()
        and scratch.is_dir()
        and compiler.is_absolute()
        and compiler.is_file(),
        "invalid tools",
    )
    pair = read_pair(stream)
    saved = tempfile.tempdir
    try:
        with tempfile.TemporaryDirectory(dir=scratch) as root:
            tempfile.tempdir = root
            paths = [Path(root) / name for name in ("before.spx", "after.spx")]
            for path, data in zip(paths, pair, strict=True):
                path.write_bytes(data)
            report = preview.generate(compiler, *paths, profile)
            for name, path, data in zip(("before", "after"), paths, pair, strict=True):
                info = report[name] if profile == "body" else report[name]["input"]
                require(
                    info["source"] == review.digest(data)
                    and review.read(path, review.MAX_SOURCE) == data,
                    "snapshot mismatch",
                )
            compact = json.loads(preview.render(report, True, LIMIT, None))
            output = review.encode(
                dict(
                    schema="semaprax.buffer-preview.v1",
                    authority="none",
                    before=review.digest(pair[0]),
                    after=review.digest(pair[1]),
                    preview=compact,
                )
            )
            require(len(output) <= LIMIT, "output limit")
            return preview.EXIT[report["status"]], output
    finally:
        tempfile.tempdir = saved


def main():
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    parser.add_argument("--compiler", type=Path, required=True)
    parser.add_argument("--scratch", type=Path, required=True)
    parser.add_argument("--profile", choices=sorted(preview.ENGINES), required=True)
    args = parser.parse_args()
    try:
        code, data = response(
            args.compiler, args.scratch, args.profile, sys.stdin.buffer
        )
        sys.stdout.buffer.write(data)
        return code
    except (
        OSError,
        ValueError,
        TypeError,
        KeyError,
        AttributeError,
        ArithmeticError,
        ImportError,
        RecursionError,
        subprocess.SubprocessError,
    ):
        print(
            "Proof preview refused. Check both snapshots and the selected local profile.",
            file=sys.stderr,
        )
        return 2


if __name__ == "__main__":
    raise SystemExit(main())
