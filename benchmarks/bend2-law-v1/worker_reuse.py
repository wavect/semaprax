"""Private #3397 trial on the exact archived #3391 units, no compiler changes."""
import argparse
import hashlib
import itertools
import json
import os
from pathlib import Path
import platform
import statistics
import subprocess
import time

HERE = Path(__file__).resolve().parent
RECEIPT = HERE / "evidence/active-pair-v1.json"
PIN = "b5478b80c60bcf14cbb232f5c17b26cf91dfae7566f503c5a7bc0428748e09d8"
ENTRY = "spx_decl_" + b"dispatch.main".hex()
BATCH = 16
ARMS = ("plain", "fresh", "reuse")


def need(ok, what):
    if not ok:
        raise ValueError(what)


def identity(data):
    return dict(size=len(data), sha256=hashlib.sha256(data).hexdigest())


def replace(unit, old, new):
    need(unit.count(old) == 1, "unexpected splice: " + old)
    return unit.replace(old, new)


def candidate(unit):
    # Keep the generated job entry, status selection, transfer of status
    # detail, serial fallback and publication barrier exactly as emitted.
    start = unit.index("        pthread_t worker;")
    end = unit.index("            if (status != SPX_STATUS_SUCCESS)", start)
    unit = replace(unit, unit[start:end], """        if (trial_send(&job)) {
            spx_status_token status = first(ctx, x, a);
            trial_wait();
""")
    site = "static __attribute__((unused)) spx_status_token spx_scoped_pair("
    unit = replace(unit, site, (HERE / "worker_reuse.c").read_text() + "\n" + site)
    unit = replace(unit, ENTRY + "(&spx_ctx, &result)", "trial_entry(&spx_ctx, &result)")
    return replace(unit, "int main(void) {", """
static spx_status_token trial_entry(struct spx_context *ctx, int64_t *out) {
    struct trial_scope scope = {0};
    if (trial_owner) spx_runtime_invariant_failure("nested trial scope");
    trial_owner = &scope;
    spx_status_token status = """ + ENTRY + """(ctx, out);
    trial_close(&scope);
    return status;
}

int main(void) {""")


def started(unit):
    # A fresh context, invocation scope and join EVERY time. Force the
    # plain arm through the same indirect call, consuming all returns.
    unit = replace(unit, "int main(void) {", "static int once(int64_t *out) {")
    unit = replace(unit, r'printf("%lld\n", (long long)result);', "*out = result;")
    return "#define _DARWIN_C_SOURCE 1\n" + unit + "\n#define BATCH " + str(BATCH) + r"""
#include <time.h>
static int (*volatile invoke)(int64_t *) = once;
static uint64_t ticks(void) {
    struct timespec t;
    if (clock_gettime(CLOCK_MONOTONIC, &t)) abort();
    return (uint64_t)t.tv_sec * UINT64_C(1000000000) + (uint64_t)t.tv_nsec;
}
int main(void) {
    int64_t results[BATCH];
    uint64_t begin = ticks();
    for (unsigned i = 0; i < BATCH; ++i)
        if (invoke(&results[i])) return 72;
    uint64_t end = ticks();
    printf("%llu\n", (unsigned long long)(end - begin));
    for (unsigned i = 0; i < BATCH; ++i) printf("%lld\n", (long long)results[i]);
    return 0;
}
"""


def controls(unit, expected, inputs):
    fields = """
#ifdef NDEBUG
#error controls require assertions
#endif
#include <assert.h>
static unsigned attempts, starts, dispatched, drained, joins, destroyed;
static unsigned calls[2], fail_mask, expected_depth;
static bool refuse_start, direct_probe;
static const int64_t expected_inputs[] = {""" + ", ".join(map(str, inputs)) + """};
static spx_status_token probe(struct spx_context *ctx, unsigned side, int64_t x) {
    unsigned i = calls[side]++;
    unsigned n = sizeof(expected_inputs) / sizeof(expected_inputs[0]);
    assert((trial_owner == NULL) == (side == 1 && !refuse_start));
    assert(ctx->call_depth == expected_depth && ctx->invocation_nonce == 73);
    assert(!ctx->status_arena.length && !ctx->trace && !ctx->imports);
    assert(!ctx->capabilities && !ctx->target_state);
    if (!direct_probe) assert(i < n && x == expected_inputs[i]);
    if ((direct_probe || i + 1 == n) && (fail_mask & (1u << side)))
        return spx_rt_arithmetic_failure(ctx, 1 + side, side ? "right" : "left");
    return SPX_STATUS_SUCCESS;
}
"""
    hook = "static _Thread_local struct trial_scope *trial_owner;"
    unit = replace(unit, hook, hook + fields)
    for old, new in [
        ("if (pthread_create(", "++attempts;\n        if (refuse_start || pthread_create("),
        ("scope->started = true;", "scope->started = true; ++starts;"),
        ("scope->job = job;", "scope->job = job; ++dispatched;"),
        ("trial_wait();", "trial_wait(); ++drained;"),
        ("trial_check(pthread_join(scope->thread, NULL));",
         "trial_check(pthread_join(scope->thread, NULL)); ++joins;"),
        ("trial_check(pthread_cond_destroy(&scope->changed));",
         "trial_check(pthread_cond_destroy(&scope->changed)); ++destroyed;"),
        ("int main(void) {", "int archived_main(void) {"),
    ]:
        unit = replace(unit, old, new)
    for side, leaf in enumerate(("low", "high")):
        symbol = "spx_decl_" + ("dispatch." + leaf).encode().hex()
        hook = symbol + "(struct spx_context *spx_ctx, int64_t spx_param_0, int64_t *spx_result_out) {"
        unit = replace(unit, hook, hook + f"""
    spx_status_token injected = probe(spx_ctx, {side}, spx_param_0);
    if (injected) return injected;""")
        unit += f"\n#define {leaf.upper()} {symbol}\n"
    return unit + f"\n#define EXPECTED INT64_C({expected})\n" + (HERE / "worker_reuse_controls.c").read_text()


def settlement(stdout, count, expected):
    lines = stdout.decode().splitlines()
    need(len(lines) == 8 and lines[-1] == "mixed 1 1 6 6 1 1 6 6", "missing mixed-depth control")
    rows = []
    fields = ("fail_mask", "refused_start", "initial_depth", "attempts", "starts",
              "dispatches", "drains", "joins", "destroyed", "left", "right", "status", "result")
    for line, (mask, refused, depth) in zip(lines, [
        (0, 0, 0), (0, 1, 5), (1, 0, 8), (2, 0, 11),
        (3, 0, 15), (3, 1, 19), (0, 0, 252)
    ]):
        started = 1 - refused
        actual = list(map(int, line.split()))
        need(actual == [mask, refused, depth, 1, started, started * count, started * count,
                        started, 1, count, count - (refused & mask), int(bool(mask)),
                        -1 if mask else expected], "worker settlement")
        rows.append(dict(zip(fields, actual)))
    return dict(invocations=rows, mixed_depth=lines[-1])


def oracle(schedule):
    acc, inputs = 1, []
    for i in reversed(range(32)):
        x = acc // 2 + i
        term = x
        if schedule == "all" or i == 17:
            inputs.append(x)
            term = 2 * x - (x & 1)
        acc = (30 * acc + term) % 2**32
    return acc, inputs


def archive(root, receipt, schedule, i, scratch, report):
    name = ("plain.spx", "pair.spx")[i]
    pin = receipt["arms"][name]
    stem = root / schedule / f"arm{i}"
    source = (stem.parent / name).read_bytes()
    unit = stem.with_suffix(".c").read_bytes()
    binary = stem.read_bytes()
    flags = stem.with_suffix(".flags").read_text().splitlines()
    need(identity(source) == pin["source"] and source.decode() == pin["text"], "source drift")
    need(identity(unit) == pin["translation_unit"] and identity(binary) == pin["binary"], "archive drift")
    need([arg.replace(str(root), "<scratch>") for arg in flags] == pin["clang_flags"]
         and flags[-2] == "-o" and flags[-3].endswith(".c"), "flag drift")
    report[ARMS[i]] = {k: pin[k] for k in ("source", "translation_unit", "binary", "clang_flags")}
    # Execute only a private copy of the exact archived cold binary.
    exe = scratch / ("cold-" + ARMS[i])
    exe.write_bytes(binary)
    exe.chmod(0o700)
    return unit.decode(), flags[:-3]


def run(args):
    raw = RECEIPT.read_bytes()
    need(identity(raw)["sha256"] == PIN, "receipt drift")
    prior = json.loads(raw)
    root, scratch, clang = [p.resolve(strict=True) for p in (args.archive, args.scratch, args.clang)]
    need(not any(scratch.iterdir()) and not scratch.is_relative_to(root), "need separate empty scratch")
    need(identity(clang.read_bytes()) == prior["tools"]["clang"], "clang drift")
    env = dict(PATH=os.environ["PATH"], HOME=str(scratch), TMPDIR=str(scratch),
               CLANG_MODULE_CACHE_PATH=str(scratch / "modules"), LC_ALL="C")

    def command(argv):
        proc = subprocess.run(argv, env=env, cwd=scratch, stdin=subprocess.DEVNULL,
                              capture_output=True, timeout=30)
        need(not proc.returncode and not proc.stderr, f"process failed {proc.returncode} {proc.stderr!r}")
        return proc.stdout

    need(command([clang, "--version"]).decode() == prior["processes"][2]["stdout"], "toolchain drift")
    result = dict(schema="semaprax.worker-reuse.v1", authority=False, prior=PIN,
                  os=platform.platform(), clang=prior["tools"]["clang"], batch=BATCH, schedules={},
                  files={f: identity((HERE / f).read_bytes()) for f in
                         ("worker_reuse.py", "worker_reuse.c", "worker_reuse_controls.c")})
    for schedule in ("once", "all"):
        work = scratch / schedule
        work.mkdir()
        expected, inputs = oracle(schedule)
        old = prior["schedules"][schedule]
        need(old["expected"] == f"{expected}\n" and old["split_inputs"] == inputs, "oracle drift")
        row = dict(expected=expected, inputs=inputs, archive={}, builds={}, timings={})
        result["schedules"][schedule] = row
        plain, serial = archive(root, old, schedule, 0, work, row["archive"])
        fresh, pair = archive(root, old, schedule, 1, work, row["archive"])
        reuse = candidate(fresh)
        for label, unit, flags in [
            ("control", controls(reuse, expected, inputs), pair),
            ("cold-reuse", reuse, pair),
            ("started-plain", started(plain), serial),
            ("started-fresh", started(fresh), pair),
            ("started-reuse", started(reuse), pair),
        ]:
            path = work / label
            src = path.with_suffix(".c")
            src.write_bytes(unit.encode())
            need(not command([clang, *flags, src, "-o", path]), "unexpected compiler output")
            row["builds"][label] = dict(flags=flags, unit=identity(src.read_bytes()),
                                        binary=identity(path.read_bytes()))
        row["controls"] = settlement(command([work / "control"]), len(inputs), expected)

    # No builds, probes or digesting inside either timing phase. Each arm
    # occupies each position twice. No sample trimming or best-of selection.
    for phase in ("cold", "started"):
        for schedule, row in result["schedules"].items():
            work = scratch / schedule
            samples = []
            values = {name: [] for name in ARMS}
            for order in itertools.permutations(ARMS):
                for name in order:
                    exe = work / (phase + "-" + name)
                    begin = time.perf_counter_ns()
                    stdout = command([exe])
                    elapsed = time.perf_counter_ns() - begin
                    if phase == "started":
                        ns, sep, stdout = stdout.partition(b"\n")
                        need(sep and ns.isdigit() and int(ns) > 0, "missing interval")
                        elapsed = int(ns)
                    count = BATCH if phase == "started" else 1
                    need(stdout == (str(row["expected"]) + "\n").encode() * count, "value drift")
                    samples.append(dict(arm=name, ns=elapsed))
                    values[name].append(elapsed / count)
            row["timings"][phase] = dict(samples=samples, per_invocation_ns={
                name: dict(min=min(v), median=statistics.median(v), max=max(v))
                for name, v in values.items()})
    return result


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for key in ("archive", "scratch", "clang"):
        parser.add_argument("--" + key, type=Path, required=True)
    print(json.dumps(run(parser.parse_args()), indent=2, sort_keys=True))
