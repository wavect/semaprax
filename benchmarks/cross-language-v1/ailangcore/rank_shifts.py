"""Compare native directory adjustments with a93e4f6f4. Run with Python 3 and cc.

Both runtime sources are compiled in isolation. Count only additions and
subtractions to existing starts, excluding directory growth, splits' new
entries and memmoves. The integer keys reproduce the rank order of one
50,000-key descending decimal range in scale.spx. This is not a timing test.
"""

import os
from pathlib import Path
import subprocess
import tempfile


ROOT = Path(__file__).resolve().parents[3]
NATIVE = Path("src/codegen/native_emit")
BASE = "a93e4f6f40f716470b342af603274899e634d7cd"
HEADER = r"""
#include <assert.h>
#include <inttypes.h>
#include <stdbool.h>
#include <stdlib.h>
#include <stdio.h>
#include <string.h>

static uint64_t adjustments;
static uint64_t spx_string_length_v10(const char *s) { return strlen(s); }
"""
DRIVER = r"""
enum { N = 50000 };
static bool present[N];
static spx_map_rows rows;
static uint64_t len;
static int edge;

static int compare(const void *a, const void *b) {
    int x = *(const int *)a, y = *(const int *)b;
    return (x > y) - (x < y);
}

/* Independent sorted ranks from the set of live keys. Exercise both
 * comparison paths and check the prediction even after the origin moves. */
static void verify(void) {
    uint64_t rank = 0;
    for (int k = 0; k < N; ++k) {
        spx_map_place p;
        bool hit = spx_rows_search(&rows, sizeof(int), len, 0, k % 2, compare, &k, &p);
        assert(hit == present[k]);
        assert(spx_rows_edge(&rows, len, p) == (rank == len ? 1 : rank == 0 ? -1 : 0));
        if (hit) {
            assert(rank < len);
            assert(*(int *)spx_rows_at(&rows, sizeof(int), rank) == k);
            assert(*(int *)spx_rows_entry(&rows, sizeof(int), p) == k);
            ++rank;
        }
    }
    assert(rank == len);
}

static void edit(int k, bool add) {
    spx_map_place p;
    bool hit = spx_rows_search(&rows, sizeof(int), len, edge, true, compare, &k, &p);
    assert(hit == present[k] && hit != add);
    if (add) {
        edge = spx_rows_edge(&rows, len, p);
        int *slot = spx_rows_insert(&rows, sizeof(int), N, len, p);
        assert(slot != NULL);
        *slot = k;
        ++len;
    } else {
        assert(*(int *)spx_rows_entry(&rows, sizeof(int), p) == k);
        spx_rows_erase(&rows, sizeof(int), len, p);
        --len;
        edge = 0;
    }
    present[k] = add;
}

static void phase(const char *name, int first, int step, bool add) {
    adjustments = 0;
    for (int i = 0; i < N; ++i) {
        edit((int)((first + (int64_t)step * i) % N), add);
        if (i == 255 || i == 256 || i == N / 2 || i == N - 1) verify();
    }
    assert(add ? rows.count > 1 : rows.count == 1);
    printf("%s %" PRIu64 "\n", name, adjustments);
}

int main(void) {
    for (int mode = 0; mode < 3; ++mode) {
        rows = (spx_map_rows){0};
        if (mode == 0) phase("ascending", 0, 1, true);
        if (mode == 1) phase("descending", N - 1, N - 1, true);
        if (mode == 2) phase("mixed", 0, 7919, true);
        /* Mixed removal drives joins, including at the first chunk.
         * Refill the surviving empty directory, then erase from the front. */
        phase("erase-mixed", 0, 7919, false);
        phase("reinsert", 0, 1, true);
        phase("erase-first", 0, 1, false);
        spx_rows_free(&rows);
    }
    return 0;
}
"""


def measure(directory, baseline):
    def source(name):
        path = NATIVE / name
        if baseline:
            return subprocess.check_output(
                ["git", "show", f"{BASE}:{path.as_posix()}"], cwd=ROOT, text=True
            )
        return (ROOT / path).read_text(encoding="utf-8")

    chunks = source("map_chunks.c")
    adjustments = (
        ("++rows->starts[next];", "--rows->starts[next];")
        if baseline else ("rows->starts[i] -= delta;", "rows->starts[i] += delta;")
    )
    for statement in adjustments:
        if chunks.count(statement) != 1:
            raise ValueError(f"unrecognized directory update: {statement}")
        chunks = chunks.replace(statement, "{ ++adjustments; " + statement + " }")
    unit = directory / "ranks.c"
    unit.write_text("\n".join((HEADER, source("map_ring.c"), chunks, DRIVER)), encoding="utf-8")
    binary = directory / "ranks"
    subprocess.run(
        [os.environ.get("CC", "cc"), "-std=c11", "-O2", unit, "-o", binary],
        check=True, env=dict(os.environ, TMPDIR=str(directory)),
    )
    lines = subprocess.check_output([binary], text=True).splitlines()
    return [(label, int(count)) for label, count in (line.split() for line in lines)]


def main():
    with tempfile.TemporaryDirectory(dir=Path(__file__).resolve().parent) as tmp:
        before = measure(Path(tmp), True)
        after = measure(Path(tmp), False)
    if len(before) != 12 or len(after) != 12:
        raise ValueError("incomplete phase output")
    print("initial phase baseline candidate")
    for i, ((label, old), (name, new)) in enumerate(zip(before, after)):
        print(before[i - i % 4][0], label, old, new)
        if label != name or new > old:
            raise ValueError("directory adjustment regression")
        if label in ("ascending", "reinsert") and new != 0:
            raise ValueError("append touched the directory")
        if label in ("descending", "erase-first") and not new <= 50000 < old:
            raise ValueError("expected at most one adjustment per front edit")
        if label == "mixed" and new >= old:
            raise ValueError("no mixed insertion improvement")


if __name__ == "__main__":
    main()
