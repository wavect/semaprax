"""Encode bounded UTF-8 edits or preview them against a known baseline."""

import argparse
import base64
import hashlib
import json
from pathlib import Path
import subprocess
import sys
import tempfile

sys.path.insert(0, str(Path(__file__).resolve().parent))
import preview_edit as preview
import review
from regression import require


LIMIT = 6 * review.MAX_SOURCE + 256
SCHEMA = "spx.edit.v1"


def baseline_id(before):
    return base64.b64encode(hashlib.sha256(before).digest()).decode("ascii")


def pack(before, after):
    require(max(len(before), len(after)) <= review.MAX_SOURCE, "oversized source")
    a, b = before.decode("utf-8"), after.decode("utf-8")
    n = min(len(a), len(b))
    left = 0
    while left < n and a[left] == b[left]:
        left += 1
    right = 0
    while right < n - left and a[-1 - right] == b[-1 - right]:
        right += 1
    return review.encode(
        [SCHEMA, baseline_id(before), left, len(a) - right, b[left : len(b) - right]]
    )


def restore(before, wire):
    require(len(before) <= review.MAX_SOURCE and len(wire) <= LIMIT, "size limit")
    row = json.loads(wire.decode("utf-8"))
    require(type(row) is list and len(row) == 5, "invalid packet")
    schema, digest, start, end, text = row
    require(schema == SCHEMA and digest == baseline_id(before), "wrong baseline")
    source = before.decode("utf-8")
    require(
        type(start) is int
        and type(end) is int
        and type(text) is str
        and 0 <= start <= end <= len(source)
        and len(text) <= review.MAX_SOURCE,
        "invalid replacement",
    )
    after = (source[:start] + text + source[end:]).encode("utf-8")
    require(pack(before, after) == wire, "noncanonical replacement")
    return after


def replay(args):
    require(
        args.scratch.is_absolute() and args.scratch.is_dir(),
        "private absolute scratch required",
    )
    require(0 < args.max_bytes <= review.MAX_REPORT, "invalid byte budget")
    original = review.read(args.before, review.MAX_SOURCE)
    packet = review.read(args.packet, LIMIT)
    import multi_edit

    new = multi_edit.restore(original, packet)
    prior = review.read(args.verify, review.MAX_REPORT) if args.verify else None
    if args.expect_full is not None:
        require(
            prior is not None and review.digest(prior) == args.expect_full,
            "local receipt mismatch",
        )
    with tempfile.TemporaryDirectory(dir=args.scratch) as root:
        left, right = Path(root) / "before.spx", Path(root) / "after.spx"
        left.write_bytes(original)
        right.write_bytes(new)
        report = preview.generate(args.compiler, left, right, args.profile)
        for side, data in (("before", original), ("after", new)):
            info = report[side] if args.profile == "body" else report[side]["input"]
            require(info["source"] == review.digest(data), "unbound source")
        if args.packed:
            import preview_wire

            output = preview_wire.pack(
                preview.render(report, True, review.MAX_REPORT, prior)
            )
            require(len(output) <= args.max_bytes, "response limit")
        else:
            output = preview.render(report, args.compact, args.max_bytes, prior)
    require(
        review.read(args.before, review.MAX_SOURCE) == original
        and review.read(args.packet, LIMIT) == packet
        and (prior is None or review.read(args.verify, review.MAX_REPORT) == prior),
        "input drift",
    )
    return preview.EXIT[report["status"]], output


def main():
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    modes = parser.add_subparsers(dest="mode", required=True)
    encoder = modes.add_parser("pack", allow_abbrev=False)
    encoder.add_argument("--before", type=Path, required=True)
    encoder.add_argument("--after", type=Path, required=True)
    encoder.add_argument("--multi", action="store_true")
    encoder.add_argument(
        "--anchored",
        action="store_true",
        help="include multi-edit and unique-line alignment candidates",
    )
    check = modes.add_parser("preview", allow_abbrev=False)
    for name in ("before", "packet", "compiler", "scratch", "verify"):
        check.add_argument("--" + name, type=Path, required=name != "verify")
    check.add_argument("--profile", choices=sorted(preview.ENGINES), required=True)
    check.add_argument(
        "--expect-full", help="expected full digest for the explicit --verify file"
    )
    output = check.add_mutually_exclusive_group()
    output.add_argument("--compact", action="store_true")
    output.add_argument("--packed", action="store_true")
    check.add_argument("--max-bytes", type=int, default=review.MAX_REPORT)
    args = parser.parse_args()
    saved = tempfile.tempdir
    try:
        if args.mode == "pack":
            code = 0
            left, right = [
                review.read(p, review.MAX_SOURCE) for p in (args.before, args.after)
            ]
            if args.multi or args.anchored:
                import multi_edit

                data = multi_edit.pack(left, right, anchored=args.anchored)
            else:
                data = pack(left, right)
            require(
                [review.read(p, review.MAX_SOURCE) for p in (args.before, args.after)]
                == [left, right],
                "source drift",
            )
        else:
            tempfile.tempdir = str(args.scratch)
            code, data = replay(args)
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
    ) as error:
        print(f"Edit packet refused. {error}", file=sys.stderr)
        return 2
    finally:
        tempfile.tempdir = saved


if __name__ == "__main__":
    raise SystemExit(main())
