"""Measure standalone scoped pairs against the same emitter's unbound dispatch.

Run with trusted local compilers and a fresh, empty scratch directory.
The two schedules are the exact archived #3391 SEMAPRAX pair sources.
"""
import argparse
import json
import os
from pathlib import Path
import platform
import re
import shutil
import statistics
import subprocess
import sys

sys.path.insert(0, str(Path(__file__).resolve().parent))
from reachable_pair import WRAPPER
from worker_reuse import BATCH, PIN, RECEIPT, identity, need, oracle, replace, started


def harness(unit):
    # Choose the scope binding outside the measured interval. Both cases
    # run the same machine code and create a fresh context per invocation.
    source = started(unit)
    source = replace(source, "static int once(int64_t *out) {",
                     "static int bind_scope;\nstatic int once(int64_t *out) {")
    # Keep the original #3501 compiler replayable alongside #3502. Refuse
    # ambiguous output instead of disabling both possible bindings.
    bindings = [name for name in ("spx_pair_owner", "spx_ctx.pair_scope")
                if f"{name} = &spx_scope;" in source]
    need(len(bindings) == 1, "expected one standalone pair binding")
    source = replace(source, f"{bindings[0]} = &spx_scope;",
                     f"{bindings[0]} = bind_scope ? &spx_scope : NULL;")
    return replace(source, "int main(void) {", """int main(int argc, char **argv) {
    if (argc != 2) abort();
    bind_scope = strcmp(argv[1], "bound") == 0;
    if (!bind_scope && strcmp(argv[1], "fresh")) abort();""")


def run(args):
    raw = RECEIPT.read_bytes()
    need(identity(raw)["sha256"] == PIN, "archived pair receipt drift")
    archive = json.loads(raw)["schedules"]
    root = args.scratch.resolve(strict=True)
    spx = args.semaprax.resolve(strict=True)
    need(re.fullmatch("[0-9a-f]{40}", args.revision), "full compiler revision required")
    need(not any(root.iterdir()), "fresh work directory required")
    clang = Path(shutil.which("clang") or "").absolute()
    need(clang.is_file(), "missing clang")
    wrapper = root / "clang"
    wrapper.write_text(WRAPPER)
    wrapper.chmod(0o700)
    env = dict(PATH=str(root) + os.pathsep + os.environ["PATH"], HOME=str(root),
               TMPDIR=str(root), REAL_CLANG=str(clang), LC_ALL="C",
               CLANG_MODULE_CACHE_PATH=str(root / "modules"))

    def command(*argv, **extra):
        p = subprocess.run(argv, cwd=root, env={**env, **extra}, capture_output=True,
                           stdin=subprocess.DEVNULL, timeout=60)
        need(p.returncode == 0 and not p.stderr, (p.returncode, p.stderr[:2000]))
        return p.stdout

    report = dict(schema="semaprax.standalone-pair.v1", authority=False, revision=args.revision,
                  compiler=identity(spx.read_bytes()), clang=command(clang, "--version").decode().splitlines()[0],
                  platform=platform.system(), machine=platform.machine(), batch=BATCH, schedules={})
    for schedule in ("once", "all"):
        work = root / schedule
        work.mkdir()
        source = work / "pair.spx"
        pin = archive[schedule]["arms"]["pair.spx"]
        source.write_bytes(pin["text"].encode())
        need(identity(source.read_bytes()) == pin["source"], "archived source drift")
        expected, inputs = oracle(schedule)
        exe = work / "original"
        command(spx, "build", source, "--target", "native", "-o", exe, OBSERVE=str(exe))
        need(command(exe) == f"{expected}\n".encode(), "standalone output drift")
        unit = exe.with_suffix(".c").read_text()
        flags = exe.with_suffix(".flags").read_text().splitlines()
        need(flags[-2] == "-o" and flags[-3].endswith(".c")
             and flags[:-3] == pin["clang_flags"][:-3], "compiler flag drift")
        comparison = work / "measure.c"
        comparison.write_text(harness(unit))
        command(clang, *flags[:-3], comparison, "-o", work / "measure")
        report["schedules"][schedule] = dict(source=pin["source"], flags=flags[:-3],
            generated=identity(unit.encode()), harness=identity(comparison.read_bytes()),
            binary=identity((work / "measure").read_bytes()), splits=len(inputs),
            expected=expected, samples=[])

    for schedule, row in report["schedules"].items():
        def sample(mode):
            ns, _, results = command(root / schedule / "measure", mode).partition(b"\n")
            need(ns.isdigit() and int(ns) > 0, "missing elapsed time")
            need(results == f"{row['expected']}\n".encode() * BATCH, "batch output drift")
            return dict(mode=mode, batch_ns=int(ns))

        modes = ("fresh", "bound")
        row["warmup"] = [sample(mode) for mode in modes]
        for index in range(8):
            row["samples"].extend(sample(mode) for mode in (modes if index % 2 == 0 else modes[::-1]))
        row["median_ns_per_entry"] = {
            mode: statistics.median(x["batch_ns"] for x in row["samples"] if x["mode"] == mode) / BATCH
            for mode in modes
        }
    return report


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--scratch", type=Path, required=True)
    parser.add_argument("--semaprax", type=Path, required=True)
    parser.add_argument("--revision", required=True)
    print(json.dumps(run(parser.parse_args()), indent=2, sort_keys=True))
