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


def targets(args):
    values = [[False, True] if z3.is_bool(arg) else list(BOUNDARIES) for arg in args]
    result = [[]]  # domain witness, including zero-argument functions
    result.extend([[[i, v]] for i, vs in enumerate(values) for v in vs])
    for i, j in combinations(range(len(args)), 2):
        result.extend([[[i, a], [j, b]] for a, b in product(values[i], values[j])])
    return result


def plan(node, query_limit=MAX_QUERIES, sample_limit=MAX_SAMPLES):
    try:
        terms = body_terms.lower(node)
        require(
            len(terms.pre) <= body_proof.MAX_CLAUSES and len(terms.args) <= MAX_PARAMS,
            "unsupported bounds",
        )
    except (ValueError, TypeError, KeyError, AttributeError, z3.Z3Exception):
        return {"status": "unsupported", "targets": [], "samples": []}
    assumptions = [part for value, safe in terms.pre for part in (safe, value)]
    samples, results, queries = [], [], 0
    for target in targets(terms.args):
        # No query after either limit: no conjecture about its satisfiability.
        if queries >= query_limit or len(samples) >= sample_limit:
            results.append({"target": target, "status": "unattempted"})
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
        if state == "sat":
            require(
                type(witness) is list and len(witness) == len(terms.args),
                "invalid witness",
            )
            conflict_sets.concrete(terms, range(len(terms.pre)), witness)
            require(
                all(
                    (
                        witness[i] == ("true" if v else "false")
                        if type(v) is bool
                        else witness[i] == str(v)
                    )
                    for i, v in target
                ),
                "witness misses target",
            )
            if witness not in samples:
                samples.append(witness)
            row["sample"] = samples.index(witness)
        results.append(row)
    for row in results:
        row["covered_by"] = [
            index
            for index, witness in enumerate(samples)
            if all(
                (
                    witness[i] == ("true" if value else "false")
                    if type(value) is bool
                    else witness[i] == str(value)
                )
                for i, value in row["target"]
            )
        ]
        require(
            row["status"] != "unreachable" or not row["covered_by"],
            "contradictory coverage",
        )
    statuses = {r["status"] for r in results}
    status = "incomplete" if statuses & {"unknown", "unattempted"} else "sampled"
    if statuses == {"unreachable"}:
        status = "empty"
    return {"status": status, "targets": results, "samples": samples}


def tool_ids():
    ids = prove_body.tool_ids()
    ids["pair_trials"] = regression.file_digest(Path(__file__).resolve())
    ids["pair_conflict_sets"] = regression.file_digest(
        Path(conflict_sets.__file__).resolve()
    )
    return ids


def generate(compiler, source, scratch):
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
            p = plan(node)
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
    return {
        "schema": "semaprax.pair-trials.v1",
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
                    "counts": counts,
                    "gaps": [
                        t
                        for t in r["targets"]
                        if t["status"] in ("unknown", "unattempted")
                        and not t["covered_by"]
                    ],
                }
            )
        wire = review.encode(
            {
                "schema": "semaprax.compact-pair-trials.v1",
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
        result = generate(args.compiler, args.source, args.scratch)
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
    ) as exc:
        print("Pair trials refused:", exc, file=sys.stderr)
        return 2
    finally:
        tempfile.tempdir = saved


if __name__ == "__main__":
    raise SystemExit(main())
