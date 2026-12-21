"""Bounded parameterized assertion mutation matrix and finite observed-kill cover."""

import argparse
from itertools import combinations
from pathlib import Path
import subprocess
import sys
import tempfile

sys.path.insert(0, str(Path(__file__).resolve().parent))
import body_replay
import impact
import mutation
import mutation_args
import regression
import review
import run_impacted

require = regression.require
MAX_VECTORS = 8
MAX_CANDIDATES = 8
MAX_EXECUTIONS = 72


def select(matrix):
    """Minimum cover of observed kills only, tie-breaking by vector order."""
    killed = {
        name
        for row in matrix
        for name, cell in row["candidates"].items()
        if cell["status"] == "postcondition_failed"
    }
    for size in range(len(matrix) + 1):
        for indices in combinations(range(len(matrix)), size):
            covered = {
                name
                for i in indices
                for name, cell in matrix[i]["candidates"].items()
                if cell["status"] == "postcondition_failed"
            }
            if covered == killed:
                return {"vectors": list(indices), "observed_killed": sorted(killed)}
    raise ValueError("cover unavailable")


def run(
    compiler,
    baseline,
    vector_path,
    root,
    target,
    candidates,
    scratch,
    budget=MAX_EXECUTIONS,
):
    require(
        all(p.is_absolute() for p in (compiler, baseline, vector_path, scratch))
        and scratch.is_dir(),
        "absolute paths and scratch directory required",
    )
    require(
        type(root) is str
        and root
        and type(target) is str
        and target
        and root != target,
        "invalid root or target",
    )
    require(
        type(budget) is int and 0 <= budget <= MAX_EXECUTIONS,
        "invalid execution budget",
    )
    require(1 <= len(candidates) <= MAX_CANDIDATES, "candidate count")
    require(
        all(mutation.NAME.fullmatch(n) and p.is_absolute() for n, p in candidates),
        "invalid candidate",
    )
    candidates = sorted(candidates)
    require(len({n for n, _ in candidates}) == len(candidates), "duplicate candidate")
    paths = [baseline, vector_path] + [p for _, p in candidates]
    limits = [review.MAX_SOURCE, review.MAX_REPORT] + [review.MAX_SOURCE] * len(
        candidates
    )
    inputs = [review.read(p, limit) for p, limit in zip(paths, limits, strict=True)]
    vectors = review.decode(inputs[1], review.MAX_REPORT)
    require(
        type(vectors) is list
        and 1 <= len(vectors) <= MAX_VECTORS
        and all(type(v) is list for v in vectors),
        "invalid vector inventory",
    )
    require(
        len({review.encode(v) for v in vectors}) == len(vectors), "duplicate vector"
    )
    binary = regression.file_digest(compiler)
    pins = mutation_args.tools()
    pins["mutation_matrix.py"] = regression.file_digest(Path(__file__).resolve())

    def unchanged():
        require(
            all(
                review.read(p, lim) == raw
                for p, lim, raw in zip(paths, limits, inputs, strict=True)
            ),
            "input drift",
        )
        require(
            regression.file_digest(compiler) == binary
            and mutation_args.tools()
            == {k: v for k, v in pins.items() if k != "mutation_matrix.py"}
            and regression.file_digest(Path(__file__).resolve())
            == pins["mutation_matrix.py"],
            "tool drift",
        )

    def prepare(source):
        graph, tool = review.compile_snapshot(compiler, source)
        require(tool == binary, "compiler drift")
        snap, nodes, other = impact.checked(graph, source, binary)
        require(root in nodes and target in nodes, "unknown root or target")
        info, node = regression.checked(compiler, source, root, binary)
        require(
            info["graph"] == snap["graph"] and info["revision"] == snap["revision"],
            "graph drift",
        )
        require(
            node["return_type_id"] in ("bool", "i64")
            and all(p["type_id"] in ("bool", "i64") for p in node["params"]),
            "unsupported root type",
        )
        return {
            "source": source,
            "snapshot": snap,
            "nodes": nodes,
            "other": other,
            "info": info,
            "node": node,
        }

    base = prepare(inputs[0])
    for vector in vectors:
        body_replay.caller(base["source"], base["node"], vector)
    reachable, pending = set(), [root]
    while pending:
        key = pending.pop()
        require(key in base["nodes"], "unresolved call")
        if key not in reachable:
            reachable.add(key)
            pending.extend(base["nodes"][key]["calls"])
    require(target in reachable, "target not reachable from root")
    prepared, dispositions = {}, []
    for (name, _), source in zip(candidates, inputs[2:], strict=True):
        try:
            graph, tool = review.compile_snapshot(compiler, source)
        except ValueError as exc:
            if str(exc) != "graph refused input; run semaprax check for diagnostics":
                raise
            dispositions.append(
                {
                    "name": name,
                    "source": review.digest(source),
                    "status": "invalid",
                    "reason": "compile_refused",
                }
            )
            continue
        require(tool == binary, "compiler drift")
        snap, nodes, other = impact.checked(graph, source, binary)
        reason = mutation.check_candidate(
            base["nodes"], nodes, base["other"], other, target, [root]
        )
        if reason is not None:
            dispositions.append(
                {
                    "name": name,
                    "source": review.digest(source),
                    "status": "invalid",
                    "reason": reason,
                }
            )
            continue
        info, node = regression.checked(compiler, source, root, binary)
        require(
            info["graph"] == snap["graph"] and info["revision"] == snap["revision"],
            "graph drift",
        )
        if info["interface"] != base["info"]["interface"]:
            dispositions.append(
                {
                    "name": name,
                    "source": review.digest(source),
                    "status": "invalid",
                    "reason": "changed_contract_dependency",
                }
            )
            continue
        item = {
            "source": source,
            "snapshot": snap,
            "nodes": nodes,
            "other": other,
            "info": info,
            "node": node,
        }
        prepared[name] = item
        dispositions.append(
            {
                "name": name,
                "source": review.digest(source),
                "status": "admitted",
                "graph": item["snapshot"]["graph"],
                "revision": item["snapshot"]["revision"],
            }
        )
    unchanged()
    used, matrix = 0, []
    with tempfile.TemporaryDirectory(
        prefix="spx-mutation-matrix-", dir=scratch
    ) as directory:
        work = Path(directory)
        probe = work / "probe.spx"

        def observe(item, vector):
            probe.write_bytes(item["source"])
            direct = regression.evaluate(
                compiler, work, item["source"], item["info"], item["node"], vector
            )
            require(probe.read_bytes() == item["source"], "direct input drift")
            row = {
                "status": run_impacted.classify(direct["outcome"]),
                "outcome": direct["outcome"],
                "interpreter": direct["interpreter"],
            }
            if direct["outcome"] == regression.POST:
                wrapped, selector = body_replay.caller(
                    item["source"], item["node"], vector
                )
                graph, tool = review.compile_snapshot(compiler, wrapped)
                require(tool == binary, "compiler drift")
                wsnap, wnodes, _ = impact.checked(graph, wrapped, tool)
                require(
                    selector not in item["nodes"]
                    and set(wnodes) == set(item["nodes"]) | {selector}
                    and wnodes[selector]["calls"] == [root]
                    and all(
                        review.encode(value) == review.encode(wnodes[key])
                        for key, value in item["nodes"].items()
                    ),
                    "wrapper graph drift",
                )
                probe.write_bytes(wrapped)
                code, wire = regression.run(
                    work,
                    [
                        str(compiler),
                        "interpret",
                        "probe.spx",
                        "--function",
                        selector,
                        "--contract-trace",
                        "--max-bytes",
                        str(regression.LIMIT),
                    ],
                )
                require(
                    code == 1
                    and wire.endswith(b"\n")
                    and probe.read_bytes() == wrapped,
                    "trace refused or changed",
                )
                attr = mutation.attribution(
                    review.decode(wire, regression.LIMIT),
                    wrapped,
                    wsnap["revision"],
                    selector,
                    wnodes,
                    direct["outcome"],
                    code,
                    review.digest(wire),
                )
                require(
                    attr["status"] == "attributed" and attr["function"] in reachable,
                    "unsupported or stale attribution",
                )
                attr["location"] = "root" if attr["function"] == root else "callee"
                row.update(
                    attribution=attr,
                    wrapper=review.digest(wrapped),
                    wrapper_graph=wsnap["graph"],
                    wrapper_revision=wsnap["revision"],
                )
            unchanged()
            return row

        for vector in vectors:
            if used < budget:
                baseline_row = observe(base, vector)
                used += 1
            else:
                baseline_row = {"status": "unattempted"}
            cells = {}
            for name, _ in candidates:
                if name not in prepared:
                    cells[name] = {"status": "invalid"}
                elif baseline_row["status"] == "unattempted" or used >= budget:
                    cells[name] = {"status": "unattempted"}
                elif baseline_row["status"] != "returned":
                    cells[name] = {"status": "baseline_inconclusive"}
                else:
                    cells[name] = observe(prepared[name], vector)
                    used += 1
            matrix.append(
                {"arguments": vector, "baseline": baseline_row, "candidates": cells}
            )
    cover = select(matrix)
    cover["arguments"] = [vectors[i] for i in cover["vectors"]]
    killed = set(cover["observed_killed"])
    for disposition in dispositions:
        name = disposition["name"]
        if disposition["status"] == "invalid":
            continue
        statuses = [row["candidates"][name]["status"] for row in matrix]
        disposition["status"] = (
            "killed"
            if name in killed
            else "inconclusive"
            if any(s != "returned" for s in statuses)
            else "not_killed"
        )
    result = dict(
        schema="semaprax.argument-mutation-matrix.v1",
        authority="none",
        scope="observed finite input pool",
        compiler=binary,
        tools=pins,
        root=root,
        target=target,
        baseline_source=review.digest(inputs[0]),
        baseline_graph=base["snapshot"]["graph"],
        baseline_revision=base["snapshot"]["revision"],
        vectors=review.digest(inputs[1]),
        budget=budget,
        executions=used,
        candidates=dispositions,
        matrix=matrix,
        selection=cover,
    )
    wire = review.encode(result)
    require(len(wire) <= review.MAX_REPORT, "report exceeds limit")
    unchanged()
    return result


def render(result, compact, budget, prior=None):
    raw = review.encode(result)
    require(
        len(raw) <= review.MAX_REPORT and (prior is None or prior == raw),
        "stale receipt",
    )
    if compact:
        raw_out = review.encode(
            dict(
                schema="semaprax.compact-argument-mutation-matrix.v1",
                authority="none",
                scope=result["scope"],
                receipt=review.digest(raw),
                candidates=result["candidates"],
                selection=result["selection"],
                executions=result["executions"],
                budget=result["budget"],
            )
        )
    else:
        raw_out = raw
    require(
        type(budget) is int
        and 0 < budget <= review.MAX_REPORT
        and len(raw_out) <= budget,
        "response limit",
    )
    return raw_out


def main():
    p = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    for name in ("compiler", "baseline", "vectors", "scratch"):
        p.add_argument("--" + name, type=Path, required=True)
    p.add_argument("--root", required=True)
    p.add_argument("--target", required=True)
    p.add_argument(
        "--candidate", action="append", type=mutation.mutant_arg, required=True
    )
    p.add_argument("--max-executions", type=int, default=MAX_EXECUTIONS)
    p.add_argument("--max-bytes", type=int, default=review.MAX_REPORT)
    p.add_argument("--compact", action="store_true")
    p.add_argument("--verify", type=Path)
    args = p.parse_args()
    saved = tempfile.tempdir
    try:
        tempfile.tempdir = str(args.scratch)
        prior = review.read(args.verify, review.MAX_REPORT) if args.verify else None
        result = run(
            args.compiler,
            args.baseline,
            args.vectors,
            args.root,
            args.target,
            args.candidate,
            args.scratch,
            args.max_executions,
        )
        wire = render(result, args.compact, args.max_bytes, prior)
        require(
            prior is None or review.read(args.verify, review.MAX_REPORT) == prior,
            "receipt drift",
        )
        sys.stdout.buffer.write(wire)
        return (
            0
            if (
                all(row["status"] == "killed" for row in result["candidates"])
                and all(
                    row["baseline"]["status"] == "returned"
                    and all(
                        cell["status"] != "unattempted"
                        for cell in row["candidates"].values()
                    )
                    for row in result["matrix"]
                )
            )
            else 4
        )
    except (
        ValueError,
        KeyError,
        TypeError,
        OSError,
        subprocess.SubprocessError,
        RecursionError,
    ) as error:
        print(f"argument mutation matrix refused: {error}", file=sys.stderr)
        return 2
    finally:
        tempfile.tempdir = saved


if __name__ == "__main__":
    raise SystemExit(main())
