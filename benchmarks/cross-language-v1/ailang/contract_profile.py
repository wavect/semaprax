"""Measure overlapping worker phases for one square edit sequence.

Run with the trusted solver Python (-IB), matching source checkout and CLI.
Separate from the wall-time benchmark. No result or timestamp is reused.
"""

import argparse
import builtins
from collections import Counter
import json
from pathlib import Path
import re
import resource
import shutil
import sys
import tempfile
from time import perf_counter_ns as now
from unittest.mock import patch


def profile(root, work, compiler, sources):
    bundle = (root / "src/cli/verify/bundle.rs").read_text()
    modules = re.findall(r'"([a-z0-9_]+\.py)"', bundle)
    if "compiler_session.py" not in modules or len(modules) != len(set(modules)):
        raise ValueError("unexpected verifier module inventory")
    for name in modules:
        shutil.copyfile(root / "scripts/graph_review" / name, work / name)
    sys.path.insert(0, str(work))
    tempfile.tempdir = str(work)
    # Match the Mac launcher. Staging time is included only by the
    # end-to-end harness, independently of copy-on-write support here.
    if (
        sys.platform == "darwin"
        and "compiler.snapshot" in (work / "compiler_reads.py").read_text()
        and compiler.stat().st_size <= 320 << 20
    ):
        shutil.copyfile(compiler, work / "compiler.snapshot")
    start = now()
    import compiler_verify
    import compiler_reads
    import regression
    import review

    costs = Counter(import_worker=now() - start)
    counts = Counter()

    def timed(owner, name, category):
        original = getattr(owner, name)

        def run(*args, **kwargs):
            key = category(*args, **kwargs) if callable(category) else category
            begin = now()
            try:
                return original(*args, **kwargs)
            finally:
                costs[key] += now() - begin
                counts[key] += 1

        setattr(owner, name, run)

    def category(path):
        if path == compiler:
            return "live_compiler"
        if path.name.startswith("libz3."):
            return "solver_library"
        return "other_tool"

    timed(review, "_file_digest", category)
    timed(review, "compile_snapshot", "graph_including_identity")
    timed(compiler_verify, "tools", "inventory_including_imports")
    timed(compiler_verify, "check", "analysis_including_replay")
    timed(regression, "run", "interpreter_process")
    disk = hasattr(compiler_reads.CompilerReads, "_snapshot")
    if disk:
        timed(compiler_reads.CompilerReads, "_snapshot", "background_snapshot")
    original_import = builtins.__import__

    def observe(name, *args, **kwargs):
        first = name not in sys.modules
        begin = now()
        result = original_import(name, *args, **kwargs)
        if first and name == "z3":
            costs["import_z3"] += now() - begin
            timed(result.Solver, "check", "solver_check")
        if first and name == "record_replay":
            timed(result, "replay", "replay_including_graph")
        return result

    samples = []
    options = {"scratch": work} if disk else {}
    with (
        patch.object(builtins, "__import__", observe),
        compiler_reads.checking(compiler, **options),
    ):
        if hasattr(compiler_verify, "checked_identities"):
            tools, identity = compiler_verify.checked_identities(compiler)
        elif disk:
            tools = compiler_verify.tools()
            identity = regression.file_digest(compiler)
        else:
            identity = regression.file_digest(compiler)
            tools = compiler_verify.tools()
        for edit, source in sources:
            code, wire = compiler_verify._verify(
                compiler, source, "full", None, None, None, pinned_tools=tools
            )
            end = now()
            receipt = json.loads(wire)
            if (
                code != (3 if edit == "overflow" else 0)
                or receipt["compiler"] != identity
                or receipt["tools"] != tools
                or receipt["source"] != review.digest(source.read_bytes())
            ):
                raise ValueError("unexpected proof")
            rss = resource.getrusage(resource.RUSAGE_SELF).ru_maxrss
            samples.append(
                dict(
                    edit=edit,
                    wall_ns=end - start,
                    inclusive_ns=dict(costs),
                    calls=dict(counts),
                    worker_peak_kib=(rss + 1023) // 1024
                    if sys.platform == "darwin"
                    else rss,
                    output_sha256=review.digest(wire),
                )
            )
            costs.clear()
            counts.clear()
            start = now()
    return dict(schema="semaprax.worker-profile.v1", compiler=identity, samples=samples)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--compiler", required=True, type=Path)
    parser.add_argument("--checkout", required=True, type=Path)
    parser.add_argument("--scratch", required=True, type=Path)
    parser.add_argument("--benchmark", required=True, type=Path)
    args = parser.parse_args()
    if not sys.flags.isolated or not sys.dont_write_bytecode:
        raise ValueError("use the trusted solver Python with -IB")
    compiler = args.compiler.resolve(strict=True)
    benchmark = json.loads(args.benchmark.read_bytes())
    fixture = Path(__file__).with_name("square.spx").read_bytes()
    with tempfile.TemporaryDirectory(dir=args.scratch.resolve(strict=True)) as d:
        work = Path(d)
        source = work / "square.spx"

        def edits():
            for edit in ("bounded", "overflow", "repaired"):
                data = (
                    fixture
                    if edit == "overflow"
                    else re.sub(
                        rb'@id\("square.unconstrained"\).*?\n}\n\n',
                        b"",
                        fixture,
                        flags=re.S,
                    )
                )
                source.write_bytes(data)
                yield edit, source

        result = profile(args.checkout.resolve(strict=True), work, compiler, edits())
    for item in result["samples"]:
        hashes = {
            row["session"]["output_sha256"]
            for row in benchmark["samples"]
            if row["edit"] == item["edit"]
        }
        if hashes != {item["output_sha256"]}:
            raise ValueError("worker disagrees with compiler session")
    print(json.dumps(result, sort_keys=True, indent=2))


if __name__ == "__main__":
    main()
