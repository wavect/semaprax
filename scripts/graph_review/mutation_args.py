"""Run one checked helper-body mutant with concrete scalar root arguments."""

import argparse
from pathlib import Path
import subprocess
import sys
import tempfile

sys.path.insert(0, str(Path(__file__).resolve().parent))
import body_replay
import impact
import mutation
import regression
import review
import run_impacted

require = regression.require


def tools():
    modules = (
        body_replay,
        impact,
        mutation,
        regression,
        review,
        run_impacted,
        impact.policy,
        mutation.audit_coverage,
    )
    files = [Path(m.__file__).resolve() for m in modules]
    files += [
        Path(__file__).resolve(),
        Path(review.review_clauses.__code__.co_filename).resolve(),
        Path(review.review_divisors.__code__.co_filename).resolve(),
    ]
    return {p.name: regression.file_digest(p) for p in files}


def run(compiler, baseline, candidate, root, target, args, scratch):
    require(
        all(p.is_absolute() for p in (compiler, baseline, candidate, scratch))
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
    require(type(args) is list, "invalid arguments")
    paths = (baseline, candidate)
    originals = [review.read(p, review.MAX_SOURCE) for p in paths]
    compiler_hash, pins = regression.file_digest(compiler), tools()

    def unchanged():
        require(
            all(
                review.read(p, review.MAX_SOURCE) == data
                for p, data in zip(paths, originals, strict=True)
            ),
            "source drift",
        )
        require(
            regression.file_digest(compiler) == compiler_hash and tools() == pins,
            "tool drift",
        )

    snapshots, inventories, others, infos, nodes = [], [], [], [], []
    for source in originals:
        graph, binary = review.compile_snapshot(compiler, source)
        require(binary == compiler_hash, "compiler drift")
        snap, inventory, other = impact.checked(graph, source, binary)
        require(root in inventory and target in inventory, "unknown root or target")
        info, node = regression.checked(compiler, source, root, compiler_hash)
        require(
            info["graph"] == snap["graph"] and info["revision"] == snap["revision"],
            "graph drift",
        )
        require(
            node["return_type_id"] in ("bool", "i64")
            and all(p["type_id"] in ("bool", "i64") for p in node["params"]),
            "unsupported root type",
        )
        body_replay.caller(
            source, node, args
        )  # canonical typed arguments and bounded count
        snapshots.append(snap)
        inventories.append(inventory)
        others.append(other)
        infos.append(info)
        nodes.append(node)
    require(
        mutation.check_candidate(
            inventories[0], inventories[1], others[0], others[1], target, [root]
        )
        is None,
        "candidate is not an isolated helper-body change",
    )
    require(
        infos[0]["interface"] == infos[1]["interface"], "changed contract dependency"
    )
    pending, reachable = [root], set()
    while pending:
        key = pending.pop()
        require(key in inventories[0], "unresolved call")
        if key not in reachable:
            reachable.add(key)
            pending.extend(inventories[0][key]["calls"])
    require(target in reachable, "target not reachable from root")
    unchanged()
    rows = []
    with tempfile.TemporaryDirectory(
        prefix="spx-mutation-args-", dir=scratch
    ) as directory:
        work = Path(directory)
        for source, snap, inventory, info, node in zip(
            originals, snapshots, inventories, infos, nodes, strict=True
        ):
            probe = work / "probe.spx"
            probe.write_bytes(source)
            direct = regression.evaluate(compiler, work, source, info, node, args)
            require(probe.read_bytes() == source, "direct input drift")
            outcome = direct["outcome"]
            wrapped, selector = body_replay.caller(source, node, args)
            graph, tool = review.compile_snapshot(compiler, wrapped)
            require(tool == compiler_hash, "compiler drift")
            wrapper_snap, wrapper_nodes, _ = impact.checked(graph, wrapped, tool)
            require(
                selector in wrapper_nodes
                and all(
                    key in wrapper_nodes
                    and review.encode(value) == review.encode(wrapper_nodes[key])
                    for key, value in inventory.items()
                ),
                "wrapper changed original graph",
            )
            require(
                selector not in inventory
                and set(wrapper_nodes) == set(inventory) | {selector}
                and wrapper_nodes[selector]["calls"] == [root],
                "wrapper inventory drift",
            )
            row = dict(
                source=review.digest(source),
                graph=snap["graph"],
                revision=snap["revision"],
                outcome=outcome,
                interpreter=direct["interpreter"],
                wrapper=review.digest(wrapped),
                wrapper_graph=wrapper_snap["graph"],
                wrapper_revision=wrapper_snap["revision"],
            )
            if outcome == regression.POST:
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
                    wrapper_snap["revision"],
                    selector,
                    wrapper_nodes,
                    outcome,
                    code,
                    review.digest(wire),
                )
                require(
                    attr["status"] == "attributed" and attr["function"] in reachable,
                    "unsupported or stale attribution",
                )
                attr["location"] = "root" if attr["function"] == root else "callee"
                row["attribution"] = attr
            rows.append(row)
            unchanged()
    require(rows[0]["outcome"]["kind"] == "returned", "baseline did not return")
    status = run_impacted.classify(rows[1]["outcome"])
    report = dict(
        schema="semaprax.argument-mutation.v1",
        authority="none",
        compiler=compiler_hash,
        tools=pins,
        root=root,
        target=target,
        arguments=args,
        baseline=rows[0],
        candidate=rows[1],
        status=status,
    )
    wire = review.encode(report)
    require(len(wire) <= review.MAX_REPORT, "report exceeds limit")
    unchanged()
    return wire, 0 if status == "postcondition_failed" else 4


def main():
    p = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    for key in ("compiler", "baseline", "candidate", "scratch"):
        p.add_argument("--" + key, type=Path, required=True)
    p.add_argument("--root", required=True)
    p.add_argument("--target", required=True)
    p.add_argument("--arg", action="append", default=[])
    p.add_argument("--verify", type=Path)
    args = p.parse_args()
    saved = tempfile.tempdir
    try:
        tempfile.tempdir = str(args.scratch)
        prior = review.read(args.verify, review.MAX_REPORT) if args.verify else None
        wire, code = run(
            args.compiler,
            args.baseline,
            args.candidate,
            args.root,
            args.target,
            args.arg,
            args.scratch,
        )
        require(
            prior is None
            or (prior == wire and review.read(args.verify, review.MAX_REPORT) == prior),
            "stale receipt",
        )
        sys.stdout.buffer.write(wire)
        return code
    except (
        ValueError,
        KeyError,
        TypeError,
        OSError,
        subprocess.SubprocessError,
        RecursionError,
    ) as error:
        print(f"argument mutation refused: {error}", file=sys.stderr)
        return 2
    finally:
        tempfile.tempdir = saved


if __name__ == "__main__":
    raise SystemExit(main())
