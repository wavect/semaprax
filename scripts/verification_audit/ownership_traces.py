#!/usr/bin/env python3
"""Compare actual buffer releases on the native and WebAssembly hosts."""

import argparse
import json
import os
from pathlib import Path
import sys
import tempfile

sys.path.insert(0, str(Path(__file__).resolve().parent))
from ownership_workload import FIXTURES, command, file_digest, require, run  # noqa: E402

SUCCESS = [7, 1, 5, 7, 5, 1, 1, 5, 7]
OVERFLOW = b"semaprax.status.v1/semaprax.arithmetic.v1/1"


def check_case(tools, emitter, work, overflow):
    work.mkdir()
    source = (FIXTURES / "flat_helper.spx").read_bytes()
    if overflow:
        # Fail after the transfer to consume, with two leaves still in settle.
        branch = b"if byte == 7u8 { 7 }"
        require(source.count(branch) == 1, "callee failure site changed")
        source = source.replace(
            branch, b"if byte == 7u8 { i64_from_u8(byte) + 9223372036854775807 }"
        )
    fixture = work / "fixture.spx"
    fixture.write_bytes(source)
    (work / "package.json").write_text('{"type":"module"}\n', encoding="utf-8")
    row, out, err = run([tools.compiler, "run", fixture], work, 120)
    if overflow:
        require(row["exit"] == 1 and not out and OVERFLOW in err and b"audit.consume" in err,
                f"unexpected interpreter fault: {err[:512]!r}")
    else:
        require(row["exit"] == 0 and out == b"82\n", f"interpreter: {out!r} {err[:512]!r}")

    generated = command("C11 emission", [emitter], work)
    (work / "generated.c").write_bytes(generated)
    observed = {}
    for level in ("-O0", "-O2"):
        executable = work / "native"
        command("clang", [
            tools.clang, "-std=c11", level, "-Wall", "-Wextra", "-Werror",
            *(["-DSPX_OBSERVE_OVERFLOW"] if overflow else []),
            "-I", work, FIXTURES / "observe.c", "-o", executable,
        ], work)
        observed[level] = json.loads(command(level, [executable], work))

    command("WebAssembly", [tools.compiler, "build", fixture, "--target", "web", "-o", "site"], work)
    probe = [tools.node, FIXTURES / "observe.mjs"]
    if overflow:
        probe.append("--overflow")
    observed["wasm"] = json.loads(command("Node", probe, work))
    require(fixture.read_bytes() == source, "fixture changed during execution")
    expected = SUCCESS[:3] if overflow else SUCCESS
    require(all(order == expected for order in observed.values()), f"release mismatch: {observed}")
    return {
        "source": file_digest(fixture),
        "outcome": OVERFLOW.decode() if overflow else 82,
        "first_byte_at_release": observed,
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for tool in ("compiler", "rlib", "rustc", "clang", "node", "scratch"):
        parser.add_argument("--" + tool, required=True, type=lambda s: Path(s).absolute())
    tools = parser.parse_args()
    require(tools.scratch.is_dir() and not any(tools.scratch.iterdir()), "use empty scratch")
    inputs = {k: v for k, v in vars(tools).items() if k != "scratch"}
    for name in ("emit.rs", "observe.c", "observe.mjs", "flat_helper.spx"):
        inputs[name] = FIXTURES / name
    pins = {k: file_digest(v) for k, v in inputs.items()}
    with tempfile.TemporaryDirectory(dir=tools.scratch) as root:
        work = Path(root)
        os.environ["TMPDIR"] = root
        emitter = work / "emit"
        command("Rust emitter", [
            tools.rustc, "--edition", "2021", FIXTURES / "emit.rs",
            "--extern", f"semaprax={tools.rlib}", "-L", f"dependency={tools.rlib.parent}",
            "-o", emitter,
        ], work)
        normal = check_case(tools, emitter, work / "normal", False)
        failure = check_case(tools, emitter, work / "failure", True)
    require(pins == {k: file_digest(v) for k, v in inputs.items()}, "probe or tool changed")
    print(json.dumps({"inputs": pins, "normal": normal, "overflow": failure}, indent=2, sort_keys=True))


if __name__ == "__main__":
    main()
