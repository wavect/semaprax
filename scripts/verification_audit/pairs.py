#!/usr/bin/env python3
"""Observe bounded boundary interactions in a checked scalar function."""

import argparse
from pathlib import Path
import subprocess
import sys
import tempfile

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import matrix as m  # noqa: E402

check, review, regression, require = m.check, m.review, m.regression, m.require


def interactions(row):
    return set(enumerate(row)) | {
        (i, row[i], j, row[j]) for i in range(len(row)) for j in range(i + 1, len(row))
    }


def plan(axes, limit, midpoints=False):
    require(1 <= limit <= 256 and 1 <= len(axes) <= 8, "invalid budget or arity")
    values = []
    for axis in axes:
        n = axis.size
        if not n:
            return [], set()
        ranks = {0, min(1, n - 1), max(0, n - 2), n - 1}
        if midpoints:
            ranks.add((n - 1) // 2)
        values.append([axis.at(i) for i in sorted(ranks)])
    singles = {(i, x) for i, axis in enumerate(values) for x in axis}
    obligations = singles | {
        (i, x, j, y) for i, x in singles for j, y in singles if i < j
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

    while remaining and len(chosen) < limit:
        # Seed the row with an unobserved interaction. Avoid spending
        # a small budget repeating one axis while others vary.
        seed = max(remaining, key=seed_score)
        assignment = dict(zip(seed[::2], seed[1::2], strict=True))
        for i, axis in enumerate(values):
            if i in assignment:
                continue

            def score(v):
                hits = 0
                for j, y in assignment.items():
                    pair = (i, v, j, y) if i < j else (j, y, i, v)
                    hits += pair in remaining
                return (i, v) in remaining, hits, priority(i, v)

            assignment[i] = max(axis, key=score)
        row = tuple(assignment[i] for i in range(len(values)))
        remaining -= interactions(row)
        chosen.append(row)
    return chosen, obligations


def domains(compiler, work, raw, function, binary, budget):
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
    require(code in (0, 3, 4) and not err and data.endswith(b"\n"), "guided refusal")
    g = check.parse_json(data.decode())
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
    return axes, g


def audit(compiler, source, scratch, function, max_cases, midpoints=False):
    require(
        all(p.is_absolute() for p in (compiler, source, scratch))
        and scratch.is_dir()
        and 1 <= max_cases <= 256,
        "absolute paths and 1 to 256 cases required",
    )
    raw = review.read(source, review.MAX_SOURCE)
    files = {
        "compiler": compiler,
        "driver": Path(__file__).resolve(),
        **{
            mod.__name__: Path(mod.__file__).resolve()
            for mod in (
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

    def pins():
        return {key: regression.file_digest(path) for key, path in files.items()}

    tools = pins()
    with tempfile.TemporaryDirectory(dir=scratch) as name:
        work = Path(name)
        axes, guided = domains(
            compiler, work, raw, function, tools["compiler"], max_cases
        )
        rows, obligations = plan(axes, max_cases, midpoints)
        observed = set()
        planned = set()
        results = []
        bound = regression.framed(b"semaprax.interpret.source.v1", raw)
        path = work / "probe.spx"
        counts = dict(returned=0, requires=0, ensures=0, runtime=0)
        remaining = review.MAX_REPORT
        for row in rows:
            args = [a.render(v) for a, v in zip(axes, row, strict=True)]
            cmd = [
                compiler,
                "interpret",
                path.name,
                "--function",
                function,
                "--failure-site",
            ]
            for value in args:
                cmd += ["--arg", value]
            status, out, err = check.run_command(cmd, work, 65536)
            remaining -= len(out)
            require(
                remaining >= 0 and status in (0, 1) and not err and out.endswith(b"\n"),
                "interpret refusal or over budget",
            )
            evidence = check.parse_json(out.decode())
            expected = [
                dict(name=a.name, type=a.kind, value=v)
                for a, v in zip(axes, args, strict=True)
            ]
            require(
                evidence["schema"] == "semaprax.failure-site.v1"
                and evidence["function"] == function
                and evidence["arguments"] == expected
                and evidence["source"] == bound
                and evidence["revision"] == guided["revision"]
                and evidence["authority"] == "none"
                and path.read_bytes() == raw,
                "interpret binding",
            )
            returned = evidence["outcome"]["kind"] == "returned"
            require(returned == (status == 0), "exit mismatch")
            planned |= interactions(row)
            site = evidence["site"]
            if returned:
                observed |= interactions(row)
                kind = "returned"
            elif site and site["phase"] == "ensures":
                kind = "ensures"
            elif site and site["phase"] == "requires" and site["function"] == function:
                kind = "requires"
            else:
                kind = "runtime"
            counts[kind] += 1
            results.append(
                dict(arguments=args, exit=status, kind=kind, evidence=evidence)
            )
    require(
        raw == review.read(source, review.MAX_SOURCE) and pins() == tools,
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
    return dict(
        schema="semaprax.boundary-pairs.v1",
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


def main(argv=None):
    p = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    for key in ("compiler", "source", "scratch"):
        p.add_argument("--" + key, type=Path, required=True)
    p.add_argument("--function", required=True)
    p.add_argument("--max-cases", type=int, default=16)
    p.add_argument("--midpoints", action="store_true")
    p.add_argument("--strict", action="store_true")
    p.add_argument("--brief", action="store_true")
    p.add_argument("--verify", type=Path)
    a = p.parse_args(argv)
    try:
        prior = review.read(a.verify, review.MAX_REPORT) if a.verify else None
        result = audit(
            a.compiler, a.source, a.scratch, a.function, a.max_cases, a.midpoints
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
                    schema="semaprax.boundary-pairs-brief.v1",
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
