"""Check dispatch, distinct leaf results and overlap outside timed programs."""

import argparse
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import sys

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import parallel_fold as bench
from reachable_pair import BEND, identity, require

PROBE = r"""
#include <stdlib.h>
#include <stdio.h>
#include <stdatomic.h>
static atomic_uint starts[2], ends[2], forked, joined, opened, overlap, next_thread, threads[2];
static _Thread_local unsigned thread_index;
static void fold_enter(unsigned seed) {
    if (seed != 1 && seed != 17) abort();
    unsigned lane = seed == 17;
    if (atomic_fetch_add(&starts[lane], 1)) abort();
    if (!thread_index) thread_index = 1 + atomic_fetch_add(&next_thread, 1);
    threads[lane] = thread_index;
    if (atomic_fetch_add(&opened, 1)) overlap = 1;
}
static void fold_leave(unsigned result) {
    if (result != @LEFT@u && result != @RIGHT@u) abort();
    unsigned lane = result == @RIGHT@u;
    if (!starts[lane] || atomic_fetch_add(&ends[lane], 1)) abort();
    if (!atomic_fetch_sub(&opened, 1)) abort();
}
static void fold_report(void) {
    if (starts[0] != 1 || starts[1] != 1 || ends[0] != 1 || ends[1] != 1 || opened) abort();
    fprintf(stderr, "%u %u %u %u %u\n", atomic_load(&forked), atomic_load(&joined),
            atomic_load(&threads[0]), atomic_load(&threads[1]), atomic_load(&overlap));
}
"""


def inject(unit, bend, leaves):
    def edit(old, new):
        nonlocal unit
        require(unit.count(old) == 1, f"expected one site {old}")
        unit = unit.replace(old, new)

    header = "#include <stdint.h>"
    require(header in unit, "missing header")
    probe = PROBE.replace("@LEFT@", str(leaves[0])).replace("@RIGHT@", str(leaves[1]))
    unit = unit.replace(header, header + "\n" + probe, 1)
    main = "int main(int argc, char** argv) {" if bend else "int main(void) {"
    edit(main, main + "\n    if (atexit(fold_report)) abort();")
    if bend:
        forks = re.findall(
            r"u64 (\w+) = task_node\(e, FID_combine_j0, WL_CONT, WL_IDX, 2\);", unit
        )
        require(len(forks) == 1, "expected one two-child task")
        fork = f"return term_tsk(FID_combine_j0, {forks[0]});"
        edit(fork, "atomic_fetch_add(&forked, 1);\n        " + fork)
        join = "WL_CASE(FID_combine_j0)"
        entry = "WL_CASE(FID_fold)"
        edit(entry, entry + "\n    fold_enter((unsigned)r0);")
        end = "if (_count_0 == 0) {\n      o[0] = _acc_0;"
        edit(end, end + "\n      fold_leave((unsigned)o[0]);")
    else:
        fork = "        if (started) {"
        edit(fork, fork + "\n            atomic_fetch_add(&forked, 1);")
        join = 'spx_runtime_invariant_failure("scoped worker join");'
        entry = f"spx_decl_{'folds.fold'.encode().hex()}(struct spx_context *spx_ctx, int64_t spx_param_0, int64_t *spx_result_out) {{"
        edit(entry, entry + "\n    fold_enter((unsigned)spx_param_0);")
        end = "    *spx_result_out = spx_result;"
        start = unit.index(entry)
        pos = unit.index(end, start)
        require(pos < unit.index("\n}", start), "wrong function")
        unit = unit[:pos] + "    fold_leave((unsigned)spx_result);\n" + unit[pos:]
    edit(join, join + "\n    atomic_fetch_add(&joined, 1);")
    return unit


def capture(args):
    receipt = json.loads(args.receipt.read_bytes())
    root, work = (p.resolve(strict=True) for p in (args.archive, args.scratch))
    require(work.is_dir() and not any(work.iterdir()), "empty scratch required")
    clang = Path(shutil.which("clang") or "").absolute()
    leaves, answer = bench.expected()
    require(
        receipt["schema"] == "semaprax.parallel-fold.native.v1"
        and receipt["authority"] is False
        and receipt["tools"]["clang"] == identity(clang)
        and receipt["driver"] == identity(Path(bench.__file__))
        and receipt["leaves"] == leaves
        and receipt["expected"] == answer.decode()
        and receipt["bend_revision"] == BEND
        and receipt["emitter_revision"] == bench.REVISION
        and receipt["bendrts"] == "--threads 2",
        "timing receipt drift",
    )
    env = dict(
        PATH=os.environ["PATH"],
        HOME=str(work),
        TMPDIR=str(work),
        LC_ALL="C",
        CLANG_MODULE_CACHE_PATH=str(work / "modules"),
        BENDRTS=receipt["bendrts"],
    )

    def run(argv):
        return subprocess.run(
            argv,
            env=env,
            cwd=work,
            stdin=subprocess.DEVNULL,
            capture_output=True,
            check=True,
            timeout=60,
        )

    arms = {}
    for i, name in ((1, "pair.spx"), (3, "pair.bend")):
        row = receipt["arms"][name]
        original = root / f"arm{i}.c"
        require(
            identity(original) == row["translation_unit"]
            and identity(root / name) == row["source"]
            and row["source"]["sha256"] == bench.PINS[name],
            "archived arm drift",
        )
        unit = work / original.name
        unit.write_text(inject(original.read_text(), i == 3, leaves))
        flags = bench.flags(i)
        require(row["clang_argv"] == flags, "flags drift")
        run([clang, *flags])
        p = run([work / f"arm{i}"])
        require(p.stdout == answer, "probe result mismatch")
        fork, join, left, right, overlap = map(int, p.stderr.split())
        require(
            fork == 1 and join == 1 and left > 0 and right > 0 and overlap in (0, 1),
            "unexpected dispatch",
        )
        arms[name] = dict(
            probe=identity(unit),
            forks=fork,
            joins=join,
            distinct_threads=left != right,
            overlapping_intervals=bool(overlap),
            results=leaves,
        )
    return dict(
        schema="semaprax.parallel-fold.probe.v1",
        authority=False,
        driver=identity(Path(__file__)),
        timing=identity(args.receipt),
        arms=arms,
    )


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    for name in ("scratch", "archive", "receipt"):
        parser.add_argument("--" + name, type=Path, required=True)
    print(json.dumps(capture(parser.parse_args()), indent=2, sort_keys=True))
