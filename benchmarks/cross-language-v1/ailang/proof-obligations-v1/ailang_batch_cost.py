#!/usr/bin/env python3
"""Measure fresh AILANG verification and separately its witness replay controls.

Each repetition verifies all 34 original programs once. Replay time includes
all subprocesses the existing witness helper requests: checked witness,
unchecked result, neighbor and caller-guarantee controls when applicable.
No AILANG batch interface or solver-only timing is implied. Unsupported models
remain not_replayed; no control is silently counted as a proof.
"""
import argparse
from collections import Counter
import importlib.util
import json
import os
from pathlib import Path
import shutil
import statistics
import sys
from types import SimpleNamespace

HERE = Path(__file__).resolve().parent
spec = importlib.util.spec_from_file_location("ailang_matrix", HERE / "matrix.py")
matrix = importlib.util.module_from_spec(spec)
sys.modules[spec.name] = matrix
spec.loader.exec_module(matrix)
compare, witness, session = matrix.compare, matrix.witness, matrix.session


def require(ok, message):
    if not ok:
        raise ValueError(message)


def main():
    p = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    p.add_argument("--ailang", required=True, type=Path)
    p.add_argument("--ailang-wrapper", type=Path, help="absolute Bash sandbox launcher")
    p.add_argument("--scratch", required=True, type=Path)
    p.add_argument("--repetitions", type=int, default=3)
    p.add_argument("--timeout", type=int, default=60)
    args = p.parse_args()
    if not 1 <= args.repetitions <= 20 or not 1 <= args.timeout <= 300:
        p.error("repetitions must be 1..20 and timeout must be 1..300 seconds")
    if sys.platform not in ("darwin", "linux"):
        p.error("measurement requires a wait4 host")
    paths = [args.ailang] + ([args.ailang_wrapper] if args.ailang_wrapper else [])
    if not all(path.is_absolute() and path.is_file() for path in paths):
        p.error("tool and wrapper paths must be absolute existing files")
    if not args.scratch.is_absolute() or not args.scratch.is_dir() or any(args.scratch.iterdir()):
        p.error("scratch must be an absolute empty directory")
    root = args.scratch.resolve()
    os.environ["TMPDIR"] = str(root)
    z3 = shutil.which("z3")
    if not z3:
        p.error("z3 must be on PATH")
    z3 = Path(z3).resolve()
    launch = ["/bin/bash", str(args.ailang_wrapper)] if args.ailang_wrapper else []
    pins = {"ailang": args.ailang, "path_z3": z3, "driver": Path(__file__),
            "matrix": HERE / "matrix.py", "cases": HERE / "matrix_cases.py",
            "witness": HERE / "witness.py", "compare": HERE / "compare.py",
            "meter": compare.SESSION}
    if args.ailang_wrapper:
        pins["wrapper"] = args.ailang_wrapper
    identities = {name: compare.sha(path) for name, path in pins.items()}
    versions = {}
    for name, command in (("ailang", [*launch, str(args.ailang), "--version"]),
                          ("path_z3", [str(z3), "-version"])):
        run = compare.invoke(command, args.timeout)
        require(run.get("exit") == 0 and not run["stderr"], name + " version unavailable")
        versions[name] = run["stdout"].decode().strip()
    require(versions["ailang"].startswith("AILANG v1.10.0"), "AILANG v1.10.0 required")
    square = compare.sources()
    cases = matrix.matrix_cases.build(compare.AILANG, compare.VERIFY.parent, square)
    require(len(cases) == 34 and sum(len(case.targets) for case in cases) == 52,
            "matrix inventory changed")
    runner = matrix.Runner(SimpleNamespace(scratch=root, timeout=args.timeout,
                                           ailang=args.ailang), launch, None)
    results = []
    for repetition in range(args.repetitions):
        samples, categories, contradictions = [], Counter(), []
        for case in cases:
            _, path = runner.paths(case)
            path.write_bytes(case.ail)
            verification = runner.verify_ail(path)
            rows, models = matrix.ail_rows(case, verification, path, root)
            require(path.read_bytes() == case.ail, "source changed during verification")
            replay_runs = []

            def execute(probe, checked):
                run = runner.execute_ail(probe, checked)
                replay_runs.append(compare.public(run))
                return run

            for name, model in models.items():
                if case.name == "records.false":
                    replay = witness.replay_square(execute, case.ail, square["exact"][1], model, path)
                else:
                    replay = witness.replay_scalar(execute, case.ail, name, model, path)
                rows[name]["runtime_replay"] = replay
                if replay["status"] == "confirmed":
                    rows[name]["category"] = "refuted_replayed"
            contradictions.extend(case.name + ": " + problem for problem in matrix.contradictions(case, rows))
            categories.update(row["category"] for row in rows.values())
            samples.append({"case": case.name, "source": session.digest(case.ail),
                            "functions": rows, "verification": compare.public(verification),
                            "replay_processes": replay_runs})
        require(sum(categories.values()) == 52, "function coverage mismatch")
        require(not contradictions, "contradiction: " + "; ".join(contradictions))
        verified = [s["verification"].get("wall_ns") for s in samples]
        replayed = [r.get("wall_ns") for s in samples for r in s["replay_processes"]]
        results.append({"repetition": repetition + 1, "categories": dict(sorted(categories.items())),
                        "verification_wall_ns": sum(x for x in verified if x is not None),
                        "verification_unmeasured": sum(x is None for x in verified),
                        "replay_wall_ns": sum(x for x in replayed if x is not None),
                        "replay_unmeasured": sum(x is None for x in replayed),
                        "replay_process_count": len(replayed), "cases": samples})
    require({name: compare.sha(path) for name, path in pins.items()} == identities, "tool changed")
    print(json.dumps({"schema": "semaprax.ailang-witness-cost.v1", "authority": "none",
                      "tools": identities, "versions": versions, "matrix_cases": 34,
                      "obligations": 52, "repetitions": args.repetitions,
                      "scope": "verification and replay are fresh processes; replay includes applicable checked, unchecked, neighbor and caller controls; z3 on PATH is not proof of the loaded solver",
                      "median_verification_wall_ns": (statistics.median(x["verification_wall_ns"] for x in results)
                          if all(not x["verification_unmeasured"] for x in results) else None),
                      "median_with_replay_wall_ns": (statistics.median(x["verification_wall_ns"] + x["replay_wall_ns"] for x in results)
                          if all(not x["verification_unmeasured"] and not x["replay_unmeasured"] for x in results) else None),
                      "samples": results}, sort_keys=True, indent=2))


if __name__ == "__main__":
    try:
        main()
    except (OSError, ValueError, KeyError, TypeError) as error:
        print("measurement refused: " + str(error), file=sys.stderr)
        sys.exit(2)
