"""Exact lazy operand reachability over candidate returns or input admission.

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


def _trace(model, tree, clause, path, guards, hits):
    # Only boolean connectives can contain another lazy expression in this
    # profile. The ordinary model eagerly evaluates both children even of
    # && and ||, so instrument their ancestors as well.
    if tree["kind"] == "unary" and tree["op"] == "!":
        inner = _trace(model, tree["value"], clause, path + ["value"], guards, hits)
        return lambda env, flip=None: not inner(env, flip)
    if tree["kind"] != "binary" or tree["left"]["type_id"] != "bool":
        predicate = model.predicates[id(tree)]
        return lambda env, flip=None: predicate(env)

    op = tree["op"]
    lazy = op in ("&&", "||")
    if lazy:
        row = {**clause, "path": path + ["right"], "op": op}
        guards.append(row)
    left = _trace(model, tree["left"], clause, path + ["left"], guards, hits)
    right = _trace(model, tree["right"], clause, path + ["right"], guards, hits)
    if not lazy:
        order.require(op in ("==", "!="), "unsupported boolean connective")
        return lambda env, flip=None: order.OPS[op](left(env, flip), right(env, flip))

    def evaluate(env, flip=None):
        # A flip can expose previously skipped operands. Only ordinary
        # evaluation contributes reachability evidence.
        if flip is None:
            row.setdefault("status", "guard_dead")
        value = left(env, flip)
        if value == (op == "&&"):
            if flip is None:
                if hits is not None:
                    hits.append(row)
                if "witness" not in row:
                    row["witness"] = _witness(row, env)
                    row["status"] = "live"
            answer = right(env, flip)
            return not answer if flip is row else answer
        return value

    return evaluate


def _witness(row, env):
    if "requires" in row:
        return dict(args=list(env))
    return dict(args=list(env[:-1]), result=env[-1])


def _influence(guards, tests, env, before):
    for row in guards:
        if "witness" not in row or "influence_witness" in row:
            continue
        # A previously reached site may be skipped on this valuation.
        # In that case the flip never fires and the verdict cannot change.
        after = all(test(env, row) for test in tests)
        if before != after:
            row["influence_witness"] = dict(
                **_witness(row, env), before=before, after=after
            )


def _ordinary(tests, env, reached):
    for i, test in enumerate(tests):
        reached.add(i)
        if not test(env):
            return False
    return True


def analyze(node, *, influence=False, requires=False):
    order.require(not (influence and requires), "choose one guard review mode")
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
    scope = "requires" if requires else "ensures"
    hits = [] if requires else None
    tests = [
        _trace(model, tree, {scope: i}, [], guards, hits)
        for i, tree in enumerate(node[scope + "_graph"])
    ]
    if requires or influence:
        work *= 1 + len(guards)
        order.require(work <= strength.MAX_WORK, "influence exceeds valuation budget")
    domain = False
    reached = set()
    for args in product(*domains):
        if requires:
            # Trace the unfiltered input. Classify ordinary hits only after
            # we know the verdict of the entire ordered precondition list.
            hits.clear()
            admitted = _ordinary(tests, args, reached)
            domain |= admitted
            outcome = "admitted_only" if admitted else "rejected_only"
            for row in hits:
                if row.setdefault("reach_domain", outcome) != outcome:
                    row["reach_domain"] = "both"
            _influence(hits, tests, args, admitted)
            continue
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
            accepted = _ordinary(tests, env, reached)
            if influence:
                _influence(guards, tests, env, accepted)
    for row in guards:
        if not requires and not domain:
            row["status"] = "empty_domain"
        elif row[scope] not in reached:
            row["status"] = "blocked_by_earlier_" + scope
        elif "status" not in row:
            row["status"] = "blocked_by_parent"
        if requires or influence:
            row["influence"] = (
                "influential"
                if "influence_witness" in row
                else "masked"
                if "witness" in row
                else "skipped"
            )
    return dict(domain="nonempty" if domain else "empty", guards=guards, work_upper=work)


def generate(compiler, path, function, *, influence=False, requires=False):
    source = review.read(path, review.MAX_SOURCE)
    graph, binary = review.compile_snapshot(compiler, source)
    snapshot, nodes, _ = impact.checked(graph, source, binary)
    order.require(set(nodes) == set(snapshot["functions"]), "partial inventory")
    order.require(function in nodes, "unknown function ID")
    report = analyze(nodes[function], influence=influence, requires=requires)
    order.require(review.read(path, review.MAX_SOURCE) == source, "source drift")
    order.require(review._file_digest(compiler) == binary, "compiler drift")
    version = 3 if requires else 2 if influence else 1
    return dict(
        schema=f"semaprax.guard-reach.v{version}",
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
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument(
        "--influence", action="store_true", help="test single RHS flips (v2 report)"
    )
    mode.add_argument(
        "--requires",
        action="store_true",
        help="trace input admission and single RHS flips (v3 report)",
    )
    args = parser.parse_args()
    try:
        wire = review.encode(
            generate(
                args.compiler,
                args.source,
                args.function,
                influence=args.influence,
                requires=args.requires,
            )
        )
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
