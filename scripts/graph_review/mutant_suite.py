"""Find and replay a minimum finite-pool suite for checked body mutations."""

import argparse
from itertools import combinations
from pathlib import Path
import subprocess
import sys
import tempfile

sys.path.insert(0, str(Path(__file__).resolve().parent))
import z3
import body_proof
import body_terms
import break_body
import conflict_sets
import impact
import mutation
import prove_body
import regression
import review
from regression import require

MAX_MUTANTS = 8
MAX_SAMPLES = 8
MAX_EXECUTIONS = 72


def suite(matrix, count):
    """Minimum cover of the observed killed columns, not all candidates."""
    killed = {j for row in matrix for j, value in enumerate(row) if value == "kill"}
    for size in range(count + 1):
        for selected in combinations(range(count), size):
            cover = {
                j for i in selected for j, v in enumerate(matrix[i]) if v == "kill"
            }
            if cover == killed:
                return {
                    "selected": list(selected),
                    "covered": sorted(killed),
                    "pool_size": count,
                }
    raise ValueError("invalid matrix")


def solve(old, new):
    try:
        a, b = body_terms.lower(old), body_terms.lower(new)
        require(
            len(a.pre) <= body_proof.MAX_CLAUSES
            and len(b.pre) <= body_proof.MAX_CLAUSES,
            "precondition limit",
        )
    except (ValueError, TypeError, KeyError, AttributeError, z3.Z3Exception):
        return "unsupported", None, 0
    require(
        len(a.args) == len(b.args)
        and all(x.eq(y) for x, y in zip(a.args, b.args, strict=True)),
        "inconsistent positional symbols",
    )
    conditions = [part for value, safe in a.pre for part in (safe, value)]
    conditions += [a.body[1], b.body[1], a.body[0] != b.body[0]]
    state, witness = body_proof._check(conditions, a.args)
    require(state in ("sat", "unsat", "unknown"), "bad solver state")
    if state == "sat":
        conflict_sets.concrete(a, range(len(a.pre)), witness)
        conflict_sets.concrete(b, range(len(b.pre)), witness)
        pins = [
            arg
            == (
                z3.BoolVal(text == "true")
                if z3.is_bool(arg)
                else z3.BitVecVal(int(text), 64)
            )
            for arg, text in zip(a.args, witness, strict=True)
        ]
        require(
            body_proof._check(conditions + pins, a.args)[0] == "sat",
            "unconfirmed solver witness",
        )
    return state, witness, 2 if state == "sat" else 1


def run(compiler, baseline, target, candidates, scratch, max_executions=MAX_EXECUTIONS):
    require(
        type(max_executions) is int and 0 <= max_executions <= MAX_EXECUTIONS,
        "invalid execution budget",
    )
    require(
        compiler.is_absolute()
        and baseline.is_absolute()
        and scratch.is_absolute()
        and scratch.is_dir(),
        "absolute paths required",
    )
    require(
        1 <= len(candidates) <= MAX_MUTANTS
        and len({n for n, _ in candidates}) == len(candidates),
        "candidate inventory",
    )
    require(
        all(mutation.NAME.fullmatch(n) and p.is_absolute() for n, p in candidates),
        "invalid candidate",
    )
    candidates = sorted(candidates)
    paths = [baseline] + [p for _, p in candidates]
    data = [review.read(p, review.MAX_SOURCE) for p in paths]
    binary = regression.file_digest(compiler)
    tool_files = [
        Path(m.__file__).resolve()
        for m in (sys.modules[__name__], mutation, break_body, conflict_sets)
    ]
    extra = {p.name: regression.file_digest(p) for p in tool_files}
    tools = prove_body.tool_ids()
    graph, selected = review.compile_snapshot(compiler, data[0])
    require(selected == binary, "compiler drift")
    base, nodes, other = impact.checked(graph, data[0], binary)
    require(
        target in nodes and nodes[target].get("persistent") is True, "invalid target"
    )
    info, node = regression.checked(compiler, data[0], target, binary)
    require(
        info["graph"] == base["graph"] and info["revision"] == base["revision"],
        "baseline drift",
    )
    rows, admitted, pool = [], [], []
    solver_checks = 0
    for (name, _), source in zip(candidates, data[1:], strict=True):
        row = {"name": name, "source": review.digest(source)}
        try:
            cg, selected = review.compile_snapshot(compiler, source)
        except ValueError as exc:
            if str(exc) != "graph refused input; run semaprax check for diagnostics":
                raise
            row.update(status="invalid", reason="compile_refused")
            rows.append(row)
            continue
        require(selected == binary, "compiler drift")
        try:
            ci, cn, co = impact.checked(cg, source, binary)
        except ValueError:
            row.update(status="invalid", reason="unsupported_graph")
            rows.append(row)
            continue
        reason = mutation.check_candidate(nodes, cn, other, co, target, [])
        if reason:
            row.update(status="invalid", reason=reason)
            rows.append(row)
            continue
        candidate_info, candidate_node = regression.checked(
            compiler, source, target, binary
        )
        require(
            candidate_info["graph"] == ci["graph"]
            and candidate_info["revision"] == ci["revision"],
            "candidate drift",
        )
        if candidate_info["interface"] != info["interface"]:
            row.update(status="invalid", reason="changed_contract_dependency")
            rows.append(row)
            continue
        state, witness, checks = solve(node, candidate_node)
        solver_checks += checks
        row.update(status=state, witness=witness)
        if witness is not None and witness not in pool:
            require(len(pool) < MAX_SAMPLES, "sample limit")
            pool.append(witness)
        admitted.append((len(rows), source, candidate_info, candidate_node))
        rows.append(row)
    require(solver_checks <= 2 * MAX_MUTANTS, "solver budget")
    matrix = []
    executions = 0
    with tempfile.TemporaryDirectory(prefix="spx-mutant-suite-", dir=scratch) as root:
        work = Path(root)
        for args in pool:
            original = None
            if executions < max_executions:
                (work / "probe.spx").write_bytes(data[0])
                original = regression.evaluate(
                    compiler, work, data[0], info, node, args
                )
                executions += 1
            outcomes = []
            for row_index, source, ci, cn in admitted:
                if original is None or executions >= max_executions:
                    outcomes.append(
                        {"candidate": row_index, "classification": "unattempted"}
                    )
                    continue
                (work / "probe.spx").write_bytes(source)
                candidate = regression.evaluate(compiler, work, source, ci, cn, args)
                executions += 1
                kind = break_body.classify(original["outcome"], candidate["outcome"])
                # A solver-predicted separation that returns equal values is
                # contradictory evidence, not an observed survivor.
                require(
                    not (
                        rows[row_index]["witness"] == args
                        and kind == "same_sampled_behavior"
                    ),
                    "solver and interpreter disagree",
                )
                outcomes.append(
                    {
                        "candidate": row_index,
                        "classification": kind,
                        "baseline": original,
                        "observed": candidate,
                    }
                )
            matrix.append(
                {"arguments": args, "baseline": original, "observations": outcomes}
            )
    cells = [["unattempted"] * len(rows) for _ in pool]
    for i, row in enumerate(matrix):
        for obs in row["observations"]:
            cells[i][obs["candidate"]] = (
                "kill"
                if obs["classification"] in ("changed_return", "postcondition_failure")
                else obs["classification"]
            )
    selection = suite(cells, len(pool))
    covered = set(selection["covered"])
    for index, row in enumerate(rows):
        col = [cells[i][index] for i in range(len(pool))]
        if row["status"] == "invalid":
            row["observed"] = "invalid"
        elif index in covered:
            row["observed"] = "killed"
        elif not col or all(c == "unattempted" for c in col):
            row["observed"] = "untested"
        elif any(c != "same_sampled_behavior" for c in col):
            row["observed"] = "inconclusive"
        else:
            row["observed"] = "not_killed"
    require(
        all(
            review.read(p, review.MAX_SOURCE) == x
            for p, x in zip(paths, data, strict=True)
        )
        and regression.file_digest(compiler) == binary
        and prove_body.tool_ids() == tools
        and all(regression.file_digest(p) == extra[p.name] for p in tool_files),
        "input or tool drift",
    )
    return {
        "schema": "semaprax.mutant-suite.v1",
        "authority": "none",
        "compiler": binary,
        "tools": tools,
        "extra_tools": extra,
        "source": review.digest(data[0]),
        "target": target,
        "graph": info["graph"],
        "revision": info["revision"],
        "candidates": rows,
        "matrix": matrix,
        "selection": selection,
        "budget": {
            "solver_checks": solver_checks,
            "execution_limit": max_executions,
            "executions": executions,
        },
        "status": "covered" if len(covered) == len(rows) else "incomplete",
    }


def candidate(value):
    name, sep, path = value.partition("=")
    require(sep and name and path, "expected NAME=PATH")
    return name, Path(path)


def main():
    p = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    for name in ("compiler", "baseline", "scratch"):
        p.add_argument("--" + name, type=Path, required=True)
    p.add_argument("--target", required=True)
    p.add_argument("--candidate", action="append", required=True)
    p.add_argument("--verify", type=Path)
    p.add_argument("--compact", action="store_true")
    p.add_argument("--max-bytes", type=int, default=review.MAX_REPORT)
    p.add_argument("--max-executions", type=int, default=MAX_EXECUTIONS)
    args = p.parse_args()
    saved = tempfile.tempdir
    try:
        require(
            args.scratch.is_absolute() and args.scratch.is_dir(),
            "absolute scratch required",
        )
        tempfile.tempdir = str(args.scratch)
        prior = review.read(args.verify, review.MAX_REPORT) if args.verify else None
        result = run(
            args.compiler,
            args.baseline,
            args.target,
            [candidate(v) for v in args.candidate],
            args.scratch,
            args.max_executions,
        )
        full = review.encode(result)
        require(
            len(full) <= review.MAX_REPORT
            and (
                prior is None
                or (
                    prior == full
                    and review.read(args.verify, review.MAX_REPORT) == prior
                )
            ),
            "stale or oversized receipt",
        )
        wire = full
        if args.compact:
            wire = review.encode(
                {
                    "schema": "semaprax.compact-mutant-suite.v1",
                    "authority": "none",
                    "receipt": review.digest(full),
                    "inputs": [
                        result["matrix"][i]["arguments"]
                        for i in result["selection"]["selected"]
                    ],
                    "status": result["status"],
                    "budget": result["budget"],
                    "selection": result["selection"],
                    "candidates": [
                        {
                            "name": r["name"],
                            "status": r["status"],
                            "observed": r["observed"],
                        }
                        for r in result["candidates"]
                    ],
                }
            )
        require(
            0 < args.max_bytes <= review.MAX_REPORT and len(wire) <= args.max_bytes,
            "response limit",
        )
        sys.stdout.buffer.write(wire)
        return 0 if result["status"] == "covered" else 4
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
    ) as e:
        print("Mutant suite refused:", e, file=sys.stderr)
        return 2
    finally:
        tempfile.tempdir = saved


if __name__ == "__main__":
    raise SystemExit(main())
