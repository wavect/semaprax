"""Replay the retained-output and later-validation allocator windows on ShiftSim."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import subprocess
import sys

sys.dont_write_bytecode = True
from replay import HERE, REVISION, driver, mapped, run, stage_image

MODES = ("ordinary", "m6")
ARMS = ("baseline", "system", "relocate", "system-repeat", "relocate-repeat")
PHASES = ("retain", "finalize", "validate")
BUNDLE_SHA256 = "d410346aafe0785edbc2a80d13ed6cb0af39ec94d9ab39f9fec16b0f42a6303e"


def observations(work, receipt):
    expected = receipt["observations"]
    candidate = "COMPLETE CANDIDATE " + " ".join(expected["candidate_project_and_workspace"])
    observed = {}
    complete_bundle = None
    for mode in MODES:
        attempts = [row for row in expected["retained128"][mode]["derive_and_verify"]
                    if row.startswith("ATTEMPT ")]
        for arm in ARMS:
            name = f"{mode}-{arm}"
            lines = (work / f"{name}.log").read_text().splitlines()
            assert lines.count("REACHED PROJECT CALLBACK") == 1, name
            assert lines.count(candidate) == 1 and lines[-1] == "OUTCOME Ok(())", name
            bundle = (work / name / "verified-bundle.json").read_bytes()
            if complete_bundle is None:
                complete_bundle = bundle
            assert bundle == complete_bundle, name
            boundaries = (("derive", "ENTER DERIVATION", candidate),
                          ("verify", "ENTER VERIFICATION", "OUTCOME Ok(())"))
            phases = {}
            for label, start, end in boundaries:
                segment = lines[lines.index(start) + 1:lines.index(end)]
                assert [line for line in segment if line.startswith("ATTEMPT ")] == attempts
                ledger = [line for line in segment if line.startswith("DEBIT ")]
                assert ledger[-1].endswith(" overflow=false"), (name, label)
                rows = {}
                for line in (line for line in segment if line.startswith("PEAK ")):
                    _, phase, route, *values = line.split()
                    assert route == ("compact=true" if mode == "m6" else "compact=false")
                    assert phase not in rows
                    row = dict((key, int(value)) for key, value in (field.split("=") for field in values))
                    assert row["modules"] == 16
                    assert row["entry"] + row["requested"] == row["exit"] + row["released"]
                    assert row["peak"] >= max(row["entry"], row["exit"])
                    assert row["above_entry"] == row["peak"] - row["entry"]
                    rows[phase] = row
                if arm == "baseline":
                    assert not rows, (name, label)
                else:
                    assert tuple(rows) == PHASES, (name, label)
                    retain, finalize, validate = rows.values()
                    assert retain["exit"] == finalize["entry"]
                    assert finalize["exit"] == validate["entry"]
                    assert retain["end"] == finalize["start"] == (16 if mode == "m6" else 0)
                    assert finalize["end"] == validate["start"] == validate["end"] == 16
                    assert validate["above_entry"] > 0 and validate["requested"] > 0
                phases[label] = {"windows": rows, "ledger": ledger}
            if arm != "baseline":
                for label in phases:
                    assert phases[label]["ledger"] == observed[f"{mode}-baseline"][label]["ledger"]
            observed[name] = phases
    assert complete_bundle is not None
    digest = hashlib.sha256(complete_bundle).hexdigest()
    assert digest == BUNDLE_SHA256, digest
    return {"bundle_bytes": len(complete_bundle), "bundle_sha256": digest, "runs": observed}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("source", type=Path, help="clean checkout of the pinned source revision")
    parser.add_argument("debug", type=Path, help="matching external Cargo debug directory")
    parser.add_argument("work", type=Path, help="fresh external scratch directory")
    parser.add_argument("--prepare-only", action="store_true")
    args = parser.parse_args()
    root, debug, work = map(Path.resolve, (args.source, args.debug, args.work))
    if subprocess.check_output(["git", "rev-parse", "HEAD"], cwd=root, text=True).strip() != REVISION:
        parser.error("supply the pinned checkout at " + REVISION)
    run(["git", "diff", "--quiet", REVISION, "--"], root, os.environ)
    work.mkdir(parents=True, exist_ok=False)
    receipt = json.loads((HERE / "receipt.json").read_text())
    for path, digest in receipt["fixture_owners"].items():
        assert hashlib.sha256((root / path).read_bytes()).hexdigest() == digest, path
    stage, binary = work / "stage", work / "peak"
    sources = stage_image(root, stage, "retained128", driver(root))
    assert sources == receipt["patched_sources"]["retained128"]
    run(["git", "apply", "--no-index", "--whitespace=nowarn",
         HERE / "retained-validation-peak.patch"], stage, os.environ)
    tmp = work / "tmp"
    tmp.mkdir()
    if args.prepare_only:
        return
    config = json.loads((HERE / "compiler.json").read_text())
    substitutions = {"@NAME@": "semaprax_retained903_peak", "@STAGE@": stage, "@BIN@": binary,
                     "@TMP@": tmp, "@ROOT@": root, "@DEBUG@": debug}
    env = os.environ.copy()
    for key in ("FORCE6", "PEAK903", "RELOCATE903", "TARGET903", "ORDER903"):
        env.pop(key, None)
    env.update({key: mapped(value, substitutions) for key, value in config["env"].items()})
    run([mapped(arg, substitutions) for arg in config["args"]], root, env, work / "build.log")
    for mode in MODES:
        for arm in ARMS:
            name = f"{mode}-{arm}"
            arm_env = env.copy()
            if mode == "m6":
                arm_env["FORCE6"] = "1"
            if arm != "baseline":
                arm_env["PEAK903"] = "1"
            if arm.startswith("relocate"):
                arm_env["RELOCATE903"] = "1"
            run([binary, "shift", work / name], root, arm_env, work / f"{name}.log")
    result = observations(work, receipt)
    (work / "validation-peak.json").write_text(json.dumps(result, indent=2) + "\n")
    print(f"Whole verified bundle SHA-256: {result['bundle_sha256']}")


if __name__ == "__main__":
    main()
