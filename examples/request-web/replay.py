"""Reproduce the request proof and Web package in a fresh private directory."""

import argparse
import hashlib
import json
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile

HERE = Path(__file__).resolve().parent
REVIEW = HERE.parents[1] / "scripts" / "graph_review"
SOURCE = HERE / "requests.spx"
ROOT = "requests.step"
MANIFEST = "semaprax.scalar-exports.json"
FILES = (
    "app.wasm",
    "index.html",
    "package.json",
    "semaprax.bindings.d.ts",
    "semaprax.bindings.js",
    "semaprax.js",
)


def require(condition, message):
    if not condition:
        raise ValueError(message)


def digest(data):
    return "sha256:" + hashlib.sha256(data).hexdigest()


def check_package(source, proof, unique, manifest, artifacts):
    # All inputs come from this invocation in a trusted, private directory.
    # No artifact pathname is obtained from the manifest.
    identity = proof["input"]
    require(
        proof["status"] == "proved"
        and unique["status"] == "unique"
        and unique["root"] == ROOT,
        "unproved transition",
    )
    require(
        identity["source"] == digest(source)
        and all(
            unique["snapshot"][key] == identity[key]
            for key in ("source", "compiler", "graph", "revision", "schema")
        ),
        "source or proof mismatch",
    )
    require(
        manifest["schema"] == "semaprax.web.v4"
        and manifest["module"] == "requests"
        and manifest["graph_revision"] == identity["revision"]
        and manifest["capabilities"] == [],
        "projection mismatch",
    )
    require(
        manifest["scalar_abi"]
        == {
            "schema": "semaprax.wasm-scalar.v1",
            "functions": [
                dict(
                    stable_id=ROOT,
                    wasm_export="spx_scalar_" + ROOT.encode().hex(),
                    parameters=["i64"] * 3,
                    result="i64",
                )
            ],
        },
        "wrong scalar ABI",
    )
    require(
        manifest["artifacts"]
        == [
            dict(path=name, sha256=hashlib.sha256(artifacts[name]).hexdigest())
            for name in FILES
        ],
        "artifact mismatch",
    )


def run(command, code=0):
    proc = subprocess.run(command, capture_output=True, timeout=90)
    require(
        proc.returncode == code,
        f"expected exit {code}, got {proc.returncode}: {proc.stderr[:512]!r}",
    )
    return proc.stdout


def replay(compiler, work, controls):
    source = SOURCE.read_bytes()

    def checker(script, path, *extra):
        return [
            sys.executable,
            "-IB",
            REVIEW / script,
            "--compiler",
            compiler,
            "--source",
            path,
            "--scratch",
            work,
            *extra,
        ]

    def verify(cmd, name):
        receipt = work / (name + ".json")
        raw = run(cmd)
        receipt.write_bytes(raw)
        brief = run([*cmd, "--verify", receipt, "--verdict", "--max-bytes", "512"])
        require(json.loads(brief)["full"] == digest(raw), "verdict mismatch")
        (work / (name + "-verdict.json")).write_bytes(brief)
        return json.loads(raw)

    proof = verify(checker("verify_contracts.py", SOURCE), "module")
    unique = verify(
        checker("refinement.py", SOURCE, "--root", ROOT, "--bitwise"), "unique"
    )
    site = work / "site"
    site.mkdir()
    out = site / "generated"
    run([compiler, "build", SOURCE, "--target", "web", "--export", ROOT, "-o", out])
    require(
        {p.name for p in out.iterdir()} == {*FILES, MANIFEST}, "unexpected inventory"
    )
    manifest = json.loads((out / MANIFEST).read_bytes())
    artifacts = {name: (out / name).read_bytes() for name in FILES}
    require(SOURCE.read_bytes() == source, "source drift")
    check_package(source, proof, unique, manifest, artifacts)
    if controls:
        for changed, package in [
            ({**manifest, "graph_revision": "sha256:" + "0" * 64}, artifacts),
            ({**manifest, "capabilities": ["network"]}, artifacts),
            ({**manifest, "scalar_abi": {}}, artifacts),
            (manifest, {**artifacts, "app.wasm": artifacts["app.wasm"] + b"x"}),
        ]:
            try:
                check_package(source, proof, unique, changed, package)
            except ValueError:
                continue
            raise ValueError("altered projection accepted")

        # Keep the ticket waiting on cancellation, violating just the body.
        needle = b"\n        base\n"
        require(source.count(needle) == 1, "mutation site drift")
        mutant = work / "wrong.spx"
        mutant.write_bytes(source.replace(needle, b"\n        state\n"))
        cmd = checker("verify_contracts.py", mutant)
        require(not run([*cmd, "--verify", work / "module.json"], 2), "stale output")
        failed = json.loads(run(cmd, 3))
        step = next(row for row in failed["functions"] if row["id"] == ROOT)
        require(step["status"] == "refuted", "cancellation failure not reproduced")
        failure = next(o for o in step["obligations"] if o["status"] == "refuted")
        caller = next(
            row for row in failed["functions"] if row["id"] == "requests.cancelled"
        )
        nested = next(o["replay"] for o in caller["obligations"] if "replay" in o)
        require(
            nested["failure"]["stack"] == ["requests.cancelled", ROOT]
            and nested["clause"] == failure["clause"],
            "missing caller replay",
        )
        state, event, ticket = map(int, failure["args"])
        require(
            failure["phase"] == "ensures"
            and failure["index"] == 3
            and event == 1
            and state >> 2 == ticket
            and state & 3 in (1, 2)
            and failure["replay"]["mode"] == "interpreter_trace"
            and failure["replay"]["failure"]["phase"] == "ensures",
            "wrong cancellation witness",
        )
        print("Rejected changed cancellation", state, event, ticket)
    for name in ("consumer.ts", "index.html"):
        shutil.copyfile(HERE / name, site / name)
    print("Proved and unique", ROOT, proof["input"]["revision"])
    print("Web example", site)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--compiler", type=Path, required=True)
    parser.add_argument("--work", type=Path, required=True)
    parser.add_argument("--controls", action="store_true")
    args = parser.parse_args()
    require(
        args.compiler.is_absolute() and args.work.is_absolute(), "use absolute paths"
    )
    args.work.mkdir(mode=0o700)
    tempfile.tempdir = str(args.work)
    replay(args.compiler, args.work, args.controls)
