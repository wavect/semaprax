"""Replay a common set of guided witnesses and boundary inputs across two revisions."""

import argparse
from collections import Counter
from pathlib import Path
import subprocess
import sys
import tempfile

sys.path.insert(0, str(Path(__file__).resolve().parent))
import pairs  # noqa: E402
from pairs import regression, require, review  # noqa: E402

# Severity order is also the stable priority for a response that has to omit rows.
ORDER = (
    "masked_failure",
    "new_failure",
    "lost_input",
    "remaining_failure",
    "changed_result",
    "repaired",
    "gained_input",
    "rejected_both",
    "same_return",
)
FAILURES = {"ensures", "runtime"}


def transition(left, right):
    old, new = left["kind"], right["kind"]
    if new == "requires":
        if old in FAILURES:
            return "masked_failure"
        return "lost_input" if old == "returned" else "rejected_both"
    if new in FAILURES:
        return "remaining_failure" if old in FAILURES else "new_failure"
    if old in FAILURES:
        return "repaired"
    if old == "requires":
        return "gained_input"
    return (
        "same_return"
        if left["evidence"]["outcome"] == right["evidence"]["outcome"]
        else "changed_result"
    )


def selection(axes, guided, budget, midpoints):
    planned, obligations = pairs.plan(axes, budget, midpoints)
    inputs = {}
    for row in planned:
        values = tuple(axis.render(v) for axis, v in zip(axes, row, strict=True))
        inputs[values] = ["boundary"]
    observation = guided["observation"]
    for key, entry in (
        ("original", observation.get("original")),
        ("reduced", observation.get("reduced")),
        ("first_runtime", guided["first_runtime"]),
    ):
        if entry is not None:
            values = tuple(a["value"] for a in entry["arguments"])
            inputs.setdefault(values, []).append(key)
    covered = set()
    for row in planned:
        covered.update(pairs.interactions(row))
    return inputs, dict(
        obligations=len(obligations), planned=len(covered), cases=len(planned)
    )


def verdict(counts, plans):
    for name in ORDER[:5]:
        if counts[name]:
            return name
    if counts["rejected_both"] or any(
        not p["obligations"] or p["obligations"] != p["planned"] for p in plans
    ):
        return "incomplete"
    if counts["repaired"]:
        return "repaired"
    return "preserved"


def pins(compiler):
    return pairs.pins(compiler) | {
        "comparison": regression.file_digest(Path(__file__).resolve())
    }


def audit(compiler, before, after, scratch, function, max_cases=16, midpoints=False):
    require(
        all(p.is_absolute() for p in (compiler, before, after, scratch))
        and scratch.is_dir(),
        "absolute paths and an existing scratch directory required",
    )
    require(
        type(max_cases) is int and 1 <= max_cases <= 256 and type(midpoints) is bool,
        "invalid case budget or midpoint option",
    )
    require(
        type(function) is str and 0 < len(function.encode()) <= 512,
        "invalid function ID",
    )
    files = (before, after)
    sources = [review.read(p, review.MAX_SOURCE) for p in files]
    tools = pins(compiler)
    with tempfile.TemporaryDirectory(dir=scratch) as root:
        prepared = []
        signature = None
        inputs = {}
        snapshots = {}
        for label, raw in zip(("before", "after"), sources, strict=True):
            work = Path(root) / label
            work.mkdir()
            axes, guided, nodes, graph = pairs.prepare(
                compiler, work, raw, function, tools["compiler"], max_cases
            )
            current = dict(
                parameters=[[a.name, a.kind] for a in axes],
                result=nodes[function]["return_type_id"],
            )
            require(
                signature is None or signature == current,
                "incompatible scalar signature",
            )
            signature = current
            selected, plan = selection(axes, guided, max_cases, midpoints)
            for args, origins in selected.items():
                inputs.setdefault(args, {})[label] = origins
            snapshots[label] = dict(
                source=review.digest(raw), graph=graph, guided=guided, plan=plan
            )
            prepared.append((label, work, raw, guided, nodes))

        # No supplied report or plan selects a call. Replay every unique
        # vector on both sides, including vectors outside the new domains.
        require(len(inputs) <= 2 * (max_cases + 3), "comparison exceeds input limit")
        rows = []
        counts = Counter()
        remaining = review.MAX_REPORT
        for args, origins in inputs.items():
            outcomes = {}
            for label, work, raw, guided, nodes in prepared:
                result, remaining = pairs.observe(
                    compiler, work, raw, function, guided, nodes, list(args), remaining
                )
                for origin in origins.get(label, []):
                    if origin in ("original", "reduced"):
                        site = result["evidence"]["site"]
                        require(
                            result["kind"] == "ensures"
                            and site["function"] == function
                            and site["index"] == guided["observation"]["ensures_index"],
                            "guided counterexample did not replay",
                        )
                    if origin == "first_runtime":
                        require(
                            result["kind"] in FAILURES, "guided runtime did not replay"
                        )
                outcomes[label] = result
            category = transition(outcomes["before"], outcomes["after"])
            counts[category] += 1
            rows.append(
                dict(arguments=list(args), origins=origins, change=category, **outcomes)
            )
        for _, work, raw, _, _ in prepared:
            require((work / "probe.spx").read_bytes() == raw, "snapshot drift")
    require(
        [review.read(p, review.MAX_SOURCE) for p in files] == sources
        and pins(compiler) == tools,
        "input or tool drift",
    )
    return dict(
        schema="semaprax.boundary-delta.v1",
        authority="none",
        proof="not_established",
        function=function,
        signature=signature,
        max_cases=max_cases,
        midpoints=midpoints,
        tools=tools,
        **snapshots,
        cases=len(rows),
        counts={key: counts[key] for key in ORDER},
        decision=verdict(counts, [s["plan"] for s in snapshots.values()]),
        rows=rows,
    )


def example(side):
    evidence = side["evidence"]
    site = evidence["site"]
    if site:
        return dict(
            kind=side["kind"],
            owner=site["function"],
            phase=site["phase"],
            index=site["index"],
            clause=site["clause"],
        )
    return evidence["outcome"]


def brief(report, wire, budget):
    require(
        type(budget) is int and 1 <= budget <= review.MAX_REPORT, "invalid byte budget"
    )
    rows = [r for r in report["rows"] if r["change"] != "same_return"]
    rows.sort(key=lambda r: ORDER.index(r["change"]))
    result = dict(
        schema="semaprax.boundary-delta-brief.v1",
        authority="none",
        proof="not_established",
        evidence=review.digest(wire),
        function=report["function"],
        decision=report["decision"],
        before=report["before"]["plan"],
        after=report["after"]["plan"],
        cases=report["cases"],
        counts=report["counts"],
        omitted=len(rows),
        examples=[],
    )
    size = len(review.encode(result))
    require(size <= budget, "budget cannot hold comparison header")
    for row in rows:
        item = dict(
            change=row["change"],
            arguments=row["arguments"],
            before=example(row["before"]),
            after=example(row["after"]),
        )
        omitted = result["omitted"]
        size += (
            len(review.encode(item))
            - 1
            + bool(result["examples"])
            + len(str(omitted - 1))
            - len(str(omitted))
        )
        if size > budget:
            break
        result["examples"].append(item)
        result["omitted"] -= 1
    return review.encode(result)


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    for name in ("compiler", "before", "after", "scratch"):
        parser.add_argument("--" + name, type=Path, required=True)
    parser.add_argument("--function", required=True)
    parser.add_argument("--max-cases", type=int, default=16)
    parser.add_argument("--midpoints", action="store_true")
    parser.add_argument("--strict", action="store_true")
    parser.add_argument("--verify", type=Path)
    parser.add_argument(
        "--max-bytes", type=int, help="emit a bounded brief with whole examples"
    )
    args = parser.parse_args(argv)
    try:
        if args.max_bytes is not None:
            require(1 <= args.max_bytes <= review.MAX_REPORT, "invalid byte budget")
        prior = None
        if args.verify:
            require(args.verify.is_absolute(), "absolute receipt required")
            prior = review.read(args.verify, review.MAX_REPORT)
        report = audit(
            args.compiler,
            args.before,
            args.after,
            args.scratch,
            args.function,
            args.max_cases,
            args.midpoints,
        )
        wire = review.encode(report)
        require(len(wire) <= review.MAX_REPORT, "comparison exceeds report limit")
        if prior is not None:
            require(
                prior == wire == review.read(args.verify, review.MAX_REPORT),
                "stale or different comparison",
            )
        if args.max_bytes is not None:
            wire = brief(report, wire, args.max_bytes)
        sys.stdout.buffer.write(wire)
        return int(args.strict and report["decision"] not in ("preserved", "repaired"))
    except (
        ValueError,
        KeyError,
        TypeError,
        OSError,
        RecursionError,
        subprocess.TimeoutExpired,
    ) as exc:
        print(f"boundary comparison refused: {exc}", file=sys.stderr)
        return 2


if __name__ == "__main__":
    raise SystemExit(main())
