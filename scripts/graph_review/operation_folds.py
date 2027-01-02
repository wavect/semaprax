"""Check fixed and runtime affine fold summaries against checked execution.

Small concrete loops only. Agreement covers the listed inputs. It is not a
soundness result.
"""

import argparse
import ast
from dataclasses import dataclass, replace
import itertools
import operator
from pathlib import Path
import subprocess
import sys
import tempfile
from types import SimpleNamespace

sys.path.insert(0, str(Path(__file__).resolve().parent))
import z3  # noqa: E402

import call_eval  # noqa: E402
import call_inventory  # noqa: E402
import fold_contracts  # noqa: E402
import fold_math  # noqa: E402
import fold_replay  # noqa: E402
import fold_shape  # noqa: E402
import operation_backends as backends  # noqa: E402
import operation_coverage as ops  # noqa: E402
import operation_inventory as inventory  # noqa: E402
import regression  # noqa: E402
import review  # noqa: E402

SCHEMA = "semaprax.operation-folds.v1"
BATCH = 10
LENGTHS = ("literal", "constant", "symbolic")
MAX = fold_math.MAX_COUNT
I64_MAX = fold_math.I64_MAX
COMPARE = {
    "<": operator.lt,
    "<=": operator.le,
    ">": operator.gt,
    ">=": operator.ge,
    "==": operator.eq,
    "!=": operator.ne,
}
# Every fold row passes through all five operator positions.
SLOTS = {"condition": ">", "decrement": "-", "reduce": "%", "sum": "+", "product": "*"}

# Branch conditions reviewed against the rows below, by function. They are
# compared as syntax trees, so formatting does not matter. A new function or a
# changed condition needs review even when all existing examples still agree.
REVIEWED = {
    "fold_contracts": {
        "runtime_proof": ["modulus > 1 << 32"],
        "runtime_residue": [
            "'increment' in proof",
            "z3.is_bv_value(steps) and steps.as_long() <= fold_math.MAX_COUNT",
            "blocks[-1][3] < fold_math.MAX_COUNT",
            "b",
        ],
        "runtime_residue.reduce": ["modulus & (modulus - 1) == 0"],
        "_domain": ["not 0 < len(predicates) <= 8"],
        "_bounds": ["'count_index' in proof"],
        "summaries": [
            "graph.get('schema') != 'semaprax.graph.v15'",
            "isinstance(shape[0], dict)",
            "_domain(node, proof)",
        ],
        "residue": ["modulus & (modulus - 1) == 0"],
        "Lowerer.__init__": [],
        "Lowerer.comparison": [
            "op in ('<', '<=', '>', '>=') and (a in self.ranges or b in self.ranges)",
            "op in ('>', '>=')",
            "op == '>'",
            "high < other_low or (op == '<=' and high == other_low)",
            "low > other_high or (op == '<' and low == other_high)",
        ],
        "Lowerer.expr": [
            "key not in self.folds or e is not node['body']",
            "'count_index' in proof",
        ],
        "lower": [],
    },
    "fold_math": {
        "compose": [],
        "step": ["increment is None"],
        "prove": [
            "type(count) is not int or type(multiplier) is not int "
            "or type(modulus) is not int or not 0 <= count <= MAX_COUNT "
            "or not 0 <= multiplier <= I64_MAX or not 1 <= modulus <= I64_MAX "
            "or (increment is not None and (type(increment) is not int "
            "or not 0 <= increment <= I64_MAX))",
            "count",
            "count",
            "increment is None",
            "sum_max > I64_MAX",
            "remaining",
            "remaining & 1",
            "remaining",
            "increment is not None",
        ],
    },
    "fold_shape": {
        "require": ["not condition"],
        "expression": [],
        "literal": [],
        "place": [],
        "binary": [],
        "block": [],
        "binding": [],
        "extract": [],
        "extract_contracted": [],
        "_call_free": ["pending", "type(item) is dict", "type(item) is list"],
        "_extract": [
            "contracted",
            "tail['place'].get('root') == aid",
            "len(params) == 1",
            "initial['place'].get('root') == params[0]",
            "type(offset) is dict and offset.get('kind') == 'int'",
        ],
    },
}
VOCABULARY = {
    "fold_contracts": {"LShift", "BitAnd", "Sub", "Mult", "Add"}
    | {
        "z3." + name
        for name in (
            "And",
            "BitVec",
            "BoolVal",
            "Extract",
            "If",
            "Not",
            "URem",
            "Z3Exception",
            "ZeroExt",
            "is_bv_value",
            "simplify",
        )
    },
    "fold_math": {"LShift", "BitAnd", "Sub", "Mult", "Add", "Mod", "FloorDiv"},
    "fold_shape": {"Add", "Sub"},
}


@dataclass(frozen=True)
class Case:
    name: str
    length: str
    seed: int
    steps: int
    multiplier: int
    modulus: int
    increment: int | None = None
    swapped: bool = False
    counter_first: bool = False
    broken: bool = False
    # (operator, constant, constant is on the left, expected encoder arm)
    compare: tuple | None = None

    @property
    def runtime(self):
        return self.length != "literal"

    @property
    def key(self):
        if self.compare:
            return f"compare:{self.compare[0]}:{self.compare[3]}"
        return fold_key(self.length, self.increment is not None, self.modulus)

    @property
    def tag(self):
        return self.name.replace("-", "_")

    @property
    def loop(self):
        return "folds.loop." + self.name

    @property
    def case(self):
        return "folds.case." + self.name

    @property
    def wrapped(self):
        return self.compare is not None or self.length == "constant"

    @property
    def target(self):
        return "folds.probe." + self.name if self.wrapped else self.loop

    @property
    def args(self):
        if self.length == "constant":
            return ()
        if self.length == "literal":
            return (self.seed,)
        pair = self.seed, self.steps
        return pair[::-1] if self.swapped else pair

    @property
    def fault(self):
        """The contract phase that the source text says must fail."""
        if not 0 <= self.seed < self.modulus or not 0 <= self.steps <= MAX:
            return "requires"
        return "ensures" if self.broken else None

    @property
    def expected(self):
        """Iterate the loop directly, without coefficients or a solver."""
        if self.fault:
            return backends.failed(
                "semaprax.contract.v1", 1 if self.fault == "requires" else 2
            )
        value, count = self.seed, self.steps
        while count > 0:
            count -= 1
            offset = count if self.increment is None else self.increment
            value = (value * self.multiplier + offset) % self.modulus
        if self.compare:
            op, constant, left, _ = self.compare
            pair = (constant, value) if left else (value, constant)
            value = int(COMPARE[op](*pair))
        return dict(kind="returned", value=value)

    def render(self):
        params = ["seed: i64"]
        clauses = f"    requires seed >= 0 && seed < {self.modulus}\n"
        if self.runtime:
            params.append("steps: i64")
            clauses += f"    requires steps >= 0 && steps <= {MAX}\n"
        if self.swapped:
            params.reverse()
        clauses += (
            f"    ensures result == {self.modulus}\n"
            if self.broken
            else f"    ensures result >= 0 && result < {self.modulus}\n"
        )
        lets = [
            "    let mut acc = seed;\n",
            f"    let mut count = {'steps' if self.runtime else self.steps};\n",
        ]
        if self.counter_first:
            lets.reverse()
        offset = "count" if self.increment is None else self.increment
        text = (
            f'@id("{self.loop}") fn loop_{self.tag}({", ".join(params)}) -> i64\n'
            + clauses
            + "{\n"
            + "".join(lets)
            + "    while count > 0 {\n"
            "        count -= 1;\n"
            f"        acc = (acc * {self.multiplier} + {offset}) % {self.modulus};\n"
            "    }\n"
            "    acc\n}\n"
        )
        pair = [str(self.seed)] + ([str(self.steps)] if self.runtime else [])
        call = f"loop_{self.tag}({', '.join(pair[::-1] if self.swapped else pair)})"
        if self.compare:
            op, constant, left, _ = self.compare
            sides = [f"loop_{self.tag}(seed)", str(constant)]
            test = f" {op} ".join(sides[::-1] if left else sides)
            text += (
                f'@id("{self.target}") fn probe_{self.tag}(seed: i64) -> i64 '
                f"{{ if {test} {{ 1 }} else {{ 0 }} }}\n"
            )
            call = f"probe_{self.tag}({self.seed})"
        elif self.wrapped:
            text += f'@id("{self.target}") fn probe_{self.tag}() -> i64 {{ {call} }}\n'
            call = f"probe_{self.tag}()"
        return text + f'@id("{self.case}") fn case_{self.tag}() -> i64 {{ {call} }}\n'


def fold_key(length, fixed, modulus):
    offset = "increment" if fixed else "counter"
    reduction = "power2" if modulus & (modulus - 1) == 0 else "modulo"
    return f"fold:{length}:{offset}:{reduction}"


def cases():
    for length in LENGTHS:
        for offset, increment in (("counter", None), ("increment", 17)):
            for reduction, m in (("power2", 1 << 32), ("modulo", 1000003)):
                for label, seed, steps in (
                    ("empty", m - 1, 0),
                    ("short", 17, 2),
                    ("carry", m - 1, 33),
                ):
                    name = f"{length}-{offset}-{reduction}-{label}"
                    yield Case(name, length, seed, steps, 31, m, increment)
        # The caller or argument violates the seed domain, then the result
        # violates a false postcondition.
        yield Case(length + "-seed-low", length, -1, 2, 31, 97)
        yield Case(length + "-seed-high", length, 97, 2, 31, 97)
        yield Case(length + "-ensures", length, 5, 2, 31, 97, broken=True)
    yield Case("symbolic-steps-low", "symbolic", 1, -1, 31, 97)
    yield Case("symbolic-steps-high", "symbolic", 1, MAX + 1, 31, 97)

    # The summary product exceeds 64 bits although every loop step fits.
    wide = (1 << 40) - 87
    yield Case("literal-wide", "literal", wide - 1, 2, (1 << 20) - 1, wide)
    # The largest original sum is exactly the signed maximum.
    yield Case("literal-sum-limit", "literal", I64_MAX - 1, 2, 1, I64_MAX)
    yield Case("literal-add-limit", "literal", I64_MAX - 1, 1, 1, I64_MAX, 1)
    half = 1 << 62
    yield Case("literal-mask-limit", "literal", half - 1, 1, 1, half, half)
    # Unsigned 64-bit products in the symbolic summary approach their bound.
    top = (1 << 32) - 5
    for length in ("constant", "symbolic"):
        yield Case(length + "-word-limit", length, top - 1, 5, (1 << 31) - 1, top)
    for length in LENGTHS:
        yield Case(length + "-modulus-one", length, 0, 3, 31, 1)
        yield Case(length + "-zero-counter", length, 96, 3, 0, 97)
        yield Case(length + "-zero-increment", length, 96, 3, 0, 97, 5)

    yield Case("literal-let-order", "literal", 5, 3, 31, 97, counter_first=True)
    for swapped, first in ((False, True), (True, False), (True, True)):
        label = ("-swapped" if swapped else "") + ("-let-order" if first else "")
        yield Case(
            "symbolic" + label,
            "symbolic",
            5,
            3,
            31,
            97,
            swapped=swapped,
            counter_first=first,
        )

    # This fold returns its seed, so the constants sit exactly at the value and
    # at both ends of the residue interval [0, 96].
    for label, op, seed, constant, left, arm in (
        ("lt-true", "<", 96, 97, False, "true"),
        ("lt-false", "<", 96, 96, True, "false"),
        ("lt-open", "<", 96, 96, False, "open"),
        ("lt-open-left", "<", 1, 0, True, "open"),
        ("le-true", "<=", 96, 96, False, "true"),
        ("le-true-left", "<=", 0, 0, True, "true"),
        ("le-false", "<=", 96, 97, True, "false"),
        ("le-open", "<=", 96, 95, False, "open"),
        ("gt-true", ">", 96, 97, True, "true"),
        ("gt-false", ">", 96, 96, False, "false"),
        ("gt-open", ">", 0, 0, False, "open"),
        ("ge-true", ">=", 0, 0, False, "true"),
        ("ge-true-left", ">=", 96, 96, True, "true"),
        ("ge-false", ">=", 96, 97, False, "false"),
        ("ge-open", ">=", 96, 96, False, "open"),
        ("eq-open", "==", 83, 83, False, "open"),
        ("ne-open", "!=", 83, 83, False, "open"),
    ):
        yield Case(
            "compare-" + label,
            "literal",
            seed,
            1,
            1,
            97,
            0,
            compare=(op, constant, left, arm),
        )


CASES = tuple(cases())
REPRESENTATIVES = {
    "literal-wide",
    "literal-increment-power2-short",
    "constant-counter-modulo-short",
    "symbolic-swapped-let-order",
    "symbolic-word-limit",
    "symbolic-seed-low",
    "literal-ensures",
    "compare-lt-open",
}


class Recorder(fold_contracts.Lowerer):
    """Record which production summary and comparison arms lowering used."""

    def __init__(self, nodes, folds, *, allow_bitwise=False):
        super().__init__(nodes, folds, allow_bitwise=allow_bitwise)
        self.arms = set()

    def comparison(self, op, a, b):
        ranged = any(z3.is_bv(t) and t in self.ranges for t in (a, b))
        term = super().comparison(op, a, b)
        if ranged:
            arm = (
                "true" if z3.is_true(term) else "false" if z3.is_false(term) else "open"
            )
            self.arms.add(f"compare:{op}:{arm}")
        return term

    def expr(self, e, env, expected, depth=0):
        result = super().expr(e, env, expected, depth)
        node = self.nodes[self.stack[-1]]
        if self.stack[-1] in self.folds and e is node["body"]:
            proof = self.folds[self.stack[-1]]
            length = "literal"
            if "count_index" in proof:
                param = node["params"][proof["count_index"]]
                steps = z3.simplify(env[param["id"]][1])
                constant = z3.is_bv_value(steps) and steps.as_long() <= MAX
                length = "constant" if constant else "symbolic"
            self.arms.add(fold_key(length, "increment" in proof, int(proof["modulus"])))
        return result


def skeleton(
    *,
    slots=SLOTS,
    runtime=False,
    fixed=False,
    multiplier=3,
    modulus=8,
    count=2,
    decrement=1,
    stop=0,
    offset=None,
    seed_low=0,
    seed_high=None,
    count_high=MAX,
):
    """Build one minimal graph to offer a shape to the production recognizer."""

    def value(kind, ty="i64", **fields):
        return dict(id="e", type_id=ty, ownership_mode="value", kind=kind, **fields)

    def number(n):
        return value("int", value=str(n))

    def place(root):
        return value("place", place=dict(root=root, projections=[]))

    def binary(op, left, right, ty="i64"):
        return value("binary", ty, op=op, left=left, right=right)

    def local(name):
        return dict(id=name, name=name, type_id="i64", ownership_mode="value")

    def let(name, initial):
        return dict(kind="let", binding=local(name), mutable=True, value=initial)

    def assign(name, update):
        return dict(kind="assign", target=local(name), value=update)

    def within(name, low, high, op):
        return binary(
            "&&",
            binary(">=", place(name), number(low), "bool"),
            binary(op, place(name), number(high), "bool"),
            "bool",
        )

    addend = number(5) if fixed else place(offset or "count")
    product = binary(slots["product"], place("acc"), number(multiplier))
    total = binary(slots["sum"], product, addend)
    steps = value(
        "block",
        statements=[
            assign(
                "count", binary(slots["decrement"], place("count"), number(decrement))
            ),
            assign("acc", binary(slots["reduce"], total, number(modulus))),
        ],
        tail=number(0),
    )
    loop = dict(
        kind="while",
        condition=binary(slots["condition"], place("count"), number(stop), "bool"),
        body=steps,
    )
    requires = [
        within("seed", seed_low, modulus if seed_high is None else seed_high, "<")
    ]
    if runtime:
        requires.append(within("steps", 0, count_high, "<="))
    node = dict(
        id="probe",
        kind="function",
        identity_origin="explicit",
        persistent=True,
        effects=[],
        calls=[],
        params=[local("seed")] + ([local("steps")] if runtime else []),
        return_type_id="i64",
        result=dict(id="result", type_id="i64", ownership_mode="value"),
        result_id="result",
        requires_graph=requires,
        ensures_graph=[],
        body=value(
            "block",
            statements=[
                let("acc", place("seed")),
                let("count", place("steps") if runtime else number(count)),
                loop,
            ],
            tail=place("acc"),
        ),
    )
    return dict(schema="semaprax.graph.v15", view={"kind": "module"}, nodes=[node])


# Each shape is offered to production on every inventory check. Accepting one
# is an unreviewed extension, not an improvement to pass silently.
EXCLUSIONS = {
    "decrement-two": ("the counter must decrease by one", dict(decrement=2)),
    "stop-at-one": ("the loop must stop at zero", dict(stop=1)),
    "seed-offset": ("the offset is the counter or a literal", dict(offset="seed")),
    "zero-modulus": ("the modulus must be positive", dict(modulus=0)),
    "step-overflow": ("an original step may overflow", dict(multiplier=I64_MAX)),
    "long-literal": ("the count exceeds 2^24", dict(count=MAX + 1)),
    "long-runtime": (
        "the precondition admits a count above 2^24",
        dict(runtime=True, count_high=MAX + 1),
    ),
    "wide-runtime-modulus": (
        "runtime summary products need a modulus of at most 2^32",
        dict(runtime=True, modulus=(1 << 32) + 1),
    ),
    "high-seed": ("the precondition admits a seed at the modulus", dict(seed_high=9)),
    "negative-seed": ("the precondition admits a negative seed", dict(seed_low=-1)),
}


def admitted(**options):
    graph = skeleton(**options)
    nodes = {n["id"]: n for n in graph["nodes"]}
    return nodes, fold_contracts.summaries(graph, nodes)


def discover():
    """Offer every operand combination to production and collect used arms."""
    found, refused = set(), {}
    for slot in SLOTS:
        for op in inventory.OPERATORS:
            item = f"slot:{slot}:{op}"
            try:
                fold_shape.extract_contracted(
                    skeleton(slots=dict(SLOTS, **{slot: op})), "probe"
                )
            except ValueError as error:
                refused.setdefault(str(error), []).append(item)
            else:
                found.add(item)
    for length, fixed, modulus in itertools.product(LENGTHS, (False, True), (8, 7)):
        nodes, folds = admitted(
            runtime=length != "literal", fixed=fixed, modulus=modulus
        )
        if "probe" not in folds:
            refused.setdefault("no summary", []).append(
                fold_key(length, fixed, modulus)
            )
            continue
        worker = Recorder(nodes, folds)
        worker.function(
            "probe",
            [z3.BitVecVal(1, 64), z3.BitVecVal(2, 64)]
            if length == "constant"
            else None,
        )
        # Contract comparisons are discovered separately below.
        found |= {arm for arm in worker.arms if arm.startswith("fold:")}
    worker = Recorder({}, {})
    term = z3.BitVec("residue", 64)
    worker.ranges[term] = (0, 7)
    for op in inventory.OPERATORS:
        for n in (0, 3, 7, 8):
            constant = z3.BitVecVal(n, 64)
            try:
                worker.comparison(op, term, constant)
                worker.comparison(op, constant, term)
            except KeyError:
                refused.setdefault("not a comparison", []).append("compare:" + op)
                break
    return found | worker.arms, refused


def sources():
    here = Path(__file__).resolve().parent
    return {name: (here / f"{name}.py").read_text("utf-8") for name in REVIEWED}


def structure(text):
    """List branch conditions by function, and the operations a module uses."""
    branches, vocabulary = {}, set()

    def visit(node, scope):
        if isinstance(node, (ast.FunctionDef, ast.AsyncFunctionDef, ast.ClassDef)):
            scope = (*scope, node.name)
            if not isinstance(node, ast.ClassDef):
                branches.setdefault(".".join(scope), [])
        if isinstance(node, (ast.If, ast.IfExp, ast.While, ast.Match)):
            test = node.subject if isinstance(node, ast.Match) else node.test
            branches.setdefault(".".join(scope), []).append(ast.dump(test))
        elif isinstance(node, ast.operator):
            vocabulary.add(type(node).__name__)
        elif (
            isinstance(node, ast.Attribute)
            and isinstance(node.value, ast.Name)
            and node.value.id == "z3"
        ):
            vocabulary.add("z3." + node.attr)
        for child in ast.iter_child_nodes(node):
            visit(child, scope)

    visit(ast.parse(text), ())
    return {name: sorted(tests) for name, tests in branches.items()}, vocabulary


def drift(modules):
    problems = []
    for module, text in modules.items():
        branches, vocabulary = structure(text)
        reviewed = {
            name: sorted(ast.dump(ast.parse(t, mode="eval").body) for t in tests)
            for name, tests in REVIEWED[module].items()
        }
        for name in sorted(branches.keys() | reviewed.keys()):
            if branches.get(name) != reviewed.get(name):
                problems.append(f"review changed encoder {module}.{name}")
        for item in sorted(vocabulary ^ VOCABULARY[module]):
            problems.append(f"review operation {module}:{item}")
    return problems


def check(rows=CASES, *, modules=None):
    """Compare production's accepted shapes with the concrete rows."""
    problems = drift(sources() if modules is None else modules)
    if len({r.name for r in rows}) != len(rows):
        problems.append("duplicate case name")
    found, refused = discover()
    returning = [r for r in rows if r.fault is None]
    covered = {r.key for r in returning}
    if any(not r.compare for r in returning):
        covered |= {f"slot:{slot}:{op}" for slot, op in SLOTS.items()}
    problems += ["missing row " + item for item in sorted(found - covered)]
    problems += ["stale row " + item for item in sorted(covered - found)]
    faults = {f"{r.length}:{r.fault}" for r in rows if r.fault}
    for length, phase in itertools.product(LENGTHS, ("requires", "ensures")):
        if f"{length}:{phase}" not in faults:
            problems.append(f"missing fault {length}:{phase}")
    layouts = {(r.runtime, r.swapped, r.counter_first) for r in returning}
    for layout in itertools.product((False, True), repeat=3):
        if (layout[0] or not layout[1]) and layout not in layouts:
            problems.append(
                "missing layout runtime={} swapped={} counter_first={}".format(*layout)
            )
    excluded = {}
    for name, (reason, options) in EXCLUSIONS.items():
        excluded[name] = reason
        if admitted(**options)[1]:
            problems.append("unreviewed shape " + name)
    return dict(
        supported=sorted(found),
        unsupported=refused,
        excluded=excluded,
        problems=problems,
    )


def module(rows):
    return (
        "module folds;\n"
        + "".join(r.render() for r in rows)
        + f'@id("app.main") fn main() -> i64 {{ case_{rows[0].tag}() }}\n'
    ).encode()


def predict(row, nodes, folds):
    """Solve the production lowering after binding the row to its checked fold."""
    proof = folds.get(row.loop)
    if proof is None:
        raise ops.Unsupported("fold has no production summary")
    increment = None if row.increment is None else str(row.increment)
    regression.require(
        proof["multiplier"] == str(row.multiplier)
        and proof["modulus"] == str(row.modulus)
        and proof.get("increment") == increment
        and ("count_index" in proof) == row.runtime
        and (row.runtime or proof["count"] == str(row.steps)),
        "checked fold drift",
    )
    workers = []

    def lowerer(nodes, *, allow_bitwise):
        workers.append(Recorder(nodes, folds, allow_bitwise=allow_bitwise))
        return workers[-1]

    result = ops.predict(nodes, row.target, row.args, lowerer)
    if row.key not in workers[-1].arms:
        # A reduction can also land here, for example with a negative constant
        # count. It is not evidence about the arm that the row names.
        raise ops.Unsupported("fixture did not reach expected encoder arm")
    return result


def evaluate(row, nodes, folds):
    """Run the verifier's bounded loop replay, which uses no summary."""
    worker = fold_replay.Evaluator(nodes, folds)
    try:
        outcome = call_eval.evaluate(
            nodes, row.target, [str(v) for v in row.args], worker=worker
        )["outcome"]
    except ValueError as error:
        raise ops.Unsupported(str(error)) from error
    events = [[e["phase"], e["clause"], e["outcome"]] for e in worker.root_events]
    return dict(outcome, events=events)


def plain(outcome):
    if outcome["kind"] == "failed":
        status = outcome["status"]
        return backends.failed(status["domain_id"], status["code"])
    return dict(kind="returned", value=outcome["value"])


def record(row, target, status, **extra):
    return dict(
        name=row.name,
        key=row.key,
        target=target,
        seed=row.seed,
        steps=row.steps,
        status=status,
        **extra,
    )


def interpret(checker, rows):
    """Check one module of rows. A refused source affects only this module."""
    source = module(rows)

    def every(status, detail):
        return [record(r, "interpreter", status, detail=detail) for r in rows]

    try:
        raw, _ = review.compile_snapshot(checker.compiler, source, checker.binary)
    except subprocess.TimeoutExpired:
        return every("timeout", "compiler graph")
    except ValueError as error:
        if "refused input" not in str(error):
            raise
        return every("rejected", str(error))
    graph = review.decode(raw)
    try:
        nodes, _ = call_inventory.inventory(graph, allow_bitwise=True)
    except ValueError as error:
        return every("unsupported", f"{graph['schema']}: {error}")
    folds = fold_contracts.summaries(graph, nodes)
    reports = []
    with tempfile.TemporaryDirectory(prefix="fold-operations-") as directory:
        work = Path(directory)
        (work / "probe.spx").write_bytes(source)
        for row in rows:
            try:
                solver = predict(row, nodes, folds)
                evaluator = evaluate(row, nodes, folds)
                actual = checker._trace(work, source, graph["revision"], row)
            except subprocess.TimeoutExpired:
                reports.append(
                    record(row, "interpreter", "timeout", detail="interpreter")
                )
                continue
            except ops.Inconclusive as error:
                reports.append(
                    record(row, "interpreter", error.status, detail=error.detail)
                )
                continue
            except ops.Unsupported as error:
                reports.append(
                    record(row, "interpreter", "unsupported", detail=str(error))
                )
                continue
            found = ops.differences(solver, evaluator, actual)
            # Catch a fixture on which all three engines miss the source loop.
            if plain(actual) != row.expected:
                found.append("interpreter.reference")
            reports.append(
                record(
                    row,
                    "interpreter",
                    "disagreement" if found else "agreed",
                    differences=found,
                    expected=row.expected,
                    solver=solver,
                    evaluator=evaluator,
                    interpreter=actual,
                )
            )
    return reports


def backend(checker, row, lane):
    actual = backends.execute(
        lane, checker.compiler, checker.hosts[lane], module([row])
    )
    status = actual["kind"]
    if status in ("returned", "failed"):
        status = "agreed" if actual == row.expected else "disagreement"
    return record(row, lane, status, expected=row.expected, actual=actual)


def probe(checker, row, target):
    if target == "interpreter":
        return interpret(checker, [row])[0]
    return backend(checker, row, target)


def bounded(row, values):
    """Keep replay and trial loops within the original small execution budget."""
    seed, steps = values
    return (
        abs(seed) <= abs(row.seed) and abs(steps) <= min(33, abs(row.steps))
    ) or values == (row.seed, row.steps)


def reproduction(checker, report):
    """Reduce the seed and count, keeping the coefficients of the named row."""
    row, target = BY_NAME[report["name"]], report["target"]

    def variant(values):
        return replace(row, seed=values[0], steps=values[1])

    values, used = ops.minimize(
        SimpleNamespace(types=("i64", "i64")),
        (row.seed, row.steps),
        lambda trial: (
            probe(checker, variant(trial), target)
            if bounded(row, trial)
            else {"status": "unsupported"}
        ),
        24 if target == "interpreter" else 6,
    )
    reduced = variant(values)
    return dict(
        name=row.name,
        key=row.key,
        target=target,
        original=[row.seed, row.steps],
        seed=reduced.seed,
        steps=reduced.steps,
        probes=used,
        function=reduced.case,
        source=module([reduced]).decode(),
    )


BY_NAME = {r.name: r for r in CASES}


def run(checker, selected=()):
    rows = [r for r in CASES if not selected or r.name in selected]
    regression.require(
        rows and set(selected) <= {r.name for r in rows}, "unknown fold case"
    )
    table = check()
    reports = []
    for start in range(0, len(rows), BATCH):
        reports += interpret(checker, rows[start : start + BATCH])
    agreed = {r["name"] for r in reports if r["status"] == "agreed"}
    for lane in checker.hosts:
        reports += [
            backend(checker, row, lane)
            for row in rows
            if row.name in agreed & REPRESENTATIVES
        ]
    totals = dict.fromkeys(ops.STATUSES, 0)
    for report in reports:
        totals[report["status"]] += 1
    complete = not table["problems"] and totals["agreed"] == len(reports)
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
        disagreements=[
            reproduction(checker, r) for r in reports if r["status"] == "disagreement"
        ],
        rows=reports,
    )


def replay(checker, report):
    """Rerun recorded reductions. Source is regenerated, never taken on trust."""
    regression.require(
        type(report) is dict
        and report.get("schema") == SCHEMA
        and isinstance(report.get("disagreements"), list)
        and 0 < len(report["disagreements"]) <= len(CASES) * (1 + len(backends.LANES)),
        "report has no disagreement to replay",
    )
    reports = []
    for item in report["disagreements"]:
        row = BY_NAME.get(item["name"])
        regression.require(row is not None, "recorded case no longer exists")
        values = item["seed"], item["steps"]
        regression.require(
            all(inventory.typed("i64", v) for v in values), "invalid recorded values"
        )
        regression.require(
            bounded(row, values), "recorded input exceeds reduction budget"
        )
        row = replace(row, seed=values[0], steps=values[1])
        regression.require(
            module([row]).decode() == item["source"], "recorded source drift"
        )
        target = item["target"]
        regression.require(
            target == "interpreter" or target in checker.hosts,
            f"replay needs the {target} host",
        )
        reports.append(probe(checker, row, target))
    states = {r["status"] for r in reports}
    return dict(
        schema="semaprax.operation-folds-replay.v1",
        status="disagreement"
        if "disagreement" in states
        else "agreed"
        if states == {"agreed"}
        else "incomplete",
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
        print(f"fold operations: {error}", file=sys.stderr)
        return 2
    sys.stdout.buffer.write(review.encode(report))
    return {"disagreement": 1, "incomplete": 3}.get(report["status"], 0)


if __name__ == "__main__":
    sys.exit(main())
