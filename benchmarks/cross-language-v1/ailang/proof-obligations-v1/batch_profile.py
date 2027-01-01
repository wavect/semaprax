"""Profile worker phases separately and require the timed CLI's exact receipt."""

from collections import Counter
import json
from pathlib import Path
import re
import shutil
import sys
import tempfile
from time import perf_counter_ns as now, thread_time_ns
from unittest.mock import patch


def profile(compiler, receipt_path, *sources):
    root = Path(__file__).resolve().parents[4]
    names = re.findall(r'"([a-z0-9_]+\.py)"', (root / "src/cli/verify/bundle.rs").read_text())
    if not sys.flags.isolated or not sys.dont_write_bytecode or "compiler_batch.py" not in names:
        raise ValueError("use the trusted solver Python with -IB and a matching checkout")
    expected = receipt_path.read_bytes()
    costs, counts = Counter(), Counter()
    with tempfile.TemporaryDirectory(dir=receipt_path.parent) as tmp:
        work = Path(tmp)
        for name in names:
            shutil.copyfile(root / "scripts/graph_review" / name, work / name)
        sys.path.insert(0, tmp)
        tempfile.tempdir = tmp
        # As in the CLI on macOS, stage the private copy outside the
        # worker. End-to-end wall samples include the launcher's copy.
        if sys.platform == "darwin" and compiler.stat().st_size <= 320 << 20:
            shutil.copyfile(compiler, work / "compiler.snapshot")
        start = now()
        import compiler_batch
        import compiler_verify
        import regression
        import review
        import z3
        costs["worker_imports"] = now() - start

        def timed(owner, attr, key):
            original = getattr(owner, attr)

            def run(*args, **kwargs):
                begin = now()
                try:
                    return original(*args, **kwargs)
                finally:
                    costs[key] += now() - begin
                    counts[key] += 1
            return patch.object(owner, attr, run)

        # The main and compiler-reader threads overlap. Charge CPU on the
        # calling thread and keep the module index instead of adding wall times.
        per_module = [{} for _ in range(len(sources) + 1)]
        original_verify = compiler_verify._verify
        original_digest = review._file_digest
        index = 0

        def verify(*args, **kwargs):
            nonlocal index
            result = original_verify(*args, **kwargs)
            index += 1
            return result

        def digest(path):
            if path == compiler:
                kind = "compiler"
            elif path == Path(sys.executable):
                kind = "python"
            elif path.parent == Path(z3.__file__).parent:
                kind = "solver_bindings"
            elif path.parent == Path(z3.__file__).parent / "lib":
                kind = "solver_library"
            else:
                kind = "review_modules"
            begin = thread_time_ns()
            value = original_digest(path)
            elapsed = thread_time_ns() - begin
            row = per_module[index].setdefault(kind, {"calls": 0, "cpu_ns": 0})
            row["calls"] += 1
            row["cpu_ns"] += elapsed
            return value

        with (
            patch.object(compiler_verify, "_verify", verify),
            patch.object(review, "_file_digest", digest),
            timed(z3.Solver, "check", "solver_check"),
            timed(compiler_verify, "tools", "inventory"),
            timed(compiler_verify, "check", "analysis_including_replay"),
            timed(review, "compile_snapshot", "graph_including_identity"),
            timed(regression, "run", "interpreter_process"),
        ):
            begin = now()
            code, wire = compiler_batch.verify_batch(compiler, list(sources), None)
            costs["worker_after_imports"] = now() - begin
        if code != 3 or wire != expected or receipt_path.read_bytes() != expected:
            raise ValueError("profiled worker disagrees with batch receipt")
        if not counts["solver_check"] or not counts["interpreter_process"]:
            raise ValueError("missing proof or counterexample phase")
        if index != len(sources) or any(row.get("solver_library", {}).get("calls") != n
                                        for row, n in zip(per_module, [2] * index + [1])):
            raise ValueError("solver library inventory coverage changed")
        return {"elapsed_ns": dict(costs), "calls": dict(counts),
                "module_digests": per_module[:-1], "final_digests": per_module[-1],
                "receipt": review.digest(wire), "exact_cli_match": True}


if __name__ == "__main__":
    print(json.dumps(profile(*map(Path, sys.argv[1:])), sort_keys=True))
