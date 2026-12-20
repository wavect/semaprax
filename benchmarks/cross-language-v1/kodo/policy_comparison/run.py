"""Measure checked contract policy decisions on small paired programs."""

import argparse
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent))
from measure_source import PINNED_TOKENIZERS, TokenCounter, cost  # noqa: E402
from verify import PIN, file_sha, require, sha  # noqa: E402

POLICY = HERE.parents[3] / "scripts/graph_review/policy.py"
# Each expected tuple records the global Kodo decision followed by three
# reachable SEMAPRAX policies, in increasing order of demanded coverage.
CASES = {
    "missing": ("", False, (False, False, False, False)),
    "requires": ("requires x >= 0", False, (True, True, False, False)),
    "literal": ("ensures true", False, (True, True, True, False)),
    "identity": ("ensures result == x", False, (True, True, True, True)),
    "unrelated": ("ensures result == x", True, (False, True, True, True)),
}
RULES = ("any", "ensures", "nonliteral-ensures")


def sources(case):
    clause, unrelated, _ = CASES[case]
    ko_clause = ""
    if clause:
        phase, expr = clause.split(" ", 1)
        ko_clause = f" {phase} {{ {expr} }}"
    spare = "    fn spare() -> Int { return 7 }\n" if unrelated else ""
    ko = (
        'module coverage {\n    meta { purpose: "Contract policy comparison", version: "1.0.0" }\n'
        f"    fn identity(x: Int) -> Int{ko_clause} {{ return x }}\n"
        + spare
        + "    fn main() -> Int ensures { result == 0 } { return identity(0) }\n}\n"
    )
    spx = (
        'module coverage;\n@id("coverage.identity")\n'
        f"fn identity(x: i64) -> i64 {clause} {{ x }}\n"
        + ('@id("coverage.spare")\nfn spare() -> i64 { 7 }\n' if unrelated else "")
        + '@id("app.main")\nfn main() -> i64 ensures result == 0 { identity(0) }\n'
    )
    return ko.encode(), spx.encode()


def inspect(case, mode, status, output):
    expected = CASES[case][2]
    doc = json.loads(output)
    if mode == "kodo":
        passed = expected[0]
        require(
            status == (0 if passed else 1) and doc["policy"]["passed"] is passed,
            "audit exit or policy",
        )
        bad = [v["function"] for v in doc["policy"]["violations"]]
        require(
            bad == ({"missing": ["identity"], "unrelated": ["spare"]}.get(case, [])),
            "audit findings",
        )
        names = sorted(f["name"] for f in doc["report"]["functions"])
        require(
            names == ["identity", "main"] + (["spare"] if case == "unrelated" else []),
            "module scope",
        )
    else:
        passed = expected[RULES.index(mode) + 1]
        require(
            status == (0 if passed else 3)
            and doc["schema"] == "semaprax.contract-coverage.v1"
            and doc["policy"] == mode
            and doc["root"] == "app.main",
            "coverage exit or policy",
        )
        now = doc["current"]
        require(
            sorted(now["functions"]) == ["app.main", "coverage.identity"]
            and now["reachable"] == 2,
            "call scope",
        )
        bad = now["violations"]
        require(
            bad == ([] if passed else ["coverage.identity"])
            and now["covered"] == (2 if passed else 1),
            "coverage findings",
        )
    return dict(passed=passed, exit=status, violations=bad)


def measure(compiler, kodoc, z3_library):
    tools = dict(compiler=compiler, kodoc=kodoc, z3_library=z3_library, policy=POLICY)
    require(
        all(p.is_file() and p.is_absolute() for p in tools.values()), "absolute tools"
    )
    for file in ("review", "clauses", "divisors"):
        tools[file] = POLICY.with_name(file + ".py")

    def identities():
        return {key: file_sha(path) for key, path in tools.items()}

    digests = identities()
    counter = TokenCounter()
    pins = [counter.identity(t) for t in PINNED_TOKENIZERS]
    require(all(p["package_version"] == "0.12.0" for p in pins), "tokenizer version")
    records = []
    with tempfile.TemporaryDirectory() as work:
        root = Path(work)
        env = {"LC_ALL": "C", "TMPDIR": work, "HOME": work, "PATH": os.defpath}
        lib = "DYLD_LIBRARY_PATH" if sys.platform == "darwin" else "LD_LIBRARY_PATH"

        def invoke(cmd, environment):
            out = subprocess.run(
                cmd,
                cwd=root,
                env=environment,
                stdin=subprocess.DEVNULL,
                capture_output=True,
                timeout=90,
            )
            require(
                not out.stderr and 0 < len(out.stdout) <= 1048576,
                "missing or unexpected output",
            )
            return out.returncode, out.stdout

        for case in CASES:
            ko, spx = sources(case)
            (root / "probe.ko").write_bytes(ko)
            (root / "probe.spx").write_bytes(spx)
            outcomes = {}
            for mode in ("kodo", *RULES):
                args = (
                    [
                        kodoc,
                        "audit",
                        "probe.ko",
                        "--json",
                        "--contracts",
                        "runtime",
                        "--policy",
                        "contracts=all_present",
                    ]
                    if mode == "kodo"
                    else [
                        sys.executable,
                        "-I",
                        "-B",
                        POLICY,
                        "probe.spx",
                        "--root",
                        "app.main",
                        "--compiler",
                        compiler,
                        "--require",
                        mode,
                    ]
                )
                status, wire = invoke(
                    args, env | {lib: str(z3_library.parent)} if mode == "kodo" else env
                )
                row = inspect(case, mode, status, wire)
                if mode != "kodo":
                    doc = json.loads(wire)
                    require(
                        doc["compiler"] == digests["compiler"]
                        and doc["current"]["source"] == sha(spx),
                        "snapshot drift",
                    )
                    (root / "prior.json").write_bytes(wire)
                    code, compact = invoke(
                        [*args, "--verify", "prior.json", "--max-bytes", "512"], env
                    )
                    summary = json.loads(compact)
                    require(
                        code == status
                        and len(compact) <= 512
                        and summary["receipt"] == sha(wire)
                        and summary["violations"] == len(row["violations"])
                        and summary["omitted"] == 0
                        and [path[-1] for path, _ in summary["findings"]]
                        == row["violations"],
                        "triage diverged from full replay",
                    )
                    row["brief"] = cost(counter, compact)
                outcomes[mode] = {**row, "response": cost(counter, wire)}
            require(
                (root / "probe.ko").read_bytes() == ko
                and (root / "probe.spx").read_bytes() == spx,
                "input drift",
            )
            records.append(
                dict(case=case, kodo=sha(ko), semaprax=sha(spx), outcomes=outcomes)
            )
    require(digests == identities(), "tool drift")
    return dict(
        schema="semaprax.kodo-contract-policy.v1",
        upstream=PIN,
        tools=digests,
        tokenizers=pins,
        cases=records,
    )


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("compiler", "kodoc", "z3-library"):
        parser.add_argument("--" + name, type=Path, required=True)
    print(json.dumps(measure(**vars(parser.parse_args())), sort_keys=True, indent=2))
