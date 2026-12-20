"""Check a saved UTF-8 snapshot and an unsaved buffer on a private stdin channel."""

import argparse
import json
from pathlib import Path
import struct
import subprocess
import sys
import tempfile

sys.path.insert(0, str(Path(__file__).resolve().parent))
import edit_packet
import preview_session
import preview_edit as preview
import regression
import review
from regression import require


LIMIT = 256 * 1024


def read_source(stream, length):
    require(0 < length <= review.MAX_SOURCE, "invalid source size")
    data = stream.read(length)
    require(len(data) == length, "truncated source")
    data.decode("utf-8")
    return data


def read_pair(stream, *, session=False):
    header = stream.read(12)
    require(len(header) == 12 and header[:4] == b"SPX1", "invalid header")
    lengths = struct.unpack(">II", header[4:])
    pair = [read_source(stream, n) for n in lengths]
    if not session:
        require(not stream.read(1), "unexpected input")
    return pair


def envelope(before, after, compact):
    return dict(
        schema="semaprax.buffer-preview.v1",
        authority="none",
        before=review.digest(before),
        after=review.digest(after),
        preview=compact,
    )


def validate_paths(compiler, scratch):
    require(
        scratch.is_absolute()
        and scratch.is_dir()
        and compiler.is_absolute()
        and compiler.is_file(),
        "invalid tools",
    )


def serve(compiler, scratch, profile, stream, output):
    """One saved snapshot. Version 1 opens it, later frames only name edits."""
    validate_paths(compiler, scratch)
    driver = Path(__file__).resolve()
    identity = regression.file_digest(driver)
    before, after = read_pair(stream, session=True)
    with tempfile.TemporaryDirectory(dir=scratch) as root:
        saved = Path(root) / "before.spx"
        saved.write_bytes(before)
        session = preview_session.Session(
            compiler, saved, profile, Path(root), incremental=True
        )
        for version in range(1, preview_session.MAX_REQUESTS + 1):
            if version > 1:
                header = stream.read(12)
                if not header:
                    return
                require(len(header) == 12, "partial frame")
                magic, seq, length = struct.unpack(">4sII", header)
                require(magic == b"SPX2" and seq == version, "unexpected version")
                after = read_source(stream, length)
            require(regression.file_digest(driver) == identity, "driver drift")
            packet = edit_packet.pack(before, after)
            code, wire = session.preview(packet, version, compact=True, max_bytes=LIMIT)
            compact = json.loads(wire)
            require(
                compact["profile"] == profile
                and code == preview.EXIT[compact["status"]]
                and review.read(saved, review.MAX_SOURCE) == before
                and regression.file_digest(driver) == identity,
                "worker drift",
            )
            reply = review.encode(
                dict(
                    version=version, exit=code, result=envelope(before, after, compact)
                )
            )
            require(len(reply) <= LIMIT, "output limit")
            output.write(reply)
            output.flush()


def response(compiler, scratch, profile, stream):
    validate_paths(compiler, scratch)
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
            output = review.encode(envelope(*pair, compact))
            require(len(output) <= LIMIT, "output limit")
            return preview.EXIT[report["status"]], output
    finally:
        tempfile.tempdir = saved


def main():
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    parser.add_argument("--compiler", type=Path, required=True)
    parser.add_argument("--scratch", type=Path, required=True)
    parser.add_argument("--profile", choices=sorted(preview.ENGINES), required=True)
    parser.add_argument("--session", action="store_true")
    args = parser.parse_args()
    try:
        if args.session:
            serve(
                args.compiler,
                args.scratch,
                args.profile,
                sys.stdin.buffer,
                sys.stdout.buffer,
            )
            return 0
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
