"""Re-run the same presence rule at both graph scopes and in kodoc."""

import argparse
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile

sys.path.insert(0, str(Path(__file__).resolve().parent))
import run as base  # noqa: E402

ROOT = "app.main"
CASES = (*base.CASES, "cycle")


def sources(case):
    if case != "cycle":
        return base.sources(case)
    ko, spx = base.sources("identity")
    return (
        ko.replace(
            b"    fn main()",
            b"""    fn ping(n: Int) -> Int {
        if n == 0 { return 0 }
        return pong(n - 1)
    }
    fn pong(n: Int) -> Int ensures { result == 0 } {
        if n == 0 { return 0 }
        return ping(n - 1)
    }
    fn main()""",
        ),
        spx.replace(
            b'@id("app.main")',
            b"""@id("coverage.ping")
fn ping(n: i64) -> i64 { if n == 0 { 0 } else { pong(n - 1) } }
@id("coverage.pong")
fn pong(n: i64) -> i64 ensures result == 0 { if n == 0 { 0 } else { ping(n - 1) } }
@id("app.main")""",
        ),
    )


def validate(case, scope, status, wire):
    doc = json.loads(wire)
    spare = {"unrelated": ["spare"], "cycle": ["ping", "pong"]}.get(case, [])
    missing = {"missing": ["identity"], "unrelated": ["spare"], "cycle": ["ping"]}.get(
        case, []
    )
    if scope == "kodo":
        base.require(
            status == int(bool(missing))
            and doc["policy"]["passed"] is (not missing)
            and [r["function"] for r in doc["policy"]["violations"]] == missing
            and sorted(r["name"] for r in doc["report"]["functions"])
            == sorted(["identity", "main", *spare]),
            f"{case} module audit drift",
        )
        return missing
    base.require(scope in ("module", "reachable"), "invalid audit scope")
    module = scope == "module"
    expected = (
        "semaprax.module-contract-coverage.v1"
        if module
        else "semaprax.contract-coverage.v1"
    )
    base.require(
        doc["schema"] == expected and doc["authority"] == "none", "wrong audit scope"
    )
    if not module and spare:
        spare = missing = []
    want = ["coverage." + x for x in missing]
    now = doc["current"]
    base.require(
        status == (3 if want else 0)
        and doc["policy"] == "any"
        and doc["root"] == ROOT
        and now["violations"] == want
        and now["reachable"] == 2
        and now["covered"] == 2 + len(spare) - len(want)
        and sorted(now["functions"])
        == sorted([ROOT, "coverage.identity", *["coverage." + x for x in spare]]),
        f"{case} {scope} decision drift",
    )
    if module:
        base.require(
            now["complete"] is True and now["total"] == len(now["functions"]),
            "partial inventory",
        )
        for key in spare:
            row = now["functions"]["coverage." + key]
            base.require(
                row["path"] is None
                and row["reachable"] is False
                and row["cyclic"] is (case == "cycle"),
                "fabricated reachability",
            )
            if case == "cycle":
                base.require(
                    row["component"] == "coverage.ping", "missing mutual recursion"
                )
            else:
                base.require(row["literal_body"]["value"] == "7", "literal observation")
    return want


def compare(compiler, kodoc, z3_library):
    tools = dict(
        compiler=compiler,
        kodoc=kodoc,
        z3=z3_library,
        policy=base.POLICY,
        review=base.POLICY.with_name("review.py"),
    )
    base.require(
        all(p.is_absolute() and p.is_file() for p in tools.values()),
        "absolute tools required",
    )

    def identify():
        return {k: base.file_sha(p) for k, p in tools.items()}

    digests = identify()
    counter = base.TokenCounter()
    pins = [counter.identity(t) for t in base.PINNED_TOKENIZERS]
    base.require(
        all(t["package_version"] == "0.12.0" for t in pins), "tokenizer version"
    )
    rows = []
    with tempfile.TemporaryDirectory() as work:
        root = Path(work)

        def invoke(cmd, foreign=False):
            env = dict(LC_ALL="C", TMPDIR=work, HOME=work, PATH=os.defpath)
            if foreign:
                env[
                    "DYLD_LIBRARY_PATH"
                    if sys.platform == "darwin"
                    else "LD_LIBRARY_PATH"
                ] = str(z3_library.parent)
            out = subprocess.run(
                cmd,
                cwd=root,
                env=env,
                stdin=subprocess.DEVNULL,
                capture_output=True,
                timeout=90,
            )
            base.require(
                not out.stderr and 0 < len(out.stdout) <= 1048576,
                f"unexpected response for {case} {scope}, exit {out.returncode}",
            )
            return out.returncode, out.stdout

        for case in CASES:
            ko, spx = sources(case)
            (root / "probe.ko").write_bytes(ko)
            (root / "probe.spx").write_bytes(spx)
            decisions = {}
            for scope in ("kodo", "reachable", "module"):
                foreign = scope == "kodo"
                cmd = (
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
                    if foreign
                    else [
                        sys.executable,
                        "-I",
                        "-B",
                        base.POLICY,
                        "probe.spx",
                        "--root",
                        ROOT,
                        "--compiler",
                        compiler,
                        "--require",
                        "any",
                    ]
                )
                if scope == "module":
                    cmd.append("--module")
                status, wire = invoke(cmd, foreign)
                missing = validate(case, scope, status, wire)
                rec = dict(
                    exit=status, violations=missing, full=base.cost(counter, wire)
                )
                if not foreign:
                    doc = json.loads(wire)
                    base.require(
                        doc["compiler"] == digests["compiler"]
                        and doc["current"]["source"] == base.sha(spx),
                        "source drift",
                    )
                    (root / "prior.json").write_bytes(wire)
                    code, compact = invoke(
                        [*cmd, "--verify", "prior.json", "--max-bytes", "512"]
                    )
                    summary = json.loads(compact)
                    base.require(
                        code == status
                        and len(compact) <= 512
                        and summary["receipt"] == base.sha(wire)
                        and summary["violations"] == len(missing)
                        and summary["omitted"] == 0,
                        "brief drift",
                    )
                    if scope == "module":
                        base.require(
                            summary["scope"] == "module"
                            and summary["complete"] is True
                            and [item[0] for item in summary["findings"]] == missing,
                            "lost module finding",
                        )
                        rec.update(
                            total=summary["total"],
                            reachable=summary["reachable"],
                            cycles=[
                                c["members"]
                                for c in doc["current"]["components"]
                                if c["cyclic"]
                            ],
                        )
                    rec["brief"] = base.cost(counter, compact)
                decisions[scope] = rec
            base.require(
                (root / "probe.spx").read_bytes() == spx
                and (root / "probe.ko").read_bytes() == ko,
                "fixture drift",
            )
            rows.append(
                dict(
                    case=case,
                    kodo=base.sha(ko),
                    semaprax=base.sha(spx),
                    decisions=decisions,
                )
            )
    base.require(identify() == digests, "artifact drift")
    return dict(
        schema="semaprax.kodo-module-presence.v1",
        upstream=base.PIN,
        tools=digests,
        tokenizers=pins,
        cases=rows,
    )


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("compiler", "kodoc", "z3-library"):
        parser.add_argument("--" + name, type=Path, required=True)
    print(json.dumps(compare(**vars(parser.parse_args())), sort_keys=True, indent=2))
