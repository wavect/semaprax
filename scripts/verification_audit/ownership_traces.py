#!/usr/bin/env python3
"""Compare buffer releases on native and WebAssembly, plus interpreter with --sized."""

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


def check_case(tools, emitter, work, overflow, prefix=False):
    work.mkdir()
    source = (FIXTURES / ("sized.spx" if tools.sized else "flat_helper.spx")).read_bytes()
    if tools.local:
        # Keep the array and the owned copy in distinct allocation classes.
        local = (b"    let data = [9u8; 5000];\n"
                 b"    let view = array_as_slice(data);\n"
                 b"    let extra = bytes_copy(byte_range(view, 0usize, 4791usize));\n")
        for marker in (b"    let first = consume(", b"    0\n}"):
            require(source.count(marker) == 1, "local insertion site changed")
            source = source.replace(marker, local + marker)
    if prefix:
        # Move a whole subtree and make field-ID order differ from both
        # declaration order and destruction order. Only @id strings change.
        for old, new in [(b"audit.envelope.left", b"audit.envelope.zleft"),
                         (b"audit.envelope.right", b"audit.envelope.aright")]:
            require(source.count(old) == 1, "field identity changed")
            source = source.replace(old, new)
        call = b"consume(packet.left.payload)"
        require(source.count(call) == 1, "prefix move site changed")
        source = source.replace(call, b"consume_leaf(packet.left)")
        source += b'\n@id("audit.consume_leaf")\nfn consume_leaf(leaf: own Leaf) -> i64 { consume(leaf.payload) }\n'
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
            *(["-DSPX_OBSERVE_SIZED"] if tools.sized else []),
            *(["-DSPX_OBSERVE_LOCAL"] if tools.local else []),
            "-I", work, FIXTURES / "observe.c", "-o", executable,
        ], work)
        observed[level] = json.loads(command(level, [executable], work))

    command("WebAssembly", [tools.compiler, "build", fixture, "--target", "web", "-o", "site"], work)
    probe = [tools.node, FIXTURES / "observe.mjs"]
    if overflow:
        probe.append("--overflow")
    if tools.sized:
        probe.append("--sized")
    if tools.local:
        probe.append("--local")
    observed["wasm"] = json.loads(command("Node", probe, work))
    require(fixture.read_bytes() == source, "fixture changed during execution")
    expected = SUCCESS[:3] if overflow else SUCCESS
    if tools.local:
        expected = [7, 9, 1, 5] if overflow else [7, 9, 1, 5, 7, 5, 9, 1, 9, 1, 5, 7]
    require(all(order == expected for order in observed.values()), f"release mismatch: {observed}")
    if tools.sized:
        observer = [emitter.parent / "observe"]
        if tools.local:
            observer.append("--local")
        traced = json.loads(command("interpreter observer", observer, work))
        outcome = traced["report"]["payload"]["outcome"]
        if overflow:
            require(outcome["kind"] == "failed" and outcome["status"]["code"] == 1 and
                    outcome["status"]["domain_id"] == "semaprax.arithmetic.v1", "observer overflow")
        else:
            require(outcome == {"kind": "returned", "type": "i64", "value": "82"}, "observer value")
        observed["interpreter"] = traced["releases"]
        require(fixture.read_bytes() == source, "input changed during interpretation")
    return {
        "source": file_digest(fixture),
        "outcome": OVERFLOW.decode() if overflow else 82,
        "first_byte_at_release": observed,
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for tool in ("compiler", "rlib", "rustc", "clang", "node", "scratch"):
        parser.add_argument("--" + tool, required=True, type=lambda s: Path(s).absolute())
    parser.add_argument("--sized", action="store_true")
    parser.add_argument("--local", action="store_true", help="trace a fourth owner with --sized")
    tools = parser.parse_args()
    if tools.local and not tools.sized:
        parser.error("--local requires --sized")
    require(tools.scratch.is_dir() and not any(tools.scratch.iterdir()), "use empty scratch")
    inputs = {k: v for k, v in vars(tools).items() if k not in ("scratch", "sized", "local")}
    if tools.sized:
        for name in ("sized.spx", "observe.rs"):
            inputs[name] = FIXTURES / name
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
        if tools.sized:
            command("interpreter observer", [
                tools.rustc, "--edition", "2021", FIXTURES / "observe.rs",
                "--extern", f"semaprax={tools.rlib}", "-L", f"dependency={tools.rlib.parent}",
                "-o", work / "observe",
            ], work)
        normal = check_case(tools, emitter, work / "normal", False)
        failure = check_case(tools, emitter, work / "failure", True)
        cases = {"normal": normal, "overflow": failure}
        if tools.sized:
            cases["prefix"] = check_case(tools, emitter, work / "prefix", False, prefix=True)
            cases["prefix_overflow"] = check_case(tools, emitter, work / "prefix_overflow", True, prefix=True)
    require(pins == {k: file_digest(v) for k, v in inputs.items()}, "probe or tool changed")
    print(json.dumps({"inputs": pins, **cases}, indent=2, sort_keys=True))
    for case in cases.values():
        order = case["first_byte_at_release"]
        require(all(row == order["wasm"] for row in order.values()), f"release mismatch: {order}")


if __name__ == "__main__":
    main()
