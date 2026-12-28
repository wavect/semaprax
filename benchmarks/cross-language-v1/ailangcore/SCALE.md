# Replay the bulk index study

Read the [analysis](../../../docs/AILANGCORE-SCALE-REVIEW.md) for results.
The earlier [released map study](MAPS.md) documents the SDK archive, library
exports and bytecode convention. The [paired application study](MAP-PAIR.md)
documents the three local SEMAPRAX execution routes and dependencies.

## Workloads

- [AiLang](scale.aos) uses a tail-recursive loop to insert string keys in
  descending order. [SEMAPRAX](scale.spx) uses a while loop and two maps.
  The six-digit strings run from `200000 + n` down to `200001`. Their byte
  order matches their numeric order. After the build the program replaces
  the first key in sorted order, checks that the hit returns 17 and a miss
  returns −5, then returns the count. The small runs change only the initial
  count. At 1,000 and 10,000 the second map is empty. At 100,000 both hold
  50,000 live keys. Source costs include both maps and the SEMAPRAX record
  selecting aggregate Web lowering. AiLang imports the SDK map module,
  which is accounted for separately.
- [Ordered](ordered.spx) is the typed integer benchmark from the earlier
  study. Ascending, descending and mixed cases use identical source with
  both compilers. The mixed key is `i * 7919 % n`, a permutation at each
  selected size. Each application replaces one value, reads twice and
  traverses every rank.
- [Rotate](rotate.spx) checks a rolling checksum over every live key and
  value after 384 rounds of inserts, overwrites and periodic removals.
  [The Python reference](scale.py) uses a dictionary and a fresh sort.
- [Range index](range_index.spx) is a copyable example of the partition
  rule for i64 keys in [0, 100000). Use a low and high segment, and keep
  them in that order. The segment key precondition checks the selected
  range. It cannot identify an accidentally swapped map. A read routes by
  key, and a rank routes by the **live** low length. Each segment admits
  50,000 entries. The application checks rank continuity across the split,
  replaces a value at capacity, tests a miss and sums all 100,000 values.
  Use `semaprax run range_index.spx --max-steps 25000000`. The interpreter
  step allowance applies to this benchmark only.

## Environment and commands

Use the macOS arm64 setup and cached tokenizers in [the input guide](README.md#inputs).
Use Python 3.13 with tiktoken 0.12.0, Node 24, Clang and trusted private
scratch space. Use absolute paths. Set `AILANG` to the clean pinned checkout,
`SDK_ARCHIVE` to the beta.58 osx-arm64 tarball, and `BASELINE` to the
[previous compiler](https://github.com/wavect/semaprax/commit/56eabf2c9cf96f74cd76fcb5f18268a3d577cd4b).
Set `SPX` to the new CLI. Keep builds in separate target directories.
Receipts identify exact local binaries. A build from the same commit
can produce a different hash.

Run each step separately from the repository root.

```sh
t=benchmarks/cross-language-v1/ailangcore
export TMPDIR="$SCRATCH"
set -- --node "$NODE" --scratch "$SCRATCH" --archive "$SDK_ARCHIVE" --upstream "$AILANG"
"$PY" -B -I "$t/scale_vm.py" "$@" > "$SCRATCH/vm.json"
"$PY" -B -I "$t/scale_vm.py" "$@" --verify "$SCRATCH/vm.json" > "$SCRATCH/vm2.json"
cmp "$SCRATCH/vm.json" "$SCRATCH/vm2.json"

set -- --node "$NODE" --scratch "$SCRATCH" --compiler "$SPX" --baseline "$BASELINE"
"$PY" -B -I "$t/scale.py" "$@" > "$SCRATCH/scale.json"
"$PY" -B -I "$t/scale.py" "$@" --verify "$SCRATCH/scale.json" > "$SCRATCH/scale2.json"
cmp "$SCRATCH/scale.json" "$SCRATCH/scale2.json"
"$PY" -B -I -m unittest discover -s "$t" -p test_scale.py -v
```

[The SDK replay](scale_vm.py) validates the archive before extraction,
restricts SDK commands with [the sandbox](sdk.sb), checks all three hosts
against full output and exit expectations and verifies inputs afterwards.
For Emscripten's abort Node prints a temporary file URL and minified code.
The driver checks exit, empty stdout, abort banner and exception and hashes
the diagnostic with the scratch prefix normalized. [The SDK capture](scale_vm.json)
contains the digest. A missing process, timeout, other failure or changed
result fails the replay. The known failures are observations for this SDK.

[The SEMAPRAX replay](scale.py) requires the exact SDK capture. It verifies
canonical round trips, graph equality and core Wasm equality between builds.
[The observer](relocations.mjs) runs the unmodified host and a private copy
with counters. For the baseline it counts the affected suffix at each
splice. For the candidate it counts IDs shifted and IDs copied at growth.
Neither measure counts engine-internal allocation, memory traffic in bytes,
slot initialization, key allocation, or native operations. The C fixture
in [the language harness](../../../tests/language/map_collections_v2/relocation.c)
counts explicit native copies and moves separately. A [single-map control](scale.json)
still checks all three routes for `semaprax.map.v2` code 3.

## Timing

[The timing driver](scale_timing.py) requires both exact published captures,
their original tools and matching rebuilt application artifacts. After a
tool change, regenerate and review the two captures and update their pins
before comparing times. With the second argument list above run

```sh
"$PY" -B -I "$t/scale_timing.py" "$@" --archive "$SDK_ARCHIVE" --upstream "$AILANG" > "$SCRATCH/times.json"
```

Each route gets one discarded warmup. Ten fresh-process samples follow,
with paired forward and reverse schedules and a rotating first position.
The timer covers sandbox launch, process startup, runtime initialization,
loading and execution through process exit. Compilation, source generation,
instrumentation and artifact checks are outside the timed interval. Each
launch must return the expected full result. [Raw nanoseconds](scale_times.json)
are local observations. Only correctness captures use byte-for-byte replay.
[The earlier trial](scale_pilot.json) records the superseded per-entry loop
for comparison. Its executable and driver digests refer to that trial.

[The repeat-call probe](rank_calls.mjs) isolates execution from process
startup. Build the three 10,000-integer workloads from the same argument
list as above. Use a fresh directory for this experiment.

```sh
PYTHONPATH="$t" "$PY" -B - "$SCRATCH" "$BASELINE" "$SPX" <<'PY'
from pathlib import Path
import sys
from map_pair import build, bulk
for name, compiler in zip(("before", "after"), sys.argv[2:], strict=True):
    base = Path(sys.argv[1]) / name
    base.mkdir()
    for order in ("ordered", "reverse", "mixed"):
        build(compiler, base / order, bulk(order, 10000))
PY
"$NODE" "$t/rank_calls.mjs" "$SCRATCH/before" "$SCRATCH/after" "$t/scale.json"
```

The probe verifies JavaScript and Wasm against the paired capture and
instantiates each package once. It alternates which compiler goes first,
discards ten calls per route and records [forty calls](rank_calls.json)
per route. Every returned i64 must agree, including during warmup.

## Updating the shorter side of the native directory (#3135)

With a relative origin for the chunk directory, changing a rank near the
front can update the shorter prefix. A common shift of all absolute starts
cancels when computing ranks relative to the first start. The origin may
wrap in unsigned arithmetic. No ranks are exposed in that representation.

[Counted adjustments](rank_shifts.txt) at `a93e4f6f4` and `87ec4ab7a`
for one 50,000-key range, using the C runtime and an independent rank oracle:

| Operation | Baseline | Candidate |
| --- | ---: | ---: |
| Ascending insert | 0 | 0 |
| Descending insert | 10,293,520 | 49,744 |
| Mixed insert | 4,969,444 | 2,511,117 |
| Remove first until empty after refilling | 6,537,665 | 49,856 |

[Run the counter](rank_shifts.py) with Python 3 from a checkout containing
the baseline commit and a C11 compiler. It instruments adjustments to existing
directory starts only. It excludes new entries, allocation and data movement.
Each order also exercises mixed deletions and reinsertion.

Separately, on macOS arm64, six alternating pairs of fresh native processes
after one warm-up per binary gave medians of **15.77 ms and 9.80 ms**
respectively for the unchanged [100,000-key application](scale.spx).
All runs printed 100000 with exit zero and empty stderr.
[Raw times and hashes](shift_times.json) include launch overhead and local
scheduling noise. This small sample concerns only the two SEMAPRAX revisions.
The counter and timing workloads have different keys and different sizes.

To reproduce, use a separate directory for each revision. Copy the unchanged
`scale.spx` to `app.spx` in each, and run that revision's
`semaprax build app.spx --target native -o native` from there. Then run
`python3 -IB shift_times.py --baseline-dir "$BASE" --candidate-dir "$CANDIDATE"`
from this directory. The [driver](shift_times.py) checks the source, process
result and artifact stability. Record the compiler revisions separately.

## Host map release work (#3148)

Build the same [100,000-key source](scale.spx) as a Web package with each
compiler. Pass the directories containing `app.wasm` and `semaprax.js` to
`node drop_lookups.mjs BEFORE_WEB AFTER_WEB`. The counter checks identical
Wasm hashes and the exact result `100000` for every run. It reports the original
loader, a counted copy with ordinary routing, and a separate host fallback
control that omits module arena initialization. The control forces both
50,000-entry maps into the host. A run with no host drops has no measured
savings. The counter measures rank lookups during host release only, excluding
transfer work outside those lookups, garbage collection and elapsed time.

On Node v24.15.0, the baseline at `cad24d422` and candidate at
`924e5b523` returned 100000 in all three modes. The WebAssembly SHA-256
was `1e6c754de87235c3b718f020442ee1e947b58163cf29711e4af621fec19a561c`
in both packages. The ordinary route kept both maps in module memory,
so neither version ran a host drop. With host fallback forced, the two
drops made 50,000 rank lookups each before the change and zero each
afterwards. This measures the cost of releasing the host byte charge.
It establishes no speedup for the ordinary route.
