"""Replay a common set of guided witnesses and boundary inputs across two revisions."""

import argparse
from collections import Counter
from pathlib import Path
import re
import subprocess
import sys
import tempfile

sys.path.insert(0, str(Path(__file__).resolve().parent))
import pairs  # noqa: E402
import result_challenges as challenges  # noqa: E402
import result_predicates  # noqa: E402
from pairs import regression, require, review  # noqa: E402

# Severity order is also the stable priority for a response that has to omit rows.
ORDER = (
    "masked_failure",
    "original_violation",
    "new_failure",
    "lost_input",
    "remaining_failure",
    "changed_result",
    "unverified_repair",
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


def selection(axes, guided, budget, midpoints, strength=2):
    planned, obligations = pairs.plan(axes, budget, midpoints, strength)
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
        covered.update(pairs.interactions(row, strength))
    return inputs, dict(
        obligations=len(obligations), planned=len(covered), cases=len(planned)
    )


def verdict(counts, plans):
    for name in ORDER[: ORDER.index("repaired")]:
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
        "comparison": regression.file_digest(Path(__file__).resolve()),
        **{
            module.__name__: regression.file_digest(Path(module.__file__).resolve())
            for module in (challenges, result_predicates, result_predicates.call_eval)
        },
    }


def audit(
    compiler,
    before,
    after,
    scratch,
    function,
    max_cases=16,
    midpoints=False,
    challenge_results=None,
    strength=2,
):
    require(type(strength) is int and 2 <= strength <= 4, "invalid strength")
    require(
        challenge_results is None
        or (
            type(challenge_results) is int
            and 1 <= challenge_results <= challenges.LIMIT
        ),
        "invalid result challenge budget",
    )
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
            selected, plan = selection(axes, guided, max_cases, midpoints, strength)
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
        old_nodes, new_nodes = (entry[-1] for entry in prepared)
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
            if category == "repaired":
                category, outcomes["original_check"] = challenges.repair(
                    old_nodes,
                    function,
                    list(args),
                    outcomes["before"],
                    outcomes["after"],
                )
            counts[category] += 1
            rows.append(
                dict(arguments=list(args), origins=origins, change=category, **outcomes)
            )
        decision = verdict(counts, [s["plan"] for s in snapshots.values()])
        if challenge_results is not None:
            comparison = challenges.compare(
                rows, signature, function, old_nodes, new_nodes, challenge_results
            )
            decision = challenges.decision(decision, comparison)
            snapshots["challenges"] = comparison
        for _, work, raw, _, _ in prepared:
            require((work / "probe.spx").read_bytes() == raw, "snapshot drift")
    require(
        [review.read(p, review.MAX_SOURCE) for p in files] == sources
        and pins(compiler) == tools,
        "input or tool drift",
    )
    report = dict(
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
        decision=decision,
        rows=rows,
    )
    if strength > 2:
        report.update(schema="semaprax.interaction-delta.v1", strength=strength)
    return report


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


def examples(report):
    # Keep a verdict's primary evidence first. A challenge is never printed
    # without its own typed value, arguments and both clause assessments.
    for row in sorted(report["rows"], key=lambda r: ORDER.index(r["change"])):
        if row["change"] == "same_return":
            continue
        item = dict(
            change=row["change"],
            arguments=row["arguments"],
            before=example(row["before"]),
            after=example(row["after"]),
        )
        if "original_check" in row:
            item["original_check"] = row["original_check"]
        yield item


def challenge_examples(report):
    detail = report["challenges"]
    for trial in sorted(
        detail["trials"], key=lambda r: challenges.ORDER.index(r["change"])
    ):
        if trial["change"] == "both_reject":
            continue
        row = report["rows"][trial["row"]]
        yield dict(
            change=trial["change"],
            arguments=row["arguments"],
            alternate=dict(type=detail["type"], value=trial["value"]),
            before=trial["before"],
            after=trial["after"],
        )


def brief(report, wire, budget):
    require(
        type(budget) is int and 1 <= budget <= review.MAX_REPORT, "invalid byte budget"
    )
    from itertools import chain

    items = examples(report)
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
        omitted=report["cases"] - report["counts"].get("same_return", 0),
        examples=[],
    )
    if "strength" in report:
        result.update(
            schema="semaprax.interaction-delta-brief.v1", strength=report["strength"]
        )
    if "challenges" in report:
        detail = report["challenges"]
        result["challenges"] = {k: v for k, v in detail.items() if k != "trials"}
        result["omitted"] += detail["attempted"] - detail["counts"]["both_reject"]
        probes = challenge_examples(report)
        items = (
            chain(probes, items)
            if report["decision"] in ("weakened", "incomplete")
            else chain(items, probes)
        )
    return fit_examples(result, items, budget)


def fit_examples(result, items, budget):
    """Keep the highest priority prefix of whole examples within the wire budget."""
    size = len(review.encode(result))
    require(size <= budget, "budget cannot hold comparison header")
    for item in items:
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


def budget(maximum):
    def parse(value):
        if not re.fullmatch(r"[1-9][0-9]{0,6}", value) or int(value) > maximum:
            raise argparse.ArgumentTypeError(f"expected decimal 1 through {maximum}")
        return int(value)

    return parse


class Once(argparse.Action):
    def __call__(self, parser, namespace, values, option_string=None):
        if getattr(self, "seen", False):
            parser.error(f"repeated option {option_string}")
        self.seen = True
        setattr(namespace, self.dest, True if self.nargs == 0 else values)


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    for name in ("compiler", "before", "after", "scratch"):
        parser.add_argument("--" + name, type=Path, required=True, action=Once)
    parser.add_argument("--function", required=True, action=Once)
    parser.add_argument("--max-cases", type=budget(256), default=16, action=Once)
    parser.add_argument(
        "--strength", type=budget(4), choices=(2, 3, 4), default=2, action=Once
    )
    parser.add_argument(
        "--challenge-results",
        type=budget(challenges.LIMIT),
        action=Once,
        metavar="N",
        help="compare up to N paired result substitutions (1–4096)",
    )
    parser.add_argument("--midpoints", action=Once, nargs=0, default=False)
    parser.add_argument("--strict", action=Once, nargs=0, default=False)
    parser.add_argument("--verify", type=Path, action=Once)
    parser.add_argument(
        "--max-bytes",
        type=budget(review.MAX_REPORT),
        action=Once,
        help="emit a bounded brief with whole examples",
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
            args.challenge_results,
            args.strength,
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
