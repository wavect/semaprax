"""Measure distinct assertion support for each contract from fresh interpreter traces."""

import argparse
from collections import Counter
from pathlib import Path
import subprocess
import sys

sys.path.insert(0, str(Path(__file__).resolve().parent))
import check  # noqa: E402
from check import regression, require, review  # noqa: E402

MAX_CLAUSES = 4096


def minimum_cover(masks, threshold):
    """Preserve each clause's support up to threshold, in at most 2**16 subsets."""
    require(
        1 <= threshold <= check.MAX_CASES and len(masks) <= check.MAX_CASES,
        "invalid cover size",
    )

    # Layer i contains clauses supported by at least i+1 distinct IDs.
    def include(layers, mask):
        if threshold == 1:
            return (layers[0] | mask,)
        return (layers[0] | mask,) + tuple(
            current | (previous & mask) for previous, current in zip(layers, layers[1:])
        )

    empty = (0,) * threshold
    target = empty
    ids = sorted(key for key, mask in masks.items() if mask)
    for key in ids:
        target = include(target, masks[key])
    if not ids:
        return []
    # Each root can contribute at most one hit per supported clause.
    # Both the highest layer and total required hits bound the root count.
    # If the lexical prefix attains the target at this bound, it wins.
    capacity = max(masks[key].bit_count() for key in ids)
    hits = sum(layer.bit_count() for layer in target)
    lower = max(sum(bool(layer) for layer in target), (hits + capacity - 1) // capacity)
    prefix = empty
    for key in ids[:lower]:
        prefix = include(prefix, masks[key])
    if prefix == target:
        return ids[:lower]
    best = tuple(ids)

    # A root is mandatory if omitting it loses any target support level.
    mandatory = []
    optional = []
    for key in ids:
        without = empty
        for other in ids:
            if other != key:
                without = include(without, masks[other])
        (mandatory if without != target else optional).append(key)
    initial = empty
    for key in mandatory:
        initial = include(initial, masks[key])

    def visit(start, chosen, layers):
        nonlocal best
        if layers == target:
            selection = tuple(sorted((*mandatory, *chosen)))
            best = min(best, selection, key=lambda value: (len(value), value))
            return
        if len(mandatory) + len(chosen) >= len(best):
            return
        possible = layers
        for key in optional[start:]:
            possible = include(possible, masks[key])
        if possible != target:
            return
        for i in range(start, len(optional)):
            updated = include(layers, masks[optional[i]])
            if updated != layers:
                visit(i + 1, chosen + (optional[i],), updated)

    visit(0, (), initial)
    return list(best)


def identity(event):
    return event["function"], event["phase"], event["clause"]


def project(audit, threshold, assertions=False):
    """Project the in-process audit. Never accept a supplied report as observations."""
    require(
        type(threshold) is int and 1 <= threshold <= check.MAX_CASES, "invalid minimum"
    )
    cases = audit["cases"]["rows"]
    roots = [row["id"] for row in cases]
    require(
        1 <= len(roots) <= check.MAX_CASES and roots == sorted(set(roots)),
        "expected one to sixteen distinct assertions",
    )
    reached = audit["reached"]
    traces = {trace["id"]: trace for trace in reached["rows"]}
    require(
        len(traces) == len(reached["rows"]) and traces.keys() <= set(roots),
        "unexpected trace identity",
    )
    observed = {
        identity(e) for trace in traces.values() for e in trace.get("events", [])
    }
    missing = {identity(e) for e in reached["unobserved"]}
    keys = sorted(observed | missing)
    require(
        not observed & missing
        and len(keys) == reached["total_obligations"]
        and len(keys) <= MAX_CLAUSES,
        "clause inventory mismatch or limit",
    )
    index = {key: i for i, key in enumerate(keys)}
    clauses = [
        dict(
            function=f,
            phase=p,
            clause=c,
            role="assertion" if f in roots else "provider",
            reached=(f, p, c) in observed,
            supported_by=[],
        )
        for f, p, c in keys
    ]
    inventory = audit["inventory"]
    functions = inventory.get("functions", {})
    known = inventory["status"] == "complete" and functions.get("status") == "complete"
    if known:
        counts = Counter((f, p) for f, p, _ in keys)
        expected = {
            (node["id"], phase): node[phase]
            for node in functions["rows"]
            for phase in ("requires", "ensures")
            if node[phase]
        }
        require(counts == expected, "inconsistent function inventory")

    rows = []
    masks = {}
    support_bytes = review.MAX_REPORT
    for case in cases:
        key = case["id"]
        trace = traces.get(key, {})
        counts = {}
        for event in trace.get("events", []):
            i = index[identity(event)]
            counts.setdefault(i, Counter())[event["outcome"]] += 1
        passed = {i for i, tally in counts.items() if set(tally) == {"passed"}}
        own = {i for i, c in enumerate(clauses) if c["function"] == key}
        result = case.get("detail", {})
        zero = result.get("type") == "i64" and result.get("value") == "0"
        clean = (
            case["outcome"] == "returned"
            and (assertions or zero)
            and trace.get("status") == "complete"
            and trace["dropped"] == 0
            and len(passed) == len(counts)
            and bool(own)
            and own <= passed
        )
        mask = 0
        if clean:
            unit = len(review.encode(key))
            for i in sorted(passed):
                support_bytes -= unit
                require(support_bytes >= 0, "support matrix exceeds limit")
                clauses[i]["supported_by"].append(key)
                if clauses[i]["role"] == "provider":
                    mask |= 1 << i
            masks[key] = mask
        rows.append(
            dict(
                id=key,
                outcome=case["outcome"],
                returned=result.get("value"),
                clean=clean,
                reason=case.get("reason", trace.get("reason")),
                interpreter=case.get("interpreter"),
                trace=trace.get("trace"),
                trace_status=trace.get("status", "not_run"),
                dropped=trace.get("dropped"),
                events=[dict(index=i, **counts[i]) for i in sorted(counts)],
                lost=[],
                below_after_removal=[],
            )
        )

    providers = [c for c in clauses if c["role"] == "provider"]
    by_root = {row["id"]: row for row in rows}
    for i, clause in enumerate(clauses):
        support = clause["supported_by"]
        if clause["role"] == "provider":
            if len(support) == 1:
                by_root[support[0]]["lost"].append(i)
            if len(support) == threshold:
                for key in support:
                    by_root[key]["below_after_removal"].append(i)
    sizes = [len(c["supported_by"]) for c in providers]
    counts = dict(
        roots=len(roots),
        clean=len(masks),
        providers=len(providers),
        covered=sum(n > 0 for n in sizes),
        uncovered=sizes.count(0),
        below_minimum=sum(n < threshold for n in sizes),
        single_root=sizes.count(1),
    )
    if not known or len(masks) != len(roots) or audit["check"]["status"] != "accepted":
        decision = "incomplete"
    elif not providers:
        decision = "no_provider_clauses"
    elif counts["below_minimum"]:
        decision = "gaps"
    else:
        require(reached["status"] == "complete", "inconsistent coverage decision")
        decision = "covered"
    return dict(
        decision=decision,
        counts=counts,
        min_roots=threshold,
        minimum_roots=minimum_cover(masks, threshold),
        success_policy="assertions" if assertions else "zero",
        inventory_complete=known,
        rows=rows,
        clauses=clauses,
        uncontracted=[
            r["id"]
            for r in functions.get("rows", [])
            if r["coverage"] == "inventoried" and r["requires"] == r["ensures"] == 0
        ],
    )


def measure(compiler, source, roots, scratch, threshold, assertions=False):
    require(1 <= threshold <= check.MAX_CASES, "invalid minimum")
    driver = Path(__file__).resolve()
    pin = regression.file_digest(driver)
    audit, _ = check.audit(compiler, source, roots, scratch, True, reached=True)
    data = project(audit, threshold, assertions)
    require(regression.file_digest(driver) == pin, "suite tool drift")
    return dict(
        schema="semaprax.contract-suite.v1",
        authority="none",
        proof="not_established",
        source=audit["source"],
        roots=audit["roots"],
        compiler=audit["compiler"],
        tools=audit["tools"] | {driver.name: pin},
        audit=review.digest(review.encode(audit)),
        check=audit["check"]["status"],
        revision=audit["check"]["revision"],
        **data,
    )


def brief(report, raw):
    return dict(
        schema="semaprax.contract-suite-brief.v1",
        authority="none",
        evidence=review.digest(raw),
        **{
            k: report[k]
            for k in (
                "decision",
                "counts",
                "min_roots",
                "minimum_roots",
                "success_policy",
                "inventory_complete",
            )
        },
    )


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    for name in ("compiler", "source", "roots", "scratch"):
        parser.add_argument("--" + name, type=Path, required=True)
    parser.add_argument("--min-roots", type=int, default=1)
    parser.add_argument("--strict", action="store_true")
    parser.add_argument(
        "--assertions",
        action="store_true",
        help="accept any return satisfying the declared contracts instead of requiring i64 zero",
    )
    parser.add_argument("--verify", type=Path)
    parser.add_argument("--brief", action="store_true")
    args = parser.parse_args(argv)
    try:
        prior = None
        if args.verify is not None:
            require(args.verify.is_absolute(), "absolute receipt path required")
            prior = review.read(args.verify, review.MAX_REPORT)
        report = measure(
            args.compiler,
            args.source,
            args.roots,
            args.scratch,
            args.min_roots,
            args.assertions,
        )
        raw = review.encode(report)
        require(len(raw) <= review.MAX_REPORT, "suite report exceeds limit")
        if prior is not None:
            require(
                prior == raw == review.read(args.verify, review.MAX_REPORT),
                "stale or different receipt",
            )
        sys.stdout.buffer.write(
            review.encode(brief(report, raw)) if args.brief else raw
        )
        return (
            3
            if report["check"] != "accepted"
            or args.strict
            and report["decision"] != "covered"
            else 0
        )
    except (
        ValueError,
        TypeError,
        KeyError,
        OSError,
        RecursionError,
        subprocess.TimeoutExpired,
    ) as error:
        print(f"contract suite refused: {error}", file=sys.stderr)
        return 1


if __name__ == "__main__":
    raise SystemExit(main())
