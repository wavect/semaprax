"""Review a checked body edit and flag contracts allowing multiple results."""

import argparse
from pathlib import Path
import subprocess
import sys
import tempfile

sys.path.insert(0, str(Path(__file__).resolve().parent))
import preview_edit
import regression
import review
from regression import require


def assessment(item):
    """Project a fresh order analysis without inferring uniqueness from absence."""
    if item is None:
        return None
    status = item["status"]
    result = dict(feasibility=status, uniqueness="unknown")
    if status in ("unsupported", "unexamined"):
        result["reason"] = item["reason"]
        return result

    require(status in ("feasible", "empty_domain", "infeasible"), "bad strength")
    evidence = item["witnesses"]
    require(
        item["ambiguous"] is ("ambiguous" in evidence)
        and ("domain" in evidence) == (status != "empty_domain")
        and ("empty_result" in evidence) == (status == "infeasible"),
        "inconsistent strength evidence",
    )
    if status == "infeasible":
        result["empty_result"] = evidence["empty_result"]
    if item["ambiguous"]:
        pair = evidence["ambiguous"]
        left, right = pair["results"]
        require(
            status != "empty_domain"
            and type(pair["args"]) is list
            and type(left) is type(right)
            and type(left) in (bool, int)
            and left != right,
            "invalid alternatives",
        )
        result.update(uniqueness="ambiguous", alternatives=pair)
    elif status == "feasible":
        require("feasible" in evidence, "missing feasible witness")
        result["uniqueness"] = "unique"
    return result


def summarize(preview):
    contracts = preview["contracts"]
    rows = contracts["rows"]
    proofs = preview["after"]["rows"]
    # Both producers enumerate persistent IDs in lexical order. Check coverage
    # before allowing even one clear verdict.
    ids = [r["id"] for r in rows if r["kind"] != "removed"]
    require(
        ids and ids == sorted(set(ids)) == [p["id"] for p in proofs],
        "candidate inventory mismatch",
    )
    by_id = {p["id"]: p["status"] for p in proofs}
    summary = []
    status = preview["status"]
    for row in rows:
        identity = row["id"]
        before = assessment(row["strength_before"])
        after = assessment(row["strength_after"])
        require(
            (before is None) == (row["kind"] == "added")
            and (after is None) == (row["kind"] == "removed"),
            "missing assessment",
        )
        entry = dict(
            id=identity,
            proof=by_id.get(identity),
            before=before,
            after=after,
            relation=row["status"],
        )
        comparison = row["comparison"]
        if comparison and "inputs" in comparison:
            entry.update(
                inputs=comparison["inputs"],
                permitted_results_on_shared=comparison["permitted_results_on_shared"],
            )
            for key in ("added_result", "removed_input"):
                if key in comparison["witnesses"]:
                    entry[key] = comparison["witnesses"][key]
        summary.append(entry)
        if status == "clear" and after and after["uniqueness"] != "unique":
            status = "review"
    return status, summary


def generate(compiler, before, after):
    driver = Path(__file__).resolve()
    tool = regression.file_digest(driver)
    # The body preview independently recompiles both proofs, validates their
    # bindings and assesses the complete module with require_unique=False.
    preview = preview_edit.generate(compiler, before, after, "body")
    status, rows = summarize(preview)
    require(
        regression.file_digest(driver) == tool
        and review.digest(review.read(before, review.MAX_SOURCE))
        == preview["before"]["source"]
        and review.digest(review.read(after, review.MAX_SOURCE))
        == preview["after"]["source"],
        "input or driver drift",
    )
    return dict(
        schema="semaprax.strength-preview.v1",
        authority="none",
        driver=tool,
        status=status,
        preview=preview,
        rows=rows,
    )


def render(report, compact, budget, prior=None):
    raw = review.encode(report)
    require(len(raw) <= review.MAX_REPORT, "full report too large")
    require(prior is None or raw == prior, "stale receipt")
    out = raw
    if compact:
        brief = preview_edit.brief(report["preview"], review.digest(raw))
        brief.update(
            schema="semaprax.compact-strength-preview.v1",
            authority="none",
            ordinary=report["preview"]["status"],
            status=report["status"],
            rows=report["rows"],
        )
        out = review.encode(brief)
    require(
        type(budget) is int and len(out) <= budget <= review.MAX_REPORT,
        "response limit",
    )
    return out


def main():
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    for name in ("compiler", "before", "after", "scratch", "verify"):
        parser.add_argument("--" + name, type=Path, required=name != "verify")
    parser.add_argument("--compact", action="store_true")
    parser.add_argument("--max-bytes", type=int, default=review.MAX_REPORT)
    args = parser.parse_args()
    saved = tempfile.tempdir
    try:
        require(
            args.scratch.is_absolute() and args.scratch.is_dir(),
            "absolute private scratch required",
        )
        require(0 < args.max_bytes <= review.MAX_REPORT, "invalid byte budget")
        tempfile.tempdir = str(args.scratch)
        prior = review.read(args.verify, review.MAX_REPORT) if args.verify else None
        report = generate(args.compiler, args.before, args.after)
        wire = render(report, args.compact, args.max_bytes, prior)
        sys.stdout.buffer.write(wire)
        return preview_edit.EXIT[report["status"]]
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
        print(f"Strength preview refused. {error}", file=sys.stderr)
        return 2
    finally:
        tempfile.tempdir = saved


if __name__ == "__main__":
    raise SystemExit(main())
