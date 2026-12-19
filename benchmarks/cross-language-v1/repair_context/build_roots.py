"""Measure checked outcomes and raw artifact bytes as independent properties."""

import argparse
import json
from pathlib import Path
import platform
import shutil
import statistics
import tempfile
import time

from common import (
    CheckedFailure,
    REPO_ROOT,
    compiler_argv,
    compiler_identity,
    dumps,
    file_sha256,
    run,
    run_ok,
    sha256,
)

RUNNER = REPO_ROOT / "proofs/rattle-list/wasm_runner.mjs"
SHAPES = ("first", "second-longer-build-directory", "layout", "control")
LANES = ("interpreter", "native", "wasm")
BASE = """module example;
@id("example.shift")
fn shift(x: i64) -> i64
    requires x >= 0
    requires x <= 100
    ensures result == x * 3 + 1
{ x * 3 + 1 }
@id("example.main")
fn main() -> i64 { shift(INPUT) }
"""


def check(condition, label):
    if not condition:
        raise CheckedFailure("root_replay", label)


def source(shape, failing):
    text = BASE.replace("INPUT", "-1" if failing else "41")
    if shape == "layout":
        text = "// An equivalent spelling.\n\n" + text.replace(
            "{ x * 3 + 1 }", "{\n    (x * 3) + 1\n}"
        )
    if shape == "control":
        text = text.replace(" + 1", " + 2")
    return text.encode()


def timed(command, root):
    start = time.monotonic_ns()
    result = run([str(arg) for arg in command], root, timeout=30)
    return result, time.monotonic_ns() - start


def observe(command, root, lane, expected):
    result, elapsed = timed(command, root)
    if lane == "wasm":
        check(result.status == 0, "node " + str(result.stderr[:240]))
        data = json.loads(result.stdout)
        if expected is None:
            ok = data["status"] == "contract_fail" and data["code"] == 1
        else:
            ok = data["status"] == "returned" and data["values"] == [str(expected)]
    elif expected is not None:
        ok = result.status == 0 and result.stdout == f"{expected}\n".encode() and not result.stderr
    elif lane == "native":
        ok = (
            result.status == 70
            and not result.stdout
            and b"contract: requires x >= 0 in example.shift\n" in result.stderr
        )
    else:
        ok = (
            result.status == 1
            and not result.stdout
            and b"semaprax.status.v1/semaprax.contract.v1/1 (" in result.stderr
        )
    check(ok, f"{lane} expected {expected}, observed {result}")
    return elapsed


def compare(rows):
    base = rows[SHAPES[0]]
    return {
        shape: {
            key: base[key] == rows[shape][key]
            for key in ("source", "graph", "native", "wasm", "expected")
        }
        for shape in SHAPES[1:]
    }


def replay(compiler, root, node):
    pin = compiler_identity(compiler, root, 15)
    clang = Path(shutil.which("clang") or "").resolve()
    tools = {
        "semaprax": pin,
        "system": platform.platform(),
        "machine": platform.machine(),
        "runner": file_sha256(RUNNER),
        "node": file_sha256(node),
        "clang": file_sha256(clang),
        "node_version": run_ok([str(node), "--version"], root, timeout=10).decode().strip(),
        "clang_version": run_ok([str(clang), "--version"], root, timeout=10)
        .decode()
        .splitlines()[0],
    }
    results = {}
    for failing in (False, True):
        rows = {}
        commands = {}
        for shape in SHAPES:
            work = root / ("refusal" if failing else "return") / shape
            work.mkdir(parents=True)
            data = source(shape, failing)
            path = work / "example.spx"
            path.write_bytes(data)
            expected = None if failing else 125 if shape == "control" else 124
            graph = run_ok([*compiler, "graph", str(path)], work, timeout=15)
            row = rows[shape] = dict(
                source=sha256(data),
                graph=sha256(graph),
                expected=expected,
                build_ns={},
                cold_process_ns={},
            )
            for target, output in (("native", work / "app"), ("wasm", work / "pkg")):
                result, elapsed = timed(
                    [*compiler, "build", path, "--target", target, "-o", output], work
                )
                check(result.status == 0, f"{shape} {target} build refused {result.stderr[:256]}")
                row["build_ns"][target] = elapsed
                artifact = output if target == "native" else output / "app.wasm"
                row[target] = dict(bytes=artifact.stat().st_size, sha256=file_sha256(artifact))
            commands[shape] = dict(
                interpreter=[*compiler, "run", path],
                native=[work / "app"],
                wasm=[node, RUNNER, work / "pkg/app.wasm", 1],
            )
            for lane, cmd in commands[shape].items():
                row["cold_process_ns"][lane] = observe(cmd, work, lane, expected)
            check(path.read_bytes() == data, "input drift")
        comp = compare(rows)
        check(
            comp[SHAPES[1]]["source"] and comp[SHAPES[1]]["graph"] and comp["layout"]["graph"],
            "graph drift",
        )
        check(
            not comp["control"]["graph"] and (failing or not comp["control"]["expected"]),
            "ineffective control",
        )
        summary = dict(builds=rows, equal_to_first=comp)
        if not failing:
            # Equal position in each direction across fresh processes. No runtime
            # speed estimate is inferred from this small process-level sample.
            samples = {s: {lane: [] for lane in LANES} for s in SHAPES}
            order = [(s, lane) for s in SHAPES for lane in LANES]
            for i in range(10):
                for shape, lane in order if i % 2 == 0 else reversed(order):
                    samples[shape][lane].append(
                        observe(
                            commands[shape][lane],
                            root / "return" / shape,
                            lane,
                            rows[shape]["expected"],
                        )
                    )
            summary["process_ns"] = {
                s: {
                    lane: dict(
                        samples=v,
                        median=statistics.median(v),
                        forward=statistics.median(v[::2]),
                        reverse=statistics.median(v[1::2]),
                    )
                    for lane, v in lanes.items()
                }
                for s, lanes in samples.items()
            }
        results["requires_failure" if failing else "return"] = summary
    check(
        pin == compiler_identity(compiler, root, 15)
        and tools["node"] == file_sha256(node)
        and tools["clang"] == file_sha256(clang),
        "tool drift",
    )
    return dict(
        tools=tools,
        results=results,
        unsupported=[],
        scope="one host, no cross-compilation, no overflow, whole processes",
    )


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("--semaprax", type=Path, required=True)
    p.add_argument("--node", type=Path, required=True)
    args = p.parse_args()
    with tempfile.TemporaryDirectory() as work:
        print(
            dumps(replay(compiler_argv(args.semaprax), Path(work), args.node.resolve())).decode(),
            end="",
        )
