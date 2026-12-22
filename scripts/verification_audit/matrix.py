#!/usr/bin/env python3
"""Compare guided scalar calls on the interpreter, native executable and Core Wasm."""

import argparse
from dataclasses import dataclass
import math
import os
from pathlib import Path
import re
import subprocess
import sys
import tempfile

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import backends as b  # noqa: E402
import guided_evidence  # noqa: E402
import interaction_plan  # noqa: E402
from backends import check, regression, require, review  # noqa: E402

MAX_CASES = 16
MAX_CONTROLS = 8
MAX_PARAMS = 8
LOW, HIGH = -(2**63), 2**63 - 1


def number(kind, value):
    if kind == "bool":
        require(value in ("false", "true"), "invalid bool")
        return int(value == "true")
    require(kind == "i64", "unsupported scalar")
    return int(b.scalar(value)["returned"])


@dataclass(frozen=True)
class Axis:
    name: str
    kind: str
    low: int
    high: int
    holes: tuple

    @classmethod
    def read(cls, param, data):
        kind = param["type_id"]
        require(
            kind in ("i64", "bool")
            and data["type"] == kind
            and param["name"] == data["parameter"]
            and param["ownership_mode"] == "value"
            and type(data["excluded"]) is list,
            "parameter mismatch",
        )
        excluded = tuple(number(kind, value) for value in data["excluded"])
        require(tuple(sorted(set(excluded))) == excluded, "noncanonical exclusions")
        if data["size"] == "0":
            require(data["min"] is None and data["max"] is None, "invalid empty domain")
            return cls(param["name"], kind, 0, -1, ())
        lo, hi = (number(kind, data[k]) for k in ("min", "max"))
        # Guided extrema already skip holes at either endpoint.
        require(
            lo <= hi and lo not in excluded and hi not in excluded, "invalid extrema"
        )
        axis = cls(param["name"], kind, lo, hi, excluded)
        require(str(axis.size) == data["size"], "domain size drift")
        return axis

    @property
    def size(self):
        return (
            self.high
            - self.low
            + 1
            - sum(self.low < value < self.high for value in self.holes)
        )

    def accepts(self, value):
        return self.low <= value <= self.high and value not in self.holes

    def at(self, rank):
        require(0 <= rank < self.size, "invalid coordinate")
        x = self.low + rank
        for hole in self.holes:
            if self.low < hole <= x:
                x += 1
        return x

    def outside(self):
        low, high = (0, 1) if self.kind == "bool" else (LOW, HIGH)
        yield from self.holes
        if self.low > low:
            yield self.low - 1
        if self.high < high:
            yield self.high + 1

    def render(self, value):
        return str(value) if self.kind == "i64" else ("true" if value else "false")


def plan(axes, observation, limit, controls):
    """Cover small products exactly. Never materialize an unbounded interval."""
    total = math.prod(axis.size for axis in axes)
    if not total:
        require(observation["outcome"] == "empty_domain", "empty domain drift")
        return "empty", [], None
    samples = []
    witness = None
    if observation["outcome"] == "counterexample":
        arguments = observation["reduced"]["arguments"]
        require(
            type(arguments) is list and len(arguments) == len(axes), "witness arity"
        )
        values = []
        for axis, arg in zip(axes, arguments, strict=True):
            value = number(axis.kind, arg["value"])
            require(
                arg["name"] == axis.name and axis.accepts(value),
                "witness outside domain",
            )
            values.append(value)
        witness = tuple(values)
        samples.append(witness)
    elif observation["outcome"] != "no_counterexample_observed":
        raise ValueError("unsupported guided observation")

    def add(values):
        if len(samples) < limit and values not in samples:
            samples.append(values)

    first = tuple(a.low for a in axes)
    if total > limit:
        add(first)
        add(tuple(a.high for a in axes))
        for index, axis in enumerate(axes):
            add(first[:index] + (axis.high,) + first[index + 1 :])
        add(tuple(a.at(a.size // 2) for a in axes))
    for ordinal in range(min(limit, total)):
        row = []
        for axis in reversed(axes):
            ordinal, rank = divmod(ordinal, axis.size)
            row.append(axis.at(rank))
        add(tuple(reversed(row)))

    def render(values):
        return [a.render(v) for a, v in zip(axes, values, strict=True)]

    probes = [("candidate", render(s)) for s in samples]
    negative = []
    for index, axis in enumerate(axes):
        for value in axis.outside():
            if len(negative) >= controls:
                break
            row = first[:index] + (value,) + first[index + 1 :]
            if row not in negative:
                negative.append(row)
    probes.extend(("control", render(row)) for row in negative)
    return (
        "complete" if total <= limit else "sampled",
        probes,
        render(witness) if witness is not None else None,
    )


def wrap(source, expression):
    # The audit needs a contracted i64 entry. The wrapper's reflexive clause
    # cannot reject a returned value. Only the provider supplies tested clauses.
    return (
        source
        + (
            '\n@id("app.main")\nfn main() -> i64\n'
            "    ensures result == result\n{\n    " + expression + "\n}\n"
        ).encode()
    )


def call(node, arguments):
    terms = [
        "(-9223372036854775807 - 1)" if arg == str(LOW) else arg for arg in arguments
    ]
    expr = node["name"] + "(" + ", ".join(terms) + ")"
    return (
        expr if node["return_type_id"] == "i64" else f"if {expr} {{ 1 }} else {{ 0 }}"
    )


def prepare(compiler, work, source, function, binary, limit, controls):
    snapshot = wrap(source, "0")
    require(len(snapshot) <= review.MAX_SOURCE, "source too large")
    path = work / "probe.spx"
    path.write_bytes(snapshot)
    accepted = check.check_output(
        *check.run_command([compiler, "check", path.name, "--json"], work), snapshot
    )
    require(accepted["status"] == "accepted", "provider failed check")
    revision = accepted["revision"]
    rc, graph, err = check.run_command(
        [compiler, "graph", path.name], work, review.MAX_GRAPH
    )
    require(rc == 0 and not err, "provider graph refused")
    inventory, nodes = check.inventory(graph, snapshot, binary, revision)
    require(
        inventory["status"] == "complete"
        and function != b.ENTRY
        and function in nodes
        and all(b.ENTRY not in n["calls"] for n in nodes.values()),
        "expected a standalone provider without an entry",
    )
    node = nodes[function]
    require(
        node["persistent"] is True
        and not node["effects"]
        and re.fullmatch(r"[a-zA-Z_][a-zA-Z_0-9]*", node["name"])
        and node["return_type_id"] in ("bool", "i64")
        and len(node["params"]) <= MAX_PARAMS
        and node["ensures_graph"],
        "expected a persistent contracted scalar provider",
    )
    code, raw, err = check.run_command(
        [
            compiler,
            "properties",
            path.name,
            "--guided",
            function,
            "--max-cases",
            str(limit),
            "--strict",
        ],
        work,
        65536,
    )
    require(
        code in (0, 3, 4) and not err and raw.endswith(b"\n") and raw.count(b"\n") == 1,
        "guided search refused",
    )
    data = review.decode(raw, 65536)
    require(
        data["schema"] == "semaprax.property-guided.v1"
        and data["authority"] == "none"
        and data["source_sha256"]
        == regression.framed(b"semaprax.property-tests.source.v1", snapshot)
        and data["revision"] == revision
        and data["stable_id"] == function
        and data["max_cases"] == limit
        and type(data["domains"]) is list
        and path.read_bytes() == snapshot,
        "guided binding drift",
    )
    axes = [
        Axis.read(p, d) for p, d in zip(node["params"], data["domains"], strict=True)
    ]
    guided_evidence.validate(data, code, axes, node, limit)
    product = math.prod(axis.size for axis in axes)
    mode, probes, witness = plan(axes, data["observation"], limit, controls)
    require(
        data["total"] == (str(product) if product < 2**128 else None)
        and data["mode"]
        == {"empty": "empty", "complete": "product", "sampled": "sample"}[mode]
        and (witness is not None) == (code == 3),
        "guided coverage drift",
    )
    detail = dict(
        snapshot=review.digest(snapshot),
        graph=inventory["graph"],
        revision=revision,
        guided=review.digest(raw),
        guided_exit=code,
        total=data["total"],
        result_type=node["return_type_id"],
        witness=witness,
        mode=mode,
    )
    return node, probes, detail, axes


def select_interactions(axes, probes, detail, limit, strength):
    if not axes or detail["mode"] == "empty":
        return probes, set()
    boundary, goals = interaction_plan.plan(axes, limit, False, strength)
    if detail["mode"] == "complete":
        return probes, goals
    # Keep a compiler counterexample first. Fill any spare slots after the
    # boundary plan with ordinary candidates, preserving order and uniqueness.
    candidates = {}
    if detail["witness"] is not None:
        candidates[tuple(detail["witness"])] = None
    for row in boundary:
        candidates[tuple(a.render(v) for a, v in zip(axes, row, strict=True))] = None
    for kind, args in probes:
        if kind == "candidate":
            candidates[tuple(args)] = None
    selected = [("candidate", list(args)) for args in list(candidates)[:limit]]
    return selected + [p for p in probes if p[0] == "control"], goals


def coverage(axes, rows, goals, strength):
    planned, covered = set(), set()
    failure = None
    for row in rows:
        if row["kind"] != "candidate":
            continue
        args = row["arguments"]
        values = tuple(number(a.kind, v) for a, v in zip(axes, args, strict=True))
        hits = goals & interaction_plan.interactions(values, strength)
        planned.update(hits)
        decision = b.decision(row["lanes"])
        if decision == "agreed_return":
            covered.update(hits)
        elif decision == "agreed_failure" and failure is None:
            failure = dict(
                arguments=args, outcome=row["lanes"]["interpreter"]["outcome"]
            )
    levels = []
    for size in range(1, min(len(axes), strength) + 1):
        level = {key for key in goals if len(key) == size * 2}
        levels.append(
            dict(
                size=size,
                obligations=len(level),
                planned=len(level & planned),
                covered=len(level & covered),
            )
        )
    return dict(strength=strength, levels=levels, first_failure=failure)


def tools(compiler, clang, node):
    files = {
        "compiler": compiler,
        "runner": b.RUNNER,
        "audit": Path(b.__file__).resolve(),
        **{
            m.__name__: Path(m.__file__).resolve()
            for m in (
                check,
                review,
                regression,
                check.policy,
                check.impact,
                check.run_impacted,
            )
        },
    }
    for key, path in (("native", clang), ("wasm", node)):
        if path.is_file() and os.access(path, os.X_OK):
            files[key] = path
    return {key: regression.file_digest(path) for key, path in files.items()}


def observe(compiler, work, clang, node, source, target, kind, arguments, pins):
    script = wrap(source, call(target, arguments))
    path = work / "call.spx"
    path.write_bytes(script)
    report = b.audit(compiler, path, work, clang, node)
    require(
        report["source"] == review.digest(script)
        and report["entry"] == b.ENTRY
        and report["tools"] == pins
        and path.read_bytes() == script,
        "call binding drift",
    )
    # backends.audit checks artifact bytes across execution. Native binaries
    # can have different build IDs, so replay binds the semantic observation.
    lanes = {}
    for key in b.LANES:
        lane = report["lanes"][key]
        current = {"status": lane["status"]}
        if current["status"] == "observed":
            current["outcome"] = lane["outcome"]
        lanes[key] = current
    return dict(
        kind=kind,
        arguments=arguments,
        source=report["source"],
        graph=report["graph"],
        revision=report["revision"],
        lanes=lanes,
        decision=b.decision(lanes),
    )


def decide(rows, detail):
    if not rows:
        return "empty_domain"
    if any(row["decision"] == "disagreement" for row in rows):
        return "disagreement"
    if any(row["decision"] == "incomplete" for row in rows):
        return "incomplete"
    outcomes = [r["lanes"]["interpreter"]["outcome"] for r in rows]
    if any(
        row["kind"] == "control" and result != b.contract(1)
        for row, result in zip(rows, outcomes, strict=True)
    ):
        return "disagreement"
    if detail["witness"] is not None and outcomes[0] != b.contract(2):
        return "disagreement"
    if any(
        row["kind"] == "candidate" and "failure" in result
        for row, result in zip(rows, outcomes, strict=True)
    ):
        return "agreed_failure"
    if detail["guided_exit"] != 0 or detail["mode"] != "complete":
        return "incomplete"
    return "agreed_return"


def audit(
    compiler,
    source,
    scratch,
    clang,
    node,
    function,
    max_cases=8,
    max_controls=4,
    strength=None,
):
    require(
        strength is None or (type(strength) is int and 2 <= strength <= 4),
        "invalid strength",
    )
    require(
        all(p.is_absolute() for p in (compiler, source, scratch, clang, node))
        and scratch.is_dir()
        and os.pathsep not in str(scratch.resolve()),
        "absolute tools, provider and scratch directory required",
    )
    require(
        type(max_cases) is int
        and 1 <= max_cases <= MAX_CASES
        and type(max_controls) is int
        and 0 <= max_controls <= MAX_CONTROLS
        and type(function) is str
        and 0 < len(function.encode()) <= 1024,
        "invalid selector or budget",
    )
    raw = review.read(source, review.MAX_SOURCE)
    pins = tools(compiler, clang, node)
    driver = regression.file_digest(Path(__file__).resolve())
    guided_validator = regression.file_digest(Path(guided_evidence.__file__).resolve())
    planner = Path(interaction_plan.__file__).resolve()
    extra_tools = (
        {}
        if strength is None
        else {"interaction_plan": regression.file_digest(planner)}
    )
    extra = {}
    with tempfile.TemporaryDirectory(dir=scratch.resolve()) as directory:
        work = Path(directory)
        target, probes, detail, axes = prepare(
            compiler, work, raw, function, pins["compiler"], max_cases, max_controls
        )
        if strength is not None:
            probes, goals = select_interactions(
                axes, probes, detail, max_cases, strength
            )
        rows = []
        for kind, args in probes:
            require(review.read(source, review.MAX_SOURCE) == raw, "source drift")
            rows.append(
                observe(compiler, work, clang, node, raw, target, kind, args, pins)
            )
        if strength is not None:
            extra = coverage(axes, rows, goals, strength)
            require(
                extra_tools["interaction_plan"] == regression.file_digest(planner),
                "planner drift",
            )
    require(
        raw == review.read(source, review.MAX_SOURCE)
        and pins == tools(compiler, clang, node)
        and driver == regression.file_digest(Path(__file__).resolve())
        and guided_validator
        == regression.file_digest(Path(guided_evidence.__file__).resolve()),
        "source or tool drift",
    )
    return dict(
        schema="semaprax.backend-interactions.v1"
        if extra
        else "semaprax.backend-matrix.v1",
        authority="none",
        tools=pins
        | {"matrix": driver, "guided_evidence": guided_validator}
        | extra_tools,
        **extra,
        source=review.digest(raw),
        function=function,
        max_cases=max_cases,
        max_controls=max_controls,
        **detail,
        rows=rows,
        decision=decide(rows, detail),
    )


def brief(report, raw):
    result = dict(
        schema="semaprax.backend-matrix-brief.v1",
        authority="none",
        function=report["function"],
        evidence=review.digest(raw),
        decision=report["decision"],
        mode=report["mode"],
        candidates=sum(row["kind"] == "candidate" for row in report["rows"]),
        controls=sum(row["kind"] == "control" for row in report["rows"]),
        witness=report["witness"],
    )
    if "strength" in report:
        result.update(
            schema="semaprax.backend-interactions-brief.v1",
            interaction_plan=report["tools"]["interaction_plan"],
            **{k: report[k] for k in ("strength", "levels", "first_failure")},
        )
    return result


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    for name in ("compiler", "source", "scratch", "clang", "node"):
        parser.add_argument("--" + name, type=Path, required=True)
    parser.add_argument("--function", required=True)
    parser.add_argument("--max-cases", type=int, default=8)
    parser.add_argument("--max-controls", type=int, default=4)
    parser.add_argument("--strength", type=int, choices=(2, 3, 4))
    parser.add_argument("--strict", action="store_true")
    parser.add_argument("--brief", action="store_true")
    parser.add_argument("--verify", type=Path)
    args = parser.parse_args(argv)
    try:
        prior = None
        if args.verify is not None:
            require(args.verify.is_absolute(), "absolute evidence path required")
            prior = review.read(args.verify, review.MAX_REPORT)
        report = audit(
            args.compiler,
            args.source,
            args.scratch,
            args.clang,
            args.node,
            args.function,
            args.max_cases,
            args.max_controls,
            args.strength,
        )
        raw = review.encode(report)
        require(len(raw) <= review.MAX_REPORT, "report limit")
        if prior is not None:
            require(
                prior == raw == review.read(args.verify, review.MAX_REPORT),
                "evidence mismatch",
            )
        sys.stdout.buffer.write(
            review.encode(brief(report, raw)) if args.brief else raw
        )
        return int(
            report["decision"] == "disagreement"
            or args.strict
            and report["decision"] != "agreed_return"
        )
    except (
        ValueError,
        KeyError,
        TypeError,
        OSError,
        subprocess.TimeoutExpired,
        RecursionError,
    ) as error:
        print(f"backend matrix refused: {error}", file=sys.stderr)
        return 2


if __name__ == "__main__":
    raise SystemExit(main())
