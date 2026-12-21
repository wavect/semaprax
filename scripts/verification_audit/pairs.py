#!/usr/bin/env python3
"""Observe bounded boundary interactions in a checked scalar function."""

import argparse
from itertools import combinations, product
from pathlib import Path
import subprocess
import sys
import tempfile

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import matrix as m  # noqa: E402
import failure_evidence  # noqa: E402
import guided_evidence  # noqa: E402

check, review, regression, require = m.check, m.review, m.regression, m.require


def _key(points):
    return tuple(part for point in points for part in point)


def interactions(row, strength=2):
    return {
        _key(points)
        for size in range(1, min(len(row), strength) + 1)
        for points in combinations(enumerate(row), size)
    }


def plan(axes, limit, midpoints=False, strength=2):
    import heapq

    require(1 <= limit <= 256 and 1 <= len(axes) <= 8, "invalid budget or arity")
    require(type(strength) is int and 2 <= strength <= 4, "invalid strength")
    values = []
    for axis in axes:
        n = axis.size
        if not n:
            return [], set()
        ranks = {0, min(1, n - 1), max(0, n - 2), n - 1}
        if midpoints:
            ranks.add((n - 1) // 2)
        values.append([axis.at(i) for i in sorted(ranks)])
    # Generate only the requested projections. Eight five-point axes have
    # 51,490 obligations through strength four, versus 390,625 full rows.
    obligations = {
        _key(zip(indices, selected, strict=True))
        for size in range(1, min(strength, len(values)) + 1)
        for indices in combinations(range(len(values)), size)
        for selected in product(*(values[i] for i in indices))
    }
    remaining = set(obligations)
    chosen = []

    def priority(index, value):
        axis = values[index]
        # Once the high end has been seen, the other extreme wins
        # over a neighboring rank. The median comes before neighbors.
        extreme = value in (axis[0], axis[-1])
        middle = midpoints and len(axis) % 2 == 1 and value == axis[len(axis) // 2]
        return (int(extreme) * 2 + int(middle), value)

    def seed_score(item):
        points = tuple(zip(item[::2], item[1::2], strict=True))
        return (
            sum(point in remaining for point in points),
            len(points),
            tuple(priority(i, v) for i, v in points),
            item,
        )

    class Seed:
        def __init__(self, item):
            self.item = item
            self.score = seed_score(item)

        def __lt__(self, other):
            return self.score > other.score

    # Scores only decrease as singles are covered. Stale scores are upper
    # bounds, so refresh only heap leaders rather than every remaining seed.
    seeds = [Seed(item) for item in remaining]
    heapq.heapify(seeds)
    while remaining and len(chosen) < limit:
        # Seed the row with an unobserved interaction. Avoid spending
        # a small budget repeating one axis while others vary.
        while True:
            top = heapq.heappop(seeds)
            if top.item not in remaining:
                continue
            current = seed_score(top.item)
            if current != top.score:
                top.score = current
                heapq.heappush(seeds, top)
                continue
            seed = top.item
            break
        assignment = dict(zip(seed[::2], seed[1::2], strict=True))
        for i, axis in enumerate(values):
            if i in assignment:
                continue

            def score(v):
                # Count only obligations completed by this new point. All
                # assigned-only projections have identical cost for each v.
                hits = sum(
                    _key(sorted((*others, (i, v)))) in remaining
                    for n in range(1, strength)
                    for others in combinations(assignment.items(), n)
                )
                return (i, v) in remaining, hits, priority(i, v)

            assignment[i] = max(axis, key=score)
        row = tuple(assignment[i] for i in range(len(values)))
        remaining.difference_update(interactions(row, strength))
        chosen.append(row)
    return chosen, obligations


def prepare(compiler, work, raw, function, binary, budget):
    path = work / "probe.spx"
    path.write_bytes(raw)
    accepted = check.check_output(
        *check.run_command([compiler, "check", path.name, "--json"], work), raw
    )
    require(accepted["status"] == "accepted", "source refused")
    rev = accepted["revision"]
    code, graph, err = check.run_command(
        [compiler, "graph", path.name], work, review.MAX_GRAPH
    )
    require(code == 0 and not err, "graph refused")
    inventory, nodes = check.inventory(graph, raw, binary, rev)
    require(
        inventory["status"] == "complete" and function in nodes,
        "unknown or unsupported function",
    )
    node = nodes[function]
    require(
        node["persistent"] is True
        and not node["effects"]
        and node["ensures_graph"]
        and node["return_type_id"] in ("bool", "i64")
        and 1 <= len(node["params"]) <= 8,
        "expected contracted scalar function with 1 to 8 parameters",
    )
    code, data, err = check.run_command(
        [
            compiler,
            "properties",
            path.name,
            "--guided",
            function,
            "--max-cases",
            str(budget),
            "--strict",
        ],
        work,
        65536,
    )
    require(
        code in (0, 3, 4)
        and not err
        and data.endswith(b"\n")
        and data.count(b"\n") == 1,
        "guided refusal",
    )
    g = review.decode(data, 65536)
    require(
        g["schema"] == "semaprax.property-guided.v1"
        and g["authority"] == "none"
        and g["source_sha256"]
        == regression.framed(b"semaprax.property-tests.source.v1", raw)
        and g["revision"] == rev
        and g["stable_id"] == function
        and g["max_cases"] == budget
        and g["observation"]["outcome"] != "deferred"
        and path.read_bytes() == raw,
        "guided input mismatch",
    )
    axes = [
        m.Axis.read(p, d) for p, d in zip(node["params"], g["domains"], strict=True)
    ]
    guided_evidence.validate(g, code, axes, node, budget)
    return axes, g, nodes, inventory["graph"]


def domains(compiler, work, raw, function, binary, budget):
    return prepare(compiler, work, raw, function, binary, budget)[:2]


def observe(compiler, work, raw, function, guided, nodes, args, remaining):
    path = work / "probe.spx"
    cmd = [compiler, "interpret", path.name, "--function", function, "--failure-site"]
    for value in args:
        cmd += ["--arg", value]
    status, out, err = check.run_command(cmd, work, 65536)
    require(
        len(out) <= remaining
        and status in (0, 1)
        and not err
        and out.endswith(b"\n")
        and out.count(b"\n") == 1
        and path.read_bytes() == raw,
        "interpret refusal, snapshot drift or over budget",
    )
    evidence = review.decode(out, 65536)
    kind = failure_evidence.validate(
        evidence, status, raw, guided["revision"], nodes, function, args
    )
    if evidence["site"] is not None:
        # A graph carries clause identities, but the interpreter owns the
        # exact source spans and the failing frame. Replay the entire site.
        with tempfile.NamedTemporaryFile(dir=work) as receipt:
            receipt.write(out)
            receipt.flush()
            replay = check.run_command(cmd + ["--verify", receipt.name], work, 65536)
            require(
                replay == (status, out, b"") and path.read_bytes() == raw,
                "failure site replay mismatch",
            )
    return dict(
        arguments=args, exit=status, kind=kind, evidence=evidence
    ), remaining - len(out)


def pins(compiler):
    files = {
        "compiler": compiler,
        "driver": Path(__file__).resolve(),
        **{
            mod.__name__: Path(mod.__file__).resolve()
            for mod in (
                failure_evidence,
                guided_evidence,
                check.coverage,
                sys.modules[review.review_clauses.__module__],
                sys.modules[review.review_divisors.__module__],
                m,
                m.b,
                check,
                review,
                regression,
                check.policy,
                check.impact,
                check.run_impacted,
            )
        },
    }

    return {key: regression.file_digest(path) for key, path in files.items()}


def audit(compiler, source, scratch, function, max_cases, midpoints=False, strength=2):
    require(
        all(p.is_absolute() for p in (compiler, source, scratch))
        and scratch.is_dir()
        and 1 <= max_cases <= 256,
        "absolute paths and 1 to 256 cases required",
    )
    raw = review.read(source, review.MAX_SOURCE)
    tools = pins(compiler)
    with tempfile.TemporaryDirectory(dir=scratch) as name:
        work = Path(name)
        axes, guided, nodes, _ = prepare(
            compiler, work, raw, function, tools["compiler"], max_cases
        )
        rows, obligations = plan(axes, max_cases, midpoints, strength)
        observed = set()
        planned = set()
        results = []
        counts = dict(returned=0, requires=0, ensures=0, runtime=0)
        remaining = review.MAX_REPORT
        for row in rows:
            args = [a.render(v) for a, v in zip(axes, row, strict=True)]
            result, remaining = observe(
                compiler, work, raw, function, guided, nodes, args, remaining
            )
            hits = interactions(row, strength)
            planned |= hits
            if result["kind"] == "returned":
                observed |= hits
            counts[result["kind"]] += 1
            results.append(result)
    require(
        raw == review.read(source, review.MAX_SOURCE) and pins(compiler) == tools,
        "source or tool drift",
    )
    uncovered = sorted(obligations - observed)
    if guided["observation"]["outcome"] == "counterexample" or counts["ensures"]:
        decision = "counterexample"
    elif guided["first_runtime"] is not None or counts["runtime"]:
        decision = "runtime"
    elif not obligations or uncovered or counts["requires"]:
        decision = "incomplete"
    else:
        decision = "covered"
    result = dict(
        schema="semaprax.boundary-pairs.v1"
        if strength == 2
        else "semaprax.boundary-interactions.v1",
        authority="none",
        source=review.digest(raw),
        tools=tools,
        function=function,
        max_cases=max_cases,
        midpoints=midpoints,
        guided=guided,
        obligations=len(obligations),
        planned=len(planned),
        covered=len(observed),
        uncovered=uncovered,
        counts=counts,
        rows=results,
        decision=decision,
    )
    if strength > 2:
        result["strength"] = strength
        result["levels"] = [
            dict(
                size=n,
                obligations=sum(len(t) == 2 * n for t in obligations),
                planned=sum(len(t) == 2 * n for t in planned),
                covered=sum(len(t) == 2 * n for t in observed),
            )
            for n in range(1, min(strength, len(axes)) + 1)
        ]
    return result


def main(argv=None):
    p = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    for key in ("compiler", "source", "scratch"):
        p.add_argument("--" + key, type=Path, required=True)
    p.add_argument("--function", required=True)
    p.add_argument("--max-cases", type=int, default=16)
    p.add_argument("--midpoints", action="store_true")
    p.add_argument("--strength", type=int, choices=(2, 3, 4), default=2)
    p.add_argument("--strict", action="store_true")
    p.add_argument("--brief", action="store_true")
    p.add_argument("--verify", type=Path)
    a = p.parse_args(argv)
    try:
        prior = review.read(a.verify, review.MAX_REPORT) if a.verify else None
        result = audit(
            a.compiler,
            a.source,
            a.scratch,
            a.function,
            a.max_cases,
            a.midpoints,
            a.strength,
        )
        raw = review.encode(result)
        require(len(raw) <= review.MAX_REPORT, "report limit")
        if a.verify:
            require(
                a.verify.is_absolute()
                and prior == raw == review.read(a.verify, review.MAX_REPORT),
                "evidence mismatch",
            )
        if a.brief:
            raw = review.encode(
                dict(
                    schema="semaprax.boundary-pairs-brief.v1"
                    if a.strength == 2
                    else "semaprax.boundary-interactions-brief.v1",
                    **(
                        {}
                        if a.strength == 2
                        else {"strength": a.strength, "levels": result["levels"]}
                    ),
                    authority="none",
                    evidence=review.digest(raw),
                    decision=result["decision"],
                    obligations=result["obligations"],
                    covered=result["covered"],
                    cases=len(result["rows"]),
                    planned=result["planned"],
                    counts=result["counts"],
                    midpoints=a.midpoints,
                    guided=result["guided"]["observation"]["outcome"],
                    first_failure=next(
                        (
                            r["arguments"]
                            for r in result["rows"]
                            if r["kind"] in ("runtime", "ensures")
                        ),
                        None,
                    ),
                    guided_witness=result["guided"]["observation"].get("original")
                    or result["guided"]["first_runtime"],
                )
            )
        sys.stdout.buffer.write(raw)
        return int(a.strict and result["decision"] != "covered")
    except (
        ValueError,
        KeyError,
        TypeError,
        OSError,
        subprocess.TimeoutExpired,
        RecursionError,
    ) as error:
        print(f"boundary pairs refused: {error}", file=sys.stderr)
        return 2


if __name__ == "__main__":
    raise SystemExit(main())
