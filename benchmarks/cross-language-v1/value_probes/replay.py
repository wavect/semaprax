"""Generate bounded, trusted local fixtures and compare with independent oracles."""

import argparse
import hashlib
import json
from pathlib import Path
import runpy
import subprocess
import tempfile


HERE = Path(__file__).resolve().parent
KINDS = ("rows", "receivers", "provider")
WEB = """
import {readFileSync} from "node:fs";
import {instantiateBytes} from "./web/semaprax.js";
const {instance,output} = await instantiateBytes(readFileSync("./web/app.wasm"));
for (let i=0; i<2; ++i) {
    const n = instance.exports.semaprax_main();
    if (typeof n !== "bigint") throw Error("missing i64 result");
    if (output) {
        const {stdout,stderr} = output();
        if (stdout.length || stderr.length) throw Error("unexpected program output");
    }
    console.log(String(n));
}
"""


def compare(output, expected, count):
    if output.returncode:
        return "refusal" if b"SPX-" in output.stderr else "process failure"
    if output.stderr:
        return "unexpected stderr"
    if output.stdout != f"{expected}\n".encode() * count:
        return "wrong output"
    return "match"


def execute(root, compiler, kind, seed):
    fixture = runpy.run_path(str(HERE / f"{kind}.py"))["fixture"]
    source, expected = fixture(seed)
    if isinstance(source, str):
        files, target = {"main.spx": source}, "main.spx"
    else:
        files, target = source, "."
    for name, text in files.items():
        path = root / name
        path.parent.mkdir(parents=True, exist_ok=True)
        data = text.encode("utf-8")
        path.write_bytes(data)

    def run(*command):
        return subprocess.run(command, cwd=root, capture_output=True, timeout=60, check=False)

    def verify(output, count=1):
        result = compare(output, expected, count)
        if result != "match":
            raise RuntimeError(
                f"{kind} seed {seed} in {root}, expected {expected} per call, {result}\n"
                f"{output!r}"
            )
        # Use the same observed bytes to reject a deliberately wrong oracle.
        if compare(output, expected + 1, count) != "wrong output":
            raise AssertionError("altered oracle accepted")
        return [int(line) for line in output.stdout.splitlines()]

    if target == ".":
        formatted = run(compiler, "fmt", target)
        if formatted.returncode:
            raise RuntimeError(f"{kind} seed {seed} in {root}, project format failed\n{formatted!r}")
    hashes = {name: hashlib.sha256((root / name).read_bytes()).hexdigest() for name in files}
    plain = verify(run(compiler, "run", target))
    native = verify(run(compiler, "run", target, "--native"))
    built = run(compiler, "build", target, "--target", "web" if target == "." else "wasm",
                "-o", "web")
    if built.returncode:
        raise RuntimeError(f"{kind} seed {seed} in {root}, Web build failed\n{built!r}")
    web = verify(run("node", "--input-type=module", "-e", WEB), 2)
    return dict(seed=seed, fixture=kind, sources=hashes, expected=expected,
                interpreter=plain, native=native, web=web, rejected_wrong_oracles=3)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--compiler", required=True, type=Path)
    parser.add_argument("--scratch", required=True, type=Path)
    parser.add_argument("--seed", type=int, default=3174)
    parser.add_argument("--only", choices=KINDS)
    args = parser.parse_args()
    for kind in (args.only,) if args.only else KINDS:
        root = Path(tempfile.mkdtemp(prefix=kind + "-", dir=args.scratch)).resolve()
        result = execute(root, args.compiler.resolve(strict=True), kind, args.seed)
        print(json.dumps(result, sort_keys=True), flush=True)


if __name__ == "__main__":
    main()
