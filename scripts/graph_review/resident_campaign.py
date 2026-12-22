"""Run one finite boundary grid with an explicit, trusted Unix preview worker."""

import argparse
from pathlib import Path
import subprocess
import sys
import tempfile

sys.path.insert(0, str(Path(__file__).resolve().parent))
import pair_campaign as campaign
import preview_worker
import regression
import review
from regression import require


def generate(compiler, source, scratch):
    """Preserve cold receipt identity and release the worker before publication."""
    context = review._preview_worker
    require(context.get() is None, "nested worker")
    require(scratch.is_absolute() and scratch.is_dir(), "absolute scratch required")
    binary = regression.file_digest(compiler)
    counters = {}
    with preview_worker.start(compiler, binary, scratch, counters) as worker:
        token = context.set(worker)
        try:
            result = campaign.generate(compiler, source, scratch)
        finally:
            context.reset(token)
        calls = sum(row.get("counts", {}).get("feasible", 0) for row in result["rows"])
        require(
            not worker.aborted
            and result["compiler"] == binary
            and counters
            == dict(worker_graph=1, worker_interpret=calls, worker_trace=0),
            "campaign worker mismatch",
        )
    require(regression.file_digest(compiler) == binary, "worker shutdown drift")
    return result, counters


def main():
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    for name in ("compiler", "source", "scratch", "verify"):
        parser.add_argument("--" + name, type=Path, required=name != "verify")
    parser.add_argument("--compact", action="store_true")
    parser.add_argument("--max-bytes", type=int, default=review.MAX_REPORT)
    args = parser.parse_args()
    saved = tempfile.tempdir
    try:
        require(
            args.scratch.is_absolute() and args.scratch.is_dir(),
            "absolute scratch required",
        )
        tempfile.tempdir = str(args.scratch)
        prior = review.read(args.verify, review.MAX_REPORT) if args.verify else None
        result, _ = generate(args.compiler, args.source, args.scratch)
        wire = campaign.render(result, args.compact, args.max_bytes, prior)
        require(
            prior is None or review.read(args.verify, review.MAX_REPORT) == prior,
            "receipt drift",
        )
        sys.stdout.buffer.write(wire)
        return {"complete_grid": 0, "failure": 3, "incomplete": 4}[result["status"]]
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
        campaign.z3.Z3Exception,
    ) as exc:
        print("Resident campaign refused:", exc, file=sys.stderr)
        return 2
    finally:
        tempfile.tempdir = saved


if __name__ == "__main__":
    raise SystemExit(main())
