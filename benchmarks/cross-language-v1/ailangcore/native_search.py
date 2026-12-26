"""Time two trusted SEMAPRAX native.c captures on identical byte-search cases."""

import argparse
import hashlib
import json
import os
from pathlib import Path
import platform
import shutil
import statistics
import subprocess
import tempfile


OPS = ("find_owner", "find_view", "contains_owner", "contains_view")
FLAGS = ["-std=c11", "-O2", "-Wall", "-Wextra", "-Werror", "-DSPX_NO_ENTRY_WRAPPER"]
ROUNDS = 11
WARMUP = 4


def digest(data):
    return hashlib.sha256(data).hexdigest()


def cases():
    yield "small", b'{"name":"agent","active":true}', b'"active"', 16384
    yield "early", b"key=" + b"x" * (16384 - 4), b"key=", 16384
    for n in (4096, 8192, 16384):
        needle = ("é" * (n // 8 - 1) + "ê").encode()
        for case, last in (("miss", "é"), ("late", "ê")):
            text = ("é" * (n // 2 - 1) + last).encode()
            yield case, text, needle, 8


def workload():
    wire = bytearray()
    trials = []
    for case, text, needle, repetitions in cases():
        expected = text.find(needle)
        if case in ("miss", "late") and expected != (-1 if case == "miss" else len(text) - len(needle)):
            raise ValueError("unexpected repeated-prefix fixture")
        wire.extend(f"{len(text)} {len(needle)} {repetitions} {WARMUP} {expected}\n".encode())
        wire.extend(text)
        wire.extend(needle)
        for op in OPS:
            trials.append({
                "case": case, "op": op, "textBytes": len(text), "needleBytes": len(needle),
                "expected": expected if op.startswith("find") else int(expected >= 0),
                "repetitions": repetitions, "blockNs": {"before": [], "after": []},
            })
    return bytes(wire), trials


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("before", type=Path)
    parser.add_argument("after", type=Path)
    parser.add_argument("--clang", default="clang")
    args = parser.parse_args()
    clang = shutil.which(args.clang)
    if not clang:
        raise SystemExit("clang not found")
    clang = os.path.abspath(clang)
    captures = {"before": args.before.read_bytes(), "after": args.after.read_bytes()}
    if captures["before"] == captures["after"]:
        raise ValueError("identical captures")
    harness = Path(__file__).with_suffix(".c").read_bytes()
    wire, trials = workload()
    with tempfile.TemporaryDirectory(prefix="native-search-") as root:
        env = dict(os.environ, TMPDIR=root)
        for tag, source in captures.items():
            (Path(root) / "native.c").write_bytes(source)
            (Path(root) / "probe.c").write_bytes(harness)
            subprocess.run([clang, *FLAGS, "probe.c", "-o", tag], cwd=root,
                           check=True, timeout=60, env=env)
        for i in range(ROUNDS):
            for tag in (("after", "before") if i % 2 else ("before", "after")):
                run = subprocess.run([str(Path(root) / tag)], input=wire, cwd=root,
                                     capture_output=True, timeout=10, check=True, env=env)
                lines = run.stdout.splitlines()
                if run.stderr or len(lines) != len(trials):
                    raise ValueError(f"{tag}: unexpected timing stream")
                for j, (row, line) in enumerate(zip(trials, lines, strict=True)):
                    op, value, ns = map(int, line.split())
                    if op != j % len(OPS) or value != row["expected"] or ns <= 0:
                        raise ValueError(f"{tag}: invalid observation at row {j}")
                    row["blockNs"][tag].append(ns)
    for row in trials:
        for tag, samples in row["blockNs"].items():
            row[tag + "Ns"] = statistics.median(samples) / row["repetitions"]
    result = {
        "clang": subprocess.check_output([clang, "--version"], timeout=10).decode().splitlines()[0],
        "platform": platform.system(), "machine": platform.machine(), "flags": FLAGS,
        "clock": "CLOCK_MONOTONIC", "rounds": ROUNDS, "warmup": WARMUP,
        "before": digest(captures["before"]), "after": digest(captures["after"]),
        "harness": digest(harness), "driver": digest(Path(__file__).read_bytes()),
        "input": digest(wire), "trials": trials,
    }
    print(json.dumps(result, indent=2))


if __name__ == "__main__":
    main()
