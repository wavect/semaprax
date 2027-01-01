"""Compare trusted local #3391 Bend, #3501 and current standalone pair programs.

Use an empty scratch directory. The archived executables are pinned macOS arm64
artifacts. The supplied revision identifies the caller's current compiler build.
"""
import argparse
import itertools
import json
import os
from pathlib import Path
import platform
import re
import shutil
import statistics
import subprocess
import sys
import time

sys.path.insert(0, str(Path(__file__).resolve().parent))
from reachable_pair import WRAPPER, identity
from worker_reuse import PIN, RECEIPT, need, oracle

PREVIOUS = RECEIPT.with_name("standalone-pair-v1.json")
PREVIOUS_PIN = "944a3997facd79d558934199e33bb2e95a19e5fc4276019621da65e7616dbfde"
# #3501's receipt identifies the instrumented started-process harness. Pin
# the unmodified output from that same build separately for process timing.
ORIGINAL = {
    "once": "487d3a364d6e22e4d17dfe8d094207b3d68f6ccfdad73613fdaa8893f333f5d0",
    "all": "5985aea0be69677df546bc6558102c689958e1f216838b5a300cf2f6b041b300",
}
ARMS = ("bend", "previous", "current")


def prepare(args, work, active, prior, env):
    schedule = work.name
    work.mkdir()
    bend, spx = active["arms"]["pair.bend"], active["arms"]["pair.spx"]
    expected, inputs = oracle(schedule)
    need(active["expected"] == f"{expected}\n" and prior["expected"] == expected
         and prior["splits"] == len(inputs), "schedule drift")
    source = work / "pair.spx"
    source.write_bytes(spx["text"].encode())
    need(identity(source) == spx["source"] == prior["source"], "pair source drift")

    shutil.copyfile(args.archive / schedule / "arm3", work / "bend")
    shutil.copyfile(args.previous / schedule / "original", work / "previous")
    generated = identity(args.previous / schedule / "original.c")
    need(identity(work / "bend") == bend["binary"], "Bend binary drift")
    need(generated == prior["generated"], "previous generated C drift")
    need(identity(work / "previous")["sha256"] == ORIGINAL[schedule], "previous binary drift")
    for arm in ("bend", "previous"):
        (work / arm).chmod(0o700)

    exe = work / "current"
    subprocess.run([args.semaprax, "build", source, "--target", "native", "-o", exe],
                   cwd=work, env=dict(env, OBSERVE=str(exe)), stdin=subprocess.DEVNULL,
                   stdout=subprocess.DEVNULL, check=True, timeout=60)
    flags = exe.with_suffix(".flags").read_text().splitlines()
    need(len(flags) >= 3 and flags[-2] == "-o" and flags[-3].endswith(".c")
         and flags[:-3] == spx["clang_flags"][:-3] == prior["flags"], "Clang flag drift")
    arms = {
        "bend": dict(source=bend["source"], generated=bend["translation_unit"],
                     flags=bend["clang_flags"]),
        "previous": dict(source=prior["source"], generated=generated, flags=prior["flags"]),
        "current": dict(source=identity(source), generated=identity(exe.with_suffix(".c")),
                        flags=flags[:-3]),
    }
    for arm in ARMS:
        arms[arm]["source_tokens"] = (bend if arm == "bend" else spx)["tokens"]
        path = work / arm
        arms[arm]["binary"] = identity(path)
        # Compare segment accounting separately from file length. These
        # exact archived executables are arm64 Mach-O and use Apple size.
        listing = subprocess.check_output(["/usr/bin/size", "-m", path],
                                          env=env, text=True, timeout=15)
        segments = re.findall(r"^Segment (\w+): (\d+)", listing, re.MULTILINE)
        need(any(k == "__TEXT" for k, _ in segments), "missing Mach-O segments")
        arms[arm]["segments"] = {k: int(v) for k, v in segments}
        arms[arm]["tls_sections"] = re.findall(r"Section (__thread_\w+):", listing)

    return dict(expected=expected, splits=len(inputs), arms=arms)


def measure(work, row, env):
    expected = f"{row['expected']}\n".encode()

    def sample(arm):
        argv = [work / arm]
        start = time.perf_counter_ns()
        process = subprocess.run(argv, cwd=work, env=env, stdin=subprocess.DEVNULL,
                                 capture_output=True, timeout=60, check=True)
        elapsed = time.perf_counter_ns() - start
        need(process.stdout == expected and not process.stderr, f"{work.name}/{arm} output drift")
        return dict(arm=arm, elapsed_ns=elapsed)

    row["warmup"] = [sample(arm) for arm in ARMS]
    row["samples"] = [sample(arm) for order in itertools.permutations(ARMS) for arm in order]
    row["median_ns"] = {
        arm: statistics.median(s["elapsed_ns"] for s in row["samples"] if s["arm"] == arm)
        for arm in ARMS
    }
    for arm in ARMS:
        need(identity(work / arm) == row["arms"][arm]["binary"], "executable changed")


def run(args):
    need(re.fullmatch("[0-9a-f]{40}", args.revision), "full compiler revision required")
    root = args.scratch.resolve(strict=True)
    need(not any(root.iterdir()), "empty scratch directory required")
    args.semaprax = args.semaprax.resolve(strict=True)
    need(identity(RECEIPT)["sha256"] == PIN and identity(PREVIOUS)["sha256"] == PREVIOUS_PIN,
         "reference receipt drift")
    active = json.loads(RECEIPT.read_bytes())
    prior = json.loads(PREVIOUS.read_bytes())
    clang = Path(shutil.which("clang") or "").absolute()
    need(clang.is_file(), "missing clang")
    need(platform.system() == "Darwin" and platform.machine() == "arm64", "arm64 macOS required")
    wrapper = root / "clang"
    wrapper.write_text(WRAPPER)
    wrapper.chmod(0o700)
    env = dict(PATH=str(root) + os.pathsep + os.environ["PATH"], HOME=str(root),
               TMPDIR=str(root), REAL_CLANG=str(clang), LC_ALL="C", BENDRTS="--threads 2",
               CLANG_MODULE_CACHE_PATH=str(root / "modules"))
    version = subprocess.check_output([clang, "--version"], env=env, timeout=15)
    report = dict(schema="semaprax.compare-pair-entries.v1", authority=False,
                  scope="fresh process including startup, stdout capture and exit",
                  driver=identity(Path(__file__)), active_receipt_sha256=PIN,
                  previous_receipt_sha256=PREVIOUS_PIN, bend_revision=active["bend_revision"],
                  previous_revision=prior["revision"], supplied_semaprax_revision=args.revision,
                  compiler=identity(args.semaprax), clang=version.decode().splitlines()[0],
                  platform=platform.system(), release=platform.release(), machine=platform.machine(),
                  python=platform.python_version(), bendrts=env["BENDRTS"], schedules={})
    need(report["clang"] == prior["clang"], "Clang version drift")
    need(report["bendrts"] == active["bendrts"], "Bend thread setting drift")
    for schedule in ORIGINAL:
        report["schedules"][schedule] = prepare(
            args, root / schedule, active["schedules"][schedule], prior["schedules"][schedule], env)
    for schedule, row in report["schedules"].items():
        measure(root / schedule, row, env)
    need(identity(args.semaprax) == report["compiler"], "compiler changed")
    return report


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for key in ("archive", "previous", "scratch", "semaprax"):
        parser.add_argument("--" + key, type=Path, required=True)
    parser.add_argument("--revision", required=True)
    print(json.dumps(run(parser.parse_args()), sort_keys=True, separators=(",", ":")))
