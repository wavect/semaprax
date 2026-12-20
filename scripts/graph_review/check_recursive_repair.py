"""Check contract compatibility and prove a recursive repair by induction."""

import argparse
from pathlib import Path
import subprocess
import sys
import tempfile

sys.path.insert(0, str(Path(__file__).resolve().parent))
import against
import prove_body
import prove_induction
import regression
import review
from regression import require


def tool_ids():
    return dict(
        comparison=against.tool_ids(),
        induction=prove_induction.tool_ids(),
        driver=regression.file_digest(Path(__file__).resolve()),
    )


def generate(compiler, source, baseline):
    tools = tool_ids()
    current = review.read(source, review.MAX_SOURCE)
    original = review.read(baseline, review.MAX_SOURCE)
    binary = regression.file_digest(compiler)
    comparison = against.generate(compiler, baseline, source, False)
    induction = prove_induction.generate(compiler, source)
    require(
        comparison["before"]["source"] == review.digest(original)
        and comparison["after"]["source"] == review.digest(current)
        and comparison["compiler"] == binary
        and induction["input"]["source"] == review.digest(current)
        and induction["input"]["compiler"] == binary
        and comparison["after"]["graph"] == induction["input"]["graph"]
        and comparison["after"]["revision"] == induction["input"]["revision"],
        "snapshot drift",
    )
    require(
        comparison["status"] in ("compatible", "breaking", "inconclusive")
        and induction["status"] in ("proved", "refuted", "incomplete"),
        "invalid status",
    )
    require(
        review.read(source, review.MAX_SOURCE) == current
        and review.read(baseline, review.MAX_SOURCE) == original
        and regression.file_digest(compiler) == binary
        and tool_ids() == tools,
        "source or tool drift",
    )
    if comparison["status"] == "breaking" or induction["status"] == "refuted":
        status = "refuted"
    elif comparison["status"] == "compatible" and induction["status"] == "proved":
        status = "proved"
    else:
        status = "incomplete"
    return dict(
        schema="semaprax.recursive-repair.v1",
        authority="none",
        status=status,
        tools=tools,
        comparison=comparison,
        induction=induction,
    )


def render(result, compact, budget, prior=None):
    require(
        type(budget) is int and 0 < budget <= review.MAX_REPORT, "invalid byte budget"
    )
    full = review.encode(result)
    require(len(full) <= review.MAX_REPORT, "full report too large")
    require(prior is None or prior == full, "stale receipt")
    if compact:
        comparison = result["comparison"]
        induction = result["induction"]
        packed_comparison = dict(
            status=comparison["status"],
            incomplete=comparison["incomplete"],
            rows=[against.packed(row) for row in comparison["rows"]],
        )
        packed_induction = prove_induction.packed(
            induction, review.digest(review.encode(induction))
        )
        wire = review.encode(
            dict(
                schema="semaprax.compact-recursive-repair.v1",
                full=review.digest(full),
                status=result["status"],
                comparison=packed_comparison,
                induction=packed_induction,
            )
        )
    else:
        wire = full
    require(len(wire) <= budget, "response limit")
    return wire


def main():
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    for name in ("compiler", "source", "baseline", "scratch", "verify"):
        parser.add_argument("--" + name, type=Path, required=name != "verify")
    parser.add_argument("--compact", action="store_true")
    parser.add_argument("--max-bytes", type=int, default=review.MAX_REPORT)
    args = parser.parse_args()
    saved = tempfile.tempdir
    try:
        require(
            args.scratch.is_absolute() and args.scratch.is_dir(),
            "private absolute scratch required",
        )
        require(0 < args.max_bytes <= review.MAX_REPORT, "invalid byte budget")
        tempfile.tempdir = str(args.scratch)
        prior = review.read(args.verify, review.MAX_REPORT) if args.verify else None
        result = generate(args.compiler, args.source, args.baseline)
        wire = render(result, args.compact, args.max_bytes, prior)
        sys.stdout.buffer.write(wire)
        return prove_body.EXIT[result["status"]]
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
    ) as exc:
        print(f"Recursive repair verification refused. {exc}", file=sys.stderr)
        return 2
    finally:
        tempfile.tempdir = saved


if __name__ == "__main__":
    raise SystemExit(main())
