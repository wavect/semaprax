"""Measure whole-row pages from a live dependency review."""

import argparse
from pathlib import Path
import subprocess
import sys

sys.path.insert(0, str(Path(__file__).resolve().parent))
import review  # noqa: E402


def measure(compiler, before, after, scratch, budget, impact=False):
    full = review.generate(compiler, before, after, scratch, impact)
    pages = []
    cursor = None
    seen = []
    while True:
        wire = review.page(full, cursor, budget)
        doc = review.json_unique(wire)
        seen.extend(doc["rows"])
        pages.append(
            dict(
                bytes=len(wire),
                sha256=review.digest(wire),
                offset=doc["offset"],
                count=len(doc["rows"]),
                next=doc["next"],
            )
        )
        cursor = doc["next"]
        if cursor is None:
            break
    report = review.json_unique(full)
    review.require(seen == report["changes"], "page reconstruction mismatch")
    return dict(
        schema="semaprax.project-dependency-page-measurement.v1",
        authority="none",
        full=dict(bytes=len(full), sha256=review.digest(full)),
        max_bytes=budget,
        pages=pages,
        page_bytes=sum(p["bytes"] for p in pages),
        total=report["total"],
        note="UTF-8 response bytes including LF. No tokenizer or billing claim.",
    )


def main():
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    for name in ("compiler", "before", "after", "scratch"):
        parser.add_argument("--" + name, type=Path, required=True)
    parser.add_argument("--max-bytes", type=int, default=8192)
    parser.add_argument("--impact", action="store_true")
    args = parser.parse_args()
    try:
        sys.stdout.buffer.write(
            review.encode(
                measure(
                    args.compiler,
                    args.before,
                    args.after,
                    args.scratch,
                    args.max_bytes,
                    args.impact,
                )
            )
        )
        return 0
    except (
        ValueError,
        KeyError,
        TypeError,
        OSError,
        subprocess.TimeoutExpired,
        RecursionError,
    ) as error:
        print(f"page measurement refused: {error}", file=sys.stderr)
        return 1


if __name__ == "__main__":
    raise SystemExit(main())
