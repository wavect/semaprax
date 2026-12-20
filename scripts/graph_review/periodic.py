"""Model check one unary predicate and an optional bounded consumer.

Only divisibility tests may inspect the unbounded signed input. No solver,
hand-written predicate, or supplied graph participates in the decision.
"""

import argparse
import json
from math import lcm
import operator
import subprocess
from pathlib import Path
import sys
import tempfile

sys.path.insert(0, str(Path(__file__).resolve().parent))
import review  # noqa: E402
import regression  # noqa: E402
from regression import require  # noqa: E402

MAX_PERIOD = 4096
MAX_CELLS = 65536
OPS = {
    "==": operator.eq,
    "!=": operator.ne,
    "<": operator.lt,
    ">": operator.gt,
    "<=": operator.le,
    ">=": operator.ge,
    "&&": operator.and_,
    "||": operator.or_,
}


def root(expr):
    require(
        expr["kind"] == "place" and expr["place"]["projections"] == [],
        "plain place required",
    )
    return expr["place"]["root"]


def number(expr):
    require(
        expr["kind"] == "int"
        and expr["type_id"] == "i64"
        and type(expr["value"]) is str,
        "expected i64 literal",
    )
    n = int(expr["value"])
    require(str(n) == expr["value"] and 0 <= n < 2**63, "literal outside profile")
    return n


def bounds(node, variable):
    conditions = node["requires_graph"]
    require(
        len(conditions) == 1 and conditions[0].get("op") == "&&",
        "expected one inclusive range",
    )
    pair = []
    for side, op in (("left", ">="), ("right", "<=")):
        condition = conditions[0][side]
        require(
            condition["kind"] == "binary"
            and condition["op"] == op
            and root(condition["left"]) == variable,
            "invalid bound",
        )
        pair.append(number(condition["right"]))
    lo, hi = pair
    require(lo <= hi and hi - lo < 256, "empty or excessive interval")
    return range(lo, hi + 1)


class Fragment:
    """Compile all branches before evaluation so dead code cannot hide unsupported operations."""

    def __init__(self, node, predicate=None):
        self.period = 1
        self.size = 0
        self.predicate = predicate
        self.node = node
        params = node["params"]
        require(
            node["persistent"] is True
            and not node["effects"]
            and len(params) == (1 if predicate is None else 2)
            and all(
                p["type_id"] == "i64" and p["ownership_mode"] == "value" for p in params
            ),
            "persistent pure scalar declaration required",
        )
        self.year = params[-1]["id"]
        self.bounded = params[0]["id"] if predicate else None
        self.result = node["result_id"]
        self.called = False
        if predicate is None:
            require(
                node["requires_graph"] == []
                and node["calls"] == []
                and node["return_type_id"] == "bool",
                "unconditional predicate required",
            )
            self.domain = None
        else:
            require(
                node["calls"] == [predicate] and node["return_type_id"] == "i64",
                "expected single predicate dependency",
            )
            self.domain = bounds(node, self.bounded)
        self.body = self.expression(node["body"], False)
        require(not predicate or self.called, "missing predicate call")
        require(node["ensures_graph"], "missing postcondition")
        self.ensures = []
        for clause in node["ensures_graph"]:
            self.read_result = False
            self.ensures.append(self.expression(clause, True))
            require(self.read_result, "postcondition must mention result")

    def expression(self, e, post):
        self.size += 1
        require(
            self.size <= 256
            and e["ownership_mode"] == "value"
            and e["type_id"] in ("bool", "i64"),
            "expression limit or type",
        )
        kind = e["kind"]
        if kind == "int":
            n = number(e)
            return lambda env: n
        if kind == "place":
            key = root(e)
            require(
                (self.bounded is not None and key == self.bounded)
                or (post and key == self.result),
                "unrestricted input must occur in a divisibility test",
            )
            if post and key == self.result:
                self.read_result = True
            return lambda env: env[key]
        if kind == "block":
            require(e["statements"] == [], "statements unsupported")
            return self.expression(e["tail"], post)
        if kind == "call":
            require(
                not post
                and self.predicate
                and e["callee"] == self.predicate
                and len(e["args"]) == 1
                and root(e["args"][0]) == self.year,
                "unsupported call",
            )
            self.called = True
            return lambda env: env[None]
        if kind == "if":
            cond, left, right = (
                self.expression(e[k], post) for k in ("condition", "then", "else")
            )
            return lambda env: left(env) if cond(env) else right(env)
        require(kind == "binary" and e["op"] in OPS, "unsupported operation")
        op = OPS[e["op"]]
        lhs, rhs = e["left"], e["right"]
        if lhs.get("kind") == "binary" and lhs.get("op") == "%":
            require(
                e["op"] in ("==", "!=")
                and root(lhs["left"]) == self.year
                and number(rhs) == 0,
                "only signed divisibility tests are admitted",
            )
            divisor = number(lhs["right"])
            require(divisor > 0, "positive divisor required")
            self.period = lcm(self.period, divisor)
            require(self.period <= MAX_PERIOD, "excessive period")
            # Signed and Euclidean remainders agree on whether the result is zero.
            return lambda env: op(env[self.year] % divisor, 0)
        left, right = self.expression(lhs, post), self.expression(rhs, post)
        return lambda env: op(left(env), right(env))

    def evaluate(self, n, x=None, value=None):
        env = {self.year: n}
        if self.domain is not None:
            env.update({self.bounded: x, None: value})
        result = self.body(env)
        env[self.result] = result
        return result, all(clause(env) is True for clause in self.ensures)


def model(node, consumer=None):
    pred = Fragment(node)
    dependent = Fragment(consumer, node["id"]) if consumer is not None else None
    period = lcm(pred.period, dependent.period if dependent else 1)
    require(1 < period <= MAX_PERIOD, "no periodic tests or excessive period")
    width = len(dependent.domain) if dependent else 0
    require(period * (1 + width) <= MAX_CELLS, "cell budget exceeded")
    table = []
    for y in range(period):
        value, ok = pred.evaluate(y)
        if not ok:
            return dict(
                status="counterexample",
                target=node["id"],
                arguments=[str(y)],
                period=period,
            )
        table.append(value)
    results = []
    if dependent:
        for y, flag in enumerate(table):
            for x in dependent.domain:
                value, ok = dependent.evaluate(y, x, flag)
                if not ok:
                    return dict(
                        status="counterexample",
                        target=consumer["id"],
                        arguments=[str(x), str(y)],
                        period=period,
                    )
                results.append(value)
    return dict(
        status="all_classes_checked",
        period=period,
        predicate_classes=len(table),
        consumer_classes=len(results),
        interval=[dependent.domain.start, dependent.domain.stop - 1]
        if dependent
        else None,
        values_sha256=review.digest(review.encode([table, results])),
    )


def analyze(compiler, source, predicate, consumer=None):
    raw, binary = review.compile_snapshot(compiler, source)
    doc = json.loads(raw)
    require(
        doc["schema"] in ("semaprax.graph.v10", "semaprax.graph.v15"),
        "unsupported graph profile",
    )
    nodes = {n["id"]: n for n in doc["nodes"] if n["kind"] == "function"}
    require(
        predicate in nodes and (consumer is None or consumer in nodes),
        "missing selected ID",
    )
    report = model(nodes[predicate], nodes.get(consumer))
    if report["status"] == "counterexample":
        with tempfile.TemporaryDirectory() as name:
            work = Path(name)
            (work / "probe.spx").write_bytes(source)
            replay = regression.evaluate(
                compiler,
                work,
                source,
                {"revision": doc["revision"]},
                nodes[report["target"]],
                report["arguments"],
            )
            require(
                replay["outcome"] == regression.POST,
                "could not reproduce postcondition failure",
            )
            report["interpreter"] = replay
    require(regression.file_digest(compiler) == binary, "compiler changed")
    return dict(
        schema="semaprax.periodic-model.v1",
        authority="none",
        source=review.digest(source),
        compiler=binary,
        revision=doc["revision"],
        graph=review.digest(raw),
        predicate=predicate,
        consumer=consumer,
        measurement=report,
    )


def main():
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    parser.add_argument("--compiler", type=Path, required=True)
    parser.add_argument("--source", type=Path, required=True)
    parser.add_argument("--predicate", required=True)
    parser.add_argument("--consumer")
    parser.add_argument("--verify", type=Path)
    args = parser.parse_args()
    prior = review.read(args.verify, review.MAX_REPORT) if args.verify else None
    source = review.read(args.source, review.MAX_SOURCE)
    tools = [
        Path(__file__).resolve(),
        Path(review.__file__).resolve(),
        Path(regression.__file__).resolve(),
    ]
    hashes = {p.name: regression.file_digest(p) for p in tools}
    result = analyze(args.compiler, source, args.predicate, args.consumer)
    result["tools"] = hashes
    require(
        source == review.read(args.source, review.MAX_SOURCE)
        and hashes == {p.name: regression.file_digest(p) for p in tools},
        "source or analysis drift",
    )
    wire = review.encode(result)
    require(prior is None or wire == prior, "replay mismatch")
    sys.stdout.buffer.write(wire)
    return 0 if result["measurement"]["status"] == "all_classes_checked" else 3


if __name__ == "__main__":
    try:
        raise SystemExit(main())
    except (
        ValueError,
        TypeError,
        KeyError,
        RecursionError,
        OSError,
        TimeoutError,
        subprocess.TimeoutExpired,
    ) as error:
        print(f"periodic analysis refused: {error}", file=sys.stderr)
        raise SystemExit(1)
