"""Bounded local native batches with independently checked rolling results."""

import argparse
import json
import math
import os
from pathlib import Path
import re
import shutil
import statistics
import signal
import subprocess
from types import SimpleNamespace
import sys
import tempfile
import time

HERE = Path(__file__).resolve().parent
PARENT = HERE.parent
ROOT = HERE.parents[3]
sys.path.insert(0, str(PARENT))
sys.path.insert(0, str(ROOT / "benchmarks/cross-language-v1/repair_context"))
from common import run  # noqa: E402
from native_pairs import inputs  # noqa: E402
from verify import PIN, file_sha, require, sha  # noqa: E402


def scales(workload):
    return (0, 250, 2500) if workload == "fib_recursive" else (0, 250, 2500, 250000)


SAMPLES = 30
DEADLINE = 165
MODULUS = 1000003
PAIRS = (
    ("gcd", "semaprax", "kodo"),
    ("fib", "semaprax", "kodo_iterative"),
    ("fib_recursive", "semaprax", "kodo"),
    ("sqrt", "semaprax_original", "semaprax_alternative"),
)


def expected(workload, count, *, changed=False):
    require(
        workload in ("gcd", "fib", "fib_recursive", "sqrt")
        and type(count) is int
        and count in scales(workload),
        "invalid workload",
    )
    acc = 0
    for i in range(count):
        if workload == "gcd":
            value = math.gcd(832040 + i % 11, 514229 + i % 7) + int(changed)
        elif workload.startswith("fib"):
            a, b = 0, 1
            for _ in range(i % 21):
                a, b = b, a + b
            value = a
        else:
            value = math.isqrt(1 + i * 7919 % 1000001)
        acc = (acc * 17 + value) % MODULUS
    return acc


def expression(workload):
    return {
        "gcd": "gcd(832040 + i % 11, 514229 + i % 7)",
        "fib": "fib(i % 21)",
        "fib_recursive": "fib(i % 21)",
        "sqrt": "isqrt(1 + i * 7919 % 1000001)",
    }[workload]


def spx_source(fixture, workload, count):
    marker = b'@id("app.main")\n'
    require(fixture.count(marker) == 1, "SPX entrypoint")
    prefix, old = fixture.split(marker)
    require(
        re.fullmatch(rb"fn main\(\) -> i64\n\{\n    [^\n]*\n\}\n", old) is not None,
        "unexpected SPX entrypoint",
    )
    body = (
        f"fn main() -> i64\n{{\n    let mut i = 0;\n    let mut acc = 0;\n"
        f"    while i < {count} {{\n        acc = (acc * 17 + {expression(workload)}) % {MODULUS};\n"
        "        i = i + 1;\n        0\n    }\n    acc\n}\n"
    )
    return prefix + marker + body.encode("ascii")


def kodo_source(fixture, workload, count):
    marker = b"    fn main() -> Int {\n"
    require(fixture.count(marker) == 1, "Kodo entrypoint")
    prefix, old = fixture.split(marker)
    require(
        re.fullmatch(
            rb"(        print_int\([^\n]+\)\n)+        return 0\n    }\n}\n", old
        )
        is not None,
        "unexpected Kodo entrypoint",
    )
    body = (
        f"        let mut i: Int = 0\n        let mut acc: Int = 0\n"
        f"        while i < {count} {{\n            acc = (acc * 17 + {expression(workload)}) % {MODULUS}\n"
        "            i = i + 1\n        }\n        print_int(acc)\n        return 0\n    }\n}\n"
    )
    return prefix + marker + body.encode("ascii")


def iterative_kodo(original):
    marker = b"    fn main() -> Int {\n"
    require(
        original.count(marker) == 1 and b"return fib(n - 1) + fib(n - 2)" in original,
        "upstream fibonacci drift",
    )
    prefix = b"""module vericoding_fibonacci_iterative {
    meta {
        purpose: "bounded iterative Fibonacci comparison",
        version: "1.0.0"
    }
    fn fib(n: Int) -> Int
        requires { n >= 0 && n <= 92 }
        ensures { result >= 0 }
    {
        if n == 0 { return 0 }
        let mut a: Int = 0
        let mut b: Int = 1
        let mut j: Int = 1
        while j < n {
            let next: Int = a + b
            a = b
            b = next
            j = j + 1
        }
        return b
    }
"""
    return prefix + marker + original.split(marker)[1]


def build_args(arm):
    if arm in ("kodo", "kodo_iterative"):
        return ["kodoc", "build", "program.ko", "-o", "app"]
    return ["compiler", "build", "program.spx", "--target", "native", "-o", "app"]


def validate_receipt(report):
    require(
        type(report) is dict
        and report.get("schema") == "semaprax.kodo-batched-native.v1",
        "receipt schema",
    )
    rows = report.get("rows")
    require(
        type(rows) is list
        and len(rows) == sum(2 * len(scales(w)) for w, _, _ in PAIRS),
        "row count",
    )
    expected_keys = {
        (w, arm, n) for w, a, b in PAIRS for arm in (a, b) for n in scales(w)
    }
    seen = set()
    indexed = {}
    for row in rows:
        require(type(row) is dict and type(row.get("iterations")) is int, "row type")
        key = (row.get("workload"), row.get("arm"), row["iterations"])
        require(key in expected_keys and key not in seen, "row identity")
        require(row.get("build") == build_args(key[1]), "build command")
        seen.add(key)
        indexed[key] = row
        require(
            type(row.get("checksum")) is int
            and row["checksum"] == expected(key[0], key[2]),
            "checksum",
        )
        samples = row.get("samples_ns")
        require(
            type(samples) is list
            and len(samples) == (SAMPLES)
            and all(type(n) is int and n > 0 for n in samples),
            "samples",
        )
        require(row.get("median_ns") == statistics.median(samples), "median")
        for field in ("source_sha256", "binary_sha256", "stdout_sha256"):
            require(
                type(row.get(field)) is str
                and re.fullmatch(r"sha256:[0-9a-f]{64}", row[field]) is not None,
                "hash",
            )
        require(
            row["stdout_sha256"] == sha(f"{row['checksum']}\n".encode()), "output hash"
        )
    controls = report.get("controls")
    require(type(controls) is list and len(controls) == 2, "missing negative controls")
    for item, arm in zip(controls, ("semaprax", "kodo"), strict=True):
        base = indexed[("gcd", arm, 250)]
        value = expected("gcd", 250, changed=True)
        require(
            item["arm"] == arm
            and item["build"] == build_args(arm)
            and item["iterations"] == 250
            and item["change"] == "return gcd + 1"
            and item["checksum"] == value
            and value != base["checksum"]
            and item["stdout_sha256"] == sha(f"{value}\n".encode())
            and type(item["exit"]) is int
            and item["exit"] == 0
            and all(
                item[field] != base[field]
                and re.fullmatch(r"sha256:[0-9a-f]{64}", item[field])
                for field in ("source_sha256", "binary_sha256")
            ),
            "GCD negative control",
        )
    events = report.get("events")
    require(type(events) is list, "events")
    planned = []
    for workload, a, b in PAIRS:
        for count in scales(workload):
            for repeat in range(SAMPLES + 1):
                for arm in (a, b) if repeat % 2 == 0 else (b, a):
                    planned.append((workload, arm, count, repeat))
    require(len(events) == len(planned), "event count")
    captured = {key: [] for key in expected_keys}
    for event, (workload, arm, count, repeat) in zip(events, planned, strict=True):
        require(
            type(event) is dict
            and event.get("workload") == workload
            and event.get("arm") == arm
            and type(event.get("iterations")) is int
            and event["iterations"] == count
            and type(event.get("round")) is int
            and event["round"] == repeat
            and type(event.get("elapsed_ns")) is int
            and event["elapsed_ns"] > 0
            and type(event.get("exit")) is int
            and event["exit"] == 0
            and all(
                event.get(field) == indexed[(workload, arm, count)][field]
                for field in ("source_sha256", "binary_sha256")
            )
            and event.get("stdout_sha256")
            == indexed[(workload, arm, count)]["stdout_sha256"],
            "event drift",
        )
        if repeat > 0:
            captured[(workload, arm, count)].append(event["elapsed_ns"])
    require(
        all(indexed[key]["samples_ns"] == captured[key] for key in expected_keys),
        "sample order",
    )
    return True


def observe(command, work, timeout, *, listing=False):
    """Blocking wait avoids poll-backoff artifacts in short native trials."""
    require(timeout > 0, "benchmark deadline")

    def expired(signum, frame):
        raise TimeoutError("native trial timed out")

    env = {"PATH": os.defpath, "LC_ALL": "C", "TMPDIR": str(work), "HOME": str(work)}
    with (
        tempfile.TemporaryFile(dir=work) as out,
        tempfile.TemporaryFile(dir=work) as err,
    ):
        old = signal.signal(signal.SIGALRM, expired)
        try:
            start = time.monotonic_ns()
            with subprocess.Popen(
                command,
                cwd=work,
                env=env,
                stdin=subprocess.DEVNULL,
                stdout=out,
                stderr=err,
                start_new_session=True,
            ) as child:
                try:
                    signal.setitimer(signal.ITIMER_REAL, timeout)
                    status = child.wait()
                    elapsed = time.monotonic_ns() - start
                finally:
                    signal.setitimer(signal.ITIMER_REAL, 0)
                    if child.poll() is None:
                        try:
                            os.killpg(child.pid, signal.SIGKILL)
                        except ProcessLookupError:
                            pass
        finally:
            signal.signal(signal.SIGALRM, old)
        size = out.tell()
        require(
            size <= (256 * 1024 * 1024 if listing else 65536) and err.tell() <= 65536,
            "output limit",
        )
        out.seek(0)
        err.seek(0)
        return SimpleNamespace(
            status=status,
            stdout=out.read(128 * 1024),
            stderr=err.read(65536),
            size=size,
        ), elapsed


def replay(args):
    paths = (
        args.compiler,
        args.kodo,
        args.kodoc,
        args.runtime,
        args.z3_library,
        args.scratch,
    )
    require(all(p.is_absolute() for p in paths), "absolute paths required")
    require(
        args.kodo.is_dir()
        and args.scratch.is_dir()
        and all(
            p.is_file()
            for p in (args.compiler, args.kodoc, args.runtime, args.z3_library)
        ),
        "missing tool",
    )
    tempfile.tempdir = str(args.scratch)
    os.environ["TMPDIR"] = str(args.scratch)
    tools = {
        name: file_sha(getattr(args, name))
        for name in ("compiler", "kodoc", "runtime", "z3_library")
    }
    _, ko_gcd, _, gcd_identity = inputs(args.kodo, "v008-gcd")
    _, ko_fib, _, fib_identity = inputs(args.kodo, "v007-fibonacci")
    fixtures = {
        "gcd": (PARENT / "v008.spx").read_bytes(),
        "fib": (PARENT / "v007.spx").read_bytes(),
        "sqrt": (PARENT / "v010.spx").read_bytes(),
        "sqrt_alt": (PARENT / "scalar_alternatives/v010.spx").read_bytes(),
    }
    iterative = iterative_kodo(ko_fib)
    start = time.monotonic()
    rows, events, artifacts = [], [], {}
    with tempfile.TemporaryDirectory(prefix="kodo-batched-", dir=args.scratch) as root:
        root = Path(root)

        def execute(command, cwd, timeout):
            remaining = DEADLINE - (time.monotonic() - start)
            require(remaining > 0, "overall benchmark deadline")
            before = time.monotonic_ns()
            result = run(
                [str(x) for x in command],
                cwd,
                timeout=min(timeout, remaining),
                max_stdout=65536,
            )
            return result, time.monotonic_ns() - before

        def build_program(work, arm, source):
            kodo = arm in ("kodo", "kodo_iterative")
            path = work / ("program.ko" if kodo else "program.spx")
            path.write_bytes(source)
            binary = work / "app"
            build = build_args(arm)
            command = [getattr(args, build[0]), *build[1:]]
            if kodo:
                # native_pairs expects the local runtime and Z3 library in the child environment.
                result = kodo_build(
                    command,
                    work,
                    args,
                    min(90, DEADLINE - (time.monotonic() - start)),
                )
            else:
                result, _ = execute(command, work, 90)
            require(
                result.status == 0 and binary.is_file() and not binary.is_symlink(),
                f"native build failed for {work.name}: {(result.stderr + result.stdout)[:800]!r}",
            )
            return build, binary

        for workload, arm_a, arm_b in PAIRS:
            for arm in (arm_a, arm_b):
                for count in scales(workload):
                    work = root / f"{workload}-{arm}-{count}"
                    work.mkdir()
                    kodo = arm in ("kodo", "kodo_iterative")
                    if kodo:
                        source = kodo_source(
                            ko_gcd
                            if workload == "gcd"
                            else (ko_fib if workload == "fib_recursive" else iterative),
                            workload,
                            count,
                        )
                    else:
                        base = fixtures[
                            "sqrt_alt"
                            if arm == "semaprax_alternative"
                            else workload.removesuffix("_recursive")
                        ]
                        source = spx_source(base, workload, count)
                    build, binary = build_program(work, arm, source)
                    checksum = expected(workload, count)
                    row = {
                        "build": build,
                        "workload": workload,
                        "arm": arm,
                        "iterations": count,
                        "checksum": checksum,
                        "source_sha256": sha(source),
                        "binary_sha256": file_sha(binary),
                        "stdout_sha256": sha(f"{checksum}\n".encode()),
                        "samples_ns": [],
                    }
                    rows.append(row)
                    artifacts[(workload, arm, count)] = (work, binary, source, row)
        # Every active observation is paired and the first arm alternates by round.
        for workload, a, b in PAIRS:
            for count in scales(workload):
                for repeat in range(SAMPLES + 1):
                    for arm in (a, b) if repeat % 2 == 0 else (b, a):
                        work, binary, source, row = artifacts[(workload, arm, count)]
                        result, elapsed = observe(
                            [binary],
                            work,
                            min(10, DEADLINE - (time.monotonic() - start)),
                        )
                        require(
                            result.status == 0
                            and not result.stderr
                            and result.stdout == f"{row['checksum']}\n".encode(),
                            "batch result mismatch",
                        )
                        require(
                            (
                                work
                                / (
                                    "program.ko"
                                    if arm in ("kodo", "kodo_iterative")
                                    else "program.spx"
                                )
                            ).read_bytes()
                            == source,
                            "source drift",
                        )
                        require(
                            file_sha(binary) == row["binary_sha256"], "binary drift"
                        )
                        events.append(
                            {
                                "exit": result.status,
                                "source_sha256": sha(source),
                                "binary_sha256": row["binary_sha256"],
                                "workload": workload,
                                "arm": arm,
                                "iterations": count,
                                "round": repeat,
                                "elapsed_ns": elapsed,
                                "stdout_sha256": sha(result.stdout),
                            }
                        )
                        if repeat > 0:
                            row["samples_ns"].append(elapsed)
        controls = []
        for arm, name in (
            ("semaprax", b"    left\n}"),
            ("kodo", b"        return x\n"),
        ):
            work = root / ("changed-" + arm)
            work.mkdir()
            _, _, source, row = artifacts[("gcd", arm, 250)]
            require(source.count(name) == 1, "GCD result shape")
            mutant = source.replace(name, name.replace(b"\n", b" + 1\n"))
            build, binary = build_program(work, arm, mutant)
            result, _ = observe(
                [binary], work, min(10, DEADLINE - (time.monotonic() - start))
            )
            checksum = expected("gcd", 250, changed=True)
            require(
                result.status == 0
                and not result.stderr
                and result.stdout == f"{checksum}\n".encode()
                and checksum != row["checksum"],
                "mutated GCD control",
            )
            controls.append(
                dict(
                    arm=arm,
                    build=build,
                    iterations=250,
                    change="return gcd + 1",
                    checksum=checksum,
                    stdout_sha256=sha(result.stdout),
                    source_sha256=sha(mutant),
                    binary_sha256=file_sha(binary),
                    exit=result.status,
                )
            )
        audit = inspect_binaries(artifacts, start)
        require(time.monotonic() - start < DEADLINE, "overall benchmark deadline")
    for row in rows:
        row["median_ns"] = statistics.median(row["samples_ns"])
    require(
        tools == {name: file_sha(getattr(args, name)) for name in tools}, "tool drift"
    )
    report = {
        "schema": "semaprax.kodo-batched-native.v1",
        "runner_sha256": file_sha(Path(__file__)),
        "upstream": PIN,
        "tools": tools,
        "upstream_identities": [gcd_identity, fib_identity],
        "samples_per_arm": SAMPLES,
        "timer": "monotonic_ns before spawn through blocking wait, SIGALRM deadline",
        "ranking": None,
        "elision": "not established by checksum or disassembly listing",
        "audit": audit,
        "controls": controls,
        "rows": rows,
        "events": events,
    }
    validate_receipt(report)
    return report


def kodo_build(command, work, args, timeout):

    require(timeout > 0, "overall benchmark deadline")
    env = {
        "PATH": os.defpath,
        "LC_ALL": "C",
        "HOME": str(work),
        "TMPDIR": str(work),
        "KODO_RUNTIME_LIB": str(args.runtime),
        "DYLD_LIBRARY_PATH": str(args.z3_library.parent),
        "CLANG_MODULE_CACHE_PATH": str(work / "clang-cache"),
    }
    # File-backed capture limits resident memory even if a compiler misbehaves.
    with (
        tempfile.TemporaryFile(dir=work) as out,
        tempfile.TemporaryFile(dir=work) as err,
    ):
        proc = subprocess.run(
            [str(x) for x in command],
            cwd=work,
            env=env,
            stdin=subprocess.DEVNULL,
            stdout=out,
            stderr=err,
            timeout=timeout,
        )
        require(out.tell() <= 65536 and err.tell() <= 65536, "compiler output limit")
        out.seek(0)
        err.seek(0)
        return SimpleNamespace(
            status=proc.returncode, stdout=out.read(), stderr=err.read()
        )


def inspect_binaries(artifacts, start):
    tool = shutil.which("otool") or shutil.which("objdump")
    if tool is None:
        return {"status": "unavailable", "verdict": "unknown"}
    tool = Path(tool).resolve()
    option = "-tvV" if tool.name == "otool" else "-d"
    listings = []
    for (workload, arm, count), (work, binary, _, row) in artifacts.items():
        if count != scales(workload)[-1]:
            continue
        try:
            result, _ = observe(
                [tool, option, binary.name],
                work,
                min(12, DEADLINE - (time.monotonic() - start)),
                listing=True,
            )
        except Exception as error:
            listings.append(
                {
                    "workload": workload,
                    "arm": arm,
                    "status": "failed",
                    "error": type(error).__name__,
                }
            )
            continue
        lines = result.stdout.decode("utf-8", "replace").splitlines()
        selected = [
            line[:240]
            for line in lines
            if re.search(r"\b(?:callq?|bl|blr|idivq?|sdiv|udiv|imulq?|mul)\b", line)
        ]
        listings.append(
            {
                "workload": workload,
                "arm": arm,
                "status": result.status,
                "binary_sha256": row["binary_sha256"],
                "prefix_sha256": sha(result.stdout),
                "prefix_bytes": len(result.stdout),
                "truncated": result.size > len(result.stdout),
                "listing_bytes": result.size,
                "candidate_instruction_lines": selected[:32],
                "omitted_instruction_lines": max(0, len(selected) - 32),
            }
        )
    return {
        "status": "recorded",
        "tool_sha256": file_sha(tool),
        "option": option,
        "verdict": "unknown",
        "listings": listings,
    }


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    for name in ("compiler", "kodo", "kodoc", "runtime", "z3-library", "scratch"):
        parser.add_argument("--" + name, type=Path, required=True)
    args = parser.parse_args()
    print(json.dumps(replay(args), indent=2, sort_keys=True))
