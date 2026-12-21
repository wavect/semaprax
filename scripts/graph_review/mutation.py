"""Run explicit checked body mutants against an explicit assertion inventory."""

import argparse
from pathlib import Path
import re
import subprocess
import sys
import tempfile

sys.path.insert(0, str(Path(__file__).resolve().parent))
sys.path.insert(0, str(Path(__file__).resolve().parent.parent / "verification_audit"))
import audit_coverage  # noqa: E402
import impact  # noqa: E402
import regression  # noqa: E402
import review  # noqa: E402
import run_impacted  # noqa: E402

MAX_MUTANTS = 16
MAX_ROOTS = 16
NAME = re.compile(r"[a-z][a-z0-9_-]{0,63}\Z")


def require(value, message):
    if not value:
        raise ValueError(message)


def check_candidate(
    base_nodes, candidate_nodes, base_other, candidate_other, target, roots
):
    """Only a checked body difference at target is admissible."""
    if base_other != candidate_other or base_nodes.keys() != candidate_nodes.keys():
        return "changed_inventory"
    if (
        target not in base_nodes
        or target in roots
        or base_nodes[target].get("persistent") is not True
        or candidate_nodes[target].get("persistent") is not True
    ):
        return "invalid_target"
    if any(
        review.encode(base_nodes[key]) != review.encode(candidate_nodes[key])
        for key in base_nodes
        if key != target
    ):
        return "changed_other_function"
    before, after = dict(base_nodes[target]), dict(candidate_nodes[target])
    old_body, new_body = before.pop("body"), after.pop("body")
    if review.encode(before) != review.encode(after):
        return "changed_target_interface"
    if review.encode(old_body) == review.encode(new_body):
        return "no_body_change"
    return None


def matrix_status(cases):
    outcomes = [case["outcome"] for case in cases]
    if "postcondition_failed" in outcomes:
        return "detected_contract_failure"
    if "runtime_failed" in outcomes:
        return "runtime_failure"
    if outcomes and all(item == "returned" for item in outcomes):
        return "survived"
    return "inconclusive"


def attribution(doc, source, revision, root, nodes, expected, code, digest):
    """Only a complete validated trace with one failed ensures identifies a clause."""
    reachable = {}
    pending = [root]
    while pending:
        identity = pending.pop()
        if identity not in reachable:
            reachable[identity] = nodes[identity]
            pending.extend(nodes[identity]["calls"])
    trace = audit_coverage.trace(
        doc,
        regression.framed(b"semaprax.interpret.source.v1", source),
        revision,
        root,
        reachable,
        expected,
        code,
    )
    if trace["dropped"]:
        return dict(status="truncated", dropped=trace["dropped"], trace=digest)
    failures = [event for event in trace["events"] if event["outcome"] == "failed"]
    if len(failures) != 1 or failures[0]["phase"] != "ensures":
        return dict(status="unattributed", trace=digest)
    event = failures[0]
    return dict(
        status="attributed",
        function=event["function"],
        clause=event["clause"],
        trace=digest,
    )


def run(compiler, baseline, roots_path, target, candidates, trace_failures=False):
    require(
        compiler.is_absolute() and baseline.is_absolute() and roots_path.is_absolute(),
        "absolute paths required",
    )
    require(type(target) is str and target, "target required")
    require(1 <= len(candidates) <= MAX_MUTANTS, "invalid candidate count")
    labels = [name for name, _ in candidates]
    require(
        all(NAME.fullmatch(name) for name in labels)
        and len(set(labels)) == len(labels),
        "invalid or duplicate candidate name",
    )
    require(
        all(path.is_absolute() for _, path in candidates),
        "absolute candidate paths required",
    )
    candidates = sorted(candidates)
    paths = [baseline, roots_path] + [path for _, path in candidates]
    limits = [review.MAX_SOURCE, impact.MAX_INVENTORY] + [review.MAX_SOURCE] * len(
        candidates
    )
    original = [
        review.read(path, limit) for path, limit in zip(paths, limits, strict=True)
    ]
    roots = impact.roots_from_bytes(original[1])
    candidate_inputs = [
        dict(name=name, source=review.digest(data))
        for (name, _), data in zip(candidates, original[2:], strict=True)
    ]
    require(
        0 < len(roots) <= MAX_ROOTS and target not in roots,
        "invalid assertion inventory",
    )
    compiler_hash = regression.file_digest(compiler)
    components = [
        Path(__file__).resolve(),
        Path(impact.__file__).resolve(),
        Path(regression.__file__).resolve(),
        Path(review.__file__).resolve(),
        Path(run_impacted.__file__).resolve(),
        Path(impact.policy.__file__).resolve(),
        Path(review.review_clauses.__code__.co_filename).resolve(),
        Path(review.review_divisors.__code__.co_filename).resolve(),
    ]
    if trace_failures:
        components.append(Path(audit_coverage.__file__).resolve())
    tool_hashes = {path.name: regression.file_digest(path) for path in components}

    def unchanged():
        require(
            all(
                review.read(p, limit) == data
                for p, limit, data in zip(paths, limits, original, strict=True)
            ),
            "input changed during mutation analysis",
        )
        require(
            regression.file_digest(compiler) == compiler_hash,
            "compiler changed during mutation analysis",
        )
        require(
            all(
                regression.file_digest(path) == tool_hashes[path.name]
                for path in components
            ),
            "analysis tool changed",
        )

    graph, binary = review.compile_snapshot(compiler, original[0])
    require(binary == compiler_hash, "compiler drift")
    base, nodes, other = impact.checked(graph, original[0], binary)
    require(
        target in nodes
        and nodes[target].get("persistent") is True
        and target not in roots
        and all(key in nodes for key in roots),
        "unknown target or root",
    )
    unsupported = [
        dict(id=key, outcome=run_impacted.eligible(nodes, key) or "not_run")
        for key in roots
    ]
    if review.decode(graph)["schema"] not in (
        "semaprax.graph.v10",
        "semaprax.graph.v15",
    ):
        unsupported = [dict(id=key, outcome="unsupported") for key in roots]
    if any(row["outcome"] != "not_run" for row in unsupported):
        unchanged()
        report = dict(
            schema="semaprax.assertion-mutations.v2"
            if trace_failures
            else "semaprax.assertion-mutations.v1",
            authority="none",
            compiler=compiler_hash,
            tools=tool_hashes,
            target=target,
            baseline=review.digest(original[0]),
            roots=review.digest(original[1]),
            candidate_inputs=candidate_inputs,
            baseline_cases=unsupported,
            status="baseline_inconclusive",
            mutants=[],
        )
        return review.encode(report), 4
    infos = {}
    for key in roots:
        info, node = regression.checked(compiler, original[0], key, binary)
        require(
            info["graph"] == base["graph"] and info["revision"] == base["revision"],
            "baseline graph drift",
        )
        infos[key] = (info, node)
    unchanged()
    with tempfile.TemporaryDirectory(prefix="spx-mutation-") as tmp:
        work = Path(tmp)

        def execute(source, plans, trace_nodes=None):
            (work / "probe.spx").write_bytes(source)
            result = []
            for key, info, node in plans:
                unchanged()
                evaluated = regression.evaluate(compiler, work, source, info, node, [])
                unchanged()
                row = dict(
                    id=key,
                    outcome=run_impacted.classify(evaluated["outcome"]),
                    interpreter=evaluated["interpreter"],
                    detail=evaluated["outcome"],
                )
                if (
                    trace_failures
                    and trace_nodes is not None
                    and row["outcome"] == "postcondition_failed"
                ):
                    if node["return_type_id"] != "i64":
                        row["attribution"] = dict(
                            status="unsupported",
                            reason="trace_requires_zero_argument_i64",
                        )
                    else:
                        code, data = regression.run(
                            work,
                            [
                                str(compiler),
                                "interpret",
                                "probe.spx",
                                "--function",
                                key,
                                "--contract-trace",
                                "--max-bytes",
                                str(regression.LIMIT),
                            ],
                        )
                        require(data.endswith(b"\n"), "contract trace refused")
                        row["attribution"] = attribution(
                            review.decode(data),
                            source,
                            info["revision"],
                            key,
                            trace_nodes,
                            row["detail"],
                            code,
                            review.digest(data),
                        )
                        require(
                            (work / "probe.spx").read_bytes() == source,
                            "working snapshot changed",
                        )
                        unchanged()
                result.append(row)
            return result

        baseline_rows = execute(original[0], [(key, *infos[key]) for key in roots])
        if any(row["outcome"] != "returned" for row in baseline_rows):
            unchanged()
            report = dict(
                schema="semaprax.assertion-mutations.v2"
                if trace_failures
                else "semaprax.assertion-mutations.v1",
                authority="none",
                compiler=compiler_hash,
                tools=tool_hashes,
                target=target,
                baseline=review.digest(original[0]),
                roots=review.digest(original[1]),
                candidate_inputs=candidate_inputs,
                baseline_cases=baseline_rows,
                status="baseline_inconclusive",
                mutants=[],
            )
            return review.encode(report), 4
        mutants = []
        for (name, _), source in zip(candidates, original[2:], strict=True):
            unchanged()
            item = dict(name=name, source=review.digest(source))
            try:
                data, selected_compiler = review.compile_snapshot(compiler, source)
            except ValueError as error:
                if (
                    str(error)
                    != "graph refused input; run semaprax check for diagnostics"
                ):
                    raise
                item.update(status="invalid", reason="compile_refused", cases=[])
                mutants.append(item)
                unchanged()
                continue
            require(selected_compiler == compiler_hash, "compiler drift")
            try:
                snapshot, changed_nodes, changed_other = impact.checked(
                    data, source, binary
                )
            except ValueError:
                item.update(status="invalid", reason="unsupported_graph", cases=[])
                mutants.append(item)
                continue
            reason = check_candidate(
                nodes, changed_nodes, other, changed_other, target, roots
            )
            if reason:
                item.update(status="invalid", reason=reason, cases=[])
                mutants.append(item)
                continue
            if not all(
                run_impacted.eligible(changed_nodes, key) is None for key in roots
            ):
                item.update(status="inconclusive", reason="unsupported_root", cases=[])
                mutants.append(item)
                continue
            plans = []
            interface_changed = False
            for key in roots:
                info, node = regression.checked(compiler, source, key, binary)
                require(
                    info["graph"] == snapshot["graph"]
                    and info["revision"] == snapshot["revision"],
                    "candidate graph drift",
                )
                if info["interface"] != infos[key][0]["interface"]:
                    interface_changed = True
                plans.append((key, info, node))
            if interface_changed:
                item.update(
                    status="invalid", reason="changed_contract_dependency", cases=[]
                )
            else:
                cases = execute(source, plans, changed_nodes)
                item.update(
                    status=matrix_status(cases), graph=snapshot["graph"], cases=cases
                )
            mutants.append(item)
    unchanged()
    report = dict(
        schema="semaprax.assertion-mutations.v2"
        if trace_failures
        else "semaprax.assertion-mutations.v1",
        authority="none",
        compiler=compiler_hash,
        tools=tool_hashes,
        target=target,
        baseline=review.digest(original[0]),
        roots=review.digest(original[1]),
        candidate_inputs=candidate_inputs,
        baseline_cases=baseline_rows,
        status="completed",
        mutants=mutants,
    )
    wire = review.encode(report)
    require(len(wire) <= review.MAX_REPORT, "mutation report exceeds limit")
    return wire, 0 if all(
        x["status"] == "detected_contract_failure" for x in mutants
    ) else 4


def mutant_arg(value):
    name, separator, path = value.partition("=")
    if not separator or not NAME.fullmatch(name) or not path:
        raise argparse.ArgumentTypeError("expected NAME=ABSOLUTE_PATH")
    return name, Path(path)


def main():
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    parser.add_argument("--compiler", type=Path, required=True)
    parser.add_argument("--baseline", type=Path, required=True)
    parser.add_argument("--roots", type=Path, required=True)
    parser.add_argument("--target", required=True)
    parser.add_argument("--mutant", type=mutant_arg, required=True, action="append")
    parser.add_argument("--trace-failures", action="store_true")
    parser.add_argument("--verify", type=Path)
    args = parser.parse_args()
    try:
        prior = review.read(args.verify, review.MAX_REPORT) if args.verify else None
        wire, status = run(
            args.compiler,
            args.baseline,
            args.roots,
            args.target,
            args.mutant,
            args.trace_failures,
        )
        if prior is not None and prior != wire:
            raise ValueError("stale or different mutation receipt")
        sys.stdout.buffer.write(wire)
        return status
    except (
        ValueError,
        KeyError,
        TypeError,
        OSError,
        subprocess.TimeoutExpired,
        RecursionError,
    ) as error:
        print(f"mutation analysis refused: {error}", file=sys.stderr)
        return 1


if __name__ == "__main__":
    raise SystemExit(main())
