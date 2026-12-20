"""Bounded paired i64 witness and non-authoritative checked regression proposal."""

import argparse
import json
from pathlib import Path
import re
import subprocess
import sys
import tempfile

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent))
import impact  # noqa: E402
import mutation  # noqa: E402
import regression  # noqa: E402
import review  # noqa: E402

LATTICE = (0, 3, -3, 2, -2, 1, -1)
LIMIT = 64
INT = re.compile(r"(?:0|[1-9][0-9]*|-[1-9][0-9]*)\Z")
IDENT = re.compile(r"[A-Za-z_][A-Za-z0-9_]*\Z")
TEST_ID = "paired.generated"


def require(value, message):
    if not value:
        raise ValueError(message)


def returned(outcome):
    if outcome.get("kind") != "returned":
        return None
    value = outcome.get("value")
    require(
        outcome.get("type") == "i64"
        and type(value) is str
        and INT.fullmatch(value)
        and -(2**63) <= int(value) < 2**63,
        "invalid returned scalar",
    )
    return value


def distinction(left, right):
    a, b = returned(left), returned(right)
    if a is None or b is None:
        return "inconclusive"
    return "different" if a != b else "same"


def reduced_input(value, probe):
    """One greedy pass towards zero; each alternative is replayed by caller."""
    current = value
    attempts = []
    for bit in range(63, -1, -1):
        magnitude = abs(current)
        step = 1 << bit
        if step > magnitude:
            continue
        candidate = (1 if current >= 0 else -1) * (magnitude - step)
        state = probe(candidate)
        attempts.append({"input": str(candidate), "result": state})
        if state == "different":
            current = candidate
    return current, attempts


def prepare(compiler, baseline, candidate, roots, target):
    paths = [baseline, candidate, roots]
    require(all(p.is_absolute() for p in paths), "absolute input paths required")
    inputs = [
        review.read(p, cap)
        for p, cap in zip(
            paths,
            [review.MAX_SOURCE, review.MAX_SOURCE, impact.MAX_INVENTORY],
            strict=True,
        )
    ]
    binary = regression.file_digest(compiler)
    tool_paths = [
        Path(__file__).resolve(),
        Path(mutation.__file__).resolve(),
        Path(impact.__file__).resolve(),
        Path(regression.__file__).resolve(),
        Path(review.__file__).resolve(),
        Path(mutation.run_impacted.__file__).resolve(),
        Path(impact.policy.__file__).resolve(),
        Path(review.review_clauses.__code__.co_filename).resolve(),
        Path(review.review_divisors.__code__.co_filename).resolve(),
    ]
    tool_hashes = {p.name: regression.file_digest(p) for p in tool_paths}

    def unchanged():
        require(
            all(
                review.read(p, cap) == data
                for p, cap, data in zip(
                    paths,
                    [review.MAX_SOURCE, review.MAX_SOURCE, impact.MAX_INVENTORY],
                    inputs,
                    strict=True,
                )
            ),
            "input drift",
        )
        require(
            regression.file_digest(compiler) == binary
            and all(
                regression.file_digest(p) == tool_hashes[p.name] for p in tool_paths
            ),
            "tool drift",
        )

    matrix, status = mutation.run(
        compiler, baseline, roots, target, [("candidate", candidate)]
    )
    m = json.loads(matrix)
    require(
        status == 4
        and m["status"] == "completed"
        and len(m["mutants"]) == 1
        and m["mutants"][0]["status"] == "survived",
        "candidate did not survive live baseline tests",
    )
    infos = []
    for source in inputs[:2]:
        info, node = regression.checked(compiler, source, target, binary)
        require(
            node.get("persistent") is True
            and node.get("return_type_id") == "i64"
            and type(node.get("params")) is list
            and len(node["params"]) == 1
            and node["params"][0].get("type_id") == "i64"
            and node["params"][0].get("ownership_mode") == "value"
            and IDENT.fullmatch(node.get("name", "")),
            "unsupported paired target",
        )
        infos.append((info, node))
    require(
        infos[0][0]["interface"] == infos[1][0]["interface"],
        "changed checked interface",
    )
    unchanged()
    return inputs, binary, tool_hashes, unchanged, matrix, infos


def run(compiler, baseline, candidate, roots, target, scratch, proposal=False):
    require(scratch.is_absolute() and scratch.is_dir(), "absolute scratch required")
    prior_tmp = tempfile.tempdir
    try:
        tempfile.tempdir = str(scratch)
        inputs, binary, tool_hashes, unchanged, matrix, infos = prepare(
            compiler, baseline, candidate, roots, target
        )
        attempts = []
        with tempfile.TemporaryDirectory(prefix="paired-witness-", dir=scratch) as name:
            work = Path(name)

            def probe(value):
                results = []
                for source, (info, node) in zip(inputs[:2], infos, strict=True):
                    unchanged()
                    (work / "probe.spx").write_bytes(source)
                    result = regression.evaluate(
                        compiler, work, source, info, node, [str(value)]
                    )
                    unchanged()
                    results.append(result)
                state = distinction(results[0]["outcome"], results[1]["outcome"])
                attempts.append(
                    {
                        "input": str(value),
                        "result": state,
                        "baseline": results[0]["outcome"],
                        "candidate": results[1]["outcome"],
                        "baseline_envelope": results[0]["interpreter"],
                        "candidate_envelope": results[1]["interpreter"],
                    }
                )
                return state

            first = None
            for value in LATTICE:
                if probe(value) == "different":
                    first = value
                    break
            doc = dict(
                schema="semaprax.paired-behavior-witness.v1",
                authority="none",
                compiler=binary,
                tools=tool_hashes,
                target=target,
                baseline=review.digest(inputs[0]),
                candidate=review.digest(inputs[1]),
                roots=review.digest(inputs[2]),
                matrix=review.digest(matrix),
                limit=LIMIT,
                attempts=attempts,
            )
            if first is None:
                doc.update(
                    status="inconclusive"
                    if any(r["result"] == "inconclusive" for r in attempts)
                    else "no_divergence_observed"
                )
                unchanged()
                return review.encode(doc), 4
            best, reductions = reduced_input(first, probe)
            require(len(attempts) <= LIMIT, "probe bound")
            last = next(
                r
                for r in reversed(attempts)
                if r["input"] == str(best) and r["result"] == "different"
            )
            doc.update(
                status="distinguished",
                original=str(first),
                reduced=str(best),
                reductions=reductions,
                baseline_value=returned(last["baseline"]),
                candidate_value=returned(last["candidate"]),
            )
            if proposal:
                doc["proposal"] = build_proposal(
                    compiler,
                    inputs,
                    infos,
                    binary,
                    best,
                    doc["baseline_value"],
                    work,
                    unchanged,
                )
            unchanged()
            wire = review.encode(doc)
            require(len(wire) <= review.MAX_REPORT, "report exceeds limit")
            return wire, 0
    finally:
        tempfile.tempdir = prior_tmp


def build_proposal(compiler, inputs, infos, binary, value, expected, work, unchanged):
    """Append and check a new root; no input is modified or published."""
    name = infos[0][1]["name"]
    graph, selected = review.compile_snapshot(compiler, inputs[0])
    require(selected == binary, "compiler drift")
    _, nodes, _ = impact.checked(graph, inputs[0], binary)
    require(
        TEST_ID not in nodes
        and all(node.get("name") != "paired_generated" for node in nodes.values()),
        "proposal identity collision",
    )
    pending, visited = [infos[0][1]["id"]], set()
    while pending:
        key = pending.pop()
        if key in visited:
            continue
        visited.add(key)
        node = nodes[key]
        require(
            node["ensures_graph"] == [], "callee postcondition provenance unsupported"
        )
        pending.extend(node["calls"])
    suffix = (
        f'\n@id("{TEST_ID}")\nfn paired_generated() -> i64\n'
        f"    ensures result == {expected}\n{{\n    {name}({value})\n}}\n"
    ).encode()
    results = []
    full_sources = []
    for source in inputs[:2]:
        require(source.endswith(b"\n"), "canonical source newline required")
        augmented = source + suffix
        graph, selected = review.compile_snapshot(compiler, augmented)
        require(selected == binary, "compiler drift")
        _, new_nodes, _ = impact.checked(graph, augmented, binary)
        require(set(new_nodes) == set(nodes) | {TEST_ID}, "proposal declaration drift")
        # Every previously checked declaration, including contracts, must remain identical
        # to its own unaugmented revision; the new assertion must be present.
        original_graph, selected = review.compile_snapshot(compiler, source)
        _, original_nodes, _ = impact.checked(original_graph, source, binary)
        require(
            selected == binary
            and all(
                review.encode(original_nodes[k]) == review.encode(new_nodes[k])
                for k in original_nodes
            ),
            "proposal changed checked declarations",
        )
        info, node = regression.checked(compiler, augmented, TEST_ID, binary)
        require(
            node["params"] == [] and len(node["ensures_graph"]) == 1,
            "invalid proposal root",
        )
        (work / "probe.spx").write_bytes(augmented)
        fmt = subprocess.run(
            [compiler, "fmt", "probe.spx", "--check"],
            cwd=work,
            env={"LC_ALL": "C"},
            stdin=subprocess.DEVNULL,
            stdout=subprocess.DEVNULL,
            stderr=subprocess.DEVNULL,
            timeout=60,
        )
        require(
            fmt.returncode == 0 and (work / "probe.spx").read_bytes() == augmented,
            "proposal is not canonical",
        )
        unchanged()
        outcome = regression.evaluate(compiler, work, augmented, info, node, [])
        unchanged()
        results.append(outcome)
        full_sources.append(augmented)
    require(
        results[0]["outcome"]["kind"] == "returned"
        and review.encode(results[1]["outcome"]) == review.encode(regression.POST),
        "proposal did not return on baseline and fail on candidate",
    )
    return dict(
        authority="none",
        provenance="observed_baseline_not_specification",
        id=TEST_ID,
        source=full_sources[0].decode(),
        candidate_source_sha256=review.digest(full_sources[1]),
        baseline_source_sha256=review.digest(full_sources[0]),
        baseline_envelope=results[0]["interpreter"],
        candidate_envelope=results[1]["interpreter"],
        baseline_outcome=results[0]["outcome"],
        candidate_outcome=results[1]["outcome"],
    )


def main():
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    for flag in ("compiler", "baseline", "candidate", "roots", "scratch"):
        parser.add_argument("--" + flag, type=Path, required=True)
    parser.add_argument("--target", required=True)
    parser.add_argument("--proposal", action="store_true")
    parser.add_argument("--verify", type=Path)
    args = parser.parse_args()
    try:
        prior = review.read(args.verify, review.MAX_REPORT) if args.verify else None
        wire, code = run(
            args.compiler,
            args.baseline,
            args.candidate,
            args.roots,
            args.target,
            args.scratch,
            args.proposal,
        )
        require(prior is None or prior == wire, "stale witness receipt")
        sys.stdout.buffer.write(wire)
        return code
    except (
        ValueError,
        KeyError,
        TypeError,
        OSError,
        subprocess.TimeoutExpired,
        RecursionError,
    ) as error:
        print(f"paired witness refused: {error}", file=sys.stderr)
        return 1


if __name__ == "__main__":
    raise SystemExit(main())
