"""Reconstruct one independent UTF-8 candidate against a retained snapshot."""

import argparse
from pathlib import Path
import sys

sys.path.insert(0, str(Path(__file__).resolve().parent))
import resident as r  # noqa: E402


def restore(base: bytes, request: bytes) -> bytes:
    """Return exact candidate bytes or raise ValueError without publishing a prefix."""
    r.require(type(base) is bytes and type(request) is bytes, "bytes required")
    r.require(len(base) <= r.MAX_SOURCE and len(request) <= r.MAX_FRAME, "input limit")
    try:
        doc = r.decode(request)
        r.require(
            type(doc) is list and len(doc) == 2 and type(doc[0]) is str,
            "expected one digest and one edit round",
        )
        r.require(r.encode(doc)[:-1] == request, "noncanonical attempt")
        # Only the digest prefix and framing LF differ from a resident round.
        # prepare checks the original digest, ranges and bounded result before
        # returning. No candidate becomes the base of another edit round.
        doc[0] = "sha256:" + doc[0]
        sources, _ = r.prepare(base, r.encode(doc))
    except RecursionError as exc:
        raise ValueError("excessive nesting") from exc
    return sources[1]


def main():
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    parser.add_argument("--base", required=True, type=Path)
    args = parser.parse_args()
    try:
        base = r.read_base(args.base)
        candidate = restore(base, sys.stdin.buffer.read(r.MAX_FRAME + 1))
        r.require(r.read_base(args.base) == base, "base changed")
    except (OSError, ValueError) as exc:
        print(f"edit attempt refused: {exc}", file=sys.stderr)
        return 2
    sys.stdout.buffer.write(candidate)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
