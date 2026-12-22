"""Exercise an owned segmented range index on three SEMAPRAX backends."""

import argparse
import json
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile

sys.path.insert(0, str(Path(__file__).resolve().parent))
import map_pair as pair  # noqa: E402

s, e, require = pair.s, pair.e, pair.require
ROOT = Path(__file__).resolve().parent
STEPS = "50000000"
EXPECTED = sum(2 * i if i != 50000 else -5 for i in range(100000))
WASM_FAILURE = """
import {readFileSync} from "node:fs";
import {instantiateBytes, semanticStatus} from "./web/semaprax.js";
const {instance} = await instantiateBytes(readFileSync("web/app.wasm"));
try { instance.exports.semaprax_main(); throw Error("unexpected success"); }
catch (error) {
  const status = semanticStatus(error);
  if (!status || status.domain_id !== "semaprax.contract.v1" || status.code !== 1) throw error;
  console.log(status.domain_id + "/" + status.code);
}
"""


def negative(raw):
    marker = b'@id("app.main")'
    require(raw.count(marker) == 1, "main identity drift")
    require(raw.count(b"put(idx, 50000, -5)") == 1, "replacement fixture drift")
    return (
        raw.split(marker)[0]
        + b"""@id("app.main")
fn main() -> i64
{
    let idx = empty_index();
    let bad = put(idx, 100000, -5);
    0
}
"""
    )


def observe(argv, folder, exit_code, stdout, stderr=""):
    env = {
        "LC_ALL": "C",
        "PATH": "/usr/bin:/bin",
        "HOME": str(folder),
        "TMPDIR": str(folder),
    }
    run = subprocess.run(argv, cwd=folder, env=env, capture_output=True, timeout=300)
    require(
        (run.returncode, run.stdout, run.stderr)
        == (exit_code, stdout.encode(), stderr.encode()),
        (str(argv[0]), run.returncode, run.stdout[:200], run.stderr[:500]),
    )
    return {"exit": run.returncode, "stdout": stdout, "stderr": stderr}


def tools(args):
    return {
        "compiler": s.pin(args.compiler),
        "node": s.pin(args.node),
        "source": s.pin(ROOT / "owned_range.spx"),
        "drivers": {
            name: s.pin(ROOT / name)
            for name in (
                "owned_range.py",
                "map_pair.py",
                "map_study.py",
                "study.py",
                "execution.py",
                "invoke.mjs",
            )
        },
    }


def capture(args):
    pins = tools(args)
    raw = (ROOT / "owned_range.spx").read_bytes()
    require(EXPECTED == 9999799995, "independent expected sum drift")
    with tempfile.TemporaryDirectory(dir=args.scratch, prefix="owned-range-") as temp:
        base = Path(temp)
        good = base / "positive"
        positive = pair.build(args.compiler, good, raw)
        s.invoke([args.compiler, "check", "app.spx"], good)
        shutil.copyfile(ROOT / "invoke.mjs", good / "invoke.mjs")
        output = f"{EXPECTED}\n"
        positive["runs"] = {
            "interpreter": observe(
                [args.compiler, "run", "app.spx", "--max-steps", STEPS], good, 0, output
            ),
            "native": observe(["./native"], good, 0, output),
            "web": observe([args.node, "invoke.mjs", "spx"], good, 0, output),
        }
        # Format the generated private negative program before the exact round trip.
        prep = base / "prepare"
        prep.mkdir()
        (prep / "app.spx").write_bytes(negative(raw))
        s.invoke([args.compiler, "fmt", "app.spx"], prep)
        neg_raw = (prep / "app.spx").read_bytes()
        bad = base / "negative"
        refusal = pair.build(args.compiler, bad, neg_raw)
        s.invoke([args.compiler, "check", "app.spx"], bad)
        out = json.loads(
            s.invoke(
                [args.compiler, "run", "app.spx", "--max-steps", STEPS, "--json"],
                bad,
                status=1,
            )
        )["payload"]["outcome"]
        require(
            out["kind"] == "failed"
            and out["status"]["domain_id"] == "semaprax.contract.v1"
            and out["status"]["code"] == 1,
            "wrong interpreter refusal",
        )
        refusal["source_sha256"] = s.digest(neg_raw)
        refusal["interpreter"] = out
        refusal["native"] = observe(
            ["./native"],
            bad,
            70,
            "",
            "SEMAPRAX contract failure\n"
            "  contract: requires key >= 0 && key < 100000 in range.put\n"
            "  arguments: idx = <data>, key = 100000, value = -5\n",
        )
        refusal["web"] = observe(
            [args.node, "--input-type=module", "-e", WASM_FAILURE],
            bad,
            0,
            "semaprax.contract.v1/1\n",
        )
    require(tools(args) == pins, "input drift")
    return {
        "schema": "semaprax.owned-range-execution.v1",
        "tools": pins,
        "steps": int(STEPS),
        "expected": EXPECTED,
        "positive": positive,
        "negative": refusal,
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    for name in ("compiler", "node", "scratch"):
        parser.add_argument("--" + name, type=Path, required=True)
    parser.add_argument("--verify", type=Path)
    args = parser.parse_args()
    require(
        all(p is None or p.is_absolute() for p in vars(args).values()),
        "absolute paths required",
    )
    report = s.encode(capture(args)) + b"\n"
    if args.verify:
        require(args.verify.read_bytes() == report, "replay mismatch")
    sys.stdout.buffer.write(report)


if __name__ == "__main__":
    main()
