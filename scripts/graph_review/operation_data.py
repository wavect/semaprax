"""Checked concrete rows for the text, vector and map contract encoders."""

import argparse
import ast
import copy
import re
from dataclasses import dataclass, replace
from pathlib import Path
import subprocess
import sys
import tempfile

sys.path.insert(0, str(Path(__file__).resolve().parent))
import z3  # noqa: E402

import list_lookup  # noqa: E402
import map_terms  # noqa: E402
import operation_backends as backends  # noqa: E402
import operation_coverage as ops  # noqa: E402
import record_contracts as records  # noqa: E402
import record_utf8  # noqa: E402
import regression  # noqa: E402
import review  # noqa: E402

SCHEMA = "semaprax.operation-data.v1"


@dataclass(frozen=True)
class Case:
    name: str
    key: str
    body: str
    argument: str | tuple | None = None
    failure: bool = False

    @property
    def case(self):
        return "data.case." + self.name

    @property
    def target(self):
        return "data.target." + self.name

    def render(self):
        label = self.name.replace("-", "_")
        body = self.body
        if isinstance(self.argument, str):
            param, call = "", f"probe_{label}()"
            body = f"let t = {records.quote_text(self.argument)}; {body}"
        elif isinstance(self.argument, tuple):
            param = "v: borrow Vec<i64>"
            elements = ", ".join(map(str, self.argument))
            call = f"let values = vec_of<i64>({elements}); probe_{label}(values)"
        else:
            param, call = "", f"probe_{label}()"
        return (
            f'@id("{self.target}") fn probe_{label}({param}) -> i64 {{ {body} }}\n'
            f'@id("{self.case}") fn case_{label}() -> i64 {{ {call} }}\n'
        )


def observe(expr):
    return f"if {expr} {{ 1 }} else {{ 0 }}"


def cases():
    for name, operation, text, body, fault in (
        ("empty", "len", "", "string_len(t)", False),
        ("bytes", "len", "é🦀", "string_len(t)", False),
        ("prefix", "starts_with", "é", observe('string_starts_with(t, "é")'), False),
        ("contains", "contains", "a\0é", observe('string_contains(t, "é")'), False),
        ("absent", "contains", "é", observe('string_contains(t, "é")'), False),
        ("join", "concat", "é", observe('string_concat(t, "é") == "éé"'), False),
        ("overlap", "find", "ababa", 'string_find(t, "aba", 1)', False),
        ("find-empty", "find", "é", 'string_find(t, "", 2)', False),
        ("past", "find", "", 'string_find(t, "", 1)', True),
        ("negative", "find", "a", 'string_find(t, "a", -1)', True),
        ("slice", "slice", "é🦀", observe('string_slice(t, 2, 6) == "🦀"'), False),
        ("split-byte", "slice", "é", "string_len(string_slice(t, 1, 2))", True),
        ("range-first", "slice", "é", "string_len(string_slice(t, 1, 3))", True),
        (
            "lazy",
            "slice",
            "",
            observe('string_len(t) == 0 || string_slice(t, 0, 1) == "a"'),
            False,
        ),
    ):
        yield Case(name, "core.string." + operation, body, text, fault)
    for name, body in (
        (
            "slice-twice",
            observe(
                "string_len(string_slice(t, 0, 1)) == string_len(string_slice(t, 0, 1))"
            ),
        ),
        (
            "slice-lazy-second",
            observe(
                'false && string_slice(t, 0, 1) == "a" || string_slice(t, 0, 1) == "b"'
            ),
        ),
    ):
        yield Case(name, "core.string.slice", body, "", True)
    for name, text, offset, fault in (
        ("char", "x🦀", 1, False),
        ("continuation", "🦀", 2, True),
        ("end", "", 0, True),
    ):
        expr = f"str_char_at(string_as_str(t), {offset}usize) == '🦀'"
        yield Case(name, "core.str.char-at", observe(expr), text, fault)
    for name, text, body, fault in (
        ("usize-zero", "", observe("usize_from_i64(0) == 0usize"), False),
        ("usize-negative", "", observe("usize_from_i64(-1) == 0usize"), True),
    ):
        yield Case(name, "core.num.usize_from_i64", body, text, fault)
    for name, text, ordinal in (
        ("ordinal-unicode", "é🦀", 1),
        ("ordinal-negative", "é", -1),
        ("ordinal-end", "é", 1),
    ):
        yield Case(
            name,
            "data.string_scalar_at",
            f"string_scalar_at(string_as_str(t), {ordinal})",
            text,
        )
    for name, text, suffix in (
        ("suffix-match", "aé", "é"),
        ("suffix-absent", "éa", "é"),
        ("suffix-empty", "é", ""),
    ):
        yield Case(
            name,
            "data.string_ends_with",
            observe(f'string_ends_with(string_as_str(t), str"{suffix}")'),
            text,
        )
    for name, items, index, fault in (
        ("last", (-7, 42), 1, False),
        ("at-end", (1,), 1, True),
        ("no-items", (), 0, True),
    ):
        yield Case(name, "core.vec.get", f"vec_get<i64>(v, {index}usize)", items, fault)
    for name, items in (("skipped", ()), ("first", (17,))):
        yield Case(
            name,
            "core.vec.len",
            "if vec_len<i64>(v) == 0usize { 3 } else { vec_get<i64>(v, 0usize) }",
            items,
        )
    for label, data in MAP_INPUTS.items():
        yield from map_cases(label, data)


# Three distinct keys, then the values stored by the first three insertions.
# The third text key spells the first with a combining mark: '"é"'
MAP_INPUTS = {
    "int": (9, 2, 4, 7, 13, 19),
    "text": ("\u00e9", "", "e\u0301", 7, 13, 19),
}


def map_cases(label, data):
    """Render every map fixture of one key type from its keys and values."""
    textual = label == "text"
    a, b, third = (records.quote_text(k) if textual else str(k) for k in data[:3])
    x, y, z = data[3:]
    ctor = "map_new" if textual else "map_new<i64, i64>"
    empty = f"let mut m = {ctor}(2usize); "
    one = empty + f"m = map_set(m, {a}, {x}); "
    two = one + f"m = map_set(m, {b}, {y}); "
    again = two + f"m = map_set(m, {a}, {z}); "
    for name, op, body, fault in (
        ("new", "new", empty + observe("map_len(m) == 0usize"), False),
        ("update", "set", again + f"map_get_or(m, {a}, 0)", False),
        ("full", "set", two + f"m = map_set(m, {third}, 1); 0", True),
        ("len", "len", again + observe("map_len(m) == 2usize"), False),
        ("has", "has", two + observe(f"map_has(m, {b})"), False),
        ("missing", "get_or", one + f"map_get_or(m, {b}, 0)", False),
        ("key", "key_at", two + observe(f"map_key_at(m, 0usize) == {b}"), False),
        ("key-end", "key_at", one + observe(f"map_key_at(m, 1usize) == {a}"), True),
        ("value", "value_at", again + "map_value_at(m, 1usize)", False),
        ("value-empty", "value_at", empty + "map_value_at(m, 0usize)", True),
    ):
        key = "core.map." + op if textual else f"core.collection.map.{op}.v2"
        yield Case(label + "-" + name, key, body, failure=fault)


CASES = tuple(cases())
BY_NAME = {row.name: row for row in CASES}


def inventory(rows=CASES):
    """Discover the builtin IDs referenced in the production encoders."""
    keys = set()
    for module, prefixes in (
        (records, ("core.string.", "core.str.", "core.num.")),
        (record_utf8, ("core.string.", "core.str.")),
        (list_lookup, ("core.vec.",)),
        (map_terms, ("core.map.", "core.collection.map.")),
    ):
        tree = ast.parse(Path(module.__file__).read_text("utf-8"))
        keys.update(
            x.value
            for x in ast.walk(tree)
            if isinstance(x, ast.Constant)
            and isinstance(x.value, str)
            and x.value.startswith(prefixes)
            and not x.value.endswith(".")
        )
    # These source helpers are selected by name rather than a fixed builtin ID.
    tree = ast.parse(Path(records.__file__).read_text("utf-8"))
    strings = {
        n.value
        for n in ast.walk(tree)
        if isinstance(n, ast.Constant) and isinstance(n.value, str)
    }
    if "string_scalar_at" in strings:
        keys.add("data.string_scalar_at")
    if ".string_ends_with" in strings:
        keys.add("data.string_ends_with")
    # Byte view metadata and the suffix helper's shadowing guard are not calls.
    keys -= {"core.string.as-str", "core.string.from_str"}
    defined = {r.key for r in rows if not r.failure}
    regression.require(len({r.name for r in rows}) == len(rows), "duplicate case name")
    return dict(
        supported=sorted(keys),
        missing=sorted(keys - defined),
        stale=sorted({r.key for r in rows} - keys),
    )


def module(rows):
    return (
        "module data;\n"
        + "".join(r.render() for r in rows)
        + '@id("app.main") fn main() -> i64 { case_'
        + rows[0].name.replace("-", "_")
        + "() }\n"
    ).encode()


def calls(node):
    if isinstance(node, dict):
        if node.get("kind") == "call":
            yield node["callee"]
        for child in node.values():
            yield from calls(child)
    elif isinstance(node, list):
        for child in node:
            yield from calls(child)


SITE_ROWS = {"slice-twice", "slice-lazy-second"}


def slice_sites(row, body):
    """Bind checked call identities to byte columns in these ASCII fixtures."""

    def visit(node):
        if node.get("callee") == "core.string.slice":
            yield node["id"]
        for field in ("tail", "condition", "then", "else", "left", "right", "value"):
            child = node.get(field)
            if isinstance(child, dict):
                yield from visit(child)
        for arg in node.get("args", []):
            yield from visit(arg)

    line = row.render().splitlines()[0]
    regression.require(line.isascii(), "site fixture must be ASCII")
    columns = [m.start() + 1 for m in re.finditer(r"\bstring_slice\(", line)]
    sites = dict(zip(visit(body), columns, strict=True))
    regression.require(len(sites) == len(columns) == 2, "slice site drift")
    return sites


class SiteLower(records.Lower):
    """Record the checked call responsible for each emitted fault."""

    def __init__(self, nodes, root):
        super().__init__(nodes, root)
        self.emitting = None
        self.site_faults = []

    def lower(self, n, env):
        previous = self.emitting
        self.emitting = n
        try:
            return super().lower(n, env)
        finally:
            self.emitting = previous

    def fail_if(self, condition, overflow=None, *, adapter=None):
        regression.require(
            self.emitting.get("callee") == "core.string.slice",
            "unexpected fault emitter",
        )
        super().fail_if(condition, overflow, adapter=adapter)
        self.site_faults.append(self.emitting["id"])


def lower(row, nodes):
    root = nodes[row.target]
    body = root["body"]
    regression.require(
        row.key in set(calls(body)), "fixture did not reach expected builtin"
    )
    if isinstance(row.argument, str):
        engine = (
            SiteLower(nodes, root)
            if row.name in SITE_ROWS
            else records.Lower(nodes, root)
        )
        choices = sorted({row.argument, *records.literals(root)})
        engine.text_choices = choices
        value = record_utf8.field(row.argument, choices)
        (binding,) = body["statements"]
        regression.require(
            binding["kind"] == "let"
            and binding["value"]["kind"] == "string"
            and binding["value"]["value"] == row.argument,
            "text input drift",
        )
        env = {binding["binding"]["id"]: records.Term("string", value)}
        result, faults = engine.segment(body["tail"], env, "body")
        regression.require(result.kind == "i64", "expected i64 observation")
        if row.name in SITE_ROWS:
            sites = slice_sites(row, body)
            regression.require(
                sorted(
                    (site, fault.adapter)
                    for (_, fault), site in zip(faults, engine.site_faults, strict=True)
                )
                == sorted(
                    (site, ("semaprax.text.v1", code))
                    for site in sites
                    for code in (1, 2)
                ),
                "missing slice fault",
            )
            return result.value, [
                (guard, (*fault.adapter, sites[site]))
                for (guard, fault), site in zip(faults, engine.site_faults, strict=True)
            ]
        return result.value, [(guard, fault.adapter) for guard, fault in faults]
    if isinstance(row.argument, tuple):
        env = {root["params"][0]["id"]: [z3.IntVal(v) for v in row.argument]}
        value, safe = list_lookup.evaluate(body, env)
        return value, [(z3.Not(safe), ("semaprax.vec.v1", 2))]
    safety = []
    value = map_terms.term(body, {}, safety, z3.BoolVal(True))
    domain = "semaprax.map.v1" if row.key.startswith("core.map.") else "semaprax.map.v2"
    # Every map fixture's only fallible operations are sets followed by at most
    # one indexed read. The encoder emits their guards in evaluation order.
    checks = [
        name
        for name in calls(body)
        if name.split(".")[-1 if domain.endswith("v1") else -2]
        in ("set", "key_at", "value_at")
    ]
    regression.require(len(safety) == len(checks), "unexpected map safety obligations")
    return value, [
        (z3.Not(guard), (domain, 1 if ".set" in name else 2))
        for guard, name in zip(safety, checks, strict=True)
    ]


def predict(row, nodes):
    value, faults = lower(row, nodes)
    solver = z3.Solver()
    solver.set(timeout=ops.SOLVER_TIMEOUT_MS, random_seed=0)
    result = z3.FreshInt()
    solver.add(result == value)
    terms = []
    for guard, status in faults:
        selected = z3.FreshBool()
        solver.add(selected == guard)
        terms.append((selected, status))
    state = solver.check()
    if state == z3.unknown:
        why = solver.reason_unknown()
        raise ops.Inconclusive("timeout" if "timeout" in why else "unknown", why)
    regression.require(state == z3.sat, "inconsistent ground encoding")
    model = solver.model()
    for term, status in terms:
        if z3.is_true(model.eval(term)):
            regression.require(status is not None, "unclassified failure")
            if len(status) == 3:
                return dict(backends.failed(*status[:2]), column=status[2])
            return backends.failed(*status)
    answer = model.eval(result)
    regression.require(z3.is_int_value(answer), "non-concrete result")
    return dict(kind="returned", value=answer.as_long())


def compare(row, wanted, actual, target):
    status = actual["kind"]
    if status in ("returned", "failed"):
        status = "agreed" if wanted == actual else "disagreement"
    if status == "agreed" and (wanted["kind"] == "failed") != row.failure:
        # A changed fixture that no longer triggers its advertised outcome
        # must not silently count as coverage.
        status = "malformed"
    return dict(
        name=row.name,
        key=row.key,
        target=target,
        status=status,
        expected=wanted,
        actual=actual,
    )


def runtime_column(compiler, work, row, actual):
    """Replay through the interpreter CLI to obtain its reported source column."""
    source = module([row])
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
        and faults[0].endswith(" in " + row.target),
        "failure location replay drift",
    )
    match = re.fullmatch(r"  source: site\.spx:2:([1-9][0-9]*)", locations[0])
    regression.require(match, "unexpected failure location")
    return int(match[1])


def execute(checker, rows, predictor=predict, *, representatives=None):
    if representatives is None:
        representatives = REPRESENTATIVES
    # The compiler-generated ordinal helper carries the loan plan of its
    # module. Authenticate it in its own text-only snapshot, independently
    # of the other probes that introduce collection and map plans.
    ordinal = [r for r in rows if r.key == "data.string_scalar_at"]
    if ordinal and len(ordinal) < len(rows):
        ordinary = [r for r in rows if r.key != "data.string_scalar_at"]
        return execute(
            checker, ordinary, predictor, representatives=representatives
        ) + execute(checker, ordinal, predictor, representatives=representatives)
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
    if ordinal:
        try:
            nodes = records.authenticate_ordinals(
                checker.compiler, checker.binary, source, nodes
            )
        except subprocess.TimeoutExpired:
            return [unavailable(r, "timeout", "ordinal reference") for r in rows]
        except ValueError as exc:
            return [unavailable(r, "unsupported", str(exc)) for r in rows]
    reports = []
    with tempfile.TemporaryDirectory(prefix="data-operations-") as work:
        work = Path(work)
        (work / "probe.spx").write_bytes(source)
        for row in rows:
            try:
                wanted = predictor(row, nodes)
            except (ValueError, KeyError, z3.Z3Exception) as exc:
                reports.append(unavailable(row, "unsupported", str(exc)))
                continue
            except ops.Inconclusive as exc:
                reports.append(unavailable(row, exc.status, exc.detail))
                continue
            try:
                traced = checker._trace(work, source, graph["revision"], row)
            except subprocess.TimeoutExpired:
                reports.append(unavailable(row, "timeout", "interpreter"))
                continue
            except ops.Inconclusive as exc:
                reports.append(unavailable(row, exc.status, exc.detail))
                continue
            regression.require(traced.pop("events") == [], "unexpected contract event")
            if traced["kind"] == "failed":
                failure = traced["status"]
                traced = backends.failed(failure["domain_id"], failure["code"])
                if row.name in SITE_ROWS:
                    try:
                        traced["column"] = runtime_column(
                            checker.compiler, work, row, traced
                        )
                    except subprocess.TimeoutExpired:
                        reports.append(
                            unavailable(row, "timeout", "failure location replay")
                        )
                        continue
            record = compare(row, wanted, traced, "interpreter")
            reports.append(record)
            if record["status"] == "agreed" and row.name in representatives:
                for lane, host in checker.hosts.items():
                    actual = backends.execute(
                        lane, checker.compiler, host, module([row])
                    )
                    reports.append(compare(row, wanted, actual, lane))
    return reports


REPRESENTATIVES = {"overlap", "last", "int-value", "text-key"}
INTERPRETER_PROBES = 32
BACKEND_PROBES = 6


def inputs(row):
    """Return the reducible data of a checked-in row as a flat tuple."""
    if isinstance(row.argument, str):
        return (row.argument,)
    if isinstance(row.argument, tuple):
        return row.argument
    return MAP_INPUTS[row.name.partition("-")[0]]


def rebuild(row, data):
    """Regenerate a checked-in row around other data, keeping its operation."""
    if isinstance(row.argument, str):
        (text,) = data
        return replace(row, argument=text)
    if isinstance(row.argument, tuple):
        return replace(row, argument=data)
    label = row.name.partition("-")[0]
    return next(r for r in map_cases(label, data) if r.name == row.name)


def simpler_text(value):
    """Propose valid text with fewer bytes, or as many and more `a`s."""

    def size(text):
        return len(text.encode()), tuple((c != "a", ord(c)) for c in text)

    found = {""}
    for i in range(len(value)):
        found.update((value[:i] + value[i + 1 :], value[:i] + "a" + value[i + 1 :]))
    return sorted((t for t in found if size(t) < size(value)), key=size)


def simpler_item(value):
    if isinstance(value, str):
        return simpler_text(value)
    # A sign would add a negation to the source that the fixture did not have.
    return [n for n in ops.simpler(value) if n >= 0 or value < 0]


def candidates(row, data):
    """List strictly smaller data in a fixed order. Replay relies on the order."""
    found = []
    if isinstance(row.argument, tuple) and data:
        found.append(())
        found += [data[:i] + data[i + 1 :] for i in range(len(data))]
    for i, value in enumerate(data):
        found += [(*data[:i], item, *data[i + 1 :]) for item in simpler_item(value)]
    if row.argument is None:
        # Merging two keys would turn an insertion into an update.
        found = [trial for trial in found if len(set(trial[:3])) == 3]
    return list(dict.fromkeys(found))


def category(record):
    """Identify how two engines differ, ignoring returned values and columns."""
    return tuple(
        (side["kind"], side.get("domain"), side.get("code"))
        for side in (record["expected"], record["actual"])
    )


def probe(checker, row, target, predictor=predict):
    """Recheck one row on its own target. An earlier failure is returned as is."""
    narrowed = copy.copy(checker)
    hosted = target != "interpreter"
    narrowed.hosts = {target: checker.hosts[target]} if hosted else {}
    reports = execute(
        narrowed, [row], predictor, representatives={row.name} if hosted else set()
    )
    return next((r for r in reports if r["target"] == target), reports[0])


def minimize(checker, record, predictor=predict, budget=None):
    """Shrink one disagreement greedily. The result is not globally minimal.

    A smaller input counts only if the same target still disagrees in the same
    category. Every other outcome is tallied under its own name.
    """
    row, target = BY_NAME[record["name"]], record["target"]
    if budget is None:
        budget = INTERPRETER_PROBES if target == "interpreter" else BACKEND_PROBES
    wanted = category(record)
    best, data = record, inputs(row)
    seen, steps, outcomes = {row.render()}, [], {}
    used, exhausted, changed = 0, False, True
    while changed:
        changed = False
        for index, trial in enumerate(candidates(row, data)):
            smaller = rebuild(row, trial)
            text = smaller.render()
            if text in seen:
                continue
            if used == budget:
                exhausted = True
                break
            seen.add(text)
            used += 1
            found = probe(checker, smaller, target, predictor)
            outcome = found["status"]
            if found["target"] != target:
                outcome = f"{found['target']}_{outcome}"
            elif outcome == "disagreement" and category(found) != wanted:
                outcome = "other_disagreement"
            outcomes[outcome] = outcomes.get(outcome, 0) + 1
            if outcome == "disagreement":
                best, data, changed = found, trial, True
                steps.append(index)
                break
    return dict(
        row=rebuild(row, data),
        inputs=data,
        steps=steps,
        expected=best["expected"],
        actual=best["actual"],
        probes=used,
        probe_outcomes=outcomes,
        budget_exhausted=exhausted,
    )


def reproduction(checker, record, predictor=predict):
    """Attach reduced data and its checked source, keeping the original result."""
    result = minimize(checker, record, predictor)
    row = result.pop("row")
    original = dict(
        inputs=list(inputs(BY_NAME[row.name])),
        expected=record["expected"],
        actual=record["actual"],
    )
    return {
        **record,
        **result,
        "inputs": list(result["inputs"]),
        "original": original,
        "function": row.case,
        "source": module([row]).decode(),
    }


def replay(checker, report, predictor=predict):
    """Rerun recorded disagreements from fixed fixtures and reduction steps.

    Text, values and source in the report are compared but never executed.
    """
    regression.require(
        type(report) is dict
        and report.get("schema") == SCHEMA
        and type(report.get("rows")) is list,
        "expected a data operation report",
    )
    items = [r for r in report["rows"] if r["status"] == "disagreement"]
    regression.require(items, "report has no disagreement to replay")
    regression.require(
        len(items) <= len(CASES) * (1 + len(backends.LANES)), "too many replay rows"
    )
    # Check every item before running any of them.
    checked = []
    for item in items:
        row, target, steps = BY_NAME.get(item["name"]), item["target"], item["steps"]
        regression.require(row is not None, "recorded case no longer exists")
        regression.require(
            target == "interpreter" or target in checker.hosts,
            f"replay needs the {target} host",
        )
        regression.require(
            type(steps) is list and len(steps) <= INTERPRETER_PROBES,
            "invalid reduction steps",
        )
        data = inputs(row)
        for step in steps:
            options = candidates(row, data)
            regression.require(
                type(step) is int and 0 <= step < len(options),
                "invalid reduction steps",
            )
            data = options[step]
        row = rebuild(row, data)
        regression.require(
            list(data) == item["inputs"] and module([row]).decode() == item["source"],
            "recorded source drift",
        )
        checked.append((row, target))
    results = [probe(checker, row, target, predictor) for row, target in checked]
    states = {r["status"] for r in results}
    return dict(
        schema="semaprax.operation-data-replay.v1",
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
        rows and set(selected) <= {r.name for r in rows}, "unknown data case"
    )
    table = inventory()
    reports = execute(checker, rows, predictor)
    totals = dict.fromkeys(ops.STATUSES, 0)
    by_name = {r.name: r for r in rows}
    for record in reports:
        totals[record["status"]] += 1
        if record["status"] == "disagreement":
            record.update(reproduction(checker, record, predictor))
        elif record["status"] != "agreed":
            # Use only a fixed case name on replay. Never execute report content.
            row = by_name[record["name"]]
            record.update(function=row.case, source=module([row]).decode())
    complete = (
        not table["missing"] and not table["stale"] and totals["agreed"] == len(reports)
    )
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
        if args.compiler or args.only or hosts or args.replay:
            parser.error("--inventory runs alone")
        table = inventory()
        sys.stdout.buffer.write(review.encode(table))
        return 3 if table["missing"] or table["stale"] else 0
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
        print(f"data operations: {error}", file=sys.stderr)
        return 2
    sys.stdout.buffer.write(review.encode(report))
    return {"disagreement": 1, "incomplete": 3}.get(report["status"], 0)


if __name__ == "__main__":
    sys.exit(main())
