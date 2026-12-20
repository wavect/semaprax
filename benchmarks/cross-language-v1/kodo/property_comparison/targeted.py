"""Recheck matched properties with explicit ranges and bounded products."""

import argparse
import json
import os
from pathlib import Path
import re
import sys
import tempfile

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
from run import (  # noqa: E402
    compare,
    digest,
    file_digest,
    invoke,
    process_env,
    require,
    source_digest,
)

SCHEMA = "semaprax.targeted-property-comparison.v1"
PAIR = b"""module probe;
@id("probe.target") fn target(a: i64, b: i64) -> i64
    requires a == b requires a > 5 ensures result == 0 { a }
@id("app.main") fn main() -> i64 { 0 }
"""
BOOL = b"""module probe;
@id("probe.target") fn target(a: bool, b: bool) -> bool
    ensures result == true { a || !a || b }
@id("app.main") fn main() -> i64 { 0 }
"""


def parse_report(
    result, source, stable_id, *, mode, ranges, coupled, cases, seed, expected_exit
):
    require(
        result.returncode == expected_exit
        and not result.stderr
        and result.stdout.endswith(b"\n"),
        "targeted process outcome",
    )

    def unique(pairs):
        output = {}
        for key, value in pairs:
            require(key not in output, "duplicate report key")
            output[key] = value
        return output

    try:
        report = json.loads(result.stdout, object_pairs_hook=unique)
    except (UnicodeDecodeError, json.JSONDecodeError) as error:
        raise ValueError("invalid targeted report") from error
    require(
        type(report) is dict
        and report.get("schema") == "semaprax.property-witness-targeted.v1"
        and report.get("authority") == "none",
        "report identity",
    )
    require(
        report.get("stable_id") == stable_id
        and report.get("source_sha256") == source_digest(source),
        "source identity",
    )
    require(
        report.get("mode") == mode
        and report.get("ranges") == ranges
        and report.get("coupled") is coupled
        and report.get("seed") == str(seed),
        "targeting identity",
    )
    require(
        type(report.get("max_cases")) is int
        and report["max_cases"] == cases
        and type(report.get("max_probes")) is int
        and report["max_probes"] == 256,
        "budget identity",
    )
    require(
        type(report.get("revision")) is str
        and re.fullmatch(r"sha256:[0-9a-f]{64}", report["revision"])
        and type(report.get("steps")) is int,
        "revision identity",
    )
    obs = report.get("observation")
    require(
        type(obs) is dict
        and obs.get("outcome")
        == ("counterexample" if expected_exit == 3 else "no_counterexample_observed"),
        "observation status",
    )
    return report


def execute(
    witness,
    root,
    source,
    stable_id,
    flags,
    expected_exit,
    *,
    mode,
    ranges,
    coupled=False,
    cases=16,
    seed=42,
):
    path = root / "source.spx"
    path.write_bytes(source)
    env = {"PATH": os.defpath, "LC_ALL": "C", "HOME": str(root), "TMPDIR": str(root)}
    cmd = [
        str(witness),
        path.name,
        stable_id,
        "--seed",
        str(seed),
        "--max-cases",
        str(cases),
        "--max-probes",
        "256",
        *flags,
        "--strict",
    ]
    first = invoke(cmd, root, env)
    report = parse_report(
        first,
        source,
        stable_id,
        mode=mode,
        ranges=ranges,
        coupled=coupled,
        cases=cases,
        seed=seed,
        expected_exit=expected_exit,
    )
    receipt = root / "targeted.json"
    receipt.write_bytes(first.stdout)
    again = invoke([*cmd, "--verify", receipt.name], root, env)
    require(
        (again.returncode, again.stdout, again.stderr)
        == (first.returncode, first.stdout, first.stderr),
        "targeted replay drift",
    )
    altered = bytearray(first.stdout)
    altered[0] ^= 1
    receipt.write_bytes(altered)
    stale = invoke([*cmd, "--verify", receipt.name], root, env)
    require(stale.returncode == 1 and not stale.stdout, "changed receipt accepted")
    require(path.read_bytes() == source, "source modified")
    return report, first.stdout


def compare_targeted(kodoc, runtime, z3, witness, root):
    for path in (kodoc, runtime, z3, witness):
        require(path.is_absolute() and path.is_file(), "absolute artifacts required")
    require(
        root.is_absolute() and root.is_dir() and not any(root.iterdir()),
        "fresh root required",
    )
    tools = {"kodoc": kodoc, "runtime": runtime, "z3": z3, "witness": witness}
    before = {key: file_digest(path) for key, path in tools.items()}
    baseline_root = root / "baseline"
    baseline_root.mkdir()
    baseline = compare(kodoc, runtime, z3, witness, baseline_root)
    require(
        [row["case"] for row in baseline["cases"]] == ["broken", "valid"],
        "baseline inventory",
    )
    require(
        [row["kodo"]["observation"]["outcome"] for row in baseline["cases"]]
        == ["counterexample", "no_counterexample_observed"],
        "Kodo outcomes",
    )
    require(
        [row["semaprax"]["observation"]["outcome"] for row in baseline["cases"]]
        == ["counterexample", "no_counterexample_observed"],
        "baseline outcomes",
    )
    work = root / "targeted"
    work.mkdir()
    rows = []
    for prior in baseline["cases"]:
        name = prior["case"]
        source = (HERE / (name + ".spx")).read_bytes()
        require(
            prior["semaprax_source"] == digest(source)
            and prior["kodo_source"] == digest((HERE / (name + ".ko")).read_bytes()),
            "paired fixture drift",
        )
        report, wire = execute(
            witness,
            work,
            source,
            "probe.identity",
            ["--range", "x=0..1000"],
            3 if name == "broken" else 0,
            mode="range",
            ranges=[{"parameter": "x", "min": "0", "max": "1000"}],
        )
        if name == "broken":
            require(
                report["observation"]["reduced"]["arguments"]
                == [{"name": "x", "value": "101"}]
                and report["observation"]["reduced"]["result"] == "100",
                "wrong reduced value",
            )
        else:
            obs = report["observation"]
            require(
                obs["passed"] == 16 and obs["runtime"] == 0 and obs["ensures"] == 1,
                "sampled status",
            )
        rows.append(
            {
                "case": name,
                "kodo_source": prior["kodo_source"],
                "kodo": prior["kodo"],
                "exit": 3 if name == "broken" else 0,
                "source": digest(source),
                "report": digest(wire),
                "observation": report["observation"],
            }
        )
    env = process_env(work, runtime, z3)
    for bad in ("x=1001..0", "missing=0..1", "x=1..", "x=0..1..2"):
        refusal = invoke(
            [str(witness), "source.spx", "probe.identity", "--range", bad, "--strict"],
            work,
            env,
        )
        require(
            refusal.returncode == 2 and not refusal.stdout, "invalid range accepted"
        )
    # A legitimate full report is not reusable under different bounds.
    source = (HERE / "valid.spx").read_bytes()
    report, wire = execute(
        witness,
        work,
        source,
        "probe.identity",
        ["--range", "x=0..1000"],
        0,
        mode="range",
        ranges=[{"parameter": "x", "min": "0", "max": "1000"}],
    )
    (work / "targeted.json").write_bytes(wire)
    wrong = invoke(
        [
            str(witness),
            "source.spx",
            "probe.identity",
            "--seed",
            "42",
            "--max-cases",
            "16",
            "--max-probes",
            "256",
            "--range",
            "x=0..999",
            "--strict",
            "--verify",
            "targeted.json",
        ],
        work,
        env,
    )
    require(wrong.returncode == 1 and not wrong.stdout, "wrong bounds receipt accepted")
    domains = [{"parameter": n, "min": "6", "max": "10"} for n in ("a", "b")]
    plain, plain_wire = execute(
        witness,
        work,
        PAIR,
        "probe.target",
        ["--product", "--range", "a=6..10", "--range", "b=6..10"],
        3,
        mode="product",
        ranges=domains,
        cases=25,
        seed=1,
    )
    coupled, coupled_wire = execute(
        witness,
        work,
        PAIR,
        "probe.target",
        ["--product", "--coupled", "--range", "a=6..10", "--range", "b=6..10"],
        3,
        mode="product",
        ranges=domains,
        coupled=True,
        cases=25,
        seed=1,
    )
    for value, expected in ((plain, ["10", "10"]), (coupled, ["6", "6"])):
        require(
            value["total"] == "25"
            and value["attempted"] == 1
            and value["truncated"] is True,
            "product accounting",
        )
        require(
            [a["value"] for a in value["observation"]["reduced"]["arguments"]]
            == expected,
            "coupled reduction",
        )
    boolean, bool_wire = execute(
        witness,
        work,
        BOOL,
        "probe.target",
        ["--product"],
        4,
        mode="product",
        ranges=[],
        cases=3,
        seed=1,
    )
    require(
        boolean["total"] == "4"
        and boolean["attempted"] == 3
        and boolean["truncated"] is True
        and boolean["observation"]["passed"] == 3,
        "truncation status",
    )
    require(
        before == {key: file_digest(path) for key, path in tools.items()},
        "artifact drift",
    )
    return {
        "schema": SCHEMA,
        "artifacts": before,
        "range": baseline["kodo_range"],
        "seed": baseline["seed"],
        "case_limit": baseline["cases_per_language"],
        "baseline_sha256": digest(
            json.dumps(baseline, sort_keys=True, separators=(",", ":")).encode()
        ),
        "cases": rows,
        "wrong_bounds_exit": wrong.returncode,
        "invalid_ranges": 4,
        "product": {
            "source": digest(PAIR),
            "plain_report": digest(plain_wire),
            "coupled_report": digest(coupled_wire),
            "plain_reduced": plain["observation"]["reduced"],
            "coupled_reduced": coupled["observation"]["reduced"],
        },
        "bool_truncated": {
            "source": digest(BOOL),
            "report": digest(bool_wire),
            "exit": 4,
            "attempted": boolean["attempted"],
            "total": boolean["total"],
        },
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("kodoc", "runtime", "z3-library", "witness"):
        parser.add_argument("--" + name, type=Path, required=True)
    args = parser.parse_args()
    with tempfile.TemporaryDirectory() as work:
        result = compare_targeted(
            args.kodoc,
            args.runtime,
            args.z3_library,
            args.witness,
            Path(work).resolve(),
        )
    print(json.dumps(result, sort_keys=True, indent=2))


if __name__ == "__main__":
    main()
