"""Check scalar operators in the map contract encoder against checked execution."""

import argparse
from dataclasses import dataclass
import hashlib
import operator
from pathlib import Path
import subprocess
import sys

sys.path.insert(0, str(Path(__file__).resolve().parent))
import z3  # noqa: E402

import map_terms  # noqa: E402
import operation_backends as backends  # noqa: E402
import operation_coverage as ops  # noqa: E402
import operation_data as data  # noqa: E402
import operation_inventory as inventory  # noqa: E402
import record_contracts as records  # noqa: E402
import regression  # noqa: E402
import review  # noqa: E402

SCHEMA = "semaprax.operation-map-scalars.v1"
# Review the probes, fault order and rows before accepting a changed encoder.
PINS = {
    "map_terms.py": "d3dda8c88c7808676c192fae825481b5b6b0a9afc407ebffe5bd4b5a6c23ee6a",
}
ARITHMETIC = "semaprax.arithmetic.v1"
CODES = {("binary", "+"): 1, ("binary", "-"): 2, ("unary", "-"): 8}
MAP_FAULTS = {
    name: (domain, code)
    for operation, code in (("set", 1), ("key_at", 2), ("value_at", 2))
    for name, domain in (
        (f"core.map.{operation}", "semaprax.map.v1"),
        (f"core.collection.map.{operation}.v2", "semaprax.map.v2"),
    )
}
FAULTING = frozenset(
    [f"binary:{op}:{ty}" for op in "+-" for ty in ("i64", "usize")] + ["unary:-:i64"]
)
COMPARISONS = {
    "eq": ("==", operator.eq),
    "ne": ("!=", operator.ne),
    "lt": ("<", operator.lt),
    "le": ("<=", operator.le),
    "gt": (">", operator.gt),
    "ge": (">=", operator.ge),
}
LO, HI = inventory.RANGES["i64"]
TOP = inventory.RANGES["usize"][1]


class Fault(Exception):
    """The status that plain integer arithmetic predicts for an input."""


def ranged(ty, value, code):
    low, high = inventory.RANGES[ty]
    if not low <= value <= high:
        raise Fault(ARITHMETIC, code)
    return value


def add(ty, a, b):
    return ranged(ty, a + b, 1)


def sub(ty, a, b):
    return ranged(ty, a - b, 2)


def fault(domain, code):
    raise Fault(domain, code)


@dataclass(frozen=True)
class Form:
    """One observation of operands `a` and `b`. `$R` is the expected result."""

    key: str
    name: str
    types: tuple
    body: str
    oracle: object
    cases: tuple


@dataclass(frozen=True)
class Case(data.Case):
    form: str = ""
    values: tuple = ()
    expected: dict | None = None


def operand(index, ty, value):
    """Bind an operand through its own map. Large usize values are literals."""
    table, name = f"m{index}", "ab"[index]
    empty = f"let mut {table} = map_new<i64, i64>(2usize); "
    if ty == "i64":
        return (
            f"let mut {table} = map_new<i64, i64>(1usize); "
            f"{table} = map_set({table}, 0, {value}); "
            f"let {name} = map_get_or({table}, 0, 0); "
        )
    if ty == "bool":
        present = f"{table} = map_set({table}, 0, 0); " if value else ""
        return empty + present + f"let {name} = map_has({table}, 0); "
    if ty == "string":
        return (
            f"let mut {table} = map_new(1usize); "
            f"{table} = map_set({table}, {records.quote_text(value)}, 0); "
            f"let {name} = map_key_at({table}, 0usize); "
        )
    if value > 2:
        return f"let {name} = {value}usize; "
    entries = "".join(f"{table} = map_set({table}, {k}, 0); " for k in range(value))
    return empty + entries + f"let {name} = map_len({table}); "


def make(form, values, name):
    """Render one case. The expected outcome never consults the encoder."""
    try:
        result = int(form.oracle(*values))
        # usize results are compared inside the source, which returns a flag.
        expected = dict(kind="returned", value=1 if "$R" in form.body else result)
    except Fault as error:
        result, expected = 0, backends.failed(*error.args)
    body = "".join(
        operand(i, ty, value)
        for i, (ty, value) in enumerate(zip(form.types, values, strict=True))
    ) + form.body.replace("$R", str(result))
    return Case(
        name,
        form.key,
        body,
        failure=expected["kind"] == "failed",
        form=form.name,
        values=tuple(values),
        expected=expected,
    )


def forms():
    half = 1 << 63
    for label, op, apply, cases in (
        (
            "add",
            "+",
            add,
            {
                "i64": (
                    (9, -4),
                    (HI, LO),
                    (HI - 1, 1),
                    (LO + 1, -1),
                    (HI, 1),
                    (LO, -1),
                ),
                "usize": ((1, 2), (TOP - 1, 1), (TOP, 1), (half, half)),
            },
        ),
        (
            "sub",
            "-",
            sub,
            {
                "i64": ((3, 10), (LO + 1, 1), (-1, LO), (LO, 1), (0, LO), (HI, -1)),
                "usize": ((2, 1), (2, 2), (TOP, 1), (0, 1), (1, TOP)),
            },
        ),
    ):
        for ty, values in cases.items():
            yield Form(
                f"binary:{op}:{ty}",
                f"{ty}-{label}",
                (ty, ty),
                f"a {op} b" if ty == "i64" else data.observe(f"a {op} b == $Rusize"),
                lambda a, b, ty=ty, apply=apply: apply(ty, a, b),
                values,
            )
    yield Form(
        "unary:-:i64",
        "i64-neg",
        ("i64",),
        "-a",
        lambda a: ranged("i64", -a, 8),
        ((5,), (-5,), (0,), (HI,), (LO + 1,), (LO,)),
    )
    pairs = tuple((a, b) for a in (False, True) for b in (False, True))
    for label, (op, apply) in COMPARISONS.items():
        for ty, values in (
            ("i64", ((LO, HI), (HI, LO), (-1, 0), (LO, LO))),
            ("usize", ((1, TOP), (TOP, 1), (half, half - 1), (2, 2))),
            ("bool", pairs),
            (
                "string",
                (("é", "é"), ("é", "e\u0301"), ("é", "z"), ("", "z"), ("a\0", "a")),
            ),
        ):
            if ty in ("i64", "usize") or op in ("==", "!="):
                yield Form(
                    f"binary:{op}:{ty}",
                    f"{ty}-{label}",
                    (ty, ty),
                    data.observe(f"a {op} b"),
                    apply,
                    values,
                )
    yield Form(
        "unary:!:bool",
        "bool-not",
        ("bool",),
        data.observe("!a"),
        operator.not_,
        ((False,), (True,)),
    )
    for label, op, apply in (
        ("and", "&&", lambda a, b: a and b()),
        ("or", "||", lambda a, b: a or b()),
    ):
        yield Form(
            f"binary:{op}:bool",
            f"bool-{label}",
            ("bool", "bool"),
            data.observe(f"a {op} b"),
            lambda a, b, apply=apply: apply(a, lambda: b),
            pairs,
        )
        skipped = label == "or"
        yield Form(
            f"binary:{op}:bool",
            f"lazy-{label}",
            ("bool", "i64"),
            data.observe(f"a {op} b + 1 == 0"),
            lambda a, b, apply=apply: apply(a, lambda: add("i64", b, 1) == 0),
            ((skipped, HI), (not skipped, HI), (not skipped, -1)),
        )
    # Each input with two faults selects the one evaluated first.
    i64s = ("i64", "i64")
    yield Form(
        "binary:-:i64",
        "order-operators",
        i64s,
        "(a - 1) + (b + 1)",
        lambda a, b: add("i64", sub("i64", a, 1), add("i64", b, 1)),
        ((LO, HI), (0, HI), (LO, 0), (0, 0)),
    )
    yield Form(
        "binary:+:i64",
        "order-read-first",
        i64s,
        "map_value_at(m0, 1usize) + (b + 1)",
        lambda a, b: fault("semaprax.map.v2", 2),
        ((0, HI),),
    )

    def read_last(a, b):
        add("i64", b, 1)
        fault("semaprax.map.v2", 2)

    yield Form(
        "binary:+:i64",
        "order-read-last",
        i64s,
        "(b + 1) + map_value_at(m0, 1usize)",
        read_last,
        ((0, HI), (0, 0)),
    )

    def replace(a, b):
        # The one-entry table is full, so only key 0 can be written.
        return 9 if add("i64", b, 1) == 0 else fault("semaprax.map.v2", 1)

    yield Form(
        "binary:+:i64",
        "order-set-argument",
        i64s,
        "m0 = map_set(m0, b + 1, 9); map_get_or(m0, 0, 0)",
        replace,
        ((4, HI), (4, 0), (4, -1)),
    )


FORMS = {form.name: form for form in forms()}
CASES = tuple(
    make(form, values, f"{form.name}-{i}")
    for form in FORMS.values()
    for i, values in enumerate(form.cases)
)
REPRESENTATIVES = {
    "i64-sub-0",
    "i64-add-4",
    "usize-sub-3",
    "i64-neg-5",
    "usize-lt-0",
    "string-eq-0",
    "lazy-and-0",
    "order-operators-0",
}


def admitted(family, op, ty):
    """Offer typed operands to the real encoder.

    Return None when refused, otherwise whether it emitted a safety condition.
    """
    values = {
        "bool": z3.Bool("x"),
        "string": z3.String("x"),
        map_terms.MAP: map_terms.Table([], 1),
        map_terms.TEXT_MAP: map_terms.Table([], 1, text=True),
    }
    env = {"x": values.get(ty, z3.Int("x"))}

    def node(kind, type_id, **fields):
        owned = type_id in ("string", map_terms.MAP, map_terms.TEXT_MAP)
        return dict(
            fields,
            id="probe",
            kind=kind,
            type_id=type_id,
            ownership_mode="own" if owned else "value",
        )

    place = node("place", ty, place=dict(root="x", projections=[]))
    children = (
        dict(left=place, right=place) if family == "binary" else dict(value=place)
    )
    for result in dict.fromkeys((ty, "bool")):
        safety = []
        try:
            map_terms.term(
                node(family, result, op=op, **children), env, safety, z3.BoolVal(True)
            )
        except ValueError:
            continue
        return bool(safety)
    return None


def explain(family, op, ty):
    """State why a refused combination is outside the encoder, if known."""
    if ty in (map_terms.MAP, map_terms.TEXT_MAP):
        return "maps have no operator encoding"
    if ty in ("i32", "u8", "char", "f32", "f64"):
        return "type has no map contract encoding"
    if ty not in ("i64", "usize", "bool", "string") or op not in inventory.OPERATORS:
        return None
    integer = ty in ("i64", "usize")
    if family == "unary":
        if op not in ("-", "!"):
            return "not an encoded unary operator"
        if op == "!" and ty != "bool":
            return "logical negation takes bool"
        if op == "-" and ty != "i64":
            return "arithmetic negation takes i64"
        return None
    if op in inventory.NO_BINARY:
        return "no binary encoding for this operator"
    if op in ("*", "/", "%"):
        return "map terms encode only addition and subtraction"
    if op in ("+", "-") and not integer:
        return "arithmetic takes i64 or usize"
    if op in inventory.ORDER and not integer:
        return "ordering takes i64 or usize"
    if op in inventory.LOGICAL and ty != "bool":
        return "logical operators take bool"
    return None


def check(rows=CASES, *, source=None):
    """Compare every admitted operator and operand type with concrete rows."""
    problems = []
    if source is None:
        source = Path(map_terms.__file__).read_bytes()
    if hashlib.sha256(source).hexdigest() != PINS["map_terms.py"]:
        problems.append("review changed encoder map_terms.py")
    found = inventory.vocabulary({"map_terms": source.decode("utf-8")})
    types = (
        found["types"]
        | set(inventory.TYPES)
        | set(inventory.OTHER_TYPES)
        | {map_terms.MAP, map_terms.TEXT_MAP}
    )
    accepted, fallible, refused = set(), set(), {}
    for family in ("binary", "unary"):
        for ty in sorted(types):
            for op in sorted(found["operators"] | set(inventory.OPERATORS)):
                signature = f"{family}:{op}:{ty}"
                outcome = admitted(family, op, ty)
                if outcome is None:
                    reason = explain(family, op, ty)
                    if reason is None:
                        problems.append("unexplained rejection " + signature)
                    else:
                        refused.setdefault(reason, []).append(signature)
                    continue
                accepted.add(signature)
                if outcome:
                    fallible.add(signature)
    if len({r.name for r in rows}) != len(rows):
        problems.append("duplicate case name")
    for item in sorted(accepted - {r.key for r in rows if not r.failure}):
        problems.append("missing row " + item)
    for item in sorted({r.key for r in rows} - accepted):
        problems.append("stale row " + item)
    for item in sorted(fallible ^ FAULTING):
        problems.append("review changed failure condition " + item)
    # A mixed row can fail elsewhere. Require the operator's own status.
    own = {
        r.key
        for r in rows
        if r.failure
        and r.expected
        == backends.failed(ARITHMETIC, CODES.get(tuple(r.key.split(":")[:2])))
    }
    for item in sorted((fallible | FAULTING) - own):
        problems.append("missing overflow " + item)
    return dict(supported=sorted(accepted), unsupported=refused, problems=problems)


def evaluation(node):
    """Yield checked expressions in the order in which their own step runs."""
    kind = node["kind"]
    if kind == "unary":
        children = [node["value"]]
    elif kind == "binary":
        children = [node["left"], node["right"]]
    elif kind == "if":
        children = [node["condition"], node["then"], node["else"]]
    elif kind == "block":
        children = [*(s["value"] for s in node["statements"]), node["tail"]]
    elif kind == "call":
        children = node["args"]
    else:
        children = []
    for child in children:
        yield from evaluation(child)
    yield node


def signature(node):
    if node["kind"] not in ("binary", "unary"):
        return None
    side = "left" if node["kind"] == "binary" else "value"
    return f"{node['kind']}:{node['op']}:{node[side]['type_id']}"


def statuses(body):
    """List the possible failures in evaluation order from the checked graph."""
    for node in evaluation(body):
        if node["kind"] == "call":
            if node["callee"] in MAP_FAULTS:
                yield MAP_FAULTS[node["callee"]]
        elif (node["kind"], node.get("op")) in CODES:
            yield ARITHMETIC, CODES[node["kind"], node["op"]]


def predict(row, nodes):
    body = nodes[row.target]["body"]
    regression.require(
        row.key in map(signature, evaluation(body)), "checked operation drift"
    )
    safety = []
    value = map_terms.term(body, {}, safety, z3.BoolVal(True))
    # A missing or additional encoder condition makes this pairing fail.
    possible = list(statuses(body))
    regression.require(
        len(safety) == len(possible), "unexpected map safety obligations"
    )
    solver = z3.Solver()
    solver.set(timeout=ops.SOLVER_TIMEOUT_MS, random_seed=0)
    result = z3.FreshInt()
    solver.add(result == value)
    guards = []
    for condition in safety:
        guard = z3.FreshBool()
        solver.add(guard == condition)
        guards.append(guard)
    state = solver.check()
    if state == z3.unknown:
        why = solver.reason_unknown()
        raise ops.Inconclusive("timeout" if "timeout" in why else "unknown", why)
    regression.require(state == z3.sat, "inconsistent ground encoding")
    evaluate = solver.model().eval
    for guard, status in zip(guards, possible, strict=True):
        holds = evaluate(guard)
        regression.require(
            z3.is_true(holds) or z3.is_false(holds), "unresolved safety condition"
        )
        if z3.is_false(holds):
            return backends.failed(*status)
    answer = evaluate(result)
    regression.require(z3.is_int_value(answer), "non-concrete result")
    return dict(kind="returned", value=answer.as_long())


def settle(row, report):
    """Hold every completed execution to the independent expectation too."""
    actual = report.get("actual", {})
    if actual.get("kind") in ("returned", "failed") and actual != row.expected:
        report.update(
            status="disagreement", detail="independent fixture expectation failed"
        )
    return report


def probe(checker, row, target, predictor):
    """Recheck one case on its original target."""
    report = data.probe(checker, row, target, predictor)
    if report["target"] != target:
        return dict(report, status="unsupported", detail="target was not reached")
    return settle(row, report)


def reproduction(checker, row, target, predictor):
    """Shrink integer and boolean operands, keeping the fixture shape."""
    form, values, used = FORMS[row.form], row.values, 0
    if "string" not in form.types:
        values, used = ops.minimize(
            form,
            values,
            lambda trial: probe(
                checker, make(form, trial, row.name), target, predictor
            ),
            24 if target == "interpreter" else 6,
        )
    reduced = make(form, values, row.name)
    return dict(
        form=form.name,
        original_values=list(row.values),
        values=list(values),
        probes=used,
        function=reduced.case,
        source=data.module([reduced]).decode(),
    )


def run(checker, selected=(), predictor=predict):
    rows = [r for r in CASES if not selected or r.name in selected]
    by_name = {r.name: r for r in rows}
    regression.require(
        rows and set(selected) <= by_name.keys(), "unknown map scalar case"
    )
    table = check()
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
    for report in reports:
        row = by_name[report["name"]]
        settle(row, report)
        totals[report["status"]] += 1
        if report["status"] == "disagreement":
            report.update(reproduction(checker, row, report["target"], predictor))
        elif report["status"] != "agreed":
            report.update(function=row.case, source=data.module([row]).decode())
    status = "selection_agreed" if selected else "agreed"
    if table["problems"] or totals["agreed"] != len(reports):
        status = "disagreement" if totals["disagreement"] else "incomplete"
    return dict(
        schema=SCHEMA,
        compiler=checker.binary,
        solver=z3.get_version_string(),
        status=status,
        inventory=table,
        totals=totals,
        coverage=ops.coverage(reports),
        rows=reports,
    )


def replay(checker, report, predictor=predict):
    """Regenerate recorded disagreements. Report source is compared, never run."""
    regression.require(
        type(report) is dict and report.get("schema") == SCHEMA,
        "expected a map scalar report",
    )
    recorded = [r for r in report["rows"] if r["status"] == "disagreement"]
    regression.require(recorded, "report has no disagreement to replay")
    names = {row.name: row for row in CASES}
    regression.require(
        len(recorded) <= len(CASES) * (1 + len(backends.LANES)), "too many replay rows"
    )
    verified = []
    for item in recorded:
        original, target = names.get(item["name"]), item["target"]
        regression.require(
            original is not None and original.form == item["form"],
            "recorded case no longer exists",
        )
        form, values = FORMS[original.form], item["values"]
        regression.require(
            type(values) is list
            and len(values) == len(form.types)
            and all(
                value == original.values[i]
                if ty == "string"
                else inventory.typed(ty, value)
                for i, (ty, value) in enumerate(zip(form.types, values, strict=True))
            ),
            "invalid recorded values",
        )
        row = make(form, values, original.name)
        regression.require(
            data.module([row]).decode() == item["source"], "recorded source drift"
        )
        regression.require(
            target == "interpreter" or target in checker.hosts,
            f"replay needs the {target} host",
        )
        verified.append((row, target))
    rows = [probe(checker, row, target, predictor) for row, target in verified]
    states = {row["status"] for row in rows}
    return dict(
        schema="semaprax.operation-map-scalars-replay.v1",
        status="disagreement"
        if "disagreement" in states
        else "agreed"
        if states == {"agreed"}
        else "incomplete",
        rows=rows,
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
        if args.replay:
            wire = review.read(args.replay, review.MAX_GRAPH)
            report = replay(checker, review.decode(wire))
        else:
            report = run(checker, args.only)
    except (
        ValueError,
        KeyError,
        TypeError,
        OSError,
        subprocess.SubprocessError,
    ) as error:
        print(f"map scalar operations: {error}", file=sys.stderr)
        return 2
    sys.stdout.buffer.write(review.encode(report))
    return {"disagreement": 1, "incomplete": 3}.get(report["status"], 0)


if __name__ == "__main__":
    sys.exit(main())
