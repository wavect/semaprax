"""Exhaustive finite boundary-grid interpreter campaign; not a domain proof."""

import argparse
from itertools import product
from pathlib import Path
import subprocess
import sys
import tempfile

sys.path.insert(0, str(Path(__file__).resolve().parent))
import z3
import body_proof
import body_terms
import conflict_sets
import pair_trials as pair
import prove_body
import regression
import review
from regression import require

MAX_ASSIGNMENTS = 625
MAX_MODULE = 1024
CHUNK = 16


def tool_ids():
    ids = pair.tool_ids()
    ids["pair_campaign"] = regression.file_digest(Path(__file__).resolve())
    return ids


def grid(node):
    try:
        terms = body_terms.lower(node)
        require(
            len(terms.args) <= pair.MAX_PARAMS
            and len(terms.pre) <= body_proof.MAX_CLAUSES,
            "unsupported bounds",
        )
    except (ValueError, TypeError, KeyError, AttributeError, z3.Z3Exception):
        return None, None
    domains = [(False, True) if z3.is_bool(a) else pair.BOUNDARIES for a in terms.args]
    vectors = list(product(*domains))
    require(len(vectors) <= MAX_ASSIGNMENTS, "function assignment limit")
    return terms, vectors


def screen(terms, vector):
    pairs = [
        (a, z3.BoolVal(v) if z3.is_bool(a) else z3.BitVecVal(v, 64))
        for a, v in zip(terms.args, vector, strict=True)
    ]
    unknown = False
    for predicate, safe in terms.pre:
        safety = z3.simplify(z3.substitute(safe, *pairs) if pairs else safe)
        if not z3.is_true(safety):
            unknown = True
            continue
        value = z3.simplify(z3.substitute(predicate, *pairs) if pairs else predicate)
        if z3.is_false(value):
            return "unknown" if unknown else "excluded"
        if not z3.is_true(value):
            unknown = True
    return "unknown" if unknown else "feasible"


def generate(compiler, source, scratch):
    tools = tool_ids()
    data = review.read(source, review.MAX_SOURCE)
    info, nodes = prove_body.snapshot(compiler, data)
    require(len(nodes) <= pair.MAX_FUNCTIONS, "function limit")
    plans = []
    total = 0
    for identity, node in sorted(nodes.items()):
        terms, vectors = grid(node)
        if vectors is not None:
            total += len(vectors)
            require(total <= MAX_MODULE, "module assignment limit")
        plans.append((identity, node, terms, vectors))
    rows = []
    with tempfile.TemporaryDirectory(prefix="spx-campaign-", dir=scratch) as root:
        work = Path(root)
        (work / "probe.spx").write_bytes(data)
        for identity, node, terms, vectors in plans:
            if vectors is None:
                rows.append(
                    dict(id=identity, status="unsupported", assignments=None, trials=[])
                )
                continue
            trials = []
            counts = dict(feasible=0, excluded=0, unknown=0, returned=0, failed=0)
            for start in range(0, len(vectors), CHUNK):
                for vector in vectors[start : start + CHUNK]:
                    state = screen(terms, vector)
                    counts[state] += 1
                    values = list(map(pair._value, vector))
                    if state != "feasible":
                        trials.append(dict(arguments=values, screening=state))
                        continue
                    conflict_sets.concrete(terms, range(len(terms.pre)), values)
                    obs = regression.evaluate(compiler, work, data, info, node, values)
                    counts[
                        "returned" if obs["outcome"]["kind"] == "returned" else "failed"
                    ] += 1
                    trials.append(
                        dict(
                            arguments=values,
                            screening=state,
                            outcome=obs["outcome"],
                            interpreter=obs["interpreter"],
                        )
                    )
            inventory = pair.targets(terms.args, strength=4)
            target_counts = {"grid_feasible": 0, "grid_excluded": 0, "grid_unknown": 0}
            for target in inventory:
                matches = [t for t in trials if pair._matches(t["arguments"], target)]
                states = {t["screening"] for t in matches}
                category = (
                    "grid_feasible"
                    if "feasible" in states
                    else "grid_unknown"
                    if "unknown" in states
                    else "grid_excluded"
                )
                target_counts[category] += 1
            status = (
                "failure"
                if counts["failed"]
                else "incomplete"
                if counts["unknown"] or not counts["feasible"]
                else "complete_grid"
            )
            rows.append(
                dict(
                    id=identity,
                    status=status,
                    parameters=["bool" if z3.is_bool(a) else "i64" for a in terms.args],
                    assignments=len(vectors),
                    counts=counts,
                    target_counts=target_counts,
                    trials=trials,
                )
            )
    require(
        review.read(source, review.MAX_SOURCE) == data
        and tool_ids() == tools
        and regression.file_digest(compiler) == info["compiler"],
        "input or tool drift",
    )
    statuses = {r["status"] for r in rows}
    status = (
        "failure"
        if "failure" in statuses
        else "incomplete"
        if not rows or statuses & {"unsupported", "incomplete"}
        else "complete_grid"
    )
    return dict(
        schema="semaprax.boundary-campaign.v1",
        authority="none",
        scope="finite boundary grid only",
        status=status,
        source=info["source"],
        graph=info["graph"],
        revision=info["revision"],
        compiler=info["compiler"],
        tools=tools,
        rows=rows,
    )


def render(result, compact, budget, prior=None):
    raw = review.encode(result)
    require(
        len(raw) <= review.MAX_REPORT and (prior is None or prior == raw),
        "report too large or stale",
    )
    if compact:
        rows = []
        for row in result["rows"]:
            item = {k: v for k, v in row.items() if k != "trials"}
            item["witnesses"] = [
                dict(
                    arguments=t["arguments"],
                    screening=t["screening"],
                    **({"outcome": t["outcome"]} if "outcome" in t else {}),
                )
                for t in row["trials"]
                if t["screening"] == "unknown"
                or ("outcome" in t and t["outcome"]["kind"] != "returned")
            ]
            rows.append(item)
        wire = review.encode(
            dict(
                schema="semaprax.compact-boundary-campaign.v1",
                receipt=review.digest(raw),
                scope=result["scope"],
                status=result["status"],
                rows=rows,
            )
        )
    else:
        wire = raw
    require(
        type(budget) is int and 0 < budget <= review.MAX_REPORT and len(wire) <= budget,
        "response limit",
    )
    return wire


def main():
    p = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    for name in ("compiler", "source", "scratch", "verify"):
        p.add_argument("--" + name, type=Path, required=name != "verify")
    p.add_argument("--compact", action="store_true")
    p.add_argument("--max-bytes", type=int, default=review.MAX_REPORT)
    args = p.parse_args()
    saved = tempfile.tempdir
    try:
        require(
            args.scratch.is_absolute() and args.scratch.is_dir(),
            "absolute scratch required",
        )
        tempfile.tempdir = str(args.scratch)
        prior = review.read(args.verify, review.MAX_REPORT) if args.verify else None
        result = generate(args.compiler, args.source, args.scratch)
        wire = render(result, args.compact, args.max_bytes, prior)
        require(
            prior is None or review.read(args.verify, review.MAX_REPORT) == prior,
            "receipt drift",
        )
        sys.stdout.buffer.write(wire)
        return {"complete_grid": 0, "failure": 3, "incomplete": 4}[result["status"]]
    except (
        OSError,
        ValueError,
        TypeError,
        KeyError,
        AttributeError,
        ArithmeticError,
        ImportError,
        RecursionError,
        subprocess.SubprocessError,
        z3.Z3Exception,
    ) as exc:
        print("Boundary campaign refused:", exc, file=sys.stderr)
        return 2
    finally:
        tempfile.tempdir = saved


if __name__ == "__main__":
    raise SystemExit(main())
