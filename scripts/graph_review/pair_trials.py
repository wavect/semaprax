"""Bounded boundary-pair trials with explicit unreachable and untried targets."""

import argparse
from itertools import combinations, product
from pathlib import Path
import subprocess
import sys
import tempfile

sys.path.insert(0, str(Path(__file__).resolve().parent))
import z3
import body_proof
import body_terms
import conflict_sets
import prove_body
import regression
import review
from regression import require

MAX_PARAMS = 4
MAX_FUNCTIONS = 16
MAX_TOTAL_SAMPLES = 64
MAX_QUERIES = 96
MAX_SAMPLES = 16
BOUNDARIES = (body_terms.LO, -1, 0, 1, body_terms.HI)


def targets(args, strength=2):
    require(
        type(strength) is int and 2 <= strength <= MAX_PARAMS,
        "invalid interaction strength",
    )
    values = [[False, True] if z3.is_bool(arg) else list(BOUNDARIES) for arg in args]
    result = [[]]  # domain witness, including zero-argument functions
    for size in range(1, strength + 1):
        for indices in combinations(range(len(args)), size):
            for vector in product(*(values[i] for i in indices)):
                result.append([[i, v] for i, v in zip(indices, vector, strict=True)])
    return result


def _value(value):
    return str(value).lower()


def _matches(witness, target):
    return all(witness[i] == _value(v) for i, v in target)


def _allowed(terms, vector):
    """Screen a single boundary vector. A miss cannot exclude a partial target."""
    if not terms.pre:
        return True
    pairs = [
        (arg, z3.BoolVal(v) if z3.is_bool(arg) else z3.BitVecVal(v, 64))
        for arg, v in zip(terms.args, vector, strict=True)
    ]
    for predicate, safe in terms.pre:
        for condition in (safe, predicate):
            instantiated = z3.substitute(condition, *pairs) if pairs else condition
            if not z3.is_true(z3.simplify(instantiated)):
                return False
    return True


def _preferred(args, valid):
    """Tie-break equal gains by an orthogonal array over five boundary indices."""
    if not valid or not args or any(z3.is_bool(arg) for arg in args):
        return
    # Assign equal columns the same sequence. This only orders concrete vectors,
    # and makes no inference about equality away from the boundary table.
    columns = list(zip(*valid, strict=True))
    distinct = list(dict.fromkeys(columns))
    order = [distinct.index(c) for c in columns]
    for shift in range(5):
        for i in range(5):
            indices = (i, i + shift, 2 * i + shift, 3 * i + shift)
            yield tuple(BOUNDARIES[indices[column] % 5] for column in order)


def _pack(terms, inventory, limit, strength=2):
    domains = [(False, True) if z3.is_bool(a) else BOUNDARIES for a in terms.args]
    candidates = list(product(*domains))
    valid = {v: None for v in candidates if _allowed(terms, v)}
    # dict order breaks ties deterministically. Each vector reaches the domain,
    # and one assignment for each admitted subset of columns.
    ordered = dict.fromkeys(v for v in _preferred(terms.args, valid) if v in valid)
    ordered.update(valid)
    positions = {tuple(map(tuple, t)): n for n, t in enumerate(inventory)}
    gains = {
        v: {
            positions[key]
            for size in range(strength + 1)
            for key in combinations(enumerate(v), size)
        }
        for v in ordered
    }
    samples = []
    while gains and len(samples) < limit:
        best = max(gains, key=lambda v: len(gains[v]))
        reached = gains.pop(best)
        if not reached:
            break
        witness = list(map(_value, best))
        conflict_sets.concrete(terms, range(len(terms.pre)), witness)
        samples.append(witness)
        for remaining in gains.values():
            remaining.difference_update(reached)
    return samples, dict(
        candidates=len(candidates), tested=len(candidates), accepted=len(samples)
    )


def check_strategy(packed, strength):
    require(
        type(packed) is bool
        and type(strength) is int
        and (strength == 2 or (packed and strength in (3, 4))),
        "higher interaction strengths require packing",
    )


def plan(
    node, query_limit=MAX_QUERIES, sample_limit=MAX_SAMPLES, *, packed=False, strength=2
):
    check_strategy(packed, strength)
    require(
        type(packed) is bool
        and type(query_limit) is int
        and 0 <= query_limit <= MAX_QUERIES
        and type(sample_limit) is int
        and 0 <= sample_limit <= MAX_SAMPLES,
        "invalid pair budget or strategy",
    )
    try:
        terms = body_terms.lower(node)
        require(
            len(terms.pre) <= body_proof.MAX_CLAUSES and len(terms.args) <= MAX_PARAMS,
            "unsupported bounds",
        )
    except (ValueError, TypeError, KeyError, AttributeError, z3.Z3Exception):
        row = {"status": "unsupported", "targets": [], "samples": []}
        if packed:
            row.update(parameters=None, packing=None)
        return row
    assumptions = [part for value, safe in terms.pre for part in (safe, value)]
    samples, results, queries = [], [], 0
    inventory = targets(terms.args, strength)
    if packed:
        samples, work = _pack(terms, inventory, sample_limit, strength)
    for target in inventory:
        if packed:
            match = next(
                (i for i, vector in enumerate(samples) if _matches(vector, target)),
                None,
            )
            if match is not None:
                results.append(
                    dict(target=target, status="sampled", sample=match, queried=False)
                )
                continue
        # No query after either limit: no conjecture about its satisfiability.
        if queries >= query_limit or len(samples) >= sample_limit:
            row = {"target": target, "status": "unattempted"}
            if packed:
                row["queried"] = False
            results.append(row)
            continue
        state, witness = body_proof._check(
            assumptions + [terms.args[i] == v for i, v in target], terms.args
        )
        queries += 1
        require(state in ("sat", "unsat", "unknown"), "invalid solver response")
        row = {
            "target": target,
            "status": {"sat": "sampled", "unsat": "unreachable", "unknown": "unknown"}[
                state
            ],
        }
        if packed:
            row["queried"] = True
        if state == "sat":
            require(
                type(witness) is list and len(witness) == len(terms.args),
                "invalid witness",
            )
            conflict_sets.concrete(terms, range(len(terms.pre)), witness)
            require(_matches(witness, target), "witness misses target")
            if witness not in samples:
                samples.append(witness)
            row["sample"] = samples.index(witness)
        results.append(row)
    for row in results:
        row["covered_by"] = [
            index
            for index, witness in enumerate(samples)
            if _matches(witness, row["target"])
        ]
        require(
            row["status"] != "unreachable" or not row["covered_by"],
            "contradictory coverage",
        )
    statuses = {r["status"] for r in results}
    status = "incomplete" if statuses & {"unknown", "unattempted"} else "sampled"
    if statuses == {"unreachable"}:
        status = "empty"
    result = {"status": status, "targets": results, "samples": samples}
    if packed:
        work.update(
            solver_queries=queries, covered=sum(bool(r["covered_by"]) for r in results)
        )
        result.update(
            packing=work,
            parameters=["bool" if z3.is_bool(arg) else "i64" for arg in terms.args],
        )
    return result


def tool_ids():
    ids = prove_body.tool_ids()
    ids["pair_trials"] = regression.file_digest(Path(__file__).resolve())
    ids["pair_conflict_sets"] = regression.file_digest(
        Path(conflict_sets.__file__).resolve()
    )
    return ids


def generate(compiler, source, scratch, *, packed=False, strength=2):
    check_strategy(packed, strength)
    tools = tool_ids()
    data = review.read(source, review.MAX_SOURCE)
    info, nodes = prove_body.snapshot(compiler, data)
    require(len(nodes) <= MAX_FUNCTIONS, "function limit")
    rows = []
    total_samples = 0
    with tempfile.TemporaryDirectory(prefix="spx-pairs-", dir=scratch) as root:
        work = Path(root)
        (work / "probe.spx").write_bytes(data)
        for identity, node in sorted(nodes.items()):
            p = plan(node, packed=packed, strength=strength)
            trials = []
            samples = p.pop("samples")
            total_samples += len(samples)
            require(total_samples <= MAX_TOTAL_SAMPLES, "module sample limit")
            for values in samples:
                obs = regression.evaluate(compiler, work, data, info, node, values)
                trials.append(
                    {
                        "arguments": values,
                        "outcome": obs["outcome"],
                        "interpreter": obs["interpreter"],
                    }
                )
            if any(row["outcome"]["kind"] != "returned" for row in trials):
                p["status"] = "failure"
            rows.append({"id": identity, **p, "trials": trials})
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
        else "sampled"
        if statuses == {"sampled"}
        else "incomplete"
    )
    schema = "semaprax.packed-pair-trials.v1" if packed else "semaprax.pair-trials.v1"
    return {
        "schema": "semaprax.packed-interaction-trials.v1" if strength > 2 else schema,
        **({"strength": strength} if strength > 2 else {}),
        "authority": "none",
        "status": status,
        "source": info["source"],
        "graph": info["graph"],
        "revision": info["revision"],
        "compiler": info["compiler"],
        "tools": tools,
        "rows": rows,
    }


def render(result, compact, budget, prior):
    raw = review.encode(result)
    require(
        len(raw) <= review.MAX_REPORT and (prior is None or prior == raw),
        "report too large or stale",
    )
    if compact:
        interaction = result.get("schema") == "semaprax.packed-interaction-trials.v1"
        packed = interaction or result.get("schema") == "semaprax.packed-pair-trials.v1"
        schema = (
            "semaprax.compact-packed-pair-trials.v1"
            if packed
            else "semaprax.compact-pair-trials.v1"
        )
        rows = []
        for r in result["rows"]:
            counts = {
                key: sum(t["status"] == key for t in r["targets"])
                for key in ("sampled", "unreachable", "unknown", "unattempted")
            }
            rows.append(
                {
                    "id": r["id"],
                    "status": r["status"],
                    "samples": len(r["trials"]),
                    **(
                        {"packing": r["packing"], "parameters": r["parameters"]}
                        if packed
                        else {}
                    ),
                    "counts": counts,
                    "gaps": [
                        [i, t["status"]] if packed else t
                        for i, t in enumerate(r["targets"])
                        if t["status"] in ("unknown", "unattempted")
                        and not t["covered_by"]
                    ],
                }
            )
        wire = review.encode(
            {
                "schema": "semaprax.compact-packed-interaction-trials.v1"
                if interaction
                else schema,
                **({"strength": result["strength"]} if interaction else {}),
                "receipt": review.digest(raw),
                "status": result["status"],
                "rows": rows,
            }
        )
    else:
        wire = raw
    require(0 < budget <= review.MAX_REPORT and len(wire) <= budget, "response limit")
    return wire


def main():
    p = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    for name in ("compiler", "source", "scratch", "verify"):
        p.add_argument("--" + name, type=Path, required=name != "verify")
    p.add_argument("--compact", action="store_true")
    p.add_argument(
        "--packed",
        action="store_true",
        help="pack safe boundary tuples before solving remaining targets",
    )
    p.add_argument(
        "--strength",
        type=int,
        choices=(2, 3, 4),
        default=2,
        help="maximum number of simultaneous boundary assignments (3 or 4 requires --packed)",
    )
    p.add_argument("--max-bytes", type=int, default=review.MAX_REPORT)
    args = p.parse_args()
    saved = tempfile.tempdir
    try:
        require(
            args.scratch.is_absolute() and args.scratch.is_dir(),
            "absolute scratch required",
        )
        require(0 < args.max_bytes <= review.MAX_REPORT, "invalid byte budget")
        tempfile.tempdir = str(args.scratch)
        prior = review.read(args.verify, review.MAX_REPORT) if args.verify else None
        result = generate(
            args.compiler,
            args.source,
            args.scratch,
            packed=args.packed,
            strength=args.strength,
        )
        wire = render(result, args.compact, args.max_bytes, prior)
        require(
            prior is None or review.read(args.verify, review.MAX_REPORT) == prior,
            "receipt drift",
        )
        sys.stdout.buffer.write(wire)
        return {"sampled": 0, "failure": 3, "incomplete": 4}[result["status"]]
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
        print("Pair trials refused:", exc, file=sys.stderr)
        return 2
    finally:
        tempfile.tempdir = saved


if __name__ == "__main__":
    raise SystemExit(main())
