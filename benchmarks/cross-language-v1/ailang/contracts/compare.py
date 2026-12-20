"""Reproduce the difference between verifying an individual implementation and preserving a client contract."""

import argparse
import json
import os
from pathlib import Path
import shutil
import sys
import tempfile

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parents[3] / "scripts/graph_review"))
sys.path.insert(0, str(HERE.parent / "diagnostics"))
import contract_order as order  # noqa: E402
import regression  # noqa: E402
import review  # noqa: E402
from measure import invoke, decode, require  # noqa: E402

TARGET = "rates.rate"


def sources(new, argument):
    low, value = (1, 0) if new else (0, 1)
    ail = f"""module rates
export pure func rate(x: int) -> int
requires {{ x >= {low} && x <= 10 }}
ensures {{ result >= {value} && result <= 10 }}
{{ {value} }}
export func main() -> int ! {{}} {{ rate({argument}) }}
""".encode()
    spx = f"""module rates;

@id("rates.rate")
fn rate(x: i64) -> i64
    requires x >= {low} && x <= 10
    ensures result >= {value} && result <= 10
{{
    {value}
}}

@id("app.main")
fn main() -> i64
{{
    rate({argument})
}}
""".encode()
    return ail, spx


def strict(code, raw, err, rejected):
    data = decode(raw)
    require(
        not err
        and code == int(rejected)
        and data["file"] == "rates.ail"
        and data["check"] == dict(passed=True, error_count=0, errors=[]),
        "check result",
    )
    v = data["verify"]
    require(
        v["available"] is True
        and v["outcome"] == ("counterexample" if rejected else "verified")
        and v["obligations"] == 1 + int(rejected)
        and v["verified"] == 1
        and v["counterexample"] == int(rejected)
        and v["skipped"] == v["errors"] == v["inconclusive"] == 0
        and len(v["results"]) == v["obligations"]
        and v["numeric_model"]["int_sort"] == "Int",
        "unexpected obligation coverage",
    )
    facts = []
    for row in v["results"]:
        facts.append({k: value for k, value in row.items() if k != "duration"})
    require(
        sorted((r["function"], r["status"]) for r in facts)
        == ([("main", "counterexample")] if rejected else []) + [("rate", "verified")],
        "unexpected verification result",
    )
    if rejected:
        failure = next(r for r in facts if r["function"] == "main")
        require(
            failure["reason_code"] == "requires_violation"
            and failure["requires_callees"] == ["rate"],
            "unexpected client failure",
        )
    return dict(
        exit=code, outcome=v["outcome"], results=facts, numeric_model=v["numeric_model"]
    )


def observe(compiler, ailang, scratch):
    require(scratch.is_absolute() and scratch.is_dir(), "absolute scratch required")
    z3 = shutil.which("z3")
    require(z3 is not None, "provide z3 on PATH")

    def tools():
        return {
            key: regression.file_digest(p)
            for key, p in (
                ("ailang", ailang),
                ("compiler", compiler),
                ("z3", Path(z3).resolve()),
                ("script", Path(__file__).resolve()),
                ("interpreter_validator", Path(regression.__file__)),
                ("runner", HERE.parent / "diagnostics/measure.py"),
            )
        }

    pins = tools()
    observations = []
    with tempfile.TemporaryDirectory(dir=scratch) as root:
        work = Path(root)
        env = {
            "HOME": root,
            "TMPDIR": root,
            "PATH": os.environ["PATH"],
            "GOMAXPROCS": "1",
            "GOMEMLIMIT": "384MiB",
            "LC_ALL": "C",
        }
        code, version, err = invoke([ailang, "--version"], work, env)
        require(
            code == 0
            and not err
            and version.startswith(b"AILANG v1.1.0\n")
            and b"154bc3aa5df701f331cfe7da7e44038e5060b26a" in version,
            "unexpected release",
        )
        paths = [work / "before.spx", work / "after.spx"]
        for index, path in enumerate(paths):
            path.write_bytes(sources(index, 1)[1])
        doc = order.generate(compiler, *paths, TARGET)
        require(
            doc["status"] == "breaking"
            and doc["witnesses"]
            == {
                "removed_input": {"args": [0]},
                "added_result": {"args": [1], "result": 0},
            },
            "unexpected contract delta",
        )
        controls = {}
        for name, a, b in (("unchanged", 0, 0), ("reverse", 1, 0)):
            control = order.generate(compiler, paths[a], paths[b], TARGET)
            require(control["status"] == "compatible", "unexpected control verdict")
            controls[name] = json.loads(order.render(control, True)[0])
        for new in (False, True):
            for arg in (1, 0):
                ail, spx = sources(new, arg)
                (work / "rates.ail").write_bytes(ail)
                (work / "probe.spx").write_bytes(spx)
                rejected = new and arg == 0
                verify = strict(
                    *invoke([ailang, "ai-check", "--strict", "rates.ail"], work, env),
                    rejected,
                )
                code, out, err = invoke(
                    [
                        ailang,
                        "run",
                        "--entry",
                        "main",
                        "--verify-contracts",
                        "rates.ail",
                    ],
                    work,
                    env,
                )
                expected = "0" if new else "1"
                require(
                    (
                        code == 1
                        and not out
                        and b"contract violation: requires failed in rate" in err
                    )
                    if rejected
                    else (code == 0 and not err and out == (expected + "\n").encode()),
                    "wrong AILANG outcome",
                )
                info, node = regression.checked(
                    compiler, spx, "app.main", pins["compiler"]
                )
                actual = regression.evaluate(compiler, work, spx, info, node, [])
                result = actual["outcome"]
                require(
                    (
                        result["kind"] == "failed"
                        and result["status"]["domain_id"] == "semaprax.contract.v1"
                        and result["status"]["code"] == 1
                    )
                    if rejected
                    else result
                    == {"kind": "returned", "type": "i64", "value": expected},
                    "wrong SEMAPRAX outcome",
                )
                require((work / "rates.ail").read_bytes() == ail, "source drift")
                observations.append(
                    dict(
                        revision="after" if new else "before",
                        input=arg,
                        ailang=dict(
                            source=review.digest(ail),
                            strict=verify,
                            exit=code,
                            stdout=out.decode(),
                            stderr=err.decode(),
                        ),
                        semaprax=dict(source_digest=review.digest(spx), **actual),
                    )
                )
        require(
            tools() == pins
            and all(
                path.read_bytes() == sources(i, 1)[1] for i, path in enumerate(paths)
            ),
            "input or tool drift",
        )
    return dict(
        schema="semaprax.ailang-contract-change.v1",
        tools=pins,
        version=version.decode(),
        observations=observations,
        comparison=doc,
        controls=controls,
    )


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    for name in ("compiler", "ailang", "scratch"):
        parser.add_argument("--" + name, type=Path, required=True)
    args = parser.parse_args()
    print(
        json.dumps(
            observe(args.compiler, args.ailang, args.scratch), sort_keys=True, indent=2
        )
    )
