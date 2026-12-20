"""Compile each pinned SEMAPRAX prompt observation and compare all three lanes."""

import argparse
import json
from pathlib import Path
import sys

sys.path.insert(0, str(Path(__file__).resolve().parent))
from audit_pairs import audit, decode, identical  # noqa: E402
from collections_spx import check as vectors  # noqa: E402
from native_pairs import ALL_TASKS, native  # noqa: E402
from verify import PIN, HERE, file_sha, sha, source_for, require  # noqa: E402


def probes(key, row):
    if "checked_calls" in row:
        source = (HERE / (key + ".spx")).read_bytes()
        require(sha(source) == row["source_sha256"], "scalar fixture drift")
        for i, call in enumerate(row["checked_calls"][: row["prompt_calls"]]):
            yield i, "value", source_for(source, call["call"]), call["value"]
    else:
        source = (vectors.HERE / (key + ".spx")).read_bytes()
        require(sha(source) == row["fixture_sha256"], "collection fixture drift")
        for i, example in enumerate(row["vectors"][: vectors.PROMPT_COUNTS[key]]):
            args, values = example["input"], example["output"]
            sequence = key in ("v019", "v020")
            if sequence:
                yield (
                    i,
                    "length",
                    vectors.source_for(source, vectors.main_source(key, args)),
                    len(values),
                )
            for index, value in enumerate(values):
                body = vectors.main_source(key, args, index if sequence else None)
                yield i, "value", vectors.source_for(source, body), value


def run(args):
    names = [
        "local-baseline.json",
        "local-check.json",
        "local-collections.json",
        "cases.json",
    ]
    raw = [(HERE / name).read_bytes() for name in names]
    baseline, scalar, collections, cases = [decode(data) for data in raw]
    summary = audit(args.kodo, baseline, scalar, collections, cases)
    summary["receipts"] = {
        name: sha(data) for name, data in zip(names, raw, strict=True)
    }
    retained = (HERE / "local-audit.json").read_bytes()
    require(identical(summary, decode(retained)), "audit differs")
    artifact = file_sha(args.compiler)
    results = []
    for task, original, row in zip(
        ALL_TASKS,
        baseline["cases"],
        scalar["cases"] + collections["cases"],
        strict=True,
    ):
        key = task[:4]
        outputs = []
        observations = []
        for i, kind, program, expected in probes(key, row):
            observed = native(args, "semaprax", program, f"{expected}\n".encode())
            require(
                observed["outcome"] == "matched", f"{key} input {i} {kind}: {observed}"
            )
            if kind == "value":
                outputs.append(observed["stdout"])
            observations.append(
                dict(
                    vector=i,
                    kind=kind,
                    value=int(observed["stdout"]),
                    source_sha256=observed["source_sha256"],
                    binary_sha256=observed["binary_sha256"],
                    build_status=observed["build_status"],
                    run_status=observed["run_status"],
                )
            )
        require(
            "".join(outputs) == original["kodo"]["stdout"], f"{key} native divergence"
        )
        results.append(dict(case=key, observations=observations))
    require(file_sha(args.compiler) == artifact, "compiler drift")
    return dict(
        schema="semaprax.kodo-native-prompts.v1",
        compiler_sha256=artifact,
        audit_sha256=sha(retained),
        kodo_commit=PIN,
        cases=results,
    )


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--compiler", required=True, type=Path)
    parser.add_argument("--kodo", required=True, type=Path)
    args = parser.parse_args()
    require(
        args.compiler.is_absolute() and args.compiler.is_file(),
        "absolute compiler required",
    )
    print(json.dumps(run(args), indent=2, sort_keys=True))
