"""Find a smallest jointly consequential set of individually redundant clauses."""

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


def _consider(row, predicates, eligible, env, post):
    """Update the minimum and return whether the original list accepted."""
    # A valuation becomes accepted exactly when every failed clause is
    # removed. Its failure set is therefore the smallest change admitting
    # this valuation. A failure outside the candidates disqualifies it.
    failed = []
    for index, predicate in enumerate(predicates):
        if not predicate(env):
            if index not in eligible:
                return False
            failed.append(index)
    if not failed:
        return True
    best = row.get("minimum")
    if best is not None and (len(best), best) <= (len(failed), failed):
        return False
    row.update(
        status="widens",
        minimum=failed,
        witness=(
            {"args": list(env[:-1]), "result": env[-1]}
            if post
            else {"args": list(env)}
        ),
    )
    return False


def analyze(model):
    order.require(isinstance(model, strength.Model), "expected strength.Model")
    # Reserve both complete strength-sized walks before the first valuation.
    constants = sorted(model.constants)
    k = model.types.count("i64")
    integers = strength._representatives(constants, k)
    domains = [integers if t == "i64" else (False, True) for t in model.types]
    inputs = len(integers) ** k * 2 ** (len(domains) - k)
    results = 2 if model.result == "bool" else 3 * (len(constants) + k) - 2
    clauses = len(model.pre_clauses) + len(model.post_clauses)
    work = 2 * inputs * (results + 1) * (model.size + 2 * clauses + 1)
    order.require(work <= strength.MAX_WORK, "joint strength exceeds valuation budget")
    individual = strength.analyze(model)
    order.require(2 * individual["work_upper"] == work, "strength budget drift")

    joint = {}
    for phase, rows in individual["clauses"].items():
        candidates = [r["index"] for r in rows if r["status"] == "redundant"]
        joint[phase] = {
            "candidates": candidates,
            "status": "empty_domain"
            if individual["status"] == "empty_domain"
            else "unchanged" if candidates else "no_candidates",
        }
    pre, post = joint["requires"], joint["ensures"]
    pre_set, post_set = set(pre["candidates"]), set(post["candidates"])
    for args in product(*domains):
        # The input question is independent of result feasibility. The output
        # question only concerns inputs admitted by the original requirements.
        if not _consider(pre, model.pre_clauses, pre_set, args, False):
            continue
        if post_set:
            values = (
                (False, True)
                if model.result == "bool"
                else strength._results(constants, args)
            )
            for value in values:
                _consider(post, model.post_clauses, post_set, (*args, value), True)
    return dict(individual=individual, joint=joint, work_upper=work)


def _tools():
    tools = order.tool_ids()
    for path in (Path(__file__), Path(strength.__file__)):
        tools[path.name] = review.digest(review.read(path, 1 << 20))
    return tools


def generate(compiler, path, function):
    source = review.read(path, review.MAX_SOURCE)
    tools = _tools()
    graph, binary = review.compile_snapshot(compiler, source)
    snapshot, nodes, _ = impact.checked(graph, source, binary)
    order.require(set(nodes) == set(snapshot["functions"]), "partial inventory")
    order.require(function in nodes, "unknown function ID")
    model = strength.Model(nodes[function])
    report = analyze(model)
    order.require(review.read(path, review.MAX_SOURCE) == source, "source drift")
    order.require(review._file_digest(compiler) == binary, "compiler drift")
    order.require(tools == _tools(), "analysis tool drift")
    return dict(
        schema="semaprax.joint-strength.v1",
        authority="none",
        profile="semaprax.integer-order-constant.v1" if model.folded else order.PROFILE,
        compiler=binary,
        tools=tools,
        source=review.digest(source),
        graph=review.digest(graph),
        revision=snapshot["revision"],
        function=function,
        signature=model.signature,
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
        print(f"Joint strength review refused. {exc}", file=sys.stderr)
        return 1


if __name__ == "__main__":
    raise SystemExit(main())
