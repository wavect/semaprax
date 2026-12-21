# Reproduce the six-edit study

For the optimized compiler comparison, use the [first-review experiment](FIRST_REVIEW.md).

Read the [analysis](../../../docs/INTENT-BURSTS-REVIEW.md) and follow
the [earlier editor setup](EDITOR.md) for the pinned upstream builds,
offline tokenizers and private scratch directory. Use a POSIX host
with trusted executables. Run one command at a time from the repo root.

```sh
t=benchmarks/cross-language-v1/intent
set -- --compiler "$SPX" --intentc "$INTENTC" --upstream "$INTENT" \
  --scratch "$SCRATCH" --frontend "$fe" --thera "$TH"
"$PY" -I -B "$t/bursts.py" "$@" > "$SCRATCH/first.json"
"$PY" -I -B "$t/bursts.py" "$@" --timings --verify "$SCRATCH/first.json" \
  > "$SCRATCH/repeat.json" 2> "$SCRATCH/times.json"
cmp "$SCRATCH/first.json" "$SCRATCH/repeat.json"
"$PY" -I -B -m unittest discover -s "$t" -p test_edit_bursts.py -v
```

The [driver](bursts.py) checks historical editor observations using
the current tools, then exercises each server through stdin and stdout.
It starts a fresh process for each configuration. With `--timings` it
rotates the starting configuration across three rounds and requires all
observations to match. The [archive](bursts.json) includes binary and
driver digests. Compare exact bytes across runs with identical tools.
A different build can produce a different digest.

Each `sessions[mode].burst` records the complete framed messages.
Sum `sent` and `costs` separately for each encoding, then add the
two totals. The [separate time sample](burst_times.json) uses nanoseconds.
For each mode take the median across rounds for `open` and `burst` and
the pooled median of `warm2`, `warm3` and `warm4`. Divide by one million
for milliseconds. An unexpected extra publication, stale response, missed
deadline or tool change can invalidate a run. Inspect failures before
using the timing file. The offline tests reconstruct the ranged edits
and recompute wire costs independently of elapsed time.

## Position-index reuse microbenchmark

Run `python3 -B benchmarks/cross-language-v1/intent/index_reuse.py` to compare
receipt validation and diagnostic projection on identical Unicode source. It
checks byte-for-byte response parity and deterministic index-build counts.
The nine-sample medians isolate the local validation and publication steps.
The old arm uses the current receipt validator followed by a separate index
build, matching the prior double-scan shape. Compiler work is excluded.
