# Matched proof obligations v1

This first part of #3995 compares three
versions of the existing matched [`square.spx`](../square.spx) and
[`square.ail`](../square.ail) record program. Both inputs contain the same
bounded signed-integer square and the same precondition. Only the guarantee
changes. The runner constructs private copies and refuses changed fixture anchors.

| Case | Guarantee | Expected body result |
| --- | --- | --- |
| exact | result equals the square | proved |
| false | result is positive | refuted at zero |
| weak | result is nonnegative | proved, though it permits other results |

The SEMAPRAX record uniqueness check separately asks whether the exact and weak
guarantees determine a single result. It checks alternatives against the graph;
this is not an AILANG uniqueness measurement. A false SEMAPRAX contract is
accepted as a refutation only with an interpreter trace of the failing ensures.
AILANG counterexamples are reported without runtime replay and should not be
treated as checked witnesses. The control alters the proved body and requires a
fresh replayed refutation. It also checks exact receipt replay and refusal of
the original receipt after a contract or body edit.

The denominator is three paired authored function cases, with one contracted
function in each. It is not a count of internal solver queries. AILANG must
report one result for the selected function; a partial inventory is marked
incomplete. SEMAPRAX must report exactly the contracted function and exclude
only `app.main`, with no unproved template rows. Incomplete and unexpected
outcomes cannot become proof claims. A mismatch with an expected outcome is
recorded rather than silently counted as success.

## Local results

The [macOS arm64 sample](macos-arm64.json) covered three paired obligations.
Each row reports one process per tool in milliseconds and its leader's
kernel peak RSS in MiB. The SEMAPRAX development binary predates the
queued-request fix in the proof worker. All three invocations were fresh.

| Guarantee | SEMAPRAX | AILANG 1.10.0 | SEMAPRAX ms / MiB | AILANG ms / MiB |
| --- | --- | --- | ---: | ---: |
| Exact | Proved, unique | Verified | 568.8 / 375.4 | 59.3 / 35.5 |
| False | Refuted and replayed | Counterexample | 580.5 / 375.3 | 47.5 / 40.4 |
| Weak | Proved, ambiguous | Verified | 442.9 / 374.9 | 51.9 / 36.4 |

Both tools matched all three expected outcomes. SEMAPRAX accepted the
unchanged receipt and refused it after either a contract or body change.
AILANG was faster on all three observations. Build profiles, solver versions
and witness replay differ. The wrapper denied network access for AILANG.
The runner records its temporary-module warning only when the entire
diagnostic matches the generated path. Additional diagnostics make the
observation incomplete. The other categories in #3995 remain open.

## Run

Provision AILANG v1.10.0, a local `z3` on `PATH`, the SEMAPRAX compiler, and a
Python with the verifier's `z3-solver` dependency. Use absolute tool paths, an
empty scratch directory on the external SSD and a disposable, offline sandbox.
The runner itself does not enforce a network boundary. Run the lightweight
report-boundary checks separately, then the live comparison:

```sh
TMPDIR="$SSD_TMP" "$PYTHON" -I -B \
  benchmarks/cross-language-v1/ailang/proof-obligations-v1/test_compare.py

"$PYTHON" -I -B benchmarks/cross-language-v1/ailang/proof-obligations-v1/compare.py \
  --compiler "$SPX" --ailang "$AILANG" --python "$PYTHON" \
  --scratch "$EMPTY_SSD_DIR" --timeout 120 > "$SSD_TMP/proof-obligations.json"
```

The JSON has `authority: none`, fixture and executable digests, exact SEMAPRAX
tool inventories, the reported AILANG version and the hash and reported version
of `z3` found on `PATH`. That PATH identity does not prove which solver AILANG
actually loaded. The two toolchains can use different Z3 versions and their
reported numeric models are retained. The compiler source revision is not
inferred from its binary hash.

Each external check has a wall deadline and a four MiB bound per captured
stream. The SEMAPRAX solver also applies its own documented per-query time and
resource limits. Timings include process startup. Peak RSS includes a sampled
process-tree peak and the leader's kernel high-water mark; sampling can miss
short-lived children, and neither value is a hard memory cap. A timeout or
output-limit refusal is incomplete. One run is not a stable performance
comparison. Retain the output and toolchain provisioning separately.

## Extended comparison

The [obligation matrix](MATRIX.md) adds sources and a runner for variants, UTF-8,
nested calls, recursion, collections, generic instances, overflow, other failure
paths and two applications. It also adds AILANG counterexample replay, partial
helper controls and separate bounded and assumed categories. The [complete rerun](MATRIX.md#all-categories-after-the-fixes)
decided all 52 SEMAPRAX targets and replayed all reported counterexamples
from both tools. A weak guarantee can admit more than one implementation.
Coverage on these pairs does not establish a language-level winner.

## Batch measurement

The SEMAPRAX-only `batch.py` compares fresh standalone proofs with the batch
command across the same 34 cases and 52 authored targets. It checks each
classification and requires replayed refutations, compares receipt objects and
witnesses, and replays the batch receipt. Differences in otherwise valid
witnesses are reported. The companion command measures AILANG separately.

```sh
"$PYTHON" -I -B benchmarks/cross-language-v1/ailang/proof-obligations-v1/batch.py \
  --compiler "$SPX" --python "$PYTHON" --scratch "$EMPTY_SSD_DIR" \
  --repetitions 3 --timeout-ms 300000 > "$SSD_TMP/batch-matrix.json"
```

Each repetition alternates the order of the standalone and batch lanes. Wall
times include startup and verification, not isolated solver time. The separate
receipt replay time also includes verification. The first observation identifies
process order only; it does not assert cold filesystem caches. Sampled process
tree RSS can miss short-lived processes; the batch and replay samples also
include the leader's kernel high-water mark. Scratch must be empty and on the
external SSD. The driver requires a compiler with the new batch interface.

Use the companion driver in a separate empty directory for AILANG 1.10.0.
The optional absolute Bash wrapper is invoked with the AILANG executable
followed by its arguments. It must allow reads of the second scratch directory.

```sh
"$PYTHON" -I -B benchmarks/cross-language-v1/ailang/proof-obligations-v1/ailang_batch_cost.py \
  --ailang "$AILANG" --ailang-wrapper "$WRAPPER" --scratch "$SECOND_SSD_DIR" \
  --repetitions 3 --timeout 60 > "$SSD_TMP/ailang-batch.json"
```

### 34 programs and 52 targets on macOS arm64

Three serial repetitions on the same host, with process startup included.
The [SEMAPRAX samples](batch-macos-arm64.json) used one release executable
(optimization level 2, 64 codegen units, LTO off) and Python 3.13 with
z3-solver 5.5.0.0. The [AILANG samples](ailang-batch-macos-arm64.json) used
v1.10.0 at 819838b, strict verification with the int64 model, one Go scheduler
thread, and a network-denied launcher. Z3 4.12.5 was first on PATH. The
driver records its identity but cannot attest which solver AILANG loaded.

| Work in each repetition | Median elapsed | Median peak tree RSS |
| --- | ---: | ---: |
| SEMAPRAX, 34 fresh checks | 9.474 s | 220,672 KiB |
| SEMAPRAX, one batch | 2.661 s | 158,688 KiB |
| SEMAPRAX, replay the whole batch | 2.676 s | |
| AILANG, 34 fresh checks | 1.654 s | |
| AILANG, checks plus 30 witness and control processes | 2.444 s | |

Batching reduced SEMAPRAX elapsed time by 72% (3.56×) and sampled peak
tree RSS by 28%. Each fresh check and the batch run checked counterexamples
in the interpreter. Replaying a receipt is an additional complete check.
Both modes found 34 static proofs, two bounded proofs and 16 replayed
refutations. Each batch regenerated byte for byte, including during replay.

One of the 34 receipts differed between modes in all three repetitions.
On a focused comparison of `application_calendar.false`, the standalone
checker chose year 100 and the batch chose −9223372036854775800. Both
replayed the same failed `date.leap` postcondition directly and via
`date.days`, with the same status, outcome and clause. Only the arguments,
enumeration counts and input-dependent wrapper and trace hashes differed.
Do not assume the solver chooses the same model across invocation modes.

The first standalone process took 274 ms in the first repetition. A separate
instrumented worker matched the exact batch receipt. Imports took 102 ms,
224 solver checks took 203 ms and 30 interpreter processes took 301 ms.
The 69 tool inventories took 1.582 s, overlapping graph creation and
compiler reads. These timings overlap and cannot be summed.

AILANG had 27 static proofs, three bounded proofs and 12 replayed
refutations. One target assumed a helper, three were unknown and six
were unsupported by the verifier. This timing driver omits the two
additional one-input runtime probes in [the earlier matrix](MATRIX.md).
It does include checked, unchecked, neighbor and caller controls where
applicable to a witness. AILANG finished sooner even with those controls.
The coverage, controls, solver versions and process isolation differ.
These numbers compare the listed workflows only.

### Isolated solver contexts on macOS arm64

The [January 1 repeat](batch-isolated-macos-arm64.json) used the same 34
source digests, host, release settings and solver wheel as the previous
SEMAPRAX measurement. Add `--require-identical` to the command above to
reject any per-file difference in a witness or complete receipt. Each module
now gets a fresh solver context in the serial worker. Tool inventories compare
the archive and loaded library against authenticated bytes through EOF.

| Measurement | Previous median | Repeat median |
| --- | ---: | ---: |
| 34 standalone processes | 9.474 s | 9.568 s |
| First standalone process of each round | 263 ms | 263 ms |
| One batch | 2.661 s | 2.578 s |
| Replay of that batch | 2.676 s | 2.558 s |
| Sampled peak tree RSS for the batch | 158,688 KiB | 196,080 KiB |

Batch times were 2.679, 2.554 and 2.578 seconds. The median fell 3.1% and
sampled peak memory rose 23.6%. The ranges overlap. These are three local
observations per build, with other compiler changes between builds. They
do not establish a general speedup. The earlier 2.444 s AILANG result
with its witness controls remains faster on this workload, with the
different coverage described above.

All 102 per-module receipt comparisons matched, including both paths to
`date.leap` clause `ensures.0`. Each round retained 34 static proofs, two
bounded proofs and 16 interpreter-replayed refutations. Every aggregate
receipt replayed byte for byte. The original measurements remain unchanged.

The independent loose-module probe regenerated the exact CLI receipt. The
69 inventories used 974 ms of overlapping wall time. The probe records
thread CPU for each module and the final check separately. Compiler reads
accounted for 979 ms, solver library reads 205 ms, loose review modules
250 ms, solver bindings 42 ms and Python 4 ms. The CLI loads review modules
from an archive. The probe uses individual files. CPU and overlapping wall
times cannot be added to predict the effect of another optimization.
