# Checking successive edits to a square function

A developer opens [the bounded function](square.spx), adds an unchecked
square and then restores the original file. Each check must prove the
bounded function. The second must also report the overflow in the added
function. The [runner](contract_session.py) verifies both verdicts and
requires a checked interpreter replay of the overflow in SEMAPRAX.
Each session response must match a fresh full receipt byte for byte,
including the source and tool identities.

See [the follow-up measurements](contract-startup.md) for the new session
storage strategy. The measurements below describe revision `988881a6d2`.

## Local measurements

Median wall time in milliseconds over three rounds on one Mac.

| Edit | AILANG fresh | SEMAPRAX fresh | SEMAPRAX session |
| --- | ---: | ---: | ---: |
| Open bounded square | 47.21 | 287.26 | 295.34 |
| Add overflowing square | 67.90 | 346.89 | 118.46 |
| Restore bounded square | 46.53 | 288.24 | 63.53 |

Keeping the session open cut the median broken edit time by 66% and
the repair time by 78% relative to launching SEMAPRAX each time. The
first check took about 8 ms longer. AILANG finished sooner on all three.
The largest sampled process trees reached 196.4 MiB for the session,
188.6 MiB for fresh SEMAPRAX and 63.0 MiB for AILANG. Some short AILANG
runs sampled only the launcher or missed most of the work. These are
observed lower bounds on peak summed RSS. Do not infer a memory ratio.

[All samples](contract-session-macos.json) include wall time in nanoseconds,
the execution order, sampled memory, source and output hashes and the
executable identities. Three rounds rotate the three commands at each
edit. Each round opens a new session. The first request includes startup.
The next two use that worker and repeat verification on the new bytes.
File writes, computing the request digest and final session shutdown are
outside the timings. Fresh commands include startup and exit. OS caches
remain available. This small experiment measures process startup and
repeated verification together. It cannot establish typical editor latency.

The runner samples the sum of resident memory for a process and its live
descendants with `ps`, waiting 20 ms between polls. The session records a
running maximum for the round. Sampling can miss transient peaks and
double-count shared pages. The original session retained a Python process and one
compiler image up to 320 MiB, and handled at most 32 requests. No verdict
is reused. See [the editor protocol](../../../scripts/graph_review/VERIFY-CONTRACTS.md#recheck-edits-to-one-file)
for deadlines and failure handling.

## Reproduce

On macOS 26.5.1 arm64, Apple M3 Pro, the local comparison used the
[AILANG 1.10.0 release](https://github.com/sunholo-data/ailang/releases/tag/v1.10.0)
with Z3 4.12.5 and checked int64 overflow, and an optimized SEMAPRAX CLI
with the Python z3-solver 5.5.0.0 environment. Set the absolute paths to
these trusted programs. Use an empty, private directory for SCRATCH.

```sh
CARGO_PROFILE_RELEASE_LTO=off CARGO_PROFILE_RELEASE_CODEGEN_UNITS=64 \
  CARGO_PROFILE_RELEASE_OPT_LEVEL=2 CARGO_BUILD_JOBS=1 \
  cargo build --offline --locked --release -p semaprax --bin semaprax
"$PYTHON" -IB benchmarks/cross-language-v1/ailang/contract_session.py \
  --compiler "$CARGO_TARGET_DIR/release/semaprax" --python "$PYTHON" \
  --ailang "$AILANG" --scratch "$SCRATCH" --rounds 3
```

The measured run also used `--ailang-wrapper "$WRAPPER"` to launch AILANG
under a local macOS network-denied sandbox with a private home, scratch
and cache, GOMAXPROCS=1 and a PATH selecting that Z3. The wrapper receives
the executable and all arguments. Its launch time is included. Omitting
it uses the current environment. Keep the same Z3 on the runner's PATH.

The proof systems, solver versions, output detail and replay differ.
AILANG reports a checked overflow counterexample. SEMAPRAX additionally
recompiles a witness and checks the interpreter fault. Compare with
[earlier debug measurements](square.md) only with those differences and
the change from summary to full receipts in mind.
