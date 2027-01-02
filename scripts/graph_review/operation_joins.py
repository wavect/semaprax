"""Exercise symbolic aggregate choices on both concrete paths of checked source."""

import argparse
from dataclasses import dataclass, replace
import hashlib
from pathlib import Path
import sys

sys.path.insert(0, str(Path(__file__).resolve().parent))
import z3  # noqa: E402

import operation_backends as backends  # noqa: E402
import operation_coverage as ops  # noqa: E402
import operation_data as data  # noqa: E402
import operation_tuples as tuples  # noqa: E402
import record_contracts as records  # noqa: E402
import record_results as results  # noqa: E402
import regression  # noqa: E402
import review  # noqa: E402

PINS = {
    "record_contracts.py": tuples.PINS["record_contracts.py"],
    "record_results.py": "9f416ee8ce88d9d2857437ea510a6f74ea83cc8c3395109fa3d7b729e35bb207",
}
REPRESENTATIVES = {
    "tuple-i64-yes",
    "tuple-char-no",
    "tuple-f32-yes",
    "tuple-u8-no",
    "option-bool-yes",
    "option-i64-no",
    "record-bind-yes",
    "tuple-fault-no",
}


@dataclass(frozen=True)
class Case(data.Case):
    choose: bool = False
    expected: int | None = None

    def render(self):
        name = self.name.replace("-", "_")
        prefix, body = "", self.body
        if self.key.startswith("record-"):
            label = f"Point_{name}"
            prefix = (
                f'@id("{self.target}.point") record {label} {{ '
                f'@id("{self.target}.point.x") x: i64, '
                f'@id("{self.target}.point.y") y: i64, '
                f'@id("{self.target}.point.b") b: bool, }}\n'
            )
            body = body.replace("Point", label)
        return (
            prefix
            + f'@id("{self.target}") fn probe_{name}(take: bool) -> i64 {{ {body} }}\n'
            + f'@id("{self.case}") fn case_{name}() -> i64 {{ probe_{name}({str(self.choose).lower()}) }}\n'
        )


def fixtures():
    for ty in records.TUPLE_SCALARS:
        a, b = {"char": (0xE9, 0x1F980), "bool": (False, True)}.get(ty, (6, 3))
        left, right = tuples.literal(ty, a), tuples.literal(ty, b)
        yield (
            "tuple-" + ty,
            f"let r = if take {{ ({left}, 31) }} else {{ ({right}, 17) }}; "
            f"if r.0 == {left} {{ r.1 }} else {{ if r.0 == {right} {{ 0 - r.1 }} else {{ 0 }} }}",
            31,
            -17,
        )
    yield (
        "tuple-fault",
        "let high = 9223372036854775807; let r = if take { (7, 9) } else { (high + 1, 0) }; r.0",
        7,
        None,
    )
    for ty, value, observe in (
        ("bool", "false", "if v { 1 } else { 2 }"),
        ("i64", "-91", "v"),
        ("string", '"é"', 'if v == "é" { string_len(v) } else { 0 }'),
    ):
        yield (
            "option-" + ty,
            f"let r: Option<{ty}> = if take {{ Some({value}) }} else {{ None }}; "
            f"match r {{ Some(v) => {observe}, None => 37, }}",
            -91 if ty == "i64" else 2,
            37,
        )
    yield (
        "option-payload",
        "let r: Option<i64> = if take { Some(12) } else { Some(23) }; "
        "match r { None => 0, Some(v) => v, }",
        12,
        23,
    )
    yield (
        "option-fault",
        "let high = 9223372036854775807; let r: Option<i64> = if take { Some(2) } else { None }; "
        "match r { Some(v) => v, None => high + 1, }",
        2,
        None,
    )
    yield (
        "text-bytes",
        'let r = if take { "é" } else { "zz" }; if r == "é" { 1 } else { if r == "zz" { 2 } else { 0 } }',
        1,
        2,
    )
    for name, observe in (
        ("bind", "match r { Point { x, y, b } => if b { x - y } else { y - x }, }"),
        ("project", "if r.b { r.x - r.y } else { r.y - r.x }"),
    ):
        yield (
            "record-" + name,
            "let r = Point { x: 7, y: 3, b: take }; " + observe,
            4,
            -4,
        )


def cases():
    for key, body, left, right in fixtures():
        for take, suffix, expected in ((True, "-yes", left), (False, "-no", right)):
            yield Case(
                key + suffix,
                key,
                body,
                failure=expected is None,
                choose=take,
                expected=expected,
            )


CASES = tuple(cases())


def check(rows=CASES):
    problems = []
    for name, digest in PINS.items():
        if (
            hashlib.sha256(Path(__file__).with_name(name).read_bytes()).hexdigest()
            != digest
        ):
            problems.append(f"review changed encoder {name}")
    required = (
        {"tuple-" + ty for ty in records.TUPLE_SCALARS}
        | {"option-" + ty for ty in results.OPTION.values()}
        | {
            "tuple-fault",
            "option-fault",
            "option-payload",
            "text-bytes",
            "record-bind",
            "record-project",
        }
    )
    if len({r.name for r in rows}) != len(rows):
        problems.append("duplicate case name")
    for key in sorted(required):
        if sorted(r.choose for r in rows if r.key == key) != [False, True]:
            problems.append("expected both paths " + key)
    for key in sorted({r.key for r in rows} - required):
        problems.append("stale row " + key)
    return dict(supported=sorted(required), problems=problems)


def predict(row, nodes):
    root = nodes[row.target]
    call = nodes[row.case]["body"]["tail"]
    regression.require(
        call["kind"] == "call"
        and call["callee"] == row.target
        and len(call["args"]) == 1
        and call["args"][0]["kind"] == "bool"
        and call["args"][0]["value"] is row.choose,
        "checked choice drift",
    )
    lower = records.Lower(nodes, root)
    if row.key in ("text-bytes", "option-string"):
        lower.text_choices = ("", "é", "zz")
    selector = z3.FreshBool()
    env = {}
    records.bind(env, root["params"][0], records.Term("bool", selector))
    # Bind only after lowering. Substituting a literal first would skip the
    # tuple merge entirely and conceal mistakes in the inactive path guards.
    term, faults = lower.segment(root["body"], env, "body")
    regression.require(term.kind == "i64", "invalid observation")
    solver = z3.Solver()
    solver.set(timeout=ops.SOLVER_TIMEOUT_MS, random_seed=0)
    solver.add(selector == row.choose)
    state = solver.check()
    if state == z3.unknown:
        why = solver.reason_unknown()
        raise ops.Inconclusive("timeout" if "timeout" in why else "unknown", why)
    regression.require(state == z3.sat, "inconsistent choice")
    evaluate = solver.model().eval
    for guard, fault in faults:
        active = evaluate(guard)
        regression.require(
            z3.is_true(active) or z3.is_false(active), "unresolved guard"
        )
        if z3.is_true(active):
            regression.require(fault.overflow is not None, "unexpected fault")
            return backends.failed("semaprax.arithmetic.v1", fault.overflow)
    value = evaluate(term.value)
    regression.require(z3.is_int_value(value), "unresolved observation")
    return dict(kind="returned", value=value.as_long())


def compact(row):
    """One trusted smaller payload per branch, keeping the symbolic selector."""
    key = row.key
    if key == "tuple-fault":
        body = row.body.replace("(7, 9)", "(1, 0)")
        yes, no = 1, None
    elif key.startswith("tuple-"):
        body = row.body.replace(", 31)", ", 1)").replace(", 17)", ", 2)")
        yes, no = 1, -2
    elif key == "option-payload":
        body = row.body.replace("Some(12)", "Some(0)").replace("Some(23)", "Some(1)")
        yes, no = 0, 1
    elif key == "option-fault":
        body = row.body.replace("Some(2)", "Some(0)")
        yes, no = 0, None
    elif key.startswith("option-"):
        body = row.body.replace("None => 37", "None => 0")
        yes, no = {"option-bool": 2, "option-string": 2, "option-i64": -1}[key], 0
        if key == "option-i64":
            body = body.replace("Some(-91)", "Some(-1)")
    elif key == "text-bytes":
        body = row.body.replace('"zz"', '""')
        yes, no = 1, 2
    else:
        regression.require(key in ("record-bind", "record-project"), "unknown join")
        body = row.body.replace("x: 7, y: 3", "x: 1, y: 0")
        yes, no = 1, -1
    regression.require(body != row.body, "compact join fixture drift")
    return replace(row, body=body, expected=yes if row.choose else no)


def settle(row, record):
    expected = (
        backends.returned(str(row.expected))
        if not row.failure
        else backends.failed("semaprax.arithmetic.v1", 1)
    )
    if record["status"] == "agreed" and record["actual"] != expected:
        record.update(
            status="disagreement", detail="independent fixture expectation failed"
        )
    return record


def probe(checker, row, target, predictor):
    found = data.probe(checker, row, target, predictor)
    if found["target"] != target:
        return dict(found, status="unsupported", detail="target was not reached")
    return settle(row, found)


def reduce_case(checker, row, original, predictor):
    candidate = compact(row)
    trial = probe(checker, candidate, original["target"], predictor)
    accepted = (
        trial["status"] == "disagreement"
        and data.category(trial) == data.category(original)
        and trial.get("detail") == original.get("detail")
    )
    chosen = candidate if accepted else row
    return dict(
        compact=accepted,
        probe_status=trial["status"],
        source=data.module([chosen]).decode(),
    )


def replay(checker, report, predictor=predict):
    regression.require(
        type(report) is dict
        and report.get("schema") == "semaprax.operation-joins.v1"
        and type(report.get("rows")) is list,
        "expected a join report",
    )
    trusted = {row.name: row for row in CASES}
    verified = {}
    for item in report["rows"]:
        if item["status"] != "disagreement":
            continue
        row, target = trusted[item["name"]], item["target"]
        regression.require(
            target == "interpreter" or target in checker.hosts, "missing replay host"
        )
        reduction = item["reduction"]
        regression.require(type(reduction["compact"]) is bool, "invalid reduction")
        chosen = compact(row) if reduction["compact"] else row
        regression.require(
            (row.name, target) not in verified
            and data.module([chosen]).decode() == reduction["source"]
            and data.module([row]).decode() == item["source"],
            "duplicate or altered fixture",
        )
        verified[(row.name, target)] = chosen
    regression.require(verified, "no disagreement to replay")
    rows = [
        probe(checker, row, target, predictor) for (_, target), row in verified.items()
    ]
    states = {r["status"] for r in rows}
    return dict(
        schema="semaprax.operation-joins-replay.v1",
        rows=rows,
        status="disagreement"
        if "disagreement" in states
        else "agreed"
        if states == {"agreed"}
        else "incomplete",
    )


def run(checker, selected=(), predictor=predict):
    rows = [r for r in CASES if not selected or r.name in selected]
    by_name = {r.name: r for r in rows}
    regression.require(rows and set(selected) <= by_name.keys(), "unknown join case")
    table = check()
    reports = []
    for key in sorted({r.key for r in rows}):
        pair = [r for r in rows if r.key == key]
        reports.extend(
            data.execute(checker, pair, predictor, representatives=REPRESENTATIVES)
        )
    totals = dict.fromkeys(ops.STATUSES, 0)
    for report in reports:
        row = by_name[report["name"]]
        settle(row, report)
        if report["status"] == "disagreement":
            report["reduction"] = reduce_case(checker, row, report, predictor)
        totals[report["status"]] += 1
        if report["status"] != "agreed":
            report.update(function=row.case, source=data.module([row]).decode())
    status = "selection_agreed" if selected else "agreed"
    if table["problems"] or totals["agreed"] != len(reports):
        status = "disagreement" if totals["disagreement"] else "incomplete"
    return dict(
        schema="semaprax.operation-joins.v1",
        compiler=checker.binary,
        solver=z3.get_version_string(),
        status=status,
        inventory=table,
        totals=totals,
        coverage=ops.coverage(reports),
        rows=reports,
    )


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--compiler", type=Path)
    parser.add_argument("--native", type=Path)
    parser.add_argument("--wasm", type=Path)
    parser.add_argument("--only", action="append", default=[])
    parser.add_argument("--inventory", action="store_true")
    parser.add_argument("--replay", type=Path, metavar="REPORT")
    args = parser.parse_args()
    hosts = {
        name: getattr(args, name) for name in backends.LANES if getattr(args, name)
    }
    if args.inventory:
        if args.compiler or args.only or hosts or args.replay:
            parser.error("--inventory runs alone")
        table = check()
        sys.stdout.buffer.write(review.encode(table))
        return 3 if table["problems"] else 0
    if not args.compiler or not all(
        p.is_absolute() and p.is_file() for p in (args.compiler, *hosts.values())
    ):
        parser.error("supply absolute paths to the compiler and any hosts")
    checker = ops.Checker(args.compiler, hosts=hosts)
    try:
        if args.replay:
            regression.require(not args.only, "--replay selects its own cases")
            wire = review.read(args.replay, review.MAX_GRAPH)
            report = replay(checker, review.decode(wire))
        else:
            report = run(checker, args.only)
    except (ValueError, KeyError, TypeError, OSError) as exc:
        print(f"join operations: {exc}", file=sys.stderr)
        return 2
    sys.stdout.buffer.write(review.encode(report))
    return {"disagreement": 1, "incomplete": 3}.get(report["status"], 0)


if __name__ == "__main__":
    sys.exit(main())
