"""#3391. Run with trusted local compilers, pinned offline tokenizers and empty scratch.

Eight serial builds, then four untimed instrumented copies. Only the original
programs enter the balanced timing blocks. These are fresh process durations,
including output and startup. They cannot isolate launch latency, prove
overlap, or rule out simplification of a closed calculation by the optimizer.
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
import time

HERE = Path(__file__).resolve().parent
sys.path[:0] = [str(HERE), str(HERE.parent / "cross-language-v1")]
from reachable_pair import ARMS, BEND, FIXTURES, ORDER, WRAPPER, identity, require
from repair_context.common import PINNED_TOKENIZERS, TokenCounter

BASE = HERE / "evidence/reachable-pair-v1.json"
SCHEDULES = ("once", "all")


def change(text, before, after):
    require(text.count(before) == 1, f"expected one {before!r}")
    return text.replace(before, after)


def sources(schedule):
    """Edit the same two caller sites. Leave the two leaf bodies intact."""
    pins = json.loads(BASE.read_bytes())["arms"]
    result = {}
    for name in ARMS:
        path = FIXTURES / name
        require(identity(path) == pins[name]["source"], "fixture drift")
        text = path.read_bytes().decode()
        if name.endswith(".spx"):
            text = change(text, "step(n: i64, acc: i64, rare:", "step(n: i64, rare:")
            text = change(text, "pair.left +" if name.startswith("pair") else "low(n) +",
                          "pair.left * 3 +" if name.startswith("pair") else "low(n) * 3 +")
            text = change(text, "(acc * 31 + n) % 4294967296", "n")
            text = change(text, "acc = step(remaining, acc, rare);",
                          "let n = acc / 2 + remaining;\n"
                          "        let term = step(n, rare || remaining == 17);\n"
                          "        acc = (acc * 30 + term) % 4294967296;")
            text = change(text, "12000000, false", "32, " + ("false" if schedule == "once" else "true"))
        else:
            text = change(text, "step(+n: U32, acc: U32, rare:", "step(+n: U32, rare:")
            text = change(text, "(a + b : U32)", "((a * 3 : U32) + b : U32)")
            text = change(text, "((acc * 31 : U32) + n : U32)", "n")
            text = change(text, "count: Nat, acc:", "count: Nat, +acc:")
            text = change(text, "walk(rest, step(U32.from_nat(rest), acc, rare), rare)",
                          "+i = U32.from_nat(rest)\n"
                          "      term = step(((acc / 2 : U32) + i : U32), Bool.or(rare, U32.is_eq(i, 17)))\n"
                          "      walk(rest, ((acc * 30 : U32) + term : U32), rare)")
            text = change(text, "12000000n, 1, False{}", "32n, 1, " +
                          ("False{}" if schedule == "once" else "True{}"))
        result[name] = text
    require(change(result["pair.spx"], "let pair = parallel(low(n), high(n)); pair.left * 3 + pair.right",
                   "low(n) * 3 + high(n)") == result["plain.spx"], "SPX arms")
    require(change(result["pair.bend"], "a b = low(n) high(n)", "a = low(n)\n      b = high(n)")
            == result["plain.bend"], "Bend arms")
    return result


def oracle(schedule, skip=None):
    # Using 31 again would make the all-split update nearly 32 * acc.
    # Losing all high bits can then hide an omitted early split. Use 30
    # in both languages and check sensitivity at every taken step.
    # 3 floor(x/2) + ceil(x/2) = 2x - (x mod 2). The SPX unreduced
    # intermediates are bounded by 33*(2^32-1), safely below i64::MAX.
    acc, inputs = 1, []
    for i in reversed(range(32)):
        x = (acc >> 1) + i
        term = x
        if (schedule == "all" or i == 17) and i != skip:
            inputs.append(x)
            term = 2 * x - (x & 1)
        acc = (acc * 30 + term) & 0xFFFF_FFFF
    return f"{acc}\n", inputs


# Each leaf records the actual argument and a process-local TLS serial.
# Comparing serials after settlement avoids retaining expired pthread IDs.
PROBE = r"""
#include <stdlib.h>
#include <stdio.h>
#include <stdatomic.h>
static atomic_uint ap_count[2], ap_next, ap_dispatch, ap_join;
static _Thread_local unsigned ap_serial;
static atomic_uint ap_thread[2][32], ap_value[2][32];
static void ap_leaf(unsigned side, unsigned value) {
    unsigned i = atomic_fetch_add(&ap_count[side], 1);
    if (i >= 32) abort();
    if (!ap_serial) ap_serial = 1 + atomic_fetch_add(&ap_next, 1);
    ap_thread[side][i] = ap_serial;
    ap_value[side][i] = value;
}
static void ap_report(void) {
    fprintf(stderr, "%u %u\n", atomic_load(&ap_dispatch), atomic_load(&ap_join));
    for (unsigned side = 0; side < 2; side++)
        for (unsigned i = 0; i < atomic_load(&ap_count[side]); i++)
            fprintf(stderr, "%u %u %u\n", side, atomic_load(&ap_value[side][i]),
                    atomic_load(&ap_thread[side][i]));
}
"""


def instrument(unit, bend):
    header = "#include <stdint.h>"
    require(header in unit, "missing C header")
    unit = unit.replace(header, header + "\n" + PROBE, 1)
    main = "int main(int argc, char** argv) {" if bend else "int main(void) {"
    unit = change(unit, main, main + "\n    if (atexit(ap_report)) abort();")
    for side, leaf in enumerate(("low", "high")):
        if bend:
            site, arg = f"WL_CASE(FID_{leaf})", "r0"
        else:
            symbol = ("dispatch." + leaf).encode().hex()
            site = (f"spx_decl_{symbol}(struct spx_context *spx_ctx, int64_t spx_param_0, "
                    "int64_t *spx_result_out) {")
            arg = "spx_param_0"
        unit = change(unit, site, f"{site}\n    ap_leaf({side}, (unsigned){arg});")
    if bend:
        # Count actual two-child task returns separately from continuation
        # entries. A sequential fallback also uses the join continuation.
        # There is also a zero-child continuation return for this FID.
        # Bind the return to the exact two-child allocation in FID_step.
        sites = re.findall(r"u64 (\w+) = task_node\(e, FID_step_j0, WL_CONT, WL_IDX, 2\);", unit)
        require(len(sites) == 1, "unique two-child Bend fork")
        fork = f"return term_tsk(FID_step_j0, {sites[0]});"
        join = "WL_CASE(FID_step_j0)"
    else:
        fork = "if (pthread_create(&worker, NULL, spx_pair_worker, &job) == 0) {"
        join = 'spx_runtime_invariant_failure("scoped worker join");'
    if bend:
        unit = change(unit, fork, "atomic_fetch_add(&ap_dispatch, 1);\n        " + fork)
    else:
        unit = change(unit, fork, fork + "\n            atomic_fetch_add(&ap_dispatch, 1);")
    return change(unit, join, join + "\n            atomic_fetch_add(&ap_join, 1);")


def dispatch(stderr, inputs, bend):
    lines = stderr.splitlines()
    require(len(lines) == 1 + 2 * len(inputs), "probe line count")
    launched, joins = map(int, lines[0].split())
    require(0 <= launched <= len(inputs) and joins == (len(inputs) if bend else launched),
            "dispatch counters")
    ids = []
    for side in range(2):
        ids.append([])
        for x in inputs:
            row = lines[1 + side * len(inputs) + len(ids[-1])]
            lane, value, thread = map(int, row.split())
            require(lane == side and value == x and thread > 0, "leaf argument or order")
            ids[-1].append(thread)
    different = sum(a != b for a, b in zip(*ids))
    if not bend:
        require(different == launched, "pthread dispatch")
    return dict(different_thread_pairs=different, **(
        dict(task_pairs=launched, join_continuations=joins) if bend else
        dict(pthread_starts=launched, pthread_joins=joins)))


def capture(args, result):
    root, spx, bun, bend = [p.resolve(strict=True) for p in
                            (args.scratch, args.semaprax, args.bun, args.bend)]
    require(not any(root.iterdir()), "fresh work directory required")
    require(re.fullmatch("[0-9a-f]{40}", args.revision), "full SEMAPRAX build revision")
    clang = Path(shutil.which("clang") or "").absolute()
    require(clang.is_file(), "missing clang")
    wrapper = root / "clang"
    wrapper.write_text(WRAPPER)
    wrapper.chmod(0o700)
    env = dict(PATH=str(root) + os.pathsep + os.environ["PATH"], HOME=str(root),
               TMPDIR=str(root), XDG_CACHE_HOME=str(root), BUN_INSTALL_CACHE_DIR=str(root / "bun-cache"),
               GIT_OPTIONAL_LOCKS="0", BEND_NO_TELEMETRY="1", BENDRTS="--threads 2", REAL_CLANG=str(clang),
               CLANG_MODULE_CACHE_PATH=str(root / "modules"), LC_ALL="C")

    # Keep compiler flags and paths relative to their declared roots. The
    # machine-specific installation directories have no evidentiary value.
    def portable(arg):
        text = str(arg)
        for tag, path in (("semaprax", spx), ("bun", bun), ("clang", clang),
                          ("bend", bend), ("scratch", root)):
            if text == str(path) or text.startswith(str(path) + os.sep):
                return "<" + tag + ">" + text[len(str(path)):]
        return text

    def command(argv, *, observe=None, sample=None):
        opts = dict(cwd=root, env=env if not observe else dict(env, OBSERVE=str(observe)),
                    stdin=subprocess.DEVNULL, capture_output=True, timeout=90 if sample is None else 15)
        row = dict(argv=list(map(portable, argv)))
        result["processes"].append(row)
        start = time.perf_counter_ns()
        try:
            proc = subprocess.run(argv, **opts)
        except subprocess.TimeoutExpired as exc:
            row.update(timeout=opts["timeout"], stdout_hex=(exc.output or b"").hex(),
                       stderr_hex=(exc.stderr or b"").hex())
            raise
        elapsed = time.perf_counter_ns() - start
        row.update(status=proc.returncode, stdout=proc.stdout.decode(errors="backslashreplace"),
                   stderr=proc.stderr.decode(errors="backslashreplace"))
        if sample is not None:
            row.update(sample=sample, ns=elapsed)
        require(not proc.returncode, f"failed process {len(result['processes'])}")
        return row

    def upstream():
        head = command(["git", "-C", bend, "rev-parse", "HEAD"])["stdout"].strip()
        require(head == BEND and not command(["git", "-C", bend, "status", "--porcelain",
                                             "--untracked-files=all", "--", "bend2"])["stdout"],
                "Bend checkout drift")

    def tools():
        return {key: identity(path) for key, path in (("semaprax", spx), ("bun", bun), ("clang", clang))}

    upstream()
    result.update(supplied_semaprax_revision=args.revision, bend_revision=BEND,
                  tools=tools(), os=platform.platform(), bendrts=env["BENDRTS"],
                  base_receipt=identity(BASE), driver=identity(Path(__file__)),
                  python=platform.python_version(), vocabularies=PINNED_TOKENIZERS, schedules={})
    prior = json.loads(BASE.read_bytes())
    require(prior["tools"] == result["tools"] and prior["supplied_semaprax_revision"] == args.revision,
            "compiler identity differs from reachable-pair-v1")
    command([clang, "--version"])
    command([bun, "--version"])
    counter = TokenCounter()
    for schedule in SCHEDULES:
        expected, inputs = oracle(schedule)
        taken = [17] if schedule == "once" else list(range(32))
        require(len(inputs) == len(taken) and all(oracle(schedule, i)[0] != expected for i in taken),
                "checksum masks an omitted split")
        arms = {}
        result["schedules"][schedule] = dict(expected=expected, split_inputs=inputs, arms=arms)
        for i, (name, text) in enumerate(sources(schedule).items()):
            # Preserve the original SPX and Bend basenames for each build.
            directory = root / schedule
            directory.mkdir(exist_ok=True)
            src = directory / name
            src.write_bytes(text.encode())
            exe = directory / f"arm{i}"
            unit = exe.with_suffix(".c")
            arm = arms[name] = dict(text=text, source=identity(src),
                                    tokens={k: counter.count(text.encode(), k) for k in PINNED_TOKENIZERS})
            if i < 2:
                command([spx, "build", src, "--target", "native", "-o", exe], observe=exe)
                flags = exe.with_suffix(".flags").read_text().splitlines()
                require(flags[-2] == "-o" and flags[-3].endswith(".c") and "-O2" in flags,
                        "unrecognized compiler invocation")
            else:
                command([bun, "--no-install", bend / "bend2/main.ts", src, "-o", unit])
                flags = ["-std=c11", "-O3", str(unit), "-lpthread", "-lm", "-o", str(exe)]
                command([clang, *flags])
            arm.update(clang_flags=flags, binary=identity(exe), translation_unit=identity(unit))
        for i in (1, 3):
            arm = arms[ARMS[i]]
            exe = directory / f"arm{i}"
            probe = directory / f"probe{i}"
            copy = probe.with_suffix(".c")
            copy.write_text(instrument(exe.with_suffix(".c").read_text(), i == 3))
            flags = [str(copy) if flag.endswith(".c") else flag for flag in arm["clang_flags"][:-1]]
            command([clang, *flags, probe])
            row = command([probe])
            require(row["stdout"] == expected, "probe result")
            arm.update(probe_source=identity(copy), probe_binary=identity(probe),
                       dispatch=dispatch(row["stderr"], inputs, i == 3))
    upstream()

    # Each complete four-block cycle balances all arm positions. Alternate
    # schedules between blocks. No retry or subtraction of process startup.
    for block, order in enumerate((range(4), *ORDER), -1):
        for schedule in SCHEDULES[::1 if block % 2 == 0 else -1]:
            case = result["schedules"][schedule]
            for i in order:
                row = command([root / schedule / f"arm{i}"],
                              sample=dict(schedule=schedule, name=ARMS[i], block=block))
                require(row["stdout"] == case["expected"] and not row["stderr"], "wrong timed result")
    for schedule, case in result["schedules"].items():
        for i, name in enumerate(ARMS):
            arm = case["arms"][name]
            exe = root / schedule / f"arm{i}"
            require(arm["binary"] == identity(exe) and arm["source"] == identity(exe.parent / name)
                    and arm["translation_unit"] == identity(exe.with_suffix(".c")), "artifact drift")
            samples = [row["ns"] for row in result["processes"] if "sample" in row
                       and row["sample"]["block"] >= 0 and row["sample"]["schedule"] == schedule
                       and row["sample"]["name"] == name]
            require(len(samples) == 4, "incomplete blocks")
            arm.update(median_ns=statistics.median(samples), min_ns=min(samples), max_ns=max(samples))
    require(tools() == result["tools"], "tool drift")
    for case in result["schedules"].values():
        for arm in case["arms"].values():
            arm["clang_flags"] = list(map(portable, arm["clang_flags"]))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for key in ("scratch", "semaprax", "bun", "bend"):
        parser.add_argument("--" + key, type=Path, required=True)
    parser.add_argument("--revision", required=True)
    args = parser.parse_args()
    receipt = dict(schema="semaprax.active-pair.native.v1", authority=False, processes=[],
                   warmup_block=-1, scope="fresh CPU process including startup, stdout and exit")
    try:
        capture(args, receipt)
    except Exception as exc:
        receipt.update(failure=str(exc), complete=False)
    else:
        receipt["complete"] = True
    print(json.dumps(receipt, indent=2, sort_keys=True))
    sys.exit(0 if receipt["complete"] else 1)
