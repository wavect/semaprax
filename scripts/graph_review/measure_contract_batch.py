"""Measure fresh single-process contract checks against the batch route.

Run: python3 -I -B scripts/graph_review/measure_contract_batch.py \
    --compiler /absolute/path/to/spx --scratch /absolute/private/directory

Three pairs alternate execution order. Each single measurement includes two
fresh CLI processes. A batch uses one graph command and separate solver
processes. JSON stdout records
source and report sizes, function/template counts, and elapsed wall seconds.
"""

import argparse
import hashlib
import json
from pathlib import Path
import subprocess
import sys
import time


HERE = Path(__file__).resolve().parent
SOURCES = [HERE / "variant-grid.spx", HERE / "variant-induction.spx"]
CLI = HERE / "verify_contracts.py"


def encode(value):
    return (
        json.dumps(
            value,
            sort_keys=True,
            ensure_ascii=False,
            allow_nan=False,
            separators=(",", ":"),
        )
        + "\n"
    ).encode()


def run(command):
    start = time.perf_counter()
    result = subprocess.run(
        command, stdout=subprocess.PIPE, stderr=subprocess.PIPE, timeout=120
    )
    elapsed = time.perf_counter() - start
    if result.returncode != 0 or result.stderr:
        raise RuntimeError(
            f"command failed: exit={result.returncode}, stderr={result.stderr!r}"
        )
    return result.stdout, elapsed


def main():
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    parser.add_argument("--compiler", type=Path, required=True)
    parser.add_argument("--scratch", type=Path, required=True)
    args = parser.parse_args()
    if not args.scratch.is_absolute() or not args.scratch.is_dir():
        parser.error("--scratch must be an existing absolute directory")
    compiler = args.compiler.resolve(strict=True)
    if not compiler.is_file():
        parser.error("--compiler must be a file")
    original = [path.read_bytes() for path in SOURCES]
    common = [
        sys.executable,
        "-I",
        "-B",
        str(CLI),
        "--compiler",
        str(compiler),
        "--scratch",
        str(args.scratch),
        "--variant-induction",
    ]

    def singles():
        reports, elapsed = [], 0.0
        for path in SOURCES:
            raw, seconds = run(common + ["--source", str(path)])
            reports.append(raw)
            elapsed += seconds
        return reports, elapsed

    def batch():
        return run(common + ["--batch", *(str(path) for path in SOURCES)])

    previous_singles = previous_batch = None
    timings = []
    try:
        for pair in range(3):
            if pair % 2 == 0:
                single_raw, single_time = singles()
                batch_raw, batch_time = batch()
                order = ["singles", "batch"]
            else:
                batch_raw, batch_time = batch()
                single_raw, single_time = singles()
                order = ["batch", "singles"]
            single_docs = [json.loads(raw) for raw in single_raw]
            batch_doc = json.loads(batch_raw)
            if batch_doc["schema"] != "semaprax.graph-contract-batch.v1":
                raise ValueError("unexpected batch schema")
            if batch_doc["status"] != "proved" or batch_doc["authority"] != "none":
                raise ValueError("unexpected batch verdict or authority")
            items = batch_doc["items"]
            if len(items) != len(single_docs):
                raise ValueError("batch item count differs")
            for data, raw, single, item in zip(
                original, single_raw, single_docs, items, strict=True
            ):
                if (
                    item["status"] != "proved"
                    or item["engine"] != "variant_induction"
                    or item["input"]["source"]
                    != "sha256:" + hashlib.sha256(data).hexdigest()
                    or item["input"]["compiler"] != items[0]["input"]["compiler"]
                ):
                    raise ValueError("unexpected proof or input binding")
                if "tools" in item or batch_doc["tools"] != single["tools"]:
                    raise ValueError("batch tool identities differ")
                if item.get("schema") != single.get("schema"):
                    raise ValueError("item schema differs")
                if encode({**item, "tools": batch_doc["tools"]}) != raw:
                    raise ValueError("ordered batch item differs from single report")
            if previous_singles is not None and (
                single_raw != previous_singles or batch_raw != previous_batch
            ):
                raise ValueError("full report bytes changed between pairs")
            previous_singles, previous_batch = single_raw, batch_raw
            timings.append(
                dict(order=order, singles_seconds=single_time, batch_seconds=batch_time)
            )
    finally:
        if [path.read_bytes() for path in SOURCES] != original:
            raise RuntimeError("source changed during measurement")

    workloads = [
        dict(
            source=path.name,
            source_bytes=len(data),
            source_sha256=hashlib.sha256(data).hexdigest(),
            report_bytes=len(raw),
            functions=len(doc["functions"]),
            templates=len(doc["templates"]),
        )
        for path, data, raw, doc in zip(
            SOURCES, original, single_raw, single_docs, strict=True
        )
    ]
    print(
        json.dumps(
            dict(
                schema="semaprax.contract-batch-measurement.v1",
                compiler=items[0]["input"]["compiler"],
                tools_sha256=hashlib.sha256(encode(batch_doc["tools"])).hexdigest(),
                graph_batch=batch_doc["graph_batch"],
                batch_sha256=hashlib.sha256(batch_raw).hexdigest(),
                workloads=workloads,
                batch_report_bytes=len(batch_raw),
                pairs=timings,
            ),
            sort_keys=True,
            separators=(",", ":"),
        )
    )


if __name__ == "__main__":
    try:
        main()
    except (
        OSError,
        ValueError,
        KeyError,
        TypeError,
        RuntimeError,
        subprocess.SubprocessError,
    ) as error:
        print(f"measurement failed: {error}", file=sys.stderr)
        sys.exit(1)
