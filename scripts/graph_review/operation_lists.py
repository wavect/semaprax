"""Check text-list, integer-list and sort encodings against checked execution."""

import argparse
import ast
from dataclasses import dataclass, replace
from functools import partial
from pathlib import Path
import subprocess
import sys

sys.path.insert(0, str(Path(__file__).resolve().parent))
import z3  # noqa: E402

import list_contracts as integers  # noqa: E402
import operation_backends as backends  # noqa: E402
import operation_coverage as ops  # noqa: E402
import operation_data as data  # noqa: E402
import operation_inventory as inventory  # noqa: E402
import record_contracts as records  # noqa: E402
import regression  # noqa: E402
import review  # noqa: E402
import text_list_contracts as texts  # noqa: E402

SORT = "list:core.vec.sort"
ENCODERS = {"text": texts, "list": integers}
# A new expression kind needs review, and a row if it is a literal.
KINDS = {
    "text": {
        "place",
        "bool",
        "usize",
        "borrowed_utf8_literal",
        "call",
        "unary",
        "binary",
    },
    "list": {"place", "usize", "int", "call", "binary"},
}
STRUCTURE = {"place", "call", "unary", "binary"}
FAULTING = {
    "text:core.vec.str-at",
    "text:binary:-:usize",
    "list:core.vec.get",
    "list:binary:-:usize",
}
COMPARISONS = {"eq": "==", "ne": "!=", "lt": "<", "le": "<=", "gt": ">", "ge": ">="}
LOW, HIGH = inventory.RANGES["i64"]
OUT_OF_RANGE = ("semaprax.vec.v1", 2)
UNDERFLOW = ("semaprax.arithmetic.v1", 2)
BATCH = 12
SHRINK_BUDGET = 24
REPRESENTATIVES = {
    "text-at-second",
    "text-contains-overlap",
    "text-sub-under",
    "sort-mixed-0",
    "sort-empty",
}


@dataclass(frozen=True)
class Case(data.Case):
    # A returned integer (booleans are 0 or 1), or a failing (domain, code).
    expected: int | tuple = 0
    result: str = "bool"

    @property
    def engine(self):
        return self.key.partition(":")[0]

    @property
    def sorter(self):
        return "data.sorted." + self.name

    def render(self):
        label = self.name.replace("-", "_")
        # vec_of renumbers temporaries in the authenticated clone helper.
        element = "string" if self.engine == "text" else "i64"
        vector = f"vec_with_capacity<{element}>({len(self.argument)}usize)"
        for item in self.argument:
            value = records.quote_text(item) if element == "string" else str(item)
            vector = f"vec_push<{element}>({vector}, {value})"
        helper, body = "", self.body
        if self.key == SORT:
            # The exact sort body that the production profile admits.
            helper = (
                f'@id("{self.sorter}") fn sorted_{label}(v: Vec<i64>) -> Vec<i64>'
                f" requires v.len() <= {integers.BOUND}usize"
                " ensures result.len() == v.len()"
                " { let mut w = v.clone(); w.sort(); w }\n"
            )
            body = f"let w = sorted_{label}(v); {body}"
        answer = "answer" if self.result == "i64" else data.observe("answer")
        return (
            helper
            + f'@id("{self.target}") fn probe_{label}(v: borrow Vec<{element}>)'
            + f" -> {self.result} {{ {body} }}\n"
            + f'@id("{self.case}") fn case_{label}() -> i64 {{ let values = {vector}; '
            + f"let answer = probe_{label}(values); {answer} }}\n"
        )


def row(name, key, body, argument, expected, result="bool"):
    return Case(
        name,
        key,
        body,
        tuple(argument),
        failure=type(expected) is tuple,
        expected=expected if type(expected) is tuple else int(expected),
        result=result,
    )


def ordered(op, order):
    """Compute a comparison from the sign of left minus right."""
    return {
        "==": order == 0,
        "!=": order != 0,
        "<": order < 0,
        "<=": order <= 0,
        ">": order > 0,
        ">=": order >= 0,
    }[op]


def text_cases():
    size = "vec_len<string>(v)"

    def at(index):
        return f"vec_str_at(v, {index}usize)"

    def starts(needle, index=0):
        return f'str_starts_with({at(index)}, str"{needle}")'

    def contains(needle):
        return f'str_contains({at(0)}, str"{needle}")'

    for name, key, body, words, expected in (
        ("at-first", "core.vec.str-at", at(0) + ' == str"é"', ("é", "b"), 1),
        ("at-second", "core.vec.str-at", at(1) + ' == str"🚀"', ("é", "🚀"), 1),
        ("at-empty-word", "core.vec.str-at", at(0) + ' == str""', ("",), 1),
        ("at-none", "core.vec.str-at", at(0) + ' == str"a"', (), OUT_OF_RANGE),
        ("at-end", "core.vec.str-at", at(1) + ' == str"a"', ("a",), OUT_OF_RANGE),
        ("len", "core.vec.len", size + " == 3usize", ("", "é", "b"), 1),
        ("len-none", "core.vec.len", size + " == 0usize", (), 1),
        # A decomposed needle does not match the precomposed character.
        ("starts", "core.str.starts_with", starts("e\u0301"), ("\u00e9cole",), 0),
        ("starts-yes", "core.str.starts_with", starts("é", 1), ("x", "é!"), 1),
        ("starts-empty", "core.str.starts_with", starts(""), ("",), 1),
        ("starts-long", "core.str.starts_with", starts("ab"), ("a",), 0),
        ("starts-inner", "core.str.starts_with", starts("b"), ("ab",), 0),
        # Both characters encode with the same first byte.
        ("starts-byte", "core.str.starts_with", starts("è"), ("é",), 0),
        ("contains", "core.str.contains", contains("é"), ("a\0é",), 1),
        ("contains-empty", "core.str.contains", contains(""), ("",), 1),
        ("contains-overlap", "core.str.contains", contains("aba"), ("xbaba",), 1),
        ("contains-absent", "core.str.contains", contains("aa"), ("aba",), 0),
        ("contains-emoji", "core.str.contains", contains("🚀"), ("é🚀",), 1),
        ("contains-byte", "core.str.contains", contains("🚀"), ("🚁",), 0),
        ("bool", "literal:bool", starts("a") + " == true", ("a",), 1),
        ("word", "literal:borrowed_utf8_literal", at(0) + ' != str"é"', ("é",), 0),
        (
            "wide",
            "literal:usize",
            size + " + 4294967294usize == 4294967295usize",
            ("a",),
            1,
        ),
        ("add", "binary:+:usize", size + " + 2usize == 3usize", ("a",), 1),
        ("sub", "binary:-:usize", size + " - 1usize == 0usize", ("a",), 1),
        ("sub-under", "binary:-:usize", size + " - 1usize == 0usize", (), UNDERFLOW),
        # The first operand to fail selects the status.
        (
            "sub-first",
            "binary:-:usize",
            f'{size} - 1usize == 0usize && {at(0)} == str"a"',
            (),
            UNDERFLOW,
        ),
        (
            "at-before-sub",
            "core.vec.str-at",
            f'{at(0)} == str"a" && {size} - 1usize == 0usize',
            (),
            OUT_OF_RANGE,
        ),
        (
            "and-lazy",
            "binary:&&:bool",
            f'{size} > 0usize && {at(0)} == str"a"',
            (),
            0,
        ),
        (
            "or-lazy",
            "binary:||:bool",
            f'{size} == 0usize || {at(0)} == str"a"',
            (),
            1,
        ),
        ("not", "unary:!:bool", "!" + starts("a"), ("b",), 1),
        ("not-true", "unary:!:bool", "!" + starts("a"), ("a",), 0),
    ):
        yield row("text-" + name, "text:" + key, body, words, expected)
    for label, op in COMPARISONS.items():
        for count in range(3):
            yield row(
                f"text-usize-{label}-{count}",
                f"text:binary:{op}:usize",
                f"{size} {op} 1usize",
                "abc"[:count],
                ordered(op, count - 1),
            )
    for suffix, words in (("same", ("é", "é")), ("other", ("é", "e\u0301"))):
        for label, op in (("eq", "=="), ("ne", "!=")):
            yield row(
                f"text-str-{label}-{suffix}",
                f"text:binary:{op}:str",
                f"{at(0)} {op} {at(1)}",
                words,
                (suffix == "same") == (op == "=="),
            )
    for words in (("a",), ("b",), ("a", "c"), ("b", "c")):
        left, right = len(words) == 1, words[0] == "a"
        suffix = f"{int(left)}{int(right)}"
        for label, op, expected in (
            ("eq", "==", left == right),
            ("ne", "!=", left != right),
            ("and", "&&", left and right),
            ("or", "||", left or right),
        ):
            yield row(
                f"text-bool-{label}-{suffix}",
                f"text:binary:{op}:bool",
                f"({size} == 1usize) {op} {starts('a')}",
                words,
                expected,
            )


def integer_cases():
    size = "vec_len<i64>(v)"

    def at(index, name="v"):
        return f"vec_get<i64>({name}, {index}usize)"

    for name, key, body, items, expected, result in (
        ("len", "core.vec.len", size + " == 2usize", (4, 4), 1, "bool"),
        ("get-first", "core.vec.get", at(0), (LOW, HIGH), LOW, "i64"),
        ("get-last", "core.vec.get", at(1), (LOW, HIGH), HIGH, "i64"),
        ("get-none", "core.vec.get", at(0), (), OUT_OF_RANGE, "i64"),
        ("get-end", "core.vec.get", at(1), (1,), OUT_OF_RANGE, "i64"),
        ("int", "literal:int", at(0) + " == 7", (7,), 1, "bool"),
        ("usize", "literal:usize", size + " < 4294967295usize", (), 1, "bool"),
        (
            "sub",
            "binary:-:usize",
            f"vec_get<i64>(v, {size} - 1usize)",
            (5, -9),
            -9,
            "i64",
        ),
        (
            "sub-under",
            "binary:-:usize",
            f"vec_get<i64>(v, {size} - 1usize)",
            (),
            UNDERFLOW,
            "i64",
        ),
    ):
        yield row("list-" + name, "list:" + key, body, items, expected, result)
    for label, op in COMPARISONS.items():
        for suffix, a, b in (
            ("less", LOW, HIGH),
            ("equal", HIGH, HIGH),
            ("more", HIGH, LOW),
        ):
            order = (a > b) - (a < b)
            expected = ordered(op, order)
            yield row(
                f"list-i64-{label}-{suffix}",
                f"list:binary:{op}:i64",
                f"{at(0)} {op} {at(1)}",
                (a, b),
                expected,
            )
            count = order + 1
            yield row(
                f"list-usize-{label}-{suffix}",
                f"list:binary:{op}:usize",
                f"{size} {op} 1usize",
                (3, 3)[:count],
                expected,
            )
    for name, items, positions in (
        ("single", (-7,), (0,)),
        ("pair", (2, 1), (0, 1)),
        ("ordered", (1, 2, 3), (1,)),
        ("same", (5, 5, 5), (1,)),
        ("mixed", (3, -1, 3, HIGH, LOW), range(5)),
        ("full", (8, -7, 6, 5, -4, 3, 2, 1), (0, integers.BOUND - 1)),
    ):
        for index in positions:
            yield row(
                f"sort-{name}-{index}",
                SORT,
                at(index, "w"),
                items,
                sorted(items)[index],
                "i64",
            )
    yield row("sort-empty", SORT, "vec_len<i64>(w) == 0usize", (), 1)
    yield row("sort-len", SORT, "vec_len<i64>(w) == 3usize", (2, 2, 1), 1)
    yield row("sort-past", SORT, at(1, "w"), (4,), OUT_OF_RANGE, "i64")


CASES = (*text_cases(), *integer_cases())


def vocabulary(module):
    """Read builtin IDs and the expression kinds dispatched by `term`."""
    tree = ast.parse(Path(module.__file__).read_text("utf-8"))
    callees = {
        n.value
        for n in ast.walk(tree)
        if isinstance(n, ast.Constant)
        and isinstance(n.value, str)
        and n.value.startswith("core.")
    }
    (term,) = [
        n for n in ast.walk(tree) if isinstance(n, ast.FunctionDef) and n.name == "term"
    ]
    kinds = {
        c.value
        for n in ast.walk(term)
        if isinstance(n, ast.Compare)
        and isinstance(n.left, ast.Name)
        and n.left.id == "kind"
        for side in n.comparators
        for c in ast.walk(side)
        if isinstance(c, ast.Constant)
    }
    return callees, kinds


def admitted(engine, family, op, ty):
    """Offer one typed operator to the production lowerer."""
    values = {"bool": z3.BoolVal(True), "usize": 1}
    env = {"x": values.get(ty, z3.IntVal(0))}
    operand = dict(kind="place", type_id=ty, place=dict(root="x", projections=[]))
    children = (
        dict(left=operand, right=operand) if family == "binary" else dict(value=operand)
    )
    expr = dict(kind=family, op=op, type_id=ty, **children)
    try:
        if engine == "text":
            texts.Case([""], 0).term(expr, env, z3.BoolVal(True), [])
        else:
            integers.term(expr, env)
    except ValueError as error:
        return str(error)
    return None


def check(rows=CASES):
    problems, supported, refused = [], set(), {}
    for engine, module in ENCODERS.items():
        callees, kinds = vocabulary(module)
        supported.update(f"{engine}:{name}" for name in callees)
        supported.update(f"{engine}:literal:{k}" for k in kinds - STRUCTURE)
        for kind in sorted(kinds ^ KINDS[engine]):
            problems.append(f"review changed expression kind {engine}:{kind}")
        for family in ("binary", "unary"):
            for ty in (*inventory.TYPES, "str"):
                for op in inventory.OPERATORS:
                    key = f"{engine}:{family}:{op}:{ty}"
                    reason = admitted(engine, family, op, ty)
                    if reason is None:
                        supported.add(key)
                    else:
                        refused.setdefault(reason, []).append(key)
    if len({r.name for r in rows}) != len(rows):
        problems.append("duplicate case name")
    for key in sorted(supported - {r.key for r in rows if not r.failure}):
        problems.append("missing row " + key)
    for key in sorted({r.key for r in rows} - supported):
        problems.append("stale row " + key)
    for key in sorted(FAULTING - {r.key for r in rows if r.failure}):
        problems.append("missing fault " + key)
    inputs = [r.argument for r in rows if r.key == SORT and not r.failure]
    for length in (0, 1, integers.BOUND):
        if length not in map(len, inputs):
            problems.append(f"missing sort length {length}")
    if not any(len(set(items)) < len(items) for items in inputs):
        problems.append("missing sort duplicate")
    return dict(supported=sorted(supported), unsupported=refused, problems=problems)


def operations(engine, node):
    """List the operation keys that occur in a checked expression."""
    if isinstance(node, list):
        for child in node:
            yield from operations(engine, child)
    elif isinstance(node, dict):
        kind = node.get("kind")
        if kind == "call":
            yield f"{engine}:{node['callee']}"
        elif kind in ("binary", "unary"):
            side = node["left" if kind == "binary" else "value"]
            yield f"{engine}:{kind}:{node['op']}:{side['type_id']}"
        elif kind in KINDS[engine] - STRUCTURE:
            yield f"{engine}:literal:{kind}"
        for child in node.values():
            yield from operations(engine, child)


def ground(items):
    """Pin symbolic elements, so the sort encoding sees the terms it proves with."""
    values = [z3.Int(f"x{i}") for i in range(len(items))]
    return values, [x == item for x, item in zip(values, items, strict=True)]


def solve(value, path, faults=()):
    """Return the only outcome the ground terms allow."""

    def decide():
        state = solver.check()
        if state == z3.unknown:
            why = solver.reason_unknown()
            raise ops.Inconclusive("timeout" if "timeout" in why else "unknown", why)
        return state == z3.sat

    if type(value) in (bool, int):
        value = z3.IntVal(int(value))
    elif z3.is_bool(value):
        value = z3.If(value, z3.IntVal(1), z3.IntVal(0))
    solver = z3.Solver()
    solver.set(timeout=ops.SOLVER_TIMEOUT_MS, random_seed=0)
    result = z3.FreshInt()
    solver.add(*path, result == value)
    guards = []
    for guard, status in faults:
        selected = z3.FreshBool()
        solver.add(selected == guard)
        guards.append((selected, status))
    # An encoding without a value, or with two, is wrong even if one matches.
    if not decide():
        return dict(kind="undefined")
    model = solver.model()
    for selected, status in guards:
        if z3.is_true(model.eval(selected, model_completion=True)):
            return backends.failed(*status)
    answer = model.eval(result, model_completion=True)
    found = dict(kind="returned", value=answer.as_long())
    solver.add(result != answer)
    if decide():
        other = solver.model().eval(result, model_completion=True)
        found["alternative"] = other.as_long()
    return found


def status(domain, category):
    failure = texts.fault_status(domain, category)
    return failure["domain_id"], failure["code"]


def checked_sort(checker, row, nodes):
    # The vector constructor in the driver adds an empty loan plan to the
    # compiler-generated clone. Run the unmodified proof profile on the
    # declarations alone and authenticate the driver's entire clone as well.
    declarations = row.render().split(f'@id("{row.case}")')[0]
    source = (
        "module data;\n" + declarations + '@id("app.main") fn main() -> i64 { 0 }\n'
    ).encode()
    wire, _ = review.compile_snapshot(checker.compiler, source, checker.binary)
    isolated = {n["id"]: n for n in review.decode(wire)["nodes"]}
    limit, sorts, clone = integers.profile(isolated, isolated[row.sorter])
    empty = dict(
        kind="loan_plan",
        schema="semaprax.loan-plan.v1",
        loans=[],
        endpoints=[],
        edges=[],
    )
    regression.require(
        sorts
        and len(row.argument) <= limit
        and nodes[clone] in (isolated[clone], dict(isolated[clone], loans=empty))
        and nodes[row.sorter]["body"] == isolated[row.sorter]["body"],
        "checked sort drift",
    )


def predict(checker, row, nodes):
    root = nodes[row.target]
    (param,), body = root["params"], root["body"]
    statements, tail = body["statements"], body["tail"]
    reached = set(operations(row.engine, tail))
    if row.engine == "text":
        regression.require(
            param["type_id"] == texts.TEXT_VECTOR
            and not statements
            and row.key in reached,
            "checked operation drift",
        )
        # Use the word table of the production proof, plus this row's inputs.
        _, words = texts.representatives({root["id"]: root})
        words = list(dict.fromkeys([*words, *row.argument]))
        engine = texts.Case(words, len(row.argument))
        path = [
            x == words.index(word)
            for x, word in zip(engine.values, row.argument, strict=True)
        ]
        faults = []
        value = engine.term(
            tail, {param["id"]: engine.values}, z3.BoolVal(True), faults
        )
        return solve(value, path, [(g, status(d, c)) for g, d, c in faults])
    regression.require(param["type_id"] == integers.VECTOR, "checked operation drift")
    values, path = ground(row.argument)
    env = {param["id"]: values}
    if row.key == SORT:
        (binding,) = statements
        regression.require(
            binding["kind"] == "let"
            and integers.place(integers.argument(binding["value"], row.sorter))
            == param["id"],
            "checked sort drift",
        )
        checked_sort(checker, row, nodes)
        env[binding["binding"]["id"]] = integers.sorted_elements(values, path)
    else:
        regression.require(
            not statements and row.key in reached, "checked operation drift"
        )
    try:
        value = integers.term(tail, env)
    except integers.Fault as fault:
        return backends.failed(*status(*fault.args))
    return solve(value, path)


def smaller(argument):
    """Propose shorter vectors, then simpler elements."""
    for i in range(len(argument)):
        yield argument[:i] + argument[i + 1 :]
    for i, item in enumerate(argument):
        if isinstance(item, str):
            simpler = [item[:j] + item[j + 1 :] for j in range(len(item))]
        else:
            simpler = [n for n in ops.simpler(item) if inventory.typed("i64", n)]
        for other in simpler:
            yield (*argument[:i], other, *argument[i + 1 :])


def check_expected(row, report):
    wanted = (
        backends.failed(*row.expected)
        if row.failure
        else dict(kind="returned", value=row.expected)
    )
    if report["status"] == "agreed" and report["actual"] != wanted:
        report["status"] = "disagreement"
        report["detail"] = "both engines missed the independent expected outcome"


def budget(target):
    return SHRINK_BUDGET if target == "interpreter" else data.BACKEND_PROBES


def minimize(checker, row, record, predictor):
    """Preserve the disagreement category on the original target."""
    best, used, seen, steps = row, 0, {row.argument}, []
    target = record["target"]
    # Independent answers apply only to the original input.
    if "detail" not in record:
        while used < budget(target):
            for index, argument in enumerate(smaller(best.argument)):
                if argument in seen:
                    continue
                seen.add(argument)
                used += 1
                trial = replace(best, argument=argument)
                found = data.probe(checker, trial, target, predictor)
                if (
                    found["target"] == target
                    and found["status"] == "disagreement"
                    and data.category(found) == data.category(record)
                ):
                    best = trial
                    steps.append(index)
                    break
                if used == budget(target):
                    break
            else:
                break
    return dict(
        argument=list(best.argument),
        steps=steps,
        probes=used,
        function=best.case,
        source=data.module([best]).decode(),
    )


def replay(checker, report):
    """Rebuild only trusted cases and bounded reduction steps before execution."""
    regression.require(
        type(report) is dict
        and report.get("schema") == "semaprax.operation-lists.v1"
        and type(report.get("rows")) is list,
        "expected a list report",
    )
    trusted = {r.name: r for r in CASES}
    verified = {}
    for item in report["rows"]:
        if item["status"] != "disagreement":
            continue
        row, target = trusted[item["name"]], item["target"]
        regression.require(
            target == "interpreter" or target in checker.hosts, "missing replay host"
        )
        reduced = item["minimized"]
        steps = reduced["steps"]
        regression.require(
            type(steps) is list
            and len(steps) <= budget(target)
            and data.module([row]).decode() == item["source"],
            "invalid list fixture",
        )
        for step in steps:
            options = list(smaller(row.argument))
            regression.require(
                type(step) is int and 0 <= step < len(options), "invalid list step"
            )
            row = replace(row, argument=options[step])
        regression.require(
            (row.name, target) not in verified
            and data.module([row]).decode() == reduced["source"]
            and list(row.argument) == reduced["argument"],
            "duplicate or altered fixture",
        )
        verified[(row.name, target)] = row
    regression.require(verified, "no disagreement to replay")
    rows = []
    for (name, target), row in verified.items():
        result = data.probe(checker, row, target, partial(predict, checker))
        if row == trusted[name]:
            check_expected(row, result)
        rows.append(result)
    states = {r["status"] for r in rows}
    return dict(
        schema="semaprax.operation-lists-replay.v1",
        rows=rows,
        status="disagreement"
        if "disagreement" in states
        else "agreed"
        if states == {"agreed"}
        else "incomplete",
    )


def run(checker, selected=(), predictor=None):
    if predictor is None:
        predictor = partial(predict, checker)
    rows = [r for r in CASES if not selected or r.name in selected]
    regression.require(
        rows and set(selected) <= {r.name for r in rows}, "unknown list case"
    )
    table = check()
    reports = []
    for offset in range(0, len(rows), BATCH):
        reports.extend(
            data.execute(
                checker,
                rows[offset : offset + BATCH],
                predictor,
                representatives=REPRESENTATIVES,
            )
        )
    totals = dict.fromkeys(ops.STATUSES, 0)
    by_name = {r.name: r for r in rows}
    for report in reports:
        r = by_name[report["name"]]
        check_expected(r, report)
        if report["status"] == "disagreement":
            report["minimized"] = minimize(checker, r, report, predictor)
        totals[report["status"]] += 1
        if report["status"] != "agreed":
            report.update(function=r.case, source=data.module([r]).decode())
    complete = not table["problems"] and totals["agreed"] == len(reports)
    state = "selection_agreed" if selected else "agreed"
    if not complete:
        state = "disagreement" if totals["disagreement"] else "incomplete"
    return dict(
        schema="semaprax.operation-lists.v1",
        compiler=checker.binary,
        solver=z3.get_version_string(),
        status=state,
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
    parser.add_argument("--only", action="append", default=[], metavar="CASE")
    parser.add_argument("--replay", type=Path, metavar="REPORT")
    parser.add_argument("--inventory", action="store_true")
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
    try:
        checker = ops.Checker(args.compiler, hosts=hosts)
        if args.replay:
            regression.require(not args.only, "--replay selects its own cases")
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
        print(f"list operations: {error}", file=sys.stderr)
        return 2
    sys.stdout.buffer.write(review.encode(report))
    return {"disagreement": 1, "incomplete": 3}.get(report["status"], 0)


if __name__ == "__main__":
    sys.exit(main())
