"""Replay both revisions' contract witnesses on the interpreter, native and Core Wasm."""

import argparse
from collections import Counter
import os
from pathlib import Path
import subprocess
import sys
import tempfile

sys.path.insert(0, str(Path(__file__).resolve().parent))
import boundary_delta as delta  # noqa: E402
import matrix  # noqa: E402
from matrix import regression, require, review  # noqa: E402

SIDES = ("before", "after")
PASS = ("repaired", "preserved")


def agreement(direct, lanes):
    """Match the typed direct call to the i64 entry convention of all lanes."""
    decision = matrix.b.decision(lanes)
    if decision in ("disagreement", "incomplete"):
        return decision
    kind = direct["kind"]
    if kind == "returned":
        value = direct["evidence"]["outcome"]
        expected = {"returned": str(matrix.number(value["type"], value["value"]))}
    elif kind in ("requires", "ensures"):
        expected = {"failure": kind}
    else:
        return "incomplete"
    return "matched" if lanes["interpreter"]["outcome"] == expected else "disagreement"


def verdict(decision, counts, complete):
    if counts["disagreement"]:
        return "disagreement"
    if counts["incomplete"] or not counts["matched"]:
        return "incomplete"
    if decision in PASS and not complete:
        return "incomplete"
    return decision


def pins(compiler, clang, node):
    return dict(
        driver=regression.file_digest(Path(__file__).resolve()),
        direct=delta.pins(compiler),
        backends=matrix.tools(compiler, clang, node),
    )


def audit(
    compiler,
    before,
    after,
    scratch,
    clang,
    node,
    function,
    max_cases=4,
    strength=2,
    midpoints=False,
    challenge_results=None,
):
    require(
        all(p.is_absolute() for p in (compiler, before, after, scratch, clang, node))
        and scratch.is_dir()
        and os.pathsep not in str(scratch.resolve()),
        "absolute paths and a private scratch directory required",
    )
    require(
        type(max_cases) is int and 1 <= max_cases <= matrix.MAX_CASES,
        "invalid backend case budget",
    )
    paths = dict(zip(SIDES, (before, after), strict=True))
    sources = {k: review.read(p, review.MAX_SOURCE) for k, p in paths.items()}
    tools = pins(compiler, clang, node)

    def unchanged():
        require(
            all(
                review.read(p, review.MAX_SOURCE) == sources[k]
                for k, p in paths.items()
            ),
            "provider drift",
        )

    with tempfile.TemporaryDirectory(dir=scratch.resolve()) as directory:
        root = Path(directory)
        # A standalone provider needs an entry for direct graph verification.
        # The zero entry never selects a call. Both plans come from the compiler.
        copies = {}
        for side in SIDES:
            work = root / side
            work.mkdir()
            copies[side] = work / "probe.spx"
            copies[side].write_bytes(matrix.wrap(sources[side], "0"))
        direct = delta.audit(
            compiler,
            copies["before"],
            copies["after"],
            root,
            function,
            max_cases,
            midpoints,
            challenge_results=challenge_results,
            strength=strength,
        )
        require(direct["tools"] == tools["direct"], "comparison tool drift")
        selected = {tuple(row["arguments"]) for row in direct["rows"]}
        targets = {}
        providers = {}
        for side in SIDES:
            target, probes, detail, _ = matrix.prepare(
                compiler,
                copies[side].parent,
                sources[side],
                function,
                tools["backends"]["compiler"],
                max_cases,
                0,
            )
            snapshot = direct[side]
            require(
                snapshot["source"] == detail["snapshot"]
                and snapshot["graph"] == detail["graph"]
                and snapshot["guided"]["revision"] == detail["revision"],
                "provider binding drift",
            )
            targets[side] = target
            exact = detail["mode"] == "complete" and all(
                tuple(args) in selected for _, args in probes
            )
            providers[side] = dict(
                source=review.digest(sources[side]),
                complete=exact,
                total=detail["total"],
            )
        counts = Counter()
        executions = []
        for row in direct["rows"]:
            runs = dict(arguments=row["arguments"])
            for side in SIDES:
                unchanged()
                call = matrix.observe(
                    compiler,
                    copies[side].parent,
                    clang,
                    node,
                    sources[side],
                    targets[side],
                    "candidate",
                    row["arguments"],
                    tools["backends"],
                )
                match = agreement(row[side], call["lanes"])
                counts[match] += 1
                runs[side] = dict(agreement=match, **call)
            executions.append(runs)
    unchanged()
    require(pins(compiler, clang, node) == tools, "backend tool drift")
    return dict(
        schema="semaprax.backend-delta.v1",
        authority="none",
        proof="not_established",
        providers=providers,
        tools=tools,
        strength=strength,
        comparison=direct,
        executions=executions,
        observations={
            key: counts[key] for key in ("matched", "incomplete", "disagreement")
        },
        decision=verdict(
            direct["decision"], counts, all(p["complete"] for p in providers.values())
        ),
    )


def brief(report, wire, budget):
    require(
        type(budget) is int and 1 <= budget <= review.MAX_REPORT, "invalid byte budget"
    )
    comparison = report["comparison"]
    items = []
    for row, runs in zip(comparison["rows"], report["executions"], strict=True):
        require(row["arguments"] == runs["arguments"], "argument drift")
        status = [runs[k]["agreement"] for k in SIDES]
        if status == ["matched", "matched"] and row["change"] == "same_return":
            continue
        item = dict(change=row["change"], arguments=row["arguments"])
        for side in SIDES:
            outcome = row[side]
            obs = runs[side]
            item[side] = dict(direct=delta.example(outcome), agreement=obs["agreement"])
            if obs["agreement"] != "matched":
                item[side]["lanes"] = obs["lanes"]
        if "original_check" in row:
            item["original_check"] = row["original_check"]
        priority = 0 if "disagreement" in status else 1 if "incomplete" in status else 2
        items.append(((priority, delta.ORDER.index(row["change"])), item))
    result = dict(
        schema="semaprax.backend-delta-brief.v1",
        authority="none",
        proof="not_established",
        evidence=review.digest(wire),
        function=comparison["function"],
        strength=report["strength"],
        decision=report["decision"],
        direct_decision=comparison["decision"],
        observations=report["observations"],
        providers=report["providers"],
        cases=comparison["cases"],
        counts=comparison["counts"],
        omitted=len(items),
        examples=[],
    )
    if "challenges" in comparison:
        detail = comparison["challenges"]
        result["challenges"] = {k: v for k, v in detail.items() if k != "trials"}
        # Lane conflicts take precedence over hypothetical substitutions.
        priority = 1 if comparison["decision"] in ("weakened", "incomplete") else 3
        for item in delta.challenge_examples(comparison):
            items.append(((priority, len(delta.ORDER)), item))
            result["omitted"] += 1
    ordered = (item for _, item in sorted(items, key=lambda pair: pair[0]))
    return delta.fit_examples(result, ordered, budget)


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    for name in ("compiler", "before", "after", "scratch", "clang", "node"):
        parser.add_argument("--" + name, type=Path, required=True, action=delta.Once)
    parser.add_argument("--function", required=True, action=delta.Once)
    parser.add_argument(
        "--challenge-results",
        type=delta.budget(delta.challenges.LIMIT),
        action=delta.Once,
    )
    parser.add_argument(
        "--max-cases", type=delta.budget(matrix.MAX_CASES), default=4, action=delta.Once
    )
    parser.add_argument(
        "--strength",
        type=delta.budget(4),
        choices=(2, 3, 4),
        default=2,
        action=delta.Once,
    )
    for flag in ("strict", "midpoints"):
        parser.add_argument("--" + flag, action=delta.Once, nargs=0, default=False)
    parser.add_argument("--verify", type=Path, action=delta.Once)
    parser.add_argument(
        "--max-bytes", type=delta.budget(review.MAX_REPORT), action=delta.Once
    )
    args = parser.parse_args(argv)
    try:
        prior = None
        if args.verify is not None:
            require(args.verify.is_absolute(), "absolute receipt required")
            prior = review.read(args.verify, review.MAX_REPORT)
        report = audit(
            args.compiler,
            args.before,
            args.after,
            args.scratch,
            args.clang,
            args.node,
            args.function,
            args.max_cases,
            args.strength,
            args.midpoints,
            args.challenge_results,
        )
        wire = review.encode(report)
        require(len(wire) <= review.MAX_REPORT, "report limit")
        if prior is not None:
            require(
                prior == wire == review.read(args.verify, review.MAX_REPORT),
                "evidence mismatch",
            )
        sys.stdout.buffer.write(
            wire if args.max_bytes is None else brief(report, wire, args.max_bytes)
        )
        return int(
            report["decision"] == "disagreement"
            or args.strict
            and report["decision"] not in PASS
        )
    except (
        ValueError,
        KeyError,
        TypeError,
        OSError,
        subprocess.TimeoutExpired,
        RecursionError,
    ) as error:
        print(f"backend comparison refused: {error}", file=sys.stderr)
        return 2


if __name__ == "__main__":
    raise SystemExit(main())
