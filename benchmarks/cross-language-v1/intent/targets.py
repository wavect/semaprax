"""Paired scalar calls on six real execution paths. Run only on trusted local tools."""

import argparse
import hashlib
import json
from pathlib import Path
import re
import subprocess
import sys
import tempfile

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import study as s  # noqa: E402

c = s.c
AUDIT = HERE.parents[2] / "scripts/verification_audit"
MATRIX = AUDIT / "matrix.py"
PRIOR = "sha256:35a59f914155787903234e4c3e1c42a09b068adff683d4c38a2cf8921d9c102f"
CENTERS = {"weak": 40002, "exact": 40002, "faulty": 40002, "precision": 2**53}
WASM = """
const fs = require("node:fs");
const m = new WebAssembly.Module(fs.readFileSync("step.wasm"));
if (WebAssembly.Module.imports(m).length) throw Error("unexpected import");
const n = new WebAssembly.Instance(m).exports.step(BigInt(process.argv[1]));
if (typeof n !== "bigint") throw Error("expected i64");
console.log(n.toString());
"""


def fixture(case):
    """Same implementation for weak and exact. Restrict each to one legal input."""
    x = CENTERS[case]
    a, b = s.inputs("faulty" if case == "faulty" else "repaired")

    def derive(src):
        if case == "weak":
            src = src.replace(b"    ensures result == x + 1\n", b"")
        for value in (40001, 40002, 40003):
            src = src.replace(str(value).encode(), str(x).encode())
        return src

    return derive(a), derive(b).split(b'@id("steps.main")')[0].rstrip() + b"\n"


def entry(case, value):
    src = fixture(case)[0]
    call = f"step({CENTERS[case]})".encode()
    c.require(src.count(call) == 1, "ambiguous entry")
    return src.replace(call, f"step({value})".encode())


def outcome(work, argv, failure_code, kind):
    with (
        tempfile.TemporaryFile(dir=work) as out,
        tempfile.TemporaryFile(dir=work) as err,
    ):
        code = subprocess.run(
            argv,
            cwd=work,
            stdin=subprocess.DEVNULL,
            stdout=out,
            stderr=err,
            env={
                "PATH": "/usr/bin:/bin",
                "LC_ALL": "C",
                "HOME": str(work),
                "TMPDIR": str(work),
            },
            timeout=20,
        ).returncode
        c.require(max(out.tell(), err.tell()) <= 65536, "excessive output")
        out.seek(0)
        err.seek(0)
        raw, detail = out.read(), err.read()
    if code == 0:
        c.require(
            not detail
            and re.fullmatch(rb"(0|-?[1-9][0-9]{0,18})\n", raw)
            and -(2**63) <= int(raw) < 2**63,
            f"invalid {kind} return",
        )
        return {"exit": code, "outcome": {"returned": raw[:-1].decode()}}
    c.require(
        not raw and code == failure_code,
        f"unexpected {kind} exit {code}: {detail[:120]!r}",
    )
    prefix = rb"Error: " if kind == "js" else rb""
    phases = re.findall(rb"^" + prefix + rb"(Pre|Post)condition failed: ", detail, re.M)
    c.require(len(phases) == 1, f"unknown {kind} failure")
    return {
        "exit": code,
        "outcome": {"failure": "requires" if phases[0] == b"Pre" else "ensures"},
    }


def emitted(args, case, value, enc):
    """Use a fresh output directory for every call, no rewriting emitted code."""
    with tempfile.TemporaryDirectory(dir=args.scratch) as dest:
        work = Path(dest)
        src = entry(case, value)
        (work / "step.intent").write_bytes(src)

        def compiler(*opts, code=0):
            return s.run_cmd(
                work,
                [args.intentc, *opts, "step.intent"],
                code=code,
                path=str(args.z3.parent) + ":/usr/bin:/bin",
            )

        compiler("check")
        result = {"source": c.measure(src, enc)}
        if value == CENTERS[case]:
            verify = compiler("verify", code=1)
            match = re.search(
                rb"Verification summary: (\d+) verified, (\d+) unverified, 0 timeouts, 0 errors",
                verify,
            )
            c.require(match, "unexpected solver summary")
            result["solver"] = {
                "exit": 1,
                "verified": int(match[1]),
                "unverified": int(match[2]),
                "report": c.measure(verify, enc),
            }
        compiler("build", "--emit")
        compiler("build", "--target", "js")
        compiler("build", "--target", "wasm")
        artifacts = {}
        for ext in ("rs", "js", "wasm"):
            artifact = work / f"step.{ext}"
            c.require(
                artifact.is_file()
                and not artifact.is_symlink()
                and 0 < artifact.stat().st_size <= 1 << 20,
                "missing artifact",
            )
            artifacts[ext] = c.digest(artifact.read_bytes())
        s.run_cmd(
            work,
            [
                args.rustc,
                "--edition",
                "2021",
                "-C",
                "codegen-units=1",
                "step.rs",
                "-o",
                "step",
            ],
        )
        result["lanes"] = {
            "rust": outcome(work, [work / "step"], 101, "rust"),
            "js": outcome(work, [args.node, "step.js"], 1, "js"),
            "wasm": outcome(work, [args.node, "-e", WASM, str(value)], None, "wasm"),
        }
        c.require((work / "step.intent").read_bytes() == src, "Intent source drift")
        result["artifacts"] = artifacts
        return result


def cost(raw, compact, enc):
    receipt, verdict = (json.loads(data) for data in (raw, compact))
    c.require(
        raw == s.encode(receipt) and compact == s.encode(verdict), "noncanonical output"
    )
    c.require(verdict["evidence"] == c.digest(raw), "unbound verdict")
    return dict(
        receipt=receipt,
        verdict=verdict,
        full=c.measure(raw, enc),
        brief=c.measure(compact, enc),
    )


def assess(args, work, case, enc):
    provider = work / "steps.spx"
    data = fixture(case)[1]
    provider.write_bytes(data)
    executable = work / "step.spx"
    executable.write_bytes(
        data
        + f'\n@id("app.main")\nfn main() -> i64 {{ step({CENTERS[case]}) }}\n'.encode()
    )
    command = [
        args.compiler,
        "properties",
        executable,
        "--guided",
        s.ID,
        "--strict",
        "--mutate-results",
    ]
    exit_code = 3 if case in ("weak", "faulty") else 0
    full = s.run_cmd(work, command, exit_code)
    compact = s.run_cmd(work, [*command, "--brief"], exit_code)
    c.require(
        full == s.run_cmd(work, [*command, "--expand", c.digest(full)], exit_code),
        "expansion drift",
    )
    mutation = cost(full, compact, enc)
    expected = {"weak": "survivor", "faulty": "counterexample"}.get(
        case, "all_rejected"
    )
    c.require(mutation["verdict"]["outcome"] == expected, "mutation drift")
    mutation["exit"] = exit_code
    mutation["source"] = c.measure(executable.read_bytes(), enc)

    def audit(extra):
        cmd = [
            sys.executable,
            "-I",
            "-B",
            MATRIX,
            "--strict",
            "--compiler",
            args.compiler,
            "--node",
            args.node,
            "--clang",
            args.clang,
            "--scratch",
            work,
            "--source",
            provider,
            "--function",
            s.ID,
            *extra,
        ]
        p = subprocess.run(
            cmd, cwd=work, stdin=subprocess.DEVNULL, capture_output=True, timeout=160
        )
        if p.returncode != int(case == "faulty") or p.stderr:
            raise ValueError(
                f"{case} matrix exit {p.returncode}: {p.stderr[:220]!r} {p.stdout[:200]!r}"
            )
        return p.stdout

    raw = audit([])
    prior = work / "matrix.json"
    prior.write_bytes(raw)
    matrix = cost(raw, audit(["--verify", prior, "--brief"]), enc)
    c.require(
        provider.read_bytes() == data and prior.read_bytes() == raw,
        "matrix source or receipt drift",
    )
    report = matrix["receipt"]
    c.require(
        report["source"] == c.digest(data) and report["mode"] == "complete",
        "coverage drift",
    )
    x = CENTERS[case]
    rows = report["rows"]
    c.require(
        len(rows) == 3
        and sorted(r["arguments"] for r in rows)
        == sorted([[str(i)] for i in [x - 1, x, x + 1]]),
        "unpaired probes",
    )
    calls = {}
    for row in rows:
        value = int(row["arguments"][0])
        expected = (
            {"failure": "requires"}
            if value != x
            else {"failure": "ensures"}
            if case == "faulty"
            else {"returned": str(x + 1)}
        )
        c.require(
            row["lanes"]
            == {
                k: {"status": "observed", "outcome": expected}
                for k in ("native", "wasm", "interpreter")
            },
            "SEMAPRAX value or phase drift",
        )
        calls[str(value)] = emitted(args, case, value, enc)
    return dict(
        provider=c.measure(data, enc), matrix=matrix, mutation=mutation, intent=calls
    )


def pins(args):
    def digest(path):
        c.require(
            path.is_absolute() and path.is_file(), "absolute local tools required"
        )
        with path.open("rb") as f:
            return "sha256:" + hashlib.file_digest(f, "sha256").hexdigest()

    prior = digest(HERE / "intent.json")
    c.require(prior == PRIOR, "previous study drift")
    return s.pins(args) | {
        "rustc": digest(args.rustc),
        "clang": digest(args.clang),
        "driver": digest(Path(__file__).resolve()),
        "matrix": digest(MATRIX),
        "prior": prior,
    }


def run(args):
    tools = pins(args)
    enc = c.encoders()
    rows = {}
    for case in CENTERS:
        with tempfile.TemporaryDirectory(dir=args.scratch) as dest:
            rows[case] = assess(args, Path(dest), case, enc)
        lane_tools = rows[case]["matrix"]["receipt"]["tools"]
        c.require(
            all(
                lane_tools[k] == tools[origin]
                for k, origin in (
                    ("compiler", "compiler"),
                    ("matrix", "matrix"),
                    ("native", "clang"),
                    ("wasm", "node"),
                )
            ),
            "matrix tools changed",
        )
    c.require(tools == pins(args), "changed tools")
    return s.encode(dict(schema="semaprax.intent-targets.v1", tools=tools, cases=rows))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    for name in (
        "compiler",
        "intentc",
        "node",
        "z3",
        "rustc",
        "clang",
        "upstream",
        "scratch",
        "verify",
    ):
        parser.add_argument("--" + name, type=Path, required=name != "verify")
    options = parser.parse_args()
    output = run(options)
    if options.verify:
        c.require(output == c.read(options.verify, 1 << 20), "archive mismatch")
    sys.stdout.buffer.write(output)
