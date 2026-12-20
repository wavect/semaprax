"""Measure Kōdo's generated test scaffold and one executable witness replay."""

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

REPLAY = HERE.parents[3] / "scripts/graph_review/regression.py"
FLAGS = [
    "--range",
    "x=0..1000",
    "--seed",
    "42",
    "--max-cases",
    "16",
    "--max-probes",
    "256",
]
KO = b"""module property_identity {
    meta { purpose: "Threshold regression", version: "1.0.0" }
    fn identity(x: Int) -> Int ensures { result == x } {
        if x > 100 { return x - 1 }
        return x
    }
    fn main() -> Int { return identity(0) }
}
"""


def inspect_stubs(data):
    # This recognizer is intentionally specific to this one pinned fixture.
    lines = [line.strip() for line in data.decode().splitlines() if line.strip()]
    todos = [line for line in lines if line.startswith("// TODO:")]
    live = [line for line in lines if not line.startswith("//")]
    expected = [
        'test "identity: contract call" {',
        "}",
        "@property(iterations: 100)",
        'test "identity: postcondition holds" {',
        "forall x: Int {",
        "}",
        "}",
    ]
    require(live == expected and len(todos) == 2, "unexpected generated test scaffold")
    return dict(test_blocks=2, todos=2, identity_calls=0, assertions=0)


def compare(compiler, kodoc, witness, z3_library):
    tools = dict(
        compiler=compiler,
        kodoc=kodoc,
        witness=witness,
        z3_library=z3_library,
        regression=REPLAY,
        review=REPLAY.with_name("review.py"),
    )
    require(
        all(p.is_file() and p.is_absolute() for p in tools.values()), "absolute tools"
    )

    def identities():
        return {k: file_sha(v) for k, v in tools.items()}

    digests = identities()
    counter = TokenCounter()
    pins = [counter.identity(t) for t in PINNED_TOKENIZERS]
    require(
        all(pin["package_version"] == "0.12.0" for pin in pins), "tokenizer version"
    )
    sources = {name: (HERE / name).read_bytes() for name in ("broken.spx", "valid.spx")}
    inputs = {**sources, "probe.ko": KO}
    with tempfile.TemporaryDirectory() as work:
        root = Path(work)
        for name, source in inputs.items():
            (root / name).write_bytes(source)

        def run(cmd, code):
            env = dict(LC_ALL="C", PATH=os.defpath, TMPDIR=work, HOME=work)
            if cmd[0] == kodoc:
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
                timeout=120,
            )
            require(
                out.returncode == code
                and not out.stderr
                and 0 < len(out.stdout) <= 65536,
                f"unexpected status {out.returncode} for {Path(cmd[0]).name}",
            )
            return out.stdout

        command = [kodoc, "generate-tests", "probe.ko", "--stdout"]
        stub = run(command, 0)
        require(stub == run(command, 0), "scaffold drift")
        inventory = inspect_stubs(stub)
        full = run([witness, "broken.spx", "probe.identity", "--strict", *FLAGS], 3)
        (root / "prior.json").write_bytes(full)
        cmd = [
            sys.executable,
            "-I",
            "-B",
            REPLAY,
            "broken.spx",
            "--root",
            "probe.identity",
            "--compiler",
            compiler,
            "--witness",
            witness,
            "--receipt",
            "prior.json",
            *FLAGS,
        ]
        failure = run(cmd, 3)
        fixed = run([*cmd, "--candidate", "valid.spx"], 0)
        row = json.loads(fixed)
        require(
            row["original"] == json.loads(failure)["original"]
            and row["arguments"] == ["101"]
            and row["witness"] == sha(full)
            and row["original"]["source"] == sha(sources["broken.spx"])
            and row["candidate"]["source"] == sha(sources["valid.spx"])
            and row["original"]["outcome"]["status"]["code"] == 2
            and row["candidate"]["outcome"]
            == dict(kind="returned", type="i64", value="101")
            and row["status"] == "returned_on_case",
            "unexpected replay result",
        )
        require(
            all((root / name).read_bytes() == source for name, source in inputs.items())
            and all(
                (HERE / name).read_bytes() == source for name, source in sources.items()
            )
            and identities() == digests,
            "artifact or fixture drift",
        )
    return dict(
        schema="semaprax.kodo-regression-comparison.v1",
        upstream=PIN,
        tools=digests,
        sources={key: sha(value) for key, value in inputs.items()},
        tokenizers=pins,
        scaffold=dict(**inventory, exit=0, stdout=cost(counter, stub)),
        witness=dict(exit=3, stdout=cost(counter, full)),
        reproduced=dict(exit=3, stdout=cost(counter, failure)),
        candidate=dict(exit=0, stdout=cost(counter, fixed), report=row),
    )


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("compiler", "kodoc", "witness", "z3-library"):
        parser.add_argument("--" + name, type=Path, required=True)
    print(json.dumps(compare(**vars(parser.parse_args())), sort_keys=True, indent=2))
