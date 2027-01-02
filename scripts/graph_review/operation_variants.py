"""Check the local Copy-variant encoding against execution of checked source.

Each row records a fixed expected result. The production inventory expands the
checked graph, the production lowerer encodes it, and Z3, the concrete evaluator
and the interpreter must all agree with that result. Agreement covers these
inputs only. It is not a soundness result.
"""

import argparse
import ast
from contextlib import contextmanager, nullcontext
from dataclasses import dataclass, replace
import hashlib
from pathlib import Path
import subprocess
import sys
import tempfile
from types import SimpleNamespace

sys.path.insert(0, str(Path(__file__).resolve().parent))
import z3  # noqa: E402

import call_inventory  # noqa: E402
import operation_backends as backends  # noqa: E402
import operation_coverage as ops  # noqa: E402
import operation_inventory as scalars  # noqa: E402
import regression  # noqa: E402
import review  # noqa: E402
import variant_terms as terms  # noqa: E402

SCHEMA = "semaprax.operation-variants.v1"
BATCH = 20
ENCODER_SHA256 = "25a9f7a30810fa810078c2346a430263ece74fd426e367121671debca8bd0db8"
LO, HI = scalars.RANGES["i64"]
TYPES = ("i64", "bool")
DIVISION = ("semaprax.arithmetic.v1", 4)
OVERFLOW = ("semaprax.arithmetic.v1", 1)
NEGATION = ("semaprax.arithmetic.v1", 8)
REQUIRES = ("semaprax.contract.v1", 1)
ENSURES = ("semaprax.contract.v1", 2)

# Every node kind that variant_terms.py dispatches on. A kind added there is a
# problem until it is reviewed here and its accepted positions have rows.
REVIEWED = {
    "variant",
    "construct_variant",
    "wildcard_pattern",
    "variant_pattern",
    "or_pattern",
    "match",
    "match_arm",
    "guard",
    "let",
    "block",
    "if",
    "place",
    "unary",
    "binary",
    "call",
    "int",
    "bool",
}
# Real graph kinds offered to the encoder so that its refusals stay visible.
OTHER_KINDS = {
    "int32",
    "uint8",
    "usize",
    "char",
    "float32",
    "float64",
    "string",
    "call_instance",
    "construct_record",
    "update_record",
    "project",
    "try_option",
    "try_result",
    "literal_pattern",
    "binding_pattern",
    "record_pattern",
}
# These positions can fail, so a returning row alone is not enough.
FAULTING = {
    "construct:construct_variant",
    "construct:block",
    "pattern:wildcard_pattern",
    "arm:guard",
    "arm:plain",
    "clause:requires_graph",
    "clause:ensures_graph",
}
DECLARATION = """@id("variants.type") variant Choice {
    @id("variants.num") Num { @id("variants.num.value") value: i64, },
    @id("variants.flag") Flag { @id("variants.flag.flag") flag: bool, },
    @id("variants.pair") Pair {
        @id("variants.pair.first") first: i64,
        @id("variants.pair.good") good: bool,
        @id("variants.pair.second") second: i64,
    },
    @id("variants.red") Red,
    @id("variants.green") Green,
    @id("variants.blue") Blue,
}
"""


@dataclass(frozen=True)
class Case:
    name: str
    key: str
    body: str
    args: tuple
    # A returned i64, a (status domain, code) pair, or None when no fixed
    # observation exists, as for inputs proposed by the minimizer.
    expected: int | tuple | None
    clause: str = ""
    extra: str = ""

    @property
    def label(self):
        return self.name.replace("-", "_")

    @property
    def target(self):
        return "variants.target." + self.name

    @property
    def case(self):
        return "variants.case." + self.name

    def render(self):
        number, flag = self.args
        text = (
            f'{self.extra}@id("{self.target}") fn probe_{self.label}(x: i64, b: bool) -> i64\n'
            f"{self.clause}{{ {self.body} }}\n"
            f'@id("{self.case}") fn case_{self.label}() -> i64 '
            f"{{ probe_{self.label}({number}, {'true' if flag else 'false'}) }}\n"
        )
        return text.replace("$H", self.label)


PICK = (
    "let c = if x == 0 { Choice::Red {} } else "
    "{ if x == 1 { Choice::Green {} } else { Choice::Blue {} } }; "
)
NUM = "let c = Choice::Num { value: x }; "
HELPER = (
    '@id("variants.helper.$H") fn helper_$H(v: i64) -> i64 '
    "{ let c = Choice::Num { value: v }; "
    "match c { Choice::Num { value: n } => n + 1, _ => 0, } }\n"
)


def rows(name, key, body, observations, **options):
    for index, (number, flag, expected) in enumerate(observations):
        yield Case(f"{name}-{index}", key, body, (number, flag), expected, **options)


def cases():
    T, F = True, False
    constructor = "construct:construct_variant"
    yield from rows(
        "number",
        constructor,
        NUM + "match c { Choice::Num { value: n } => n, _ => -1, }",
        ((LO, F, LO), (HI, F, HI), (0, F, 0)),
    )
    # The inactive payload slot has a default. It must never select its arm.
    yield from rows(
        "inactive",
        constructor,
        "let c = Choice::Red {}; "
        "match c { Choice::Num { value: n } => n, Choice::Red {} => 5, _ => 6, }",
        ((9, F, 5),),
    )
    yield from rows(
        "flag",
        "payload:bool",
        "let c = Choice::Flag { flag: b }; "
        "match c { Choice::Flag { flag: f } => if f { 11 } else { 12 }, _ => 0, }",
        ((0, T, 11), (0, F, 12)),
    )
    yield from rows(
        "pair",
        "payload:i64",
        "let c = Choice::Pair { first: x, good: b, second: 7 }; "
        "match c { Choice::Pair { first: p, good: g, second: q } => "
        "if g { p - q } else { q - p }, _ => 0, }",
        ((10, T, 3), (10, F, -3)),
    )
    yield from rows(
        "pair-order",
        "payload:i64",
        "let c = Choice::Pair { second: x, good: b, first: 7 }; "
        "match c { Choice::Pair { good: g, second: q, first: p } => "
        "if g { p - q } else { q - p }, _ => 0, }",
        ((10, T, -3), (10, F, 3)),
    )
    # Both payloads fail at x = 1. Initializer order selects the status.
    yield from rows(
        "fault-first",
        constructor,
        f"let c = Choice::Pair {{ first: {HI} + x, good: b, second: 1 / (x - 1) }}; "
        "match c { _ => 6, }",
        ((1, F, OVERFLOW), (0, F, 6)),
    )
    yield from rows(
        "fault-second",
        constructor,
        f"let c = Choice::Pair {{ second: 1 / (x - 1), good: b, first: {HI} + x }}; "
        "match c { _ => 6, }",
        ((1, F, DIVISION), (2, F, OVERFLOW), (0, F, 6)),
    )
    yield from rows(
        "discarded",
        "pattern:wildcard_pattern",
        "let c = Choice::Num { value: 1 / x }; match c { _ => 6, }",
        ((0, F, DIVISION), (1, F, 6)),
    )
    yield from rows(
        "same-case",
        "construct:if",
        "let c = if b { Choice::Num { value: x } } else { Choice::Num { value: 5 } }; "
        "match c { Choice::Num { value: n } => n, _ => 0, }",
        ((42, T, 42), (42, F, 5)),
    )
    yield from rows(
        "lazy-branch",
        "construct:block",
        "let c = if b { Choice::Num { value: 8 / x } } else { Choice::Red {} }; "
        "match c { Choice::Num { value: n } => n, Choice::Red {} => 3, _ => 0, }",
        ((0, F, 3), (0, T, DIVISION), (2, T, 4)),
    )
    yield from rows(
        "copied",
        "construct:place",
        NUM + "let d = c; "
        "let one = match c { Choice::Num { value: n } => n, _ => 0, }; "
        "let two = match d { Choice::Num { value: m } => m, _ => 0, }; one * 10 + two",
        ((4, F, 44),),
    )
    yield from rows(
        "exact",
        "pattern:variant_pattern",
        PICK + "match c { Choice::Red {} => 10, Choice::Green {} => 20, "
        "Choice::Blue {} => 30, _ => 40, }",
        ((0, F, 10), (1, F, 20), (2, F, 30)),
    )
    yield from rows(
        "grouped",
        "pattern:or_pattern",
        PICK + "match c { Choice::Red {} | Choice::Green {} => 1, _ => 2, }",
        ((0, F, 1), (1, F, 1), (2, F, 2)),
    )
    yield from rows(
        "grouped-guard",
        "pattern:or_pattern",
        PICK + "match c { Choice::Red {} | Choice::Green {} if b => 1, "
        "Choice::Red {} | Choice::Blue {} => 2, _ => 3, }",
        ((0, T, 1), (1, T, 1), (2, T, 2), (0, F, 2), (1, F, 3)),
    )
    yield from rows(
        "fallthrough",
        "arm:guard",
        NUM + "match c { Choice::Num { value: n } if n < 0 => -n, "
        "Choice::Num { value: m } => m, _ => 0, }",
        ((-7, F, 7), (9, F, 9), (LO, F, NEGATION)),
    )
    # A guard runs only after its case matches.
    yield from rows(
        "guard-case",
        "arm:guard",
        PICK + "match c { Choice::Green {} if 1 / (x - x) > 0 => 1, "
        "Choice::Green {} => 2, _ => 3, }",
        ((0, F, 3), (1, F, DIVISION)),
    )
    # A selected arm skips every later guard, including one that would fail.
    yield from rows(
        "guard-order",
        "arm:guard",
        NUM + "match c { Choice::Num { value: n } if b => 1, "
        "Choice::Num { value: m } if 1 / m > 0 => 2, "
        "Choice::Num { value: q } => 3, _ => 4, }",
        ((0, T, 1), (0, F, DIVISION), (1, F, 2), (2, F, 3)),
    )
    yield from rows(
        "guard-wildcard",
        "arm:guard",
        PICK + "match c { _ if b => 1, Choice::Red {} => 2, _ => 3, }",
        ((0, T, 1), (0, F, 2), (1, F, 3)),
    )
    yield from rows(
        "arm-lazy",
        "arm:plain",
        PICK + "match c { Choice::Red {} => 1, "
        "Choice::Green {} => 1 / (x - x), _ => 3, }",
        ((0, F, 1), (1, F, DIVISION), (2, F, 3)),
    )
    yield from rows(
        "nested",
        "scalar:match",
        NUM + "let d = Choice::Flag { flag: b }; "
        "match c { Choice::Num { value: n } => "
        "match d { Choice::Flag { flag: f } => if f { n } else { 1 - n }, _ => 0, }, "
        "_ => 1, }",
        ((5, T, 5), (5, F, -4)),
    )
    yield from rows(
        "call",
        "scalar:call",
        "let c = Choice::Num { value: helper_$H(x) }; "
        "match c { Choice::Num { value: n } => helper_$H(n), _ => 0, }",
        ((4, F, 6), (HI - 1, F, OVERFLOW)),
        extra=HELPER,
    )
    yield from rows(
        "short-circuit",
        "scalar:binary",
        NUM + "match c { Choice::Num { value: n } if b && 1 / n > 0 => 1, _ => 2, }",
        ((0, F, 2), (0, T, DIVISION), (1, T, 1)),
    )
    yield from rows(
        "negated",
        "scalar:unary",
        "let c = Choice::Flag { flag: !b }; "
        "match c { Choice::Flag { flag: f } if !f => 1, "
        "Choice::Flag { flag: g } => 2, _ => 0, }",
        ((0, T, 1), (0, F, 2)),
    )
    yield from rows(
        "constant-flag",
        "scalar:bool",
        "let c = Choice::Flag { flag: true }; "
        "match c { Choice::Flag { flag: f } => if f { x } else { 0 }, _ => 1, }",
        ((8, F, 8),),
    )
    yield from rows(
        "constant-number",
        "scalar:int",
        "let c = Choice::Num { value: 6 }; "
        "match c { Choice::Num { value: n } => n + x, _ => 0, }",
        ((1, F, 7),),
    )
    yield from rows(
        "inner-if",
        "scalar:if",
        "let c = Choice::Num { value: if b { x } else { 0 - x } }; "
        "match c { Choice::Num { value: n } => n, _ => 0, }",
        ((3, T, 3), (3, F, -3)),
    )
    yield from rows(
        "inner-block",
        "scalar:block",
        NUM
        + "match c { Choice::Num { value: n } => { let m = n + 1; m * 2 }, _ => 0, }",
        ((3, F, 8),),
    )
    yield from rows(
        "outer-place",
        "scalar:place",
        "let k = x + 1; let c = Choice::Num { value: k }; "
        "match c { Choice::Num { value: n } => n - x, _ => 0, }",
        ((5, F, 1),),
    )
    yield from rows(
        "requires",
        "clause:requires_graph",
        "x",
        ((4, F, 4), (0, F, REQUIRES), (LO, F, REQUIRES)),
        clause="    requires match (Choice::Num { value: x }) "
        "{ Choice::Num { value: n } => n > 0, _ => false, }\n",
    )
    yield from rows(
        "ensures",
        "clause:ensures_graph",
        "if x == 3 { 4 } else { x }",
        ((3, F, ENSURES), (3, T, 4), (5, F, 5)),
        clause="    ensures match "
        "(Choice::Pair { first: result, good: b, second: x }) "
        "{ Choice::Pair { first: p, good: g, second: q } => p == q || g, _ => false, }\n",
    )
    yield from rows(
        "ensures-fault",
        "clause:ensures_graph",
        "x",
        ((0, F, DIVISION), (1, F, ENSURES), (2, F, 2)),
        clause="    ensures match (Choice::Num { value: 8 / x }) "
        "{ Choice::Num { value: n } => n == 4, _ => false, }\n",
    )


CASES = tuple(cases())
# Valid source that the local encoder deliberately refuses. Each runs in its own
# module, because one unsupported variant declaration refuses the whole graph.
REFUSED = (
    Case(
        "refused-i32-payload",
        "payload:i32",
        "let c = Small::Item { item: 3i32 }; "
        "match c { Small::Item { item: n } => 1, Small::Empty {} => 0, }",
        (0, False),
        1,
        extra='@id("variants.small") variant Small { '
        '@id("variants.small.item") Item { @id("variants.small.item.item") item: i32, }, '
        '@id("variants.small.empty") Empty, }\n',
    ),
    Case(
        "refused-prelude-option",
        "payload:prelude",
        "let c = Option<i64>::Some { value: x }; "
        "match c { Option::Some { value: n } => n, Option::None {} => 0, }",
        (3, False),
        3,
    ),
    Case(
        "refused-match-constructor",
        "construct:match",
        "let c = match x { 0 => Choice::Red {}, _ => Choice::Blue {}, }; "
        "match c { Choice::Red {} => 1, _ => 2, }",
        (0, False),
        1,
    ),
)
# At least one returning and one failing row for native and Web execution.
REPRESENTATIVES = frozenset(
    {
        "number-0",
        "flag-0",
        "pair-order-0",
        "discarded-0",
        "grouped-1",
        "fallthrough-0",
        "fallthrough-2",
        "guard-case-1",
    }
)


def module(rows):
    main = f'@id("app.main") fn main() -> i64 {{ case_{rows[0].label}() }}\n'
    text = "module variants;\n" + DECLARATION + "".join(r.render() for r in rows)
    return (text + main).encode()


def source_text():
    return Path(terms.__file__).read_text("utf-8")


def probe_graph(t):
    """A variant with one payload case and two payload-free cases."""

    def case(key, index, fields):
        return dict(id=key, kind="variant_case", owner="v", index=index, fields=fields)

    return dict(
        nodes=[
            dict(
                id="v",
                kind="variant",
                type_id="V",
                type_parameters=[],
                cases=["a", "b", "c"],
            ),
            case("a", 0, ["a.x"]),
            case("b", 1, []),
            case("c", 2, []),
            dict(id="a.x", kind="case_field", owner="a", index=0, type_id=t),
        ]
    )


def probe_scalar(types, kind):
    """Offer one node carrying the fields of every known expression kind."""
    for t in TYPES:
        value = terms.default(t)
        place = terms.expression("place", "V", place=dict(root="v", projections=[]))
        arm = dict(
            kind="match_arm", pattern=dict(id="p", kind="wildcard_pattern"), value=value
        )
        node = terms.expression(
            kind,
            t,
            value=value,
            op="-",
            left=value,
            right=value,
            condition=terms.default("bool"),
            then=value,
            args=[],
            callee="f",
            place=dict(root="x", projections=[]),
            statements=[],
            tail=value,
            scrutinee=place,
            arms=[arm],
            **{"else": value},
        )
        terms.Lower(types).scalar(node, {"v": ("V", ({}, {}))}, t)


def probe_construct(types, kind):
    leaf = terms.expression("construct_variant", "V", variant="v", case="b", fields=[])
    node = terms.expression(
        kind,
        "V",
        variant="v",
        case="b",
        fields=[],
        condition=terms.default("bool"),
        then=leaf,
        statements=[],
        tail=leaf,
        place=dict(root="v", projections=[]),
        **{"else": leaf},
    )
    terms.Lower(types).construct(node, "V", {"v": ("V", ({}, {}))}, [])


def probe_pattern(types, kind):
    def exact(key, case, spelling):
        return dict(id=key, kind=spelling, variant="v", case=case, fields=[])

    alternatives = [exact(f"p{c}", c, "variant_pattern") for c in "bc"]
    shapes = (
        dict(id="p", kind=kind),
        exact("p", "b", kind),
        dict(id="p", kind=kind, alternatives=alternatives),
    )
    problem = None
    for shape in shapes:
        try:
            terms.pattern_cases(shape, types["V"])
            return
        except (ValueError, KeyError) as error:
            problem = error
    raise problem


def clauses(text):
    """Find the function members that the expansion rewrites clause by clause."""
    return {
        node.value
        for node in ast.walk(ast.parse(text))
        if isinstance(node, ast.Constant)
        and type(node.value) is str
        and node.value.endswith("_graph")
    }


def accepted(text, found):
    """Probe the real encoder with its own vocabulary and known graph kinds."""
    supported, refused = {"arm:plain", "arm:guard"}, {}
    supported |= {"clause:" + name for name in clauses(text)}

    def offer(key, probe, *args):
        try:
            probe(*args)
        except (ValueError, KeyError, TypeError) as error:
            reason = f"{type(error).__name__}: {error}"
            refused.setdefault(reason, []).append(key)
        else:
            supported.add(key)

    types = terms.layouts(probe_graph("i64"))
    for kind in sorted(found["kinds"] | REVIEWED | OTHER_KINDS):
        offer("scalar:" + kind, probe_scalar, types, kind)
        offer("construct:" + kind, probe_construct, types, kind)
        offer("pattern:" + kind, probe_pattern, types, kind)
    for t in sorted(found["types"] | set(scalars.TYPES + scalars.OTHER_TYPES)):
        offer("payload:" + t, lambda t=t: terms.layouts(probe_graph(t)))
    return supported, refused


def check(rows=CASES, text=None):
    """Compare what the encoder accepts with the reviewed, concrete rows."""
    text = source_text() if text is None else text
    found = scalars.vocabulary({"variant_terms": text})
    supported, refused = accepted(text, found)
    problems = [f"unreviewed kind {k}" for k in sorted(found["kinds"] - REVIEWED)]
    problems += [f"stale kind {k}" for k in sorted(REVIEWED - found["kinds"])]
    for role in ("operators", "callees"):
        # The encoder forwards these. A special case here needs its own rows.
        problems += [f"unreviewed {role} {item}" for item in sorted(found[role])]
    if len({r.name for r in rows}) != len(rows):
        problems.append("duplicate case name")
    for row in rows:
        if not all(map(scalars.typed, TYPES, row.args)) or row.expected is None:
            problems.append("invalid case " + row.name)
    returning = {r.key for r in rows if type(r.expected) is int}
    failing = {r.key for r in rows if type(r.expected) is tuple}
    problems += [f"missing row {k}" for k in sorted(supported - returning)]
    problems += [f"missing failure {k}" for k in sorted(FAULTING - failing)]
    problems += [f"stale row {k}" for k in sorted({r.key for r in rows} - supported)]
    if hashlib.sha256(text.encode("utf-8")).hexdigest() != ENCODER_SHA256:
        problems.append("review changed encoder variant_terms")
    return dict(supported=sorted(supported), unsupported=refused, problems=problems)


def branch_sites(text):
    """Locate each return and each non-raising branch body in the encoder."""
    sites = {}
    for node in ast.walk(ast.parse(text)):
        starts = [node] if isinstance(node, ast.Return) else []
        if isinstance(node, ast.If):
            starts += [part[0] for part in (node.body, node.orelse) if part]
        for start in starts:
            # Some Python versions fold `continue` into the preceding jump.
            if isinstance(start, (ast.Raise, ast.Continue)):
                continue
            end = start.lineno if hasattr(start, "body") else start.end_lineno
            sites[f"variant_terms:{start.lineno}"] = range(start.lineno, end + 1)
    return sites


class Reached:
    """Record the encoder lines that run while checked graphs are expanded."""

    def __init__(self):
        self.lines = set()

    def _trace(self, frame, _event, _argument):
        if frame.f_globals.get("__name__") != terms.__name__:
            return None
        self.lines.add(frame.f_lineno)
        return self._trace

    @contextmanager
    def watch(self):
        previous = sys.gettrace()
        sys.settrace(self._trace)
        try:
            yield
        finally:
            sys.settrace(previous)

    def missing(self):
        return sorted(
            site
            for site, lines in branch_sites(source_text()).items()
            if self.lines.isdisjoint(lines)
        )


def observed(node):
    """List the operations present in one unexpanded checked function."""
    keys = set(_operations(node["body"]))
    for name in ("requires_graph", "ensures_graph"):
        found = set(_operations(node[name]))
        if "scalar:match" in found:
            found.add("clause:" + name)
        keys |= found
    return keys


def _operations(value):
    if isinstance(value, list):
        for child in value:
            yield from _operations(child)
        return
    if not isinstance(value, dict):
        return
    kind = value.get("kind")
    if type(kind) is str:
        if kind.endswith("_pattern"):
            yield "pattern:" + kind
            for field in value.get("fields", []):
                yield "payload:" + field["binding"]["type_id"]
        elif kind == "match_arm":
            yield "arm:guard" if "guard" in value else "arm:plain"
        elif "type_id" in value:
            scalar = value["type_id"] in terms.SCALARS
            yield ("scalar:" if scalar else "construct:") + kind
    for child in value.values():
        yield from _operations(child)


def outcome(result):
    """Project an engine result onto the form of a fixed observation."""
    if result["kind"] == "returned":
        return result["value"]
    return result["status"]["domain_id"], result["status"]["code"]


def execute(checker, rows, hosted=frozenset(), reached=None):
    """Check rows in one module, then run the hosted names on each backend."""
    source = module(rows)

    def record(row, status, target="interpreter", **extra):
        return dict(
            name=row.name,
            key=row.key,
            args=list(row.args),
            target=target,
            status=status,
            **extra,
        )

    def every(status, detail):
        return [record(row, status, detail=detail) for row in rows]

    try:
        raw, _ = review.compile_snapshot(checker.compiler, source, checker.binary)
    except subprocess.TimeoutExpired:
        return every("timeout", "compiler graph")
    except ValueError as error:
        if "refused input" not in str(error):
            raise
        return every("rejected", str(error))
    graph = review.decode(raw)
    original = {node["id"]: node for node in graph["nodes"]}
    try:
        with reached.watch() if reached else nullcontext():
            nodes, _ = call_inventory.inventory(graph, variants=True)
    except ValueError as error:
        return every("unsupported", f"{graph['schema']}: {error}")
    reports = []
    with tempfile.TemporaryDirectory(prefix="variant-operations-") as directory:
        work = Path(directory)
        (work / "probe.spx").write_bytes(source)
        for row in rows:
            if row.key not in observed(original[row.target]):
                detail = "checked source does not contain the operation"
                reports.append(record(row, "malformed", detail=detail))
                continue
            try:
                solver = ops.predict(nodes, row.target, row.args)
                evaluator = ops.evaluate(nodes, row.target, row.args)
                actual = checker._trace(work, source, graph["revision"], row)
            except subprocess.TimeoutExpired:
                reports.append(record(row, "timeout", detail="interpreter"))
                continue
            except ops.Inconclusive as error:
                reports.append(record(row, error.status, detail=error.detail))
                continue
            except ops.Unsupported as error:
                reports.append(record(row, "unsupported", detail=str(error)))
                continue
            found = ops.differences(solver, evaluator, actual)
            result = outcome(actual)
            if row.expected is not None and result != row.expected:
                found.append("fixed.interpreter")
            reports.append(
                record(
                    row,
                    "disagreement" if found else "agreed",
                    differences=found,
                    expected=row.expected,
                    solver=solver,
                    evaluator=evaluator,
                    actual=actual,
                )
            )
            if found or row.name not in hosted:
                continue
            wanted = (
                backends.failed(*result)
                if type(result) is tuple
                else dict(kind="returned", value=result)
            )
            for lane, host in checker.hosts.items():
                ran = backends.execute(lane, checker.compiler, host, module([row]))
                status = ran["kind"]
                if status in ("returned", "failed"):
                    status = "agreed" if ran == wanted else "disagreement"
                reports.append(record(row, status, lane, expected=wanted, actual=ran))
    return reports


def minimize(checker, row, report):
    """Shrink arguments while an encoding still differs from the interpreter."""
    engines = [d for d in report.get("differences", []) if not d.startswith("fixed.")]
    if report["target"] != "interpreter" or not engines:
        # Other inputs have no fixed observation, so this input is the evidence.
        return row, 0

    def probe(args):
        return execute(checker, [replace(row, args=args, expected=None)])[0]

    args, used = ops.minimize(SimpleNamespace(types=TYPES), row.args, probe, 16)
    return row if args == row.args else replace(row, args=args, expected=None), used


def run(checker, selected=()):
    rows = [r for r in CASES if not selected or r.name in selected]
    regression.require(
        rows and set(selected) <= {r.name for r in rows}, "unknown variant case"
    )
    table = check()
    reached = Reached()
    reports = []
    for offset in range(0, len(rows), BATCH):
        group = rows[offset : offset + BATCH]
        result = execute(checker, group, REPRESENTATIVES, reached)
        if len(group) > 1 and {r["status"] for r in result} <= {
            "rejected",
            "unsupported",
        }:
            # Isolate the source that refused the module from its neighbours.
            result = [
                record
                for row in group
                for record in execute(checker, [row], REPRESENTATIVES, reached)
            ]
        reports += result
    refused = []
    if not selected:
        for row in REFUSED:
            refused += execute(checker, [row])
    totals = dict.fromkeys(ops.STATUSES, 0)
    by_name = {r.name: r for r in rows}
    for report in reports:
        totals[report["status"]] += 1
        if report["status"] != "agreed":
            row = by_name[report["name"]]
            if report["status"] == "disagreement":
                row, used = minimize(checker, row, report)
                report.update(original_args=report["args"], probes=used)
                report["args"] = list(row.args)
            report.update(function=row.case, source=module([row]).decode())
    # A selection cannot be expected to reach every encoder branch.
    unreached = [] if selected else reached.missing()
    complete = (
        not table["problems"]
        and not unreached
        and totals["agreed"] == len(reports)
        and all(r["status"] == "unsupported" for r in refused)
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
        selection=list(selected),
        targets=["interpreter", *checker.hosts],
        totals=totals,
        coverage=ops.coverage(reports),
        unreached_branches=unreached,
        refused=refused,
        rows=reports,
    )


def replay(checker, report):
    """Rerun recorded disagreements from fixed case names and checked values."""
    regression.require(
        type(report) is dict
        and report.get("schema") == SCHEMA
        and type(report.get("rows")) is list,
        "expected a variant operation report",
    )
    items = [r for r in report["rows"] if r["status"] == "disagreement"]
    regression.require(items, "report has no disagreement to replay")
    regression.require(
        len(items) <= len(CASES) * (1 + len(backends.LANES)), "too many replay rows"
    )
    by_name = {r.name: r for r in CASES}
    results = []
    for item in items:
        row, args = by_name.get(item["name"]), tuple(item["args"])
        regression.require(row is not None, "recorded case no longer exists")
        regression.require(
            len(args) == len(TYPES) and all(map(scalars.typed, TYPES, args)),
            "invalid recorded values",
        )
        if args != row.args:
            row = replace(row, args=args, expected=None)
        # Never execute source taken from the report itself.
        regression.require(
            module([row]).decode() == item["source"], "recorded source drift"
        )
        target = item["target"]
        regression.require(
            target == "interpreter" or target in checker.hosts,
            f"replay needs the {target} host",
        )
        ran = execute(checker, [row], () if target == "interpreter" else {row.name})
        results += [r for r in ran if r["target"] in ("interpreter", target)]
    states = {r["status"] for r in results}
    return dict(
        schema="semaprax.operation-variants-replay.v1",
        status="disagreement"
        if "disagreement" in states
        else "agreed"
        if states == {"agreed"}
        else "incomplete",
        rows=results,
    )


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--compiler", type=Path)
    parser.add_argument("--native", type=Path, metavar="CLANG")
    parser.add_argument("--wasm", type=Path, metavar="NODE")
    parser.add_argument("--only", action="append", default=[], metavar="CASE")
    parser.add_argument("--inventory", action="store_true")
    parser.add_argument("--replay", type=Path, metavar="REPORT")
    args = parser.parse_args(argv)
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
        print(f"variant operations: {error}", file=sys.stderr)
        return 2
    sys.stdout.buffer.write(review.encode(report))
    return {"disagreement": 1, "incomplete": 3}.get(report["status"], 0)


if __name__ == "__main__":
    sys.exit(main())
