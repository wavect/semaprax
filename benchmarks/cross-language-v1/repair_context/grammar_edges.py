"""Finite source/formatter/graph agreement. No generated expectations."""

import argparse
import json
from pathlib import Path
import tempfile

from common import (
    CheckedFailure,
    compiler_argv,
    compiler_identity,
    dumps,
    run,
    run_ok,
    sha256,
    strict_json,
)

ZERO = "semaprax.arithmetic.v1/4"
GUARD = "semaprax.contract.v1/1"
HEADER = """module edge;
@id("edge.guard")
fn guard(x: i64) -> i64 requires x > 0 { x }
@id("edge.main")
fn main() -> i64 """
# Each tuple gives the hand-computed outcome for each side. Equal outcomes
# here must also have identical checked nodes, including expression identities.
PAIRS = [
    ("precedence", "2 + 3 * 4", 14, "2 + (3 * 4)", 14),
    ("grouping", "2 + 3 * 4", 14, "(2 + 3) * 4", 20),
    ("left", "20 - 6 - 3", 11, "(20 - 6) - 3", 11),
    ("right", "20 - 6 - 3", 11, "20 - (6 - 3)", 17),
    ("division", "24 / 4 / 2", 3, "24 / (4 / 2)", 12),
    (
        "lazy",
        "if true || false && false { 1 } else { 2 }",
        1,
        "if (true || false) && false { 1 } else { 2 }",
        2,
    ),
    (
        "skip",
        "if false && 1 / 0 == 0 { 0 } else { 9 }",
        9,
        "if false && ((1 / 0) == 0) { 0 } else { 9 }",
        9,
    ),
    (
        "reach",
        "if true || guard(0) > 0 { 1 } else { 2 }",
        1,
        "if false || guard(0) > 0 { 1 } else { 2 }",
        GUARD,
    ),
    ("branch", "if true { 2 } else { 3 } + 4", 6, "if true { 2 } else { 3 + 4 }", 2),
    ("comment", "1 + // * 9 }\n 2", 3, "1 + 2", 3),
    (
        "delimiter",
        'if "a//b" == "a//b" { 3 } else { 4 }',
        3,
        'if "a//b" == "a" { 3 } else { 4 }',
        4,
    ),
    ("first", "guard(0) + 1 / 0", GUARD, "1 / 0 + guard(0)", ZERO),
]
REJECT = [
    ("1 + 2 *", "SPX-P201"),
    ("if true { 1 } else", "SPX-P106"),
    ('if "a//b == "a" { 3 } else { 4 }', "SPX-P004"),
    ("1 < 2 < 3", "SPX-T208"),
    ("1 2", "SPX-P106"),
    ("(3+2", "SPX-P106"),
    ("if 1 { 2 } else { 3 }", "SPX-T210"),
]


def check(condition, label):
    if not condition:
        raise CheckedFailure("grammar_disagreement", label)


def outcome(result, expected):
    if type(expected) is int:
        return (
            result.status == 0 and result.stdout == f"{expected}\n".encode() and not result.stderr
        )
    prefix = f"single-file execution failed with language status semaprax.status.v1/{expected} (".encode()
    return result.status == 1 and not result.stdout and result.stderr.startswith(prefix)


def replay(compiler, root):
    path = root / "edge.spx"

    def put(expr):
        path.write_text(HEADER + "{ " + expr + " }\n", encoding="utf-8")

    def invoke(verb, *extra):
        return run([*compiler, verb, path.name, *extra], root, timeout=10)

    def graph():
        data = run_ok([*compiler, "graph", path.name], root, timeout=10)
        value = strict_json(data, "graph")
        check(value["schema"] == "semaprax.graph.v10", "graph version")
        return value

    def verify(expr, expected):
        put(expr)
        original = graph()
        result = invoke("run")
        check(outcome(result, expected), f"{expr} expected {expected}, got {result}")
        check(not outcome(result, 1234567), "wrong-expectation control")
        check(invoke("fmt").status == 0, expr)
        canonical = path.read_bytes()
        check(
            invoke("fmt").status == 0 and path.read_bytes() == canonical, "formatter drift " + expr
        )
        check(original == graph(), "graph drift " + expr)
        check(result == invoke("run"), "runtime drift " + expr)
        return original["nodes"]

    cases = []
    for label, a, av, b, bv in PAIRS:
        left = verify(a, av)
        right = verify(b, bv)
        check((left == right) == (av == bv), label)
        cases.append(dict(case=label, identical_nodes=left == right, left=av, right=bv))
    refusals = []
    for expr, code in REJECT:
        put(expr)
        result = invoke("check", "--json")
        check(
            result.status == 1 and invoke("check", "--json") == result, "unstable refusal " + expr
        )
        diag = json.loads(result.stdout)
        check(diag["code"] == code and diag["severity"] == "error", expr)
        refusals.append(dict(expr=expr, code=code, location=diag["location"]))
    return dict(
        compiler=compiler_identity(compiler, root, 10),
        corpus=sha256(dumps([HEADER, PAIRS, REJECT])),
        pairs=cases,
        rejected=refusals,
        wrong_expectations_rejected=2 * len(cases),
    )


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("--semaprax", type=Path, required=True)
    with tempfile.TemporaryDirectory() as work:
        print(dumps(replay(compiler_argv(p.parse_args().semaprax), Path(work))).decode(), end="")
