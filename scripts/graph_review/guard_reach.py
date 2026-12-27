"""Exact reachability of lazy ensures operands over candidate returns.

A witness can violate the clause it reaches. This says nothing about which
values the function body actually returns.
"""

import argparse
from itertools import product
from pathlib import Path
import subprocess
import sys

sys.path.insert(0, str(Path(__file__).resolve().parent))
import contract_order as order
import impact
import review
import strength


class _Model(strength.Model):
    """Retain the checked predicates so tracing can reuse all scalar leaves."""

    def __init__(self, node):
        self.predicates = {}
        super().__init__(node)

    def parse(self, e, t):
        predicate = super().parse(e, t)
        self.predicates[id(e)] = predicate
        return predicate


def _trace(model, tree, clause, path, guards):
    # Only boolean connectives can contain another lazy expression in this
    # profile. The ordinary model eagerly evaluates both children even of
    # && and ||, so instrument their ancestors as well.
    if tree["kind"] == "unary" and tree["op"] == "!":
        inner = _trace(model, tree["value"], clause, path + ["value"], guards)
        return lambda env: not inner(env)
    if tree["kind"] != "binary" or tree["left"]["type_id"] != "bool":
        return model.predicates[id(tree)]

    op = tree["op"]
    lazy = op in ("&&", "||")
    if lazy:
        row = dict(ensures=clause, path=path + ["right"], op=op)
        guards.append(row)
    left = _trace(model, tree["left"], clause, path + ["left"], guards)
    right = _trace(model, tree["right"], clause, path + ["right"], guards)
    if not lazy:
        order.require(op in ("==", "!="), "unsupported boolean connective")
        return lambda env: order.OPS[op](left(env), right(env))

    def evaluate(env):
        row.setdefault("status", "guard_dead")
        value = left(env)
        if value == (op == "&&"):
            if "witness" not in row:
                row["witness"] = dict(args=list(env[:-1]), result=env[-1])
                row["status"] = "live"
            return right(env)
        return value

    return evaluate


def analyze(node):
    model = _Model(node)  # Validate even unreachable clauses before tracing.
    # Same precharge and order cells as strength.analyze. Each execution
    # path depends only on comparisons, so it is constant within a cell.
    constants = sorted(model.constants)
    k = model.types.count("i64")
    integers = strength._representatives(constants, k)
    domains = [integers if t == "i64" else (False, True) for t in model.types]
    input_count = len(integers) ** k * 2 ** (len(domains) - k)
    result_cap = 2 if model.result == "bool" else 3 * (len(constants) + k) - 2
    clauses = len(model.pre_clauses) + len(model.post_clauses)
    work = input_count * (result_cap + 1) * (model.size + 2 * clauses + 1)
    order.require(work <= strength.MAX_WORK, "strength exceeds valuation budget")

    guards = []
    post = [
        _trace(model, tree, i, [], guards)
        for i, tree in enumerate(node["ensures_graph"])
    ]
    domain = False
    reached = set()
    for args in product(*domains):
        if not model.pre(args):
            continue
        domain = True
        results = (
            (False, True)
            if model.result == "bool"
            else strength._results(constants, args)
        )
        for result in results:
            env = (*args, result)
            for i, test in enumerate(post):
                reached.add(i)
                if not test(env):
                    break
    for row in guards:
        if not domain:
            row["status"] = "empty_domain"
        elif row["ensures"] not in reached:
            row["status"] = "blocked_by_earlier_ensures"
        elif "status" not in row:
            row["status"] = "blocked_by_parent"
    return dict(domain="nonempty" if domain else "empty", guards=guards, work_upper=work)


def generate(compiler, path, function):
    source = review.read(path, review.MAX_SOURCE)
    graph, binary = review.compile_snapshot(compiler, source)
    snapshot, nodes, _ = impact.checked(graph, source, binary)
    order.require(set(nodes) == set(snapshot["functions"]), "partial inventory")
    order.require(function in nodes, "unknown function ID")
    report = analyze(nodes[function])
    order.require(review.read(path, review.MAX_SOURCE) == source, "source drift")
    order.require(review._file_digest(compiler) == binary, "compiler drift")
    return dict(
        schema="semaprax.guard-reach.v1",
        authority="none",
        profile=order.PROFILE,
        compiler=binary,
        source=review.digest(source),
        graph=review.digest(graph),
        revision=snapshot["revision"],
        function=function,
        **report,
    )


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--compiler", required=True, type=Path)
    parser.add_argument("--source", required=True, type=Path)
    parser.add_argument("--function", required=True)
    args = parser.parse_args()
    try:
        wire = review.encode(generate(args.compiler, args.source, args.function))
        order.require(len(wire) <= review.MAX_REPORT, "report limit")
        sys.stdout.buffer.write(wire)
        return 0
    except (
        ValueError,
        TypeError,
        KeyError,
        AttributeError,
        ArithmeticError,
        OSError,
        RecursionError,
        subprocess.SubprocessError,
    ) as exc:
        print(f"Guard review refused. {exc}", file=sys.stderr)
        return 1


if __name__ == "__main__":
    raise SystemExit(main())
