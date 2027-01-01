"""Check tuple field operators against the interpreter and selected backends."""

import argparse
from dataclasses import dataclass, replace
import hashlib
from pathlib import Path
import sys
import subprocess

sys.path.insert(0, str(Path(__file__).resolve().parent))
import z3  # noqa: E402

import operation_backends as backends  # noqa: E402
import operation_coverage as ops  # noqa: E402
import operation_data as data  # noqa: E402
import operation_inventory as inventory  # noqa: E402
import record_contracts as records  # noqa: E402
import regression  # noqa: E402
import review  # noqa: E402
import tuple_float  # noqa: E402

# A newly supported expression, type or opcode outside the probe vocabulary
# needs review even when the existing examples still work.
PINS = {
    "record_contracts.py": "47d9020670429613798a12d0490df0268e0ef7adedc0e91b71e6ed39a17b5196",
    "tuple_float.py": "3ec709901dbdc1228600128d544cf1bdcc897bbc6b6732fbc2117e0b4ffe5a3f",
}
COMPARISONS = {"eq": "==", "ne": "!=", "lt": "<", "le": "<=", "gt": ">", "ge": ">="}
ARITHMETIC = {"add": "+", "sub": "-", "mul": "*", "div": "/"}
REPRESENTATIVES = {
    "i64-sub",
    "i32-add-over",
    "usize-sub-over",
    "u8-mul",
    "bool-and",
    "char-lt",
    "f32-neg",
    "f64-zero",
    "f64-nan",
    "four-fields",
}


@dataclass(frozen=True)
class Case(data.Case):
    expected: tuple = ()


def key(node):
    side = "left" if node["kind"] == "binary" else "value"
    return f"{node['kind']}:{node['op']}:{node[side]['type_id']}"


def literal(ty, n):
    if ty in tuple_float.KINDS:
        return f"{n}.0" + ("f32" if ty == "f32" else "")
    if ty == "bool":
        return "true" if n else "false"
    if ty == "char":
        return records.char_literal(n)
    return records.width_literal(ty, n)


def row(name, ty, a, b, op, result, *, unary=False, extra=()):
    # Store fixed expected values separately from the solver. Each engine
    # checks every field, including the preserved operand and its position.
    lhs, rhs = literal(ty, a), literal(ty, b)
    expression = f"{op}t.0" if unary else f"t.0 {op} t.1"
    if result is None:
        result_type, first = ty, literal(ty, 0)
    elif type(result) is bool:
        result_type, first = "bool", literal("bool", result)
    else:
        result_type = ty
        first = result if isinstance(result, str) else literal(ty, result)
    values = ((result_type, first), (ty, rhs), *extra)
    tests = []
    for i, (kind, value) in enumerate(values):
        if value == "nan":
            tests.append(f"r.{i} != r.{i}")
        elif kind in tuple_float.KINDS and value.startswith("-0."):
            tests.append(
                f"r.{i} == {value} && {literal(kind, 1)} / r.{i} < {literal(kind, 0)}"
            )
        else:
            tests.append(f"r.{i} == {value}")
    fields = ", ".join([expression, "t.1", *(v for _, v in extra)])
    body = f"let t = ({lhs}, {rhs}); let r = ({fields}); if {' && '.join(tests)} {{ 1 }} else {{ 0 }}"
    family = "unary" if unary else "binary"
    return Case(
        name, f"{family}:{op}:{ty}", body, failure=result is None, expected=values
    )


def cases():
    for ty in inventory.WORDS + ("f32", "f64", "char", "bool"):
        a, b = {"char": (0xE9, 0x1F980), "bool": (False, True)}.get(ty, (6, 3))
        for label, op in COMPARISONS.items():
            if ty == "bool" and label not in ("eq", "ne"):
                continue
            for suffix, left, right in [
                ("", a, b),
                ("-equal", b, b),
                ("-reverse", b, a),
            ]:
                expected = {
                    "eq": left == right,
                    "ne": left != right,
                    "lt": left < right,
                    "le": left <= right,
                    "gt": left > right,
                    "ge": left >= right,
                }
                yield row(f"{ty}-{label}{suffix}", ty, left, right, op, expected[label])
        if ty == "char":
            continue
        if ty == "bool":
            yield row("bool-not", ty, False, True, "!", True, unary=True)
            for label, op in (("and", "&&"), ("or", "||")):
                for suffix, left, right in (
                    ("", False, True),
                    ("-true", True, True),
                    ("-false", False, False),
                    ("-reverse", True, False),
                ):
                    yield row(
                        f"bool-{label}{suffix}",
                        ty,
                        left,
                        right,
                        op,
                        (left and right) if op == "&&" else (left or right),
                    )
            continue
        for label, op in ARITHMETIC.items():
            if op == "/" and ty not in tuple_float.KINDS:
                continue
            yield row(
                f"{ty}-{label}", ty, a, b, op, {"+": 9, "-": 3, "*": 18, "/": 2}[op]
            )
        if ty in tuple_float.KINDS:
            yield row(ty + "-neg", ty, a, b, "-", -a, unary=True)
            yield row(
                ty + "-zero", ty, 0, -1, "/", "-0.0" + ("f32" if ty == "f32" else "")
            )
            yield row(ty + "-nan", ty, 0, 0, "/", "nan")
        else:
            low, high = inventory.RANGES[ty]
            for label, value, other in [
                ("add", high, 1),
                ("sub", low, 1),
                ("mul", high, 2),
            ]:
                yield row(
                    f"{ty}-{label}-over", ty, value, other, ARITHMETIC[label], None
                )
    yield row("three-fields", "i64", 10, 4, "-", 6, extra=(("bool", "true"),))
    yield row(
        "four-fields",
        "u8",
        10,
        4,
        "-",
        6,
        extra=(("bool", "false"), ("char", records.char_literal(0x10FFFF))),
    )


CASES = tuple(cases())


def admitted(family, op, ty):
    """Probe the real dispatch with field types, outside text mode."""
    engine = records.Lower({}, {"id": "probe"})
    value = records.constant(
        ty,
        tuple_float.one(ty)
        if ty in tuple_float.KINDS
        else "true"
        if ty == "bool"
        else 1,
    )
    env = {"x": records.Term(ty, value)}
    operand = dict(kind="place", type_id=ty, place=dict(root="x", projections=[]))
    children = (
        dict(left=operand, right=operand) if family == "binary" else dict(value=operand)
    )
    try:
        engine.lower(dict(kind=family, op=op, type_id=ty, **children), env)
    except ValueError as exc:
        return str(exc)
    return None


def check(rows=CASES):
    problems = []
    for name, digest in PINS.items():
        if (
            hashlib.sha256(Path(__file__).with_name(name).read_bytes()).hexdigest()
            != digest
        ):
            problems.append(f"review changed encoder {name}")
    accepted, refused = set(), {}
    for family in ("binary", "unary"):
        for ty in records.TUPLE_SCALARS:
            for op in inventory.OPERATORS:
                signature = f"{family}:{op}:{ty}"
                reason = admitted(family, op, ty)
                if reason is None:
                    accepted.add(signature)
                else:
                    refused.setdefault(reason, []).append(signature)
    if len({r.name for r in rows}) != len(rows):
        problems.append("duplicate case name")
    for item in sorted(accepted - {r.key for r in rows if not r.failure}):
        problems.append("missing row " + item)
    for item in sorted({r.key for r in rows} - accepted):
        problems.append("stale row " + item)
    required = {f"binary:{op}:{ty}" for ty in inventory.WORDS for op in "+-*"}
    for item in sorted(required - {r.key for r in rows if r.failure}):
        problems.append("missing overflow " + item)
    return dict(supported=sorted(accepted), unsupported=refused, problems=problems)


def predict(row, nodes):
    root = nodes[row.target]
    first, second = root["body"]["statements"]
    expression = second["value"]["fields"][0]["value"]
    regression.require(key(expression) == row.key, "checked operation drift")
    engine = records.Lower(nodes, root)
    env = {}
    records.bind(env, first["binding"], engine.expr(first["value"], env))
    result = engine.expr(second["value"], env)
    solver = z3.Solver()
    solver.set(timeout=ops.SOLVER_TIMEOUT_MS, random_seed=0)
    state = solver.check()
    if state == z3.unknown:
        why = solver.reason_unknown()
        raise ops.Inconclusive("timeout" if "timeout" in why else "unknown", why)
    regression.require(state == z3.sat, "inconsistent ground encoding")
    evaluate = solver.model().eval
    for guard, fault in engine.faults:
        active = evaluate(guard)
        regression.require(
            z3.is_true(active) or z3.is_false(active), "unresolved guard"
        )
        if z3.is_true(active):
            regression.require(fault.overflow is not None, "unexpected tuple fault")
            return backends.failed("semaprax.arithmetic.v1", fault.overflow)
    prediction = records.tuple_prediction(nodes, result, evaluate)
    fields = []
    for field in prediction["fields"]:
        ty = nodes[field["id"]]["type_id"]
        value = field["value"]
        if ty in tuple_float.KINDS:
            bits = tuple_float.payload(ty, value)
            value = "nan" if bits == "nan" else tuple_float.spelling(ty, value)
        fields.append((ty, value))
    return dict(kind="returned", value=int(tuple(fields) == row.expected))


def execute_case(checker, row, target, predictor=predict):
    """Execute a trusted fixture on one lane, retaining independent checks."""
    result = data.probe(checker, row, target, predictor)
    if result["target"] != target:
        return None
    if result["status"] == "agreed" and result["actual"] == backends.returned("0"):
        result.update(
            status="disagreement",
            detail="both projections missed the independent expected fields",
        )
    return result


def minimize(checker, row, report, predictor=predict):
    """Search smaller checked-in fixtures, retaining both exact outcomes."""
    candidates = sorted(
        (
            r
            for r in CASES
            if r.key == row.key
            and r.failure == row.failure
            and len(r.body) < len(row.body)
        ),
        key=lambda r: (len(r.body), r.name),
    )[:16]
    for candidate in candidates:
        probe = replace(candidate, name=row.name)
        result = execute_case(checker, probe, report["target"], predictor)
        if (
            result is not None
            and result["status"] == "disagreement"
            and result.get("expected") == report.get("expected")
            and result.get("actual") == report.get("actual")
            and result.get("detail") == report.get("detail")
        ):
            return probe, candidate.name
    return row, row.name


def replay(checker, report, predictor=predict):
    regression.require(
        type(report) is dict
        and report.get("schema") == "semaprax.operation-tuples.v1"
        and type(report.get("rows")) is list,
        "expected a tuple operation report",
    )
    items = [r for r in report["rows"] if r["status"] == "disagreement"]
    regression.require(
        items and len(items) <= len(CASES) * (1 + len(backends.LANES)),
        "invalid disagreement rows",
    )
    by_name = {r.name: r for r in CASES}
    verified = []
    for item in items:
        original = by_name.get(item["name"])
        candidate = by_name.get(item.get("reduced_case", item["name"]))
        regression.require(
            original is not None
            and candidate is not None
            and candidate.key == original.key
            and candidate.failure == original.failure,
            "recorded fixture drift",
        )
        row = replace(candidate, name=original.name)
        regression.require(
            item.get("key") == row.key
            and item.get("function") == row.case
            and item.get("source") == data.module([row]).decode(),
            "recorded source drift",
        )
        target = item["target"]
        regression.require(
            target == "interpreter" or target in checker.hosts,
            f"replay needs the {target} host",
        )
        verified.append((row, target))
    output = []
    for row, target in verified:
        result = execute_case(checker, row, target, predictor)
        # A backend is reached only after interpreter agreement.
        output.append(
            result
            if result is not None
            else dict(
                name=row.name,
                key=row.key,
                target=target,
                status="incomplete",
                detail="interpreter did not agree",
            )
        )
    states = {r["status"] for r in output}
    return dict(
        schema="semaprax.operation-tuples-replay.v1",
        status="disagreement"
        if "disagreement" in states
        else "agreed"
        if states == {"agreed"}
        else "incomplete",
        rows=output,
    )


def run(checker, selected=(), predictor=predict):
    rows = [r for r in CASES if not selected or r.name in selected]
    regression.require(
        rows and set(selected) <= {r.name for r in rows}, "unknown tuple case"
    )
    table = check()
    # Bound graph and interpreter setup cost. A refused source affects
    # only its group. Every command uses a new immutable probe in scratch.
    reports = []
    for offset in range(0, len(rows), 20):
        reports.extend(
            data.execute(
                checker,
                rows[offset : offset + 20],
                predictor,
                representatives=REPRESENTATIVES,
            )
        )
    totals = dict.fromkeys(ops.STATUSES, 0)
    by_name = {r.name: r for r in rows}
    for report in reports:
        if report["status"] == "agreed" and report["actual"] == backends.returned("0"):
            report["status"] = "disagreement"
            report["detail"] = "both projections missed the independent expected fields"
        totals[report["status"]] += 1
        if report["status"] != "agreed":
            r = by_name[report["name"]]
            if report["status"] == "disagreement":
                r, reduced = minimize(checker, r, report, predictor)
                report["reduced_case"] = reduced
            report.update(function=r.case, source=data.module([r]).decode())
    complete = not table["problems"] and totals["agreed"] == len(reports)
    status = "selection_agreed" if selected else "agreed"
    if not complete:
        status = "disagreement" if totals["disagreement"] else "incomplete"
    return dict(
        schema="semaprax.operation-tuples.v1",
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
    parser.add_argument("--replay", type=Path)
    args = parser.parse_args()
    hosts = {
        name: getattr(args, name) for name in backends.LANES if getattr(args, name)
    }
    if args.inventory:
        if args.compiler or args.only or args.replay or hosts:
            parser.error("--inventory runs alone")
        table = check()
        sys.stdout.buffer.write(review.encode(table))
        return 3 if table["problems"] else 0
    if not args.compiler or not all(
        p.is_absolute() and p.is_file() for p in (args.compiler, *hosts.values())
    ):
        parser.error("supply absolute paths to the compiler and any hosts")
    if args.replay and args.only:
        parser.error("--replay selects its own cases")
    try:
        checker = ops.Checker(args.compiler, hosts=hosts)
        report = (
            replay(checker, review.decode(review.read(args.replay, review.MAX_GRAPH)))
            if args.replay
            else run(checker, args.only)
        )
    except (
        ValueError,
        KeyError,
        TypeError,
        OSError,
        subprocess.SubprocessError,
    ) as error:
        print(f"tuple operations: {error}", file=sys.stderr)
        return 2
    sys.stdout.buffer.write(review.encode(report))
    return {"disagreement": 1, "incomplete": 3}.get(report["status"], 0)


if __name__ == "__main__":
    sys.exit(main())
