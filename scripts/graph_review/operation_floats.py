"""Differential checks of the IEEE lowerer on checked, closed expressions."""

import argparse
from dataclasses import dataclass, replace
import inspect
import math
from pathlib import Path
import re
import struct
import subprocess
import sys
import tempfile

sys.path.insert(0, str(Path(__file__).resolve().parent))

import z3  # noqa: E402
import encoder_inventory  # noqa: E402
import float_replay  # noqa: E402
import float_terms  # noqa: E402
import operation_backends as backends  # noqa: E402
import operation_coverage as ops  # noqa: E402
import operation_data  # noqa: E402
import regression  # noqa: E402
import review  # noqa: E402

SCHEMA = "semaprax.operation-floats.v1"


@dataclass(frozen=True)
class Case:
    name: str
    key: str
    ty: str
    expr: str
    failure: bool = False

    @property
    def case(self):
        return "ops.float." + self.name

    @property
    def function(self):
        return "case_" + self.name.replace("-", "_")

    def render(self):
        return (
            f'@id("{self.case}") fn {self.function}() -> {self.ty} {{ {self.expr} }}\n'
        )


def cases():
    compare = dict(eq="==", ne="!=", lt="<", le="<=", gt=">", ge=">=")
    for ty, s, large, tiny in (
        ("f32", "f32", "16777216.0", "1.401298464324817e-45"),
        ("f64", "", "9007199254740992.0", "5.0e-324"),
    ):
        zero, one = "0.0" + s, "1.0" + s
        for name, op, a, b in (
            ("tie", "+", large + s, one),
            ("sub", "-", zero, tiny + s),
            ("mul", "*", "-" + zero, one),
            ("infinity", "/", one, zero),
            ("nan", "/", zero, zero),
        ):
            yield Case(ty + "-" + name, f"binary:{op}:{ty}", ty, f"{a} {op} {b}")
        yield Case(ty + "-neg", f"unary:-:{ty}", ty, "-" + zero)
        for name, op in compare.items():
            for sample, left, right in (
                ("nan", f"({zero} / {zero})", zero),
                ("zero", "-" + zero, zero),
                ("ordered", "-" + one, one),
            ):
                yield Case(
                    f"{ty}-{name}-{sample}",
                    f"binary:{op}:{ty}",
                    "bool",
                    f"{left} {op} {right}",
                )
    for name, op in compare.items():
        yield Case(
            "i64-" + name,
            f"binary:{op}:i64",
            "bool",
            f"i64_from_f64(-9223372036854775808.0) {op} 9223372036854775807",
        )
    yield Case("literal", "unary:-:i64", "i64", "-13")
    yield Case("not", "unary:!:bool", "bool", "!false")
    nan = "i64_from_f64(0.0 / 0.0)"
    inf = "i64_from_f64(1.0 / 0.0)"
    for name, op, left, right in (
        ("and", "&&", "false", f"({nan} == 0)"),
        ("or", "||", "true", f"({inf} == 0)"),
        ("eq", "==", "true", "false"),
        ("ne", "!=", "false", "true"),
    ):
        yield Case("bool-" + name, f"binary:{op}:bool", "bool", f"{left} {op} {right}")
    for name, left, right in (("nan-first", nan, inf), ("range-first", inf, nan)):
        yield Case(name, "binary:==:i64", "bool", f"{left} == {right}", True)
    upper = "i64_from_f64(9223372036854775808.0)"
    for name, left, right in (
        ("range-inf-upper", inf, upper),
        ("range-upper-inf", upper, inf),
        ("nan-twice", nan, nan),
    ):
        yield Case(name, "binary:==:i64", "bool", f"{left} == {right}", True)
    yield Case(
        "lazy-second",
        "binary:||:bool",
        "bool",
        f"(false && ({nan} == 0)) || ({nan} == 0)",
        True,
    )
    for name in ("abs", "sqrt", "ceil", "floor", "trunc"):
        arg = "2.0" if name == "sqrt" else "-2.75"
        yield Case(
            name, f"builtin:core.num.f64_{name}:f64->f64", "f64", f"f64_{name}({arg})"
        )
    yield Case(
        "from-int",
        "builtin:core.num.f64_from_i64:i64->f64",
        "f64",
        "f64_from_i64(9007199254740993)",
    )
    for name, arg, failure in (
        ("fraction", "-2.75", False),
        ("lower", "-9223372036854775808.0", False),
        ("upper", "f64_from_i64(9223372036854775807)", True),
        ("invalid", "0.0 / 0.0", True),
        ("branch", "if true { 1.0 } else { f64_from_i64(" + nan + ") }", False),
    ):
        yield Case(
            name,
            "builtin:core.num.i64_from_f64:f64->i64",
            "i64",
            f"i64_from_f64({arg})",
            failure,
        )


CASES = tuple(cases())
REPRESENTATIVES = {
    "f32-tie",
    "f64-neg",
    "f64-nan",
    "bool-and",
    "upper",
    "invalid",
    "lower",
}


def module(rows, entry="0"):
    return (
        "module ops;\n"
        + "".join(row.render() for row in rows)
        + '@id("app.main") fn main() -> i64 { '
        + entry
        + " }\n"
    ).encode()


def operation(expr):
    if expr["kind"] == "call":
        return (
            f"builtin:{expr['callee']}:{expr['args'][0]['type_id']}->{expr['type_id']}"
        )
    child = "left" if expr["kind"] == "binary" else "value"
    return f"{expr['kind']}:{expr['op']}:{expr[child]['type_id']}"


def conversion_sites(row, body):
    """Match checked calls in lexical order to the one-line ASCII fixture."""

    def calls(node):
        if node.get("callee") == "core.num.i64_from_f64":
            yield node["id"]
        for field in ("tail", "condition", "then", "else", "left", "right", "value"):
            child = node.get(field)
            if isinstance(child, dict):
                yield from calls(child)
        for arg in node.get("args", []):
            yield from calls(arg)

    line = row.render()
    regression.require(line.isascii() and line.count("\n") == 1, "invalid fixture line")
    columns = [m.start() + 1 for m in re.finditer(r"\bi64_from_f64\(", line)]
    sites = dict(zip(calls(body), columns, strict=True))
    regression.require(len(sites) == len(columns), "duplicate conversion identity")
    return sites


class ConversionFaults(list):
    """Observe the emitting checked node without changing the pinned lowerer."""

    def append(self, fault):
        # The lowerer supplies only (guard, code). Pairing those by position
        # would silently accept a reversed traversal of identical faults.
        frame = inspect.currentframe()
        try:
            caller = frame.f_back if frame else None
            regression.require(
                caller is not None
                and caller.f_globals is vars(float_terms)
                and caller.f_code.co_name == "lower",
                "cannot locate conversion emitter",
            )
            node = caller.f_locals["node"]
            regression.require(
                node["callee"] == "core.num.i64_from_f64", "unexpected fault emitter"
            )
            super().append((*fault, node["id"]))
        finally:
            del frame


def runtime_column(compiler, work, row, actual):
    """Plain run exposes the expression location omitted from interpret JSON."""
    call = row.function + "()"
    entry = call if row.ty == "i64" else f"if {call} {{ 1 }} else {{ 0 }}"
    source = module([row], entry)
    path = work / "site.spx"
    path.write_bytes(source)
    done = subprocess.run(
        [compiler, "run", path.name],
        cwd=work,
        env={"LC_ALL": "C"},
        stdin=subprocess.DEVNULL,
        capture_output=True,
        timeout=60,
    )
    regression.require(
        done.returncode == 1 and not done.stdout and path.read_bytes() == source,
        "failure location replay refused",
    )
    lines = done.stderr.decode().splitlines()
    prefix = "single-file execution failed with language status "
    status = f"semaprax.status.v1/{actual['domain']}/{actual['code']}"
    locations = [line for line in lines if line.startswith("  source: ")]
    faults = [line for line in lines if line.startswith("  fault: ")]
    regression.require(
        [line.split(" (")[0] for line in lines if line.startswith(prefix)]
        == [prefix + status]
        and len(locations) == len(faults) == 1
        and faults[0].endswith(" in " + row.case),
        "failure location replay drift",
    )
    match = re.fullmatch(r"  source: site\.spx:2:([1-9][0-9]*)", locations[0])
    regression.require(match, "unexpected failure location")
    return int(match[1])


def predict(row, node):
    regression.require(
        node["return_type_id"] == row.ty and operation(node["body"]["tail"]) == row.key,
        "checked operation drift",
    )
    width = 32 if row.key.endswith(":f32") else 64
    faults = ConversionFaults()
    term = float_terms.term(node["body"], {}, width, faults)
    sites = conversion_sites(row, node["body"])
    regression.require(
        sorted((site, code) for _, code, site in faults)
        == sorted((site, code) for site in sites for code in (1, 2)),
        "missing conversion guard",
    )
    solver = z3.Solver()
    solver.set(timeout=1000, rlimit=1_000_000)
    # Force evaluation under the configured limits. Use SMT equality here
    # so the binding preserves signed zero and permits NaN.
    result = z3.Const("result", term.sort())
    solver.add(result == term)
    for i, (guard, _, _) in enumerate(faults):
        solver.add(z3.Bool(f"fault_{i}") == guard)
    if solver.check() != z3.sat:
        reason = solver.reason_unknown()
        raise ops.Inconclusive("timeout" if "timeout" in reason else "unknown", reason)
    model = solver.model()

    def truth(test):
        result = model.eval(test)
        regression.require(
            z3.is_true(result) or z3.is_false(result), "non-ground predicate"
        )
        return z3.is_true(result)

    for condition, code, site in faults:
        if truth(condition):
            return dict(backends.failed("semaprax.convert.v1", code), column=sites[site])
    if row.ty == "bool":
        value = str(truth(term)).lower()
    elif row.ty == "i64":
        value = str(model.eval(term).as_signed_long())
    elif truth(z3.fpIsNaN(term)):
        value = "nan"
    else:
        bits = model.eval(z3.fpToIEEEBV(term)).as_long()
        value = f"{bits:0{width // 4}x}"
    return dict(kind="returned", type=row.ty, value=value)


def observed(outcome):
    if outcome["kind"] == "failed":
        fault = outcome["status"]
        return backends.failed(fault["domain_id"], fault["code"])
    if outcome["kind"] != "returned":
        return dict(kind="unknown", detail=outcome["kind"])
    ty = outcome["type"]
    if ty in ("f32", "f64"):
        number = struct.unpack(
            ">f" if ty == "f32" else ">d", bytes.fromhex(outcome["value"])
        )[0]
        if math.isnan(number):
            return dict(outcome, value="nan")
    return outcome


def wrapper(row, wanted):
    """Transport a typed observation over the backends' i64 entry ABI."""
    call = row.function + "()"
    if row.ty == "i64":
        expected = (
            backends.failed(wanted["domain"], wanted["code"])
            if row.failure
            else backends.returned(wanted["value"])
        )
        return module([row], call), expected
    if row.ty == "bool":
        test = "x" if wanted["value"] == "true" else "!x"
    elif wanted["value"] == "nan":
        test = "x != x"
    else:
        literal = float_replay.spelling(wanted["value"], row.ty)
        test = f"x == {literal}"
        if int(wanted["value"], 16) % (1 << (len(wanted["value"]) * 4 - 1)) == 0:
            s = "f32" if row.ty == "f32" else ""
            op = "<" if literal.startswith("-") else ">"
            test += f" && (1.0{s} / x {op} 0.0{s})"
    return module(
        [row], f"let x = {call}; if {test} {{ 1 }} else {{ 0 }}"
    ), backends.returned("1")


LITERAL = re.compile(r"(?<![\w.])\d+(?:\.\d+(?:e-\d+)?)?(?:f32)?(?![\w.])")
CONVERSION = re.compile(r"\bi64_from_f64\(")
BUDGETS = {"interpreter": 32, "native": 6, "wasm": 6}


def literals(row):
    """List numeric magnitudes. Signs belong to the fixed expression shape."""
    return tuple(LITERAL.findall(row.expr))


def substitute(row, inputs):
    values = iter(inputs)
    return replace(row, expr=LITERAL.sub(lambda _: next(values), row.expr))


def magnitude(token):
    text = token.removesuffix("f32")
    return float(text) if "." in text else int(text)


def ending(token):
    return ".0f32" if token.endswith("f32") else ".0" if "." in token else ""


def simpler(token):
    """Propose whole magnitudes, simplest first, each exact in its type."""
    value = magnitude(token)
    whole = int(value)
    proposed = {0, 1, 2}
    if value == whole:
        proposed |= {whole >> 16, whole >> 1}
        if 0 < whole <= 1024:
            # Stepping down from a large rounding boundary would only replace it
            # with an arbitrary neighbour that rounds to the same value.
            proposed.add(whole - 1)
        proposed = {n for n in proposed if n < whole}
    return [f"{n}{ending(token)}" for n in sorted(proposed)]


def admitted(token, original):
    """Accept only a fixture literal or a canonical, simpler whole magnitude."""
    if token == original:
        return True
    if type(token) is not str or not re.fullmatch(
        r"(0|[1-9][0-9]{0,18})" + re.escape(ending(original)), token
    ):
        return False
    value, limit = int(magnitude(token)), magnitude(original)
    return value < limit if limit == int(limit) else value <= 2


def category(row, outcome):
    """Classify an outcome by what a reduction must not change."""
    if outcome["kind"] == "failed":
        column = outcome.get("column")
        # Columns move with literal lengths, so compare the lexical call index.
        site = column and sum(
            m.start() + 1 < column for m in CONVERSION.finditer(row.render())
        )
        return "failed", outcome["domain"], outcome["code"], site
    ty, value = outcome.get("type"), outcome["value"]
    if ty == "bool":
        return "returned", value
    if ty not in ("f32", "f64"):
        return ("returned",)
    if value == "nan":
        return "returned", "nan"
    number = struct.unpack(">f" if ty == "f32" else ">d", bytes.fromhex(value))[0]
    smallest = 2.0 ** (-126 if ty == "f32" else -1022)
    size = (
        "zero"
        if number == 0
        else "infinity"
        if math.isinf(number)
        else "subnormal"
        if abs(number) < smallest
        else "normal"
    )
    return "returned", size, math.copysign(1.0, number)


def evidence(row, reports, target):
    """Return a disagreement on one target with the categories it exhibits."""
    found = {r["target"]: r for r in reports if r["name"] == row.name}
    record = found.get(target)
    if record is None or record["status"] != "disagreement":
        return None, None
    # A backend observes a predicate, so its class comes from the interpreter.
    return record, [
        category(row, r[side])
        for r in (found["interpreter"], record)
        for side in ("expected", "actual")
    ]


def minimize(checker, row, reports, target, predictor):
    """Shrink literals greedily while the same kind of disagreement remains."""
    record, wanted = evidence(row, reports, target)
    hosts = {} if target == "interpreter" else {target: checker.hosts[target]}
    best = literals(row)
    seen, used, changed = {best}, 0, True
    while changed and used < BUDGETS[target]:
        changed = False
        trials = [
            (*best[:i], token, *best[i + 1 :])
            for i, current in enumerate(best)
            for token in simpler(current)
        ]
        for trial in trials:
            if trial in seen:
                continue
            if used == BUDGETS[target]:
                break
            seen.add(trial)
            used += 1
            candidate = substitute(row, trial)
            result, kept = evidence(
                candidate, execute(checker, [candidate], predictor, hosts), target
            )
            if result is not None and kept == wanted:
                best, record, changed = trial, result, True
                break
    return substitute(row, best), dict(
        record,
        original_inputs=list(literals(row)),
        inputs=list(best),
        probes=used,
    )


def execute(checker, rows, predictor, hosts=None):
    hosts = checker.hosts if hosts is None else hosts
    source = module(rows)

    def unavailable(row, status, detail):
        return dict(
            name=row.name,
            key=row.key,
            target="interpreter",
            status=status,
            detail=detail,
        )

    try:
        raw, _ = review.compile_snapshot(checker.compiler, source, checker.binary)
    except subprocess.TimeoutExpired:
        return [unavailable(r, "timeout", "compiler graph") for r in rows]
    except ValueError as exc:
        if "refused input" not in str(exc):
            raise
        return [unavailable(r, "rejected", str(exc)) for r in rows]
    graph = review.decode(raw)
    nodes = {n["id"]: n for n in graph["nodes"]}
    regression.require(
        len(nodes) == len(graph["nodes"]) and not graph["permits"],
        "invalid checked graph",
    )
    reports = []
    with tempfile.TemporaryDirectory(prefix="float-operations-") as work:
        work = Path(work)
        (work / "probe.spx").write_bytes(source)
        for row in rows:
            node = nodes[row.case]
            try:
                wanted = predictor(row, node)
                execution = regression.evaluate(
                    checker.compiler,
                    work,
                    source,
                    dict(revision=graph["revision"]),
                    node,
                    [],
                )
                actual = observed(execution["outcome"])
                if actual["kind"] == "failed" and row.failure:
                    actual["column"] = runtime_column(
                        checker.compiler, work, row, actual
                    )
            except (ValueError, KeyError, z3.Z3Exception) as exc:
                status = (
                    "rejected"
                    if "refused input" in str(exc)
                    else "unsupported"
                    if "unsupported float expression" in str(exc)
                    else "malformed"
                )
                reports.append(unavailable(row, status, str(exc)))
                continue
            except subprocess.TimeoutExpired:
                reports.append(unavailable(row, "timeout", "interpreter"))
                continue
            except ops.Inconclusive as exc:
                reports.append(unavailable(row, exc.status, exc.detail))
                continue
            record = operation_data.compare(row, wanted, actual, "interpreter")
            reports.append(record)
            if record["status"] == "agreed" and row.name in REPRESENTATIVES:
                probe, expected = wrapper(row, wanted)
                for lane, host in hosts.items():
                    result = backends.execute(lane, checker.compiler, host, probe)
                    checked = operation_data.compare(row, expected, result, lane)
                    if checked["status"] != "agreed":
                        checked["source"] = probe.decode()
                    reports.append(checked)
    return reports


def describe(row, record):
    """Attach the standalone source and entry point of one finding."""
    record.setdefault("source", module([row]).decode())
    record["function"] = row.case if record["target"] == "interpreter" else "app.main"


def replay(checker, report, predictor=predict):
    """Rerun disagreements from fixed case names and validated magnitudes."""
    regression.require(
        type(report) is dict
        and report.get("schema") == SCHEMA
        and type(report.get("rows")) is list,
        "expected a float operation report",
    )
    items = [r for r in report["rows"] if r["status"] == "disagreement"]
    regression.require(items, "report has no disagreement to replay")
    regression.require(
        len(items) <= len(CASES) + len(REPRESENTATIVES) * len(backends.LANES),
        "too many replay rows",
    )
    by_name = {r.name: r for r in CASES}
    planned = []
    for item in items:
        row, inputs, target = by_name.get(item["name"]), item["inputs"], item["target"]
        regression.require(
            row is not None and row.key == item["key"],
            "recorded case no longer exists",
        )
        original = literals(row)
        regression.require(
            type(inputs) is list
            and len(inputs) == len(original)
            and all(map(admitted, inputs, original)),
            "invalid recorded values",
        )
        row = substitute(row, inputs)
        # Report source is only compared, never executed. A backend entry
        # depends on the prediction, so only its checked function is compared.
        source = item["source"]
        regression.require(
            type(source) is str
            and (
                source == module([row]).decode()
                if target == "interpreter"
                else source.startswith("module ops;\n" + row.render())
            ),
            "recorded source drift",
        )
        regression.require(
            target == "interpreter"
            or target in checker.hosts
            and row.name in REPRESENTATIVES,
            f"replay needs the {target} host and a representative case",
        )
        planned.append((row, inputs, target))
    results = []
    for row, inputs, target in planned:
        hosts = {} if target == "interpreter" else {target: checker.hosts[target]}
        for record in execute(checker, [row], predictor, hosts):
            record["inputs"] = list(inputs)
            describe(row, record)
            results.append(record)
    states = {r["status"] for r in results}
    return dict(
        schema="semaprax.operation-floats-replay.v1",
        status="disagreement"
        if "disagreement" in states
        else "agreed"
        if states == {"agreed"}
        else "incomplete",
        rows=results,
    )


def run(checker, selected=(), predictor=predict):
    rows = [r for r in CASES if not selected or r.name in selected]
    regression.require(
        rows and set(selected) <= {r.name for r in rows}, "unknown float case"
    )
    table = encoder_inventory.check(CASES)
    reports = execute(checker, rows, predictor)
    totals = dict.fromkeys(ops.STATUSES, 0)
    by_name = {r.name: r for r in rows}
    for record in reports:
        totals[record["status"]] += 1
        if record["status"] != "agreed":
            row = by_name[record["name"]]
            if record["status"] == "disagreement":
                row, reduced = minimize(
                    checker, row, reports, record["target"], predictor
                )
                record.update(reduced)
            describe(row, record)
    complete = table["status"] == "complete" and totals["agreed"] == len(reports)
    return dict(
        schema=SCHEMA,
        compiler=checker.binary,
        solver=z3.get_version_string(),
        status="disagreement"
        if totals["disagreement"]
        else "incomplete"
        if not complete
        else "selection_agreed"
        if selected
        else "agreed",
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
        if args.compiler or args.only or args.replay or hosts:
            parser.error("--inventory runs alone")
        table = encoder_inventory.check(CASES)
        sys.stdout.buffer.write(review.encode(table))
        return 3 if table["status"] != "complete" else 0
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
        print(f"float operations: {error}", file=sys.stderr)
        return 2
    sys.stdout.buffer.write(review.encode(report))
    return {"disagreement": 1, "incomplete": 3}.get(report["status"], 0)


if __name__ == "__main__":
    sys.exit(main())
