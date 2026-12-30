# Bend 2 on laws, proof checking and edit cost

Status: Comparative review, 26 December 2026.

Audience: language designers, compiler developers and benchmark maintainers.

[Bend 2 source](https://github.com/bendlang/bend/tree/6dda2093ab084e21529e1906b3d0e55b8b5ebe50) · [SEMAPRAX source](https://github.com/wavect/semaprax/tree/322668b6baf245d0c18f6b7a6d9972780f051ccd) · [Review request](https://github.com/wavect/semaprax/issues/3079)

When an agent edits a function, which command checks that the original law
still holds? Bend gives the proof its own entry point. In SEMAPRAX the
command and its flags decide whether an unresolved law can pass. We read
the upstream documentation and the SEMAPRAX source. The experiments below
come from an earlier benchmark. Neither compiler was run for this review.

## Which claim was checked?

The [Bend guide in the README](https://github.com/bendlang/bend/blob/6dda2093ab084e21529e1906b3d0e55b8b5ebe50/README.md)
places specifications in `LAWS.bend` and implementations of their proofs in
`PROOF.bend`. Its example proves a statement by induction and rewriting.
The proposed workflow checks the proof entry after an edit. Checking some
other entry does not show that the intended theorem was included.

| Question | Bend 2, as documented | SEMAPRAX at the reviewed revision |
| --- | --- | --- |
| What does the author supply? | A proposition and a proof term. The guide describes explicit type annotations and no general tactic search. | A [file law](FILE-LAWS-V1.md) can call pure functions under a guard. The compiler can establish some propositions by reasoning about bodies. Separate [induction tools](LIST-INDUCTION-V1.md) cover specific shapes. |
| Can a sample pass without proof? | The proof entry requires the theorem's proof to check. | An undecided law with successful samples can pass ordinary `test`. Use `test --fail-undecided` on the whole interpreter suite to require a decision. A proved returning-value claim can still leave runtime faults open. |
| What does the kernel see? | [The verdict kernel](https://github.com/bendlang/bend/blob/6dda2093ab084e21529e1906b3d0e55b8b5ebe50/bend2/bendtt.lean) checks translated terms. Upstream excludes parsing and translation from its proof. | [Wasm certification](../proofs/kernel-stack/codec/README.md) checks an artifact under stated assumptions for admitted exports. The ordinary law report supplies no such artifact theorem. |
| What runs in parallel? | The README distinguishes native and GPU targets and flags experimental shared atomic arrays as unsafe. | [#3078](https://github.com/wavect/semaprax/issues/3078) tracks simultaneous source calls. A model of scheduling alone establishes no execution speedup or authority to launch work. |

For a code review, keep the intended property fixed across both versions.
A proof of sortedness alone accepts a function that always returns an empty
list. [LAW-16](BEND2-LAW-BENCHMARK-V1.md) also requires permutation with
multiplicity. Its transfer task similarly requires the intended balance
changes as well as conservation.

## What can a warm check skip?

The [Bend changelog](https://github.com/bendlang/bend/blob/6dda2093ab084e21529e1906b3d0e55b8b5ebe50/CHANGELOG.md)
lists `bend-cache` as a separate tool. Its
[cache guide](https://github.com/bendlang/bend/blob/6dda2093ab084e21529e1906b3d0e55b8b5ebe50/tools/bend-cache/README.md)
describes recording which definitions a check read. Unchanged reads permit
a skip for `--check-only`. The authors recommend an uncached final check.
The verdict kernel still checks everything.

SEMAPRAX has [dependency-aware proof work](https://github.com/wavect/semaprax/issues/385)
and [affected test selection](PROJECT-TEST-SELECTION-V1.md). Selecting a
smaller set of tests answers a different question from reusing a checked
proof. A fair edit experiment compares unchanged reruns, unrelated edits,
changed callees and rejected signature changes. Record the selected law IDs,
proof decisions and failure statuses before interpreting elapsed time. An
omitted or undecided obligation cannot count as a faster proof.

## What the earlier measurements support

[Issue #392](https://github.com/wavect/semaprax/issues/392) records evidence
through SEMAPRAX `7985e4be1`. The [benchmark](BEND2-LAW-BENCHMARK-V1.md)
pins Bend `947db722640c86247849343657bf2f7ef01cb7f1`, a different revision
from the one reviewed above. Each retained capsule identifies its own inputs
and tools.

* The Boolean agent campaign used ten paired trials in its second profile.
  Nine pairs were fully accepted and one Bend candidate failed. It retained
  provider token and cost events. The first profile stopped after exceeding
  its requested budget and stays separate. A count of accepted pairs cannot
  establish a token advantage.
* The matched Boolean Project edit recorded thirty ordinary checks per
  language and state. Both rejected a provider signature change. The
  separate Bend verdict measurements cover a different phase. This experiment
  did not demonstrate incremental cache reuse.
* Five original checked-`u32` cells lacked an equivalent SEMAPRAX domain at
  the measured revisions. Neither the Boolean trials nor the guarded-`i64`
  programs replace those cells.

A new comparison should charge the prompt, implementation, proof text,
diagnostic feedback and all repairs to the same model budget. Keep cold
checks, cached checks, verdicts, compilation and execution separate. The
published samples do not settle current compiler speed, GPU throughput or
model cost on a larger project.

## Open work reviewed on 27 December 2026

The [Bend 2 repository](https://github.com/HigherOrderCO/Bend2/blob/main/README.md)
points to [bendlang/bend](https://github.com/bendlang/bend). The source head
was still `6dda2093a`. We paged through the repository's open GitHub items
and recorded [162 issues and 139 pull requests](../benchmarks/cross-language-v1/landscape/bend-open-work.json).
All 37 Bend entries in the earlier [multi-repository sample](../benchmarks/cross-language-v1/landscape/open-work-extended.json)
occur here. This adds 264 distinct items. The snapshot records returned
numbers and kinds. A paginated read has no atomic snapshot guarantee.
Proposals and reported workloads guide the following checks. They do
not establish which compiler wins an execution benchmark.

### What gets read when looking for a separator?

[Bend #2353](https://github.com/bendlang/bend/issues/2353) and
[PR #2407](https://github.com/bendlang/bend/pull/2407) discuss byte search
and equality of ranges of unsigned words. The matching workload for
`std.bytes.index_of` is a scan for one byte. `field_end` starts at a
caller-supplied offset. Both must ignore adjacent bytes outside a borrowed
window. The native [lowering](../src/codegen/native_emit/expression.rs)
can use one bounded search for an eligible nonempty window. A class with
excluded byte values or two distinct stops still needs the general scan.
Interpreter steps measure fuel, while the native witness intercepts actual
search calls. Neither tells us which instructions a C library uses.

For equality, [the library](../std/bytes/README.md) compares up to eight
bytes per iteration. A mismatch in the first byte can cause seven more
in-range reads on each side. The [comparison harness](../tests/project/standard_library/byte_spans.rs)
counts word operations and the underlying byte reads separately. This
exercise covers bytes. It does not expose a general U32 array operation.
Secret comparisons must use the dedicated authentication routine.

### What gets repeated across branches or workers?

* [Bend #1266](https://github.com/bendlang/bend/issues/1266) and
  [PR #2433](https://github.com/bendlang/bend/pull/2433) concern the cost
  of rebuilding text during matching. SEMAPRAX [lowers text patterns](../src/parser/text_match.rs)
  into comparisons. The distinct risk is scanning an already checked
  borrowed input on each attempted arm. [#3360](https://github.com/wavect/semaprax/issues/3360)
  counts UTF-8 validations on hits and misses while retaining entry checks.
* [Bend #2141](https://github.com/bendlang/bend/issues/2141) describes a
  worker wakeup cost for small parallel expressions. A SEMAPRAX
  [scoped pair](SCOPED-PAIR-V1.md) can create one joinable worker per pair.
  Worker creation itself can dominate a tiny calculation. The regression
  distinguishes failure to start from a started sibling that must settle.
  The interpreter and Web execute in source order. The
  [Bend proposal for shared array readers](https://github.com/bendlang/bend/pull/2412)
  goes beyond this scalar interface. It would require an explicit loan
  covering the join, including when a sibling fails.
* [Bend #2229](https://github.com/bendlang/bend/issues/2229) and
  [PR #2411](https://github.com/bendlang/bend/pull/2411) concern copies
  of wide records. SEMAPRAX [scoped traversal](SCOPED-RECORD-VEC-TRAVERSAL-V2.md)
  admits specific row layouts. Success on the ShiftSim rows cannot be
  extrapolated to the reported 80-field workload or concurrent traversal.

### Which evidence would change the comparison?

[Bend #2347](https://github.com/bendlang/bend/issues/2347) raises a boundary
question about U32 input from JavaScript. Source acceptance, arithmetic
overflow, and checks at an external ABI are separate questions. The
[SEMAPRAX source probe](../benchmarks/bend2-law-v1/law16_checked_u32_admission.py)
requires successful checks of all three fixed inputs before it executes
anything. The maximum accepted result and the exact addition failure
must both match. A syntax error, crash or different executable cannot
substitute for checked overflow. The probe makes no JavaScript ABI claim.

At `54da9584a` the [admission receipt](../benchmarks/bend2-law-v1/evidence/checked-u32-admission-54da9584a/report.json)
records three successful checks and three matching interpreter outcomes,
including the refusal of `4294967295u32 + 1u32`. The [same run](https://github.com/wavect/semaprax/actions/runs/52146933820/job/161248664335)
passed all three integer profile tests, covering unsigned order, carry and
first failure in the interpreter, native O0 and O2 and both Core Wasm
emitters. Other steps in that job failed. This result admits the three
fixed internal scalar probes only. The five historical law tasks still
need their own checked obligations and matched measurements.

[Bend #2431](https://github.com/bendlang/bend/issues/2431) reports different
instruction counts with the same loop text. For a speed comparison retain
the whole translation unit, compiler version, target and options, input
distribution, warmup and repeated elapsed samples. For an agent comparison
retain the entire repair transcript and verify the resulting law on the
same domain. Tokenizing the accepted source alone misses diagnostic and
repair costs. Neither comparison is supplied by a count of upstream issues.

## Boolean source cost by interface, 27 December 2026

The [historical recount](../benchmarks/bend2-law-v1/evidence/boolean-source-v1.json)
authenticates the recorded outcomes and source inventories at Bend
`947db722640c86247849343657bf2f7ef01cb7f1`. Each file is a separate frame.
Counts include all authored proofs, drivers, manifests and tests in that arm.
Both cl100k_base and o200k_base produced the figures below.

| Accepted task and scope | SEMAPRAX bytes | Bend bytes | SEMAPRAX tokens | Bend tokens |
| --- | ---: | ---: | ---: | ---: |
| Historical negation | 501 | 327 | 166 | 91 |
| Historical refactor | 532 | 451 | 173 | 124 |
| Project before edit | 853 | 427 | 260 | 115 |
| Project after edit | 879 | 551 | 266 | 148 |
| Replacement provider only, prior tree retained | 142 | 330 | 40 | 87 |
| Single file, negation | 264 | 327 | 90 | 91 |
| Single file, refactor | 290 | 451 | 96 | 124 |

Bend uses fewer tokens for each historical whole input. SEMAPRAX uses fewer
for the changed file when the client retains the rest of the Project. The
historical negation and refactor use a selected SEMAPRAX Z3 postcondition
and score only the false input in main. The Project edit has a separate
relay and tests in SEMAPRAX. Its entry returns i64 where Bend returns Bool.
The three rejected attacks have their own counts in the recount and do
not enter this table.

The [single-file capture](../benchmarks/bend2-law-v1/evidence/boolean-single-file-v1.json)
uses the local SEMAPRAX debug build from `d6db67f76576bdb9d7cdd7b37b2162fb67d4766c`
and the same archived Bend inputs. Bend prints two Boolean strings. SEMAPRAX
packs the false and true results into the high and low bits of an i64.
The driver evaluated both calls and returned 2 for both implementations.
The strict test command proved the unchanged `app.not` law by body paths
in both cases. Identity and constant true returned 1 and 3 and both produced
counterexamples. The harness independently rejects a removed, weakened or
renamed law before execution. Each input passes a canonical format check.
This compares different proof mechanisms and output encodings. The one-token
margin is sensitive to driver spelling. It establishes no general ranking,
provider cost, elapsed time, proof equivalence or checked-u32 result.

From the repository root with tiktoken 0.12.0 and both pinned vocabulary
files in the offline cache, use the following commands. The second command
requires an existing scratch directory and writes a new capture to stdout.

```sh
B=benchmarks/bend2-law-v1
python3 -IB "$B/law16_boolean_source_tokens.py" --verify "$B/evidence/boolean-source-v1.json"
python3 -IB "$B/law16_single_file.py" --compiler "$SPX" --scratch "$SCRATCH"
```

## Reachable, untaken parallel branch, 27 December 2026

[Bend #2382](https://github.com/bendlang/bend/issues/2382) asks how a
reachable parallel expression changes sequential execution. In this
[local comparison](../benchmarks/bend2-law-v1/evidence/reachable-pair-v1.json)
each program starts with 1 and performs 12,000,000 steps. The next word is
`(31 * acc + n) mod 2^32` with n descending from 11,999,999 to zero.
Both variants pass false to the branch in step. Only the unused arm changes
from ordinary calls to a parallel pair. Each of the 20 fresh processes
printed the independent oracle's 1953391233 with a newline and exited
successfully with empty stderr.

| Input | Source bytes | cl100k_base | o200k_base | Executable bytes | Median ms |
| --- | ---: | ---: | ---: | ---: | ---: |
| SEMAPRAX plain | 581 | 205 | 205 | 34,280 | 23.763 |
| Bend plain | 543 | 212 | 211 | 71,288 | 11.090 |
| SEMAPRAX pair | 625 | 213 | 213 | 34,280 | 23.707 |
| Bend pair | 535 | 210 | 209 | 71,704 | 48.802 |

Each source file was counted alone with tiktoken 0.12.0. After one
warmup per arm, four balanced blocks rotate every arm through every
position. Times include process startup, output and exit. Bend won the
plain loop. SEMAPRAX won the pair case. The small difference between
the two SEMAPRAX times is within the variation of this short run.

The local arm64 Mac used Apple clang 21.0.0. SEMAPRAX debug compiler
`d6db67f76576bdb9d7cdd7b37b2162fb67d4766c` built native C at its default
-O2, with a while loop, checked i64 arithmetic and explicit remainder.
Bend `6dda2093ab084e21529e1906b3d0e55b8b5ebe50` used Bun 1.2.5 to emit C,
then clang -O3 with pthread and libm, a Nat countdown and wrapping U32.
The harness sets BENDRTS to --threads 2. The receipt includes tool,
source, C and binary hashes, flags, order and individual observations.
These costs include runtime and arithmetic differences. This run measures
neither active fork throughput nor the original issue's workload.

To repeat in an offline environment with a clean Bend checkout, an empty
scratch directory and clang on PATH, provide the build revision explicitly.

```sh
python3 -IB benchmarks/bend2-law-v1/reachable_pair.py \
  --scratch "$SCRATCH" --semaprax "$SPX" --revision "$REVISION" \
  --bun "$BUN" --bend "$BEND"
```

### Numeric inputs to comparison tools

[Bend PR #2315](https://github.com/bendlang/bend/pull/2315) checks a cache
threshold before writing a file. The same issue arises for deadlines in
our law comparison. Python accepts `1e9999` as infinity and `NaN` compares
neither greater than nor less than zero. The law runner, Boolean driver
and historical nonadmission driver now require finite, positive seconds
before tool discovery. The offline checks mock invocation and exercise
both fractional durations and defaults. They leave the previous result
files and all measured times unchanged.

```sh
python3 -IB -m unittest discover -s benchmarks/bend2-law-v1 -p test_driver_deadlines.py
```

### Which changes helped the loop?

A [ten-program comparison](../benchmarks/bend2-law-v1/REACHABLE-MASK.md)
separates checked failure-token guards in native code from an explicit
low-word mask justified by the input bounds. All 110 processes printed
the expected result. The mask alone moved both medians by less than 1%.
With guards, the mask took the plain loop from 19.657 to 13.715 ms.
Bend still won that case at 10.992 ms. SEMAPRAX took 13.697 ms against
Bend's 48.706 ms with the untaken pair. That branch starts no worker
on the SEMAPRAX path. No inference about parallel scaling follows.

### Keeping both names when a serial operation becomes parallel

The [four pricing inputs](../benchmarks/bend2-law-v1/fixtures/pair-binding-v1)
calculate goods and fee separately and use each result three times.
Binding the two results directly costs one more token than the original
two serial statements. It saves ten compared with introducing a pair
and writing both projections. Replacing all uses with projections
requires changing the following conditional as well.

| SEMAPRAX variant | Source bytes | Source tokens | Replacement tokens | Formatted bytes | Formatted tokens |
| --- | ---: | ---: | ---: | ---: | ---: |
| Serial | 310 | 102 | 16 | 318 | 109 |
| Pair and two bindings | 358 | 113 | 27 | 366 | 120 |
| Pair and inline projections | 338 | 105 | 35 | 346 | 112 |
| Named pair | 313 | 103 | 17 | 366 | 126 |

Both pinned tokenizers give the same numbers. The replacement counts
complete lines through the last changed line, including their newlines.
The serial row counts the original bindings. The inline edit replaces
32 tokens including the conditional. This is a cost for a specific edit
within SEMAPRAX. There is no matched Bend authoring transcript here.

The [hosted check](https://github.com/wavect/semaprax/actions/runs/52140883571/job/161229327066)
on 9765a6422 accepted all four files and reparsed their formatted output.
The named form returned 105. The formatter expands it with the fresh
name `_if1`, which costs **six more tokens** in the complete file than
the handwritten temporary `pair`. The [receipt](../benchmarks/bend2-law-v1/evidence/pair-binding-cost-v1.json)
records both forms. Recount offline with the same vocabulary cache.

```sh
B=benchmarks/bend2-law-v1
python3 -IB "$B/pair_binding.py" | cmp - "$B/evidence/pair-binding-cost-v1.json"
```

### Entering the fork once and on every iteration

The [active driver](../benchmarks/bend2-law-v1/active_pair.py) fixes the
same native tools as the earlier reachable-pair run. It starts at one and
runs 32 steps, with i decreasing from 31 to zero. Set x to half the previous
word rounded down plus i. Use x directly except on split steps, when the
term is three times the lower half plus the upper half. The next word is
30 times the previous word plus this term, reduced modulo 2³². All
unreduced intermediates fit checked i64. Bend reduces earlier with U32,
which gives the same final word at each step. The calls use x, before any
multiplication by three.

The independent oracle uses twice x minus its low bit for a split.
With multiplier 31, omitting some early splits left the final word unchanged.
The new driver rejects a workload if omitting any one scheduled split
preserves the answer. Splitting only at i = 17 returns 3,263,771,719.
Splitting every time returns 485,864,673.

[Raw receipt](../benchmarks/bend2-law-v1/evidence/active-pair-v1.json)
on arm64 macOS, SEMAPRAX d6db67f76 with clang -O2 and Bend 6dda2093a
with clang -O3 and two runtime threads. The source token counts use
cl100k_base and o200k_base. Only the Boolean literal changes between
schedules. Each time is the median of four fresh processes in balanced
order after a warmup. The range is the full minimum to maximum in ms.

| Language and construction | Tokens | Executable bytes | One split, ms | 32 splits, ms |
| --- | ---: | ---: | ---: | ---: |
| SEMAPRAX serial | 220 / 220 | 34,312 | 2.599 (2.080–7.570) | 2.554 (2.219–3.673) |
| Bend serial | 247 / 246 | 71,288 | 2.857 (2.171–3.898) | 2.905 (2.462–3.353) |
| SEMAPRAX pair | 228 / 228 | 34,696 | 2.668 (2.112–4.661) | 3.214 (2.778–4.033) |
| Bend pair | 245 / 244 | 71,704 | 2.896 (2.345–4.270) | 2.905 (2.546–3.958) |

All 40 process outputs matched. SEMAPRAX used fewer source tokens and
smaller executables in these examples. The repeated pair had a higher
median than Bend. The ranges overlap and startup is included, so the
timings do not isolate the cost of a worker or establish a general ranking.

Separate instrumented copies verified both leaves' arguments in order.
SEMAPRAX started and joined one worker per split. Bend returned one
two-child task per split and entered the corresponding join continuation.
The leaves ran on distinct threads for 0 of 1 and 11 of 32 Bend splits,
compared with 1 of 1 and 32 of 32 SEMAPRAX splits. Different thread
identities do not establish simultaneous execution. Instrumentation can
change scheduling. Neither probe was timed.

To repeat, use the same local tools, pinned offline vocabularies and a
fresh empty directory. The receipt substitutes `<scratch>` in the four
native build confirmations as well as in the recorded paths.

```sh
python3 -IB benchmarks/bend2-law-v1/active_pair.py \
  --scratch "$SCRATCH" --semaprax "$SPX" --bun "$BUN" --bend "$BEND_CHECKOUT" \
  --revision d6db67f76576bdb9d7cdd7b37b2162fb67d4766c > "$REPORT"
```

### Canonical pair binding at 54da9584a

The [second count](../benchmarks/bend2-law-v1/evidence/pair-binding-cost-v2.json)
uses [four formatter outputs](../benchmarks/bend2-law-v1/evidence/pair-binding-canonical-v2.jsonl)
from the [focused run](https://github.com/wavect/semaprax/actions/runs/52146933820/job/161248664335).
All seven binding checks passed. The named binding now formats to 321
bytes and 110 tokens in both pinned tokenizers, down from 366 bytes and
126 tokens. Projections still cost 366 bytes and 120 tokens. The serial
control uses 109 tokens and the inline pair uses 112. Authored inputs and
the three other canonical outputs are unchanged. The earlier reader still
reproduces its entire receipt byte for byte.

```sh
B=benchmarks/bend2-law-v1
python3 -IB "$B/pair_binding.py" --compact | cmp - "$B/evidence/pair-binding-cost-v2.json"
```

[Worker reuse](../benchmarks/bend2-law-v1/WORKER-REUSE.md) measures a
different cost. Repeated dispatch got faster in a private trial, but the
single-dispatch started median grew and serial execution still won.

## Standalone pair entry, 29 December 2026

[Issue #3502](https://github.com/wavect/semaprax/issues/3502) moves the
worker binding from thread-local storage into the invocation context.
On this arm64 Mac the previous executable had a 16,384-byte Mach-O
`__DATA` segment containing only `__thread_vars` and `__thread_bss`.
The new executable has neither section and omits that segment. The file
shrunk by 16,672 bytes, or 31.6%. Segment sizes and file lengths differ
because the latter include other changes such as link metadata.

The [comparison](../benchmarks/bend2-law-v1/compare_pair_entries.py)
uses the [two split schedules above](#entering-the-fork-once-and-on-every-iteration).
The [receipt](../benchmarks/bend2-law-v1/evidence/pair-entries-v1.json)
records six fresh process samples per cell, in all six orders after one
warmup per executable and schedule. All 42 runs returned the expected
word and newline with empty stderr. Times include process startup, output
capture and exit. Parentheses give the minimum and maximum in milliseconds.

| Compiler and revision | cl100k / o200k source tokens | Executable bytes | One split, median ms | 32 splits, median ms |
| --- | ---: | ---: | ---: | ---: |
| Bend `6dda2093a` | 245 / 244 | 71,704 | 2.864 (2.433–6.598) | 2.626 (2.547–8.182) |
| SEMAPRAX `39a7b7ff0` | 228 / 228 | 52,776 | 2.622 (2.200–4.965) | 2.507 (2.429–5.257) |
| SEMAPRAX `e740d1b88` | 228 / 228 | 36,104 | 2.464 (2.285–3.710) | 2.445 (2.239–3.673) |

Only the new SEMAPRAX executables were rebuilt. The driver verified
the archived Bend and previous SEMAPRAX executables by hash before
running fresh copies. Source counts come from the pinned #3391 inputs.
Bend used Clang `-O3` and two runtime threads. SEMAPRAX used `-O2` and
the [standalone dispatch policy](SCOPED-PAIR-V1.md#worker-lifetime).
The new medians were lower in both schedules. The ranges overlap and
six samples cannot establish a lasting speed advantage. This comparison
covers neither serial execution nor throughput on larger computations.

[Rattle #1800](https://github.com/anthropics/rattle/issues/1800) asks
about proving termination of an empty thread scope. The SEMAPRAX
zero-split regression checks return and zero thread starts on one concrete
loop. It supplies no termination proof. [Bend PR #2441](https://github.com/bendlang/bend/pull/2441)
concerns the lifetime of a join node after dispatch. The SEMAPRAX worker
uses one stack job at a time. The caller waits for the worker to release
that job before returning, even when the left call fails. The timing
run does not exercise the multi-worker scenario discussed in that PR.

To repeat on the original Mac, use the trusted scratch archives from
`active_pair.py` and `standalone_pair.py` at the recorded revisions.
The driver requires their exact binaries and an empty output directory.

```sh
python3 -IB benchmarks/bend2-law-v1/compare_pair_entries.py \
  --archive "$ACTIVE_PAIR_ARCHIVE" --previous "$STANDALONE_PAIR_ARCHIVE" \
  --scratch "$SCRATCH" --semaprax "$SPX" --revision "$BUILD_REVISION"
```

## Portable low-word arithmetic, 30 December 2026

On the same 12-million-step countdown, Bend still wins the plain loop.
When the program also contains a reachable parallel branch that never
runs, both SEMAPRAX versions finish sooner. The
[standard function](STANDARD-LIBRARY-V1.md#low-word-multiply-add) also
handles inputs whose product overflows before a trailing mask can run.

| Program | Plain median, ms | Untaken branch median, ms | Executable bytes, plain / branch |
| --- | ---: | ---: | ---: |
| SEMAPRAX checked product and mask | 14.949 | 14.891 | 34,216 / 34,872 |
| SEMAPRAX standard multiply-add | 14.462 | 14.813 | 33,432 / 33,432 |
| Bend 2 U32 | 11.857 | 50.609 | 71,288 / 71,704 |

[All samples and build identities](../benchmarks/bend2-law-v1/evidence/word-comparison-v1.json)
come from one arm64 Darwin 25.5.0 session. A warmup per program preceded
six balanced blocks of fresh processes. Medians include startup and
output. All 42 runs printed 1953391233 and exited successfully with empty
stderr. The ranges of the two SEMAPRAX implementations overlap. The
small difference between them does not establish a repeatable speedup.
The branch comparison says nothing about active parallel throughput.

The [driver](../benchmarks/bend2-law-v1/word_comparison.py) checks the
[original receipt](../benchmarks/bend2-law-v1/evidence/reachable-pair-v1.json),
Bend sources, generated C and binaries from `6dda2093a` before reuse.
It verifies the [mask edit](../benchmarks/bend2-law-v1/REACHABLE-MASK.md)
and requires each word fixture to insert the exact library declaration
and change only the recurrence expression. The cached SEMAPRAX compiler
at `f3dd27c36` compiled the standalone inputs. This avoids depending on
a newer bundled library. Apple clang 21 used the ordinary compiler flags,
including -O2 for SEMAPRAX and -O3 for Bend. Bend ran with two runtime
threads. The tool revisions are operator supplied. The file hashes bind
the measured artifacts.

To replay locally, keep the original reachable-pair scratch directory,
including arm2 and arm3, and use a new empty directory for the four
SEMAPRAX builds. The original binaries are local and platform specific.
Run with trusted tools in an offline sandbox.

```sh
python3 -IB benchmarks/bend2-law-v1/word_comparison.py \
  --semaprax "$SPX" --revision "$BUILD_COMMIT" \
  --prior "$PAIR_SCRATCH" --scratch "$EMPTY_SCRATCH"
```

## Two consecutive steps per loop, 30 December 2026

[Plain](../benchmarks/bend2-law-v1/fixtures/reachable-pair-v1/plain-two.spx)
and [pair](../benchmarks/bend2-law-v1/fixtures/reachable-pair-v1/pair-two.spx)
still call the same step function on every term. The loop now consumes
two terms at a time. At remaining count r > 1, it visits r − 1 and
r − 2 in order. The second call receives the first result. Subtracting
two is safe and leaves the same state as two original iterations. A
remaining count of one consumes zero once. Nonpositive counts preserve
the initial value. Interpreter probes for both Boolean values at counts
−1, 0, 1, 2, 3, 7 and 10 agreed with the sequential oracle in both
fixtures. The true branch returns its input, so it ends at zero on any
nonempty walk.

The [driver](../benchmarks/bend2-law-v1/countdown.py) verifies the exact
source edit against the preceding word fixtures and rechecks both pairs
of archived controls. In [this run](../benchmarks/bend2-law-v1/evidence/countdown-v1.json)
all 42 processes produced 1953391233. One warmup per arm preceded six
balanced blocks. Each median includes startup, output and exit on the
same arm64 Darwin host with the preceding compiler versions and flags.

| Source shape | Plain median, ms | Untaken branch median, ms | Plain / branch source bytes | Plain / branch executable bytes |
| --- | ---: | ---: | ---: | ---: |
| SEMAPRAX one step | 14.552 | 14.990 | 960 / 1,004 | 33,432 / 33,432 |
| SEMAPRAX two steps | 6.878 | 6.685 | 1,056 / 1,100 | 33,432 / 33,432 |
| Bend 2 one step | 11.932 | 50.247 | 543 / 535 | 71,288 / 71,704 |

In the plain SEMAPRAX binary, Apple clang 21 reduced the two dependent
updates to a 32-bit multiply-add by 961. The additive term decreases by
64 each iteration. Expanding 31 × (31 × acc + r − 1) + r − 2 gives
961 × acc + 32 × r − 33, which explains both constants. This is the
optimizer's result for a fixed entry point. The extra 96 source bytes
buy a speedup here. The default compiler does not rewrite user loops.
The Bend controls still take one step at a time in this experiment.

Replay with trusted local tools in the offline sandbox, the original
reachable-pair archive, the word comparison archive and an empty directory.

```sh
python3 -IB benchmarks/bend2-law-v1/countdown.py --semaprax "$SPX" \
  --scratch "$EMPTY_SCRATCH" --word "$WORD_SCRATCH" --prior "$PAIR_SCRATCH"
```

## Matched two-step loops, 30 December 2026

With both programs processing two terms per iteration, SEMAPRAX took
less time and produced smaller executables on this Mac. Bend needed
fewer source tokens. The shorter one-step Bend program also ran faster
than its two-step version in the preceding and current sessions respectively.
The two sessions had separate warmups and timing blocks.

| Program | Median ms (range) | Executable bytes | Source bytes | cl100k / o200k tokens |
| --- | ---: | ---: | ---: | ---: |
| SEMAPRAX plain | 6.789 (6.268–8.082) | 33,432 | 1,056 | 373 / 376 |
| Bend plain | 13.421 (13.142–14.081) | 71,288 | 704 | 265 / 264 |
| SEMAPRAX untaken branch | 6.830 (6.461–7.260) | 33,432 | 1,100 | 381 / 384 |
| Bend untaken branch | 52.848 (51.716–54.295) | 71,736 | 696 | 263 / 262 |

The [driver](../benchmarks/bend2-law-v1/two_step.py) changes only the
recursive walk in [plain Bend](../benchmarks/bend2-law-v1/fixtures/reachable-pair-v1/plain-two.bend)
and [pair Bend](../benchmarks/bend2-law-v1/fixtures/reachable-pair-v1/pair-two.bend).
Matching the remaining Nat before binding the intermediate value keeps
the pattern in a position accepted by Bend. For a count of at least two,
the first step uses tail + 1 and the second uses tail. Both fit U32
throughout this workload. At count one the final step uses zero. The
plain Bend route also returned the expected 1, 31 and 2919796290 at
counts 0, 1 and 7. Negative counts are outside the Nat domain.

[All 36 processes](../benchmarks/bend2-law-v1/evidence/two-step-v1.json)
returned 1953391233 with empty stderr. Block −1 warmed each executable.
The next eight blocks used two balanced cycles. Times include process
startup and output. Counts use tiktoken 0.12.0 `encode_ordinary` on each
complete UTF-8 input including the final newline. The SEMAPRAX inputs
include a copy of the exact standard word helper and its range guarantee.
Bend uses U32 directly. Neither side includes its runtime sources.

In the plain arm64 binaries, the SEMAPRAX hot loop used a multiply-add
by 961. Bend's hot loop kept two shift-and-add updates. Its multiply-add
by 961 was after the loop. This observation concerns these specific
compiled programs. The parallel branch stays untaken and this run
measures no proof-checking time or active worker scaling.

The driver checks the previous SEMAPRAX sources, generated C and binaries
against the countdown receipt. It builds Bend at `6dda2093a` with Bun 1.2.5
and Apple clang 21 at -O3. SEMAPRAX used the cached `f3dd27c36` compiler
at -O2. Use the original local countdown archive and an empty directory
in the offline sandbox.

```sh
python3 -IB benchmarks/bend2-law-v1/two_step.py --countdown "$COUNTDOWN_SCRATCH" \
  --scratch "$EMPTY_SCRATCH" --bend "$BEND_CHECKOUT" --bun "$BUN"
```

## Fixed multiplier source cost

The [plain](../benchmarks/bend2-law-v1/fixtures/reachable-pair-v1/plain-fixed.spx)
and [pair](../benchmarks/bend2-law-v1/fixtures/reachable-pair-v1/pair-fixed.spx)
sources inline a [checked expression for multiplier 31](NUMERIC-FUNCTIONS-V1.md#a-fixed-low-word-multiplier).
Every dispatch identity, branch and loop stays intact. The
[live proof](../scripts/graph_review/test_prove_live.py) compares the
two extracted branches, binds the wrapper's graph to its proof receipt
and checks both arithmetic safety and equality with an independent U32
calculation for all signed inputs. Omitting the accumulator's input
mask makes a concrete multiplication overflow.

| Complete two-step input | cl100k / o200k tokens | Source bytes | Median ms |
| --- | ---: | ---: | ---: |
| SEMAPRAX plain, general helper | 373 / 376 | 1,056 | 6.570 |
| SEMAPRAX plain, fixed factor | 247 / 247 | 710 | 6.799 |
| Bend plain | 265 / 264 | 704 | 12.968 |
| SEMAPRAX untaken branch, general helper | 381 / 384 | 1,100 | 6.578 |
| SEMAPRAX untaken branch, fixed factor | 255 / 255 | 754 | 6.397 |
| Bend untaken branch | 263 / 262 | 696 | 52.768 |

The [42 process results](../benchmarks/bend2-law-v1/evidence/fixed-word-v1.json)
all matched the independent oracle. The previous toolchain and flags,
one warmup and six balanced blocks per arm apply. All four SEMAPRAX
binaries had the same SHA-256 digest and size of 33,432 bytes. The
opposite shifts in plain and branch medians reflect measurement variation.
Bend used 71,288 and 71,736 executable bytes respectively.

The table counts submitted UTF-8 files with tiktoken 0.12.0
`encode_ordinary`. SEMAPRAX used fewer tokens but more source bytes.
Canonical formatting expanded the fixed programs to 738 and 782 bytes,
or 255 and 264 tokens with either encoder. The formatted pair costs
one more cl100k token and two more o200k tokens than the Bend pair.
A second format check passed and the entire graph JSON compared equal
before and after formatting for each program.

Use the same offline setup with the countdown and matched two-step
archives. Here `--word` supplies the two-step SEMAPRAX executables
and `--prior` supplies the two-step Bend executables.

```sh
python3 -IB benchmarks/bend2-law-v1/countdown.py --fixed --semaprax "$SPX" \
  --scratch "$EMPTY_SCRATCH" --word "$COUNTDOWN_SCRATCH" --prior "$TWO_STEP_SCRATCH"
```

## Can clang get the same speedup automatically?

On the original one-step programs, the answer for a two-way clang loop
hint was no. [The experiment](../benchmarks/bend2-law-v1/unroll.py)
checked the archived source, C, flags, clang and executables against the
word comparison receipt. It added only `#pragma clang loop unroll_count(2)`
at the unique application loop in each complete translation unit.

| One-step input | Original median ms | Hinted median ms |
| --- | ---: | ---: |
| Plain | 15.277 | 15.526 |
| Reachable but untaken fork | 15.333 | 15.581 |

All [36 processes](../benchmarks/bend2-law-v1/evidence/unroll-v1.json)
returned 1953391233, including one warmup per arm before eight balanced
blocks. Each executable occupied 33,432 bytes. On arm64, `otool -tv`
showed the same six instructions per loop from `sub w10, w9, w8` through
`b.hi` in the original and hinted mains. The binary hashes differed.
The small timing differences give no evidence of an improvement.

A separate loop calling a `noduplicate` function failed compilation under
the same warning policy with `-Werror,-Wpass-failed=transform-warning`.
The sandbox also denied xcrun cache writes during successful builds.
A blanket hint could break builds. The compiler stays unchanged.

Replay on the recorded host with the original word comparison scratch
directory and another empty directory, in the same offline environment.

```sh
python3 -IB benchmarks/bend2-law-v1/unroll.py --word "$WORD_SCRATCH" --scratch "$EMPTY_SCRATCH"
```

## Two scoped iterations on unchanged input

[The second experiment](../benchmarks/bend2-law-v1/unroll.py) copied the
whole checked iteration into two sibling C scopes. Each copy tests the
condition before changing the countdown. Both return to the same failure
epilogue. The source and the step function stayed unchanged. This measured
a candidate lowering on two exact archived C units. The compiler at the
recorded source revision still emits one iteration.

| One-step input | Original SEMAPRAX | Two scoped iterations | Bend |
| --- | ---: | ---: | ---: |
| Plain | 14.827 ms | 7.023 ms | 12.189 ms |
| Reachable but untaken fork | 14.661 ms | 7.016 ms | 55.753 ms |

These are medians of six balanced blocks on arm64 macOS, with a warmup
for each executable. All [42 processes](../benchmarks/bend2-law-v1/evidence/scoped-iterations-v1.json)
returned 1953391233. SEMAPRAX used the original clang O2 flags and 33,432
executable bytes in all four cases. Bend used its archived O3 builds at
71,288 and 71,704 bytes. The two candidate mains each contained an arm64
`madd` with multiplier 961 and a decrement of two. This explains how the
optimizer combined two multiplications by 31. No parallel fork ran.

The [separate control harness](../benchmarks/bend2-law-v1/iteration_controls.py)
instrumented the plain unit, selecting both step branches and checking
20 cases per shape. Counts 0, 1, 2, 3, 4, 5 and 7 matched an independent
oracle. Injected subtraction overflow at calls 1, 2 and 4 stopped at the
failing call, restored call depth, preserved the caller's result sentinel
and reported the expected arithmetic status. The receipt records the
branch, case index, status token, result, call count and final call depth.

Supply the original word and reachable-pair archives under the same
offline runner. The transformation depends on exact authenticated bytes.

```sh
python3 -IB benchmarks/bend2-law-v1/unroll.py --word "$WORD_SCRATCH" \
  --scratch "$EMPTY_SCRATCH" --duplicate-with-bend "$REACHABLE_PAIR_SCRATCH"
```

## Automatic lowering of scalar countdown folds

The ordinary unmetered C11 emitter now checks the
[resolved loop shape](../src/codegen/native_emit/expression/lexical_exit/countdown.rs).
A positive local counter decreases by one. The second assignment updates
a different integer accumulator by calling an ordinary scalar function
that reads both values. Literal and direct scalar arguments are allowed,
up to four in total. The function containing the fold must have no effects,
loans, cleanup storage or lexical control plan. The decision does not
inspect function names, the trip count or the implementation of the step.

The emitter opens two sibling scopes. Each has the original condition,
break, checked decrement, ordinary call, status test and assignment.
Neither the second step nor the output write can run after a failure.
Local temporaries are scoped to one copy. Both copies use the usual
bounded output sink. The transformation introduces no new loop nesting,
and the fixed body shape prevents repeated expansion of nested loops.
The Wasm and interpreter paths retain one step at a time.

The [complete-unit regression](../tests/native/status_abi.rs#L548)
requires both copies to be byte-identical. Restoring a single step must
reproduce the historical C for all six sources. Two older pair fixtures
predate the scoped worker in #3501 and #3502. For those, the test first
checks the complete unit with the newer worker, then reverses the worker
edits and checks the earlier digest. The two word programs must also
match the complete measured two-step C files above. Timings apply only
to those two units and this toolchain.

## Two fixed-length workers

The [earlier scheduled pairs](#entering-the-fork-once-and-on-every-iteration)
split a word into two halves. Those calls do very little work. With
[bounded countdown folds](SCOPED-PAIR-V1.md#bounded-countdown-folds) each
child can now perform 12 million arithmetic steps before the join.
The [four sources](../benchmarks/bend2-law-v1/fixtures/parallel-fold-v1/)
use the same recurrence. In each language, changing the two calls from
serial bindings to a single fork is the only source edit.

The left seed is 1 and the right seed is 17. On every step, decrement
the count and add it to 31 times the current word, keeping the low 32
bits. The largest possible intermediate is at most 31 × (2³² − 1) plus
11,999,999. It fits in signed 64 bits. Both seeds are positive, so signed
remainder and unsigned reduction agree on every step here. The result is
three times the left word plus the right word, reduced to 32 bits.

An [independent calculation](../benchmarks/bend2-law-v1/parallel_fold.py)
raises the affine transformation of the word and count to the power
12,000,000 by repeated squaring. It gives 1,953,391,233 and 987,259,537.
Joining them gives 2,552,465,940. Swapping the answers gives 620,202,548.
The [oracle checks](../benchmarks/bend2-law-v1/test_parallel_fold.py)
compare small counts with direct iteration and reject unmatched source
edits.

The [four focused tests and C emission](https://github.com/wavect/semaprax/actions/runs/52762777490/job/163307490193)
ran on Ubuntu at `b65ee905f` after memory pressure stopped local Rust
builds. Both generated C files matched the SHA-256 digests in that job.
Compilation of all four C files and all timings ran locally on arm64 macOS.
SEMAPRAX used clang O2 and Bend `6dda2093a` used O3 with two threads.
Each executable had one warmup, then eight fresh-process measurements in
two balanced sets. Times include process startup, printing and exit.
Both cl100k_base and o200k_base gave the same counts with tiktoken
0.12.0 on complete authored UTF-8 files, including the final newline.

| Program | Source tokens | Executable bytes | Median ms | Range ms |
| --- | ---: | ---: | ---: | ---: |
| SEMAPRAX serial | 124 | 34,216 | 40.514 | 39.774–56.223 |
| SEMAPRAX parallel | 126 | 35,256 | 23.467 | 22.702–24.443 |
| Bend serial | 150 | 71,288 | 22.358 | 21.449–24.141 |
| Bend parallel | 148 | 71,656 | 13.009 | 12.466–13.920 |

All [36 runs](../benchmarks/bend2-law-v1/evidence/parallel-fold-v1.json)
returned the expected word. The [untimed probes](../benchmarks/bend2-law-v1/evidence/parallel-fold-probe-v1.json)
each counted one fork, one join, both expected seed entries and both
distinct results. The two calls ran on different threads with overlapping
entry-to-return intervals in both probes. This does not establish
simultaneous CPU execution or the schedule of a timed run.

Bend won both timings. Parallel dispatch reduced the SEMAPRAX median by
42%, yet even the serial comparison shows a gap. The SEMAPRAX worker's
arm64 loop retained checked multiply and add branches and a sign correction
for remainder. Its parameter admits negative seeds and overflow is an
observable failure. Bend used an unsigned 32-bit accumulator. The comparison
also includes loop lowering, conversion and runtime differences. The fixed
inputs allow compiler specialization. These measurements do not isolate
scheduler overhead.

### Repeating the comparison

Use a trusted checkout of Bend at `6dda2093a` with the same Bun and clang
binaries as in the earlier reachable-pair receipt. Generate the SEMAPRAX
units at `b65ee905f` with the [small driver](../benchmarks/bend2-law-v1/emit_fold.rs)
and a matching compiler library. Run the driver from the fixture directory
with `plain.spx` and `pair.spx` separately. Save stdout as `plain.c` and
`pair.c` in a private directory named by `UNITS`. The timing driver checks
both units against the recorded digests before compilation.

Use two empty scratch directories and a trusted offline environment.
Keep the receipts outside those directories.

```sh
D=benchmarks/bend2-law-v1
python3 -IB "$D/parallel_fold.py" --scratch "$ARCHIVE" --units "$UNITS" \
  --bend "$BEND_CHECKOUT" --bun "$BUN" > "$TIMING"
python3 -IB "$D/parallel_fold_probe.py" --scratch "$PROBE" \
  --archive "$ARCHIVE" --receipt "$TIMING" > "$DISPATCH"
```

## Specializing the same two folds

At `50164836b`, the native compiler can replace all 12 million logical
steps in a leaf with one affine calculation.
The four authored programs are unchanged. The compiler derives the two
coefficients from the resolved loop at emission time. For this example it
computes `(2087100417 * seed + 4161258112) % 4294967296` at entry for
seeds from 0 to 4,294,967,295. The [graph proof](../scripts/graph_review/FOLD-PROOF.md)
derives the same coefficients independently. No proof file or benchmark
result is an input to code generation.

The [driver](../benchmarks/bend2-law-v1/affine_fold.py) checked all four
archived sources, C files and binaries against the earlier receipt. The two
new C files match their predecessors byte for byte after removing the
guarded calculation. On the same arm64 Mac, each shape had one warmup
per executable and six measured blocks covering all orders of the three
executables. All [42 processes](../benchmarks/bend2-law-v1/evidence/affine-fold-v1.json)
printed 2,552,465,940 with no stderr. Times include process startup and exit.

| Shape | Earlier SEMAPRAX median | Specialized SEMAPRAX median | Bend median |
| --- | ---: | ---: | ---: |
| Serial | 40.459 ms | 2.882 ms | 22.498 ms |
| Parallel | 24.341 ms | 3.201 ms | 13.547 ms |

The new serial and pair binaries were 33,432 and 35,256 bytes respectively.
The specialized implementation wins both comparisons by eliminating work.
The serial form is now faster than dispatching a pair. This run measures
neither general parallel throughput nor the cost of 24 million physical
updates. It excludes emission and compilation time. The earlier overlap
probe applies only to the earlier loops.

An [untimed C probe](../benchmarks/bend2-law-v1/affine_probe.c) counted
entries into the shortcut and compared seven results with direct signed
iteration. Negative seeds and 2³² stayed on the checked path. Three overflow
cases preserved their arithmetic codes and left the result untouched.
A failing right call ran on a distinct thread. When both sides failed, the
left addition error took priority over the right multiplication error.

To repeat, keep the exact private archive from the preceding comparison.
Build [emit_fold.rs](../benchmarks/bend2-law-v1/emit_fold.rs) against the
revision under test. The recorded run used a focused local compiler build
with the same parse and emit calls. The revision is supplied by the runner.
Use a trusted offline environment and a fresh scratch directory.

```sh
python3 -IB benchmarks/bend2-law-v1/affine_fold.py --archive "$ARCHIVE" \
  --scratch "$SCRATCH" --emitter "$EMITTER" --revision "$REVISION"
```

## Keeping contracts on the optimized loop

The [contracted example](../scripts/graph_review/contracted-fold.spx)
uses the same two serial calls as the timing fixture. Adding a precondition
and a range guarantee previously disabled the optimization. With #3630
the generated function still checks both clauses at runtime. The native
emitter decides whether to specialize using the body and current values.
It never treats the postcondition as an assumption.

The [comparison driver](../benchmarks/bend2-law-v1/contracted_fold.py)
verified that removing the shortcut from each new translation unit
recovered the old bytes exactly. The unchanged example printed 2,552,465,940.
For a second program the driver changed the contracts to admit signed
seeds, reject 42 at entry and reject 1 after the calculation. An
[untimed native probe](../benchmarks/bend2-law-v1/contracted_fold.c)
instrumented the shortcut in that private copy.

| Seed | Shortcut entries | Observed outcome |
| --- | ---: | --- |
| 17 | 1 | Matched direct iteration |
| 42 | 0 | Precondition failed before the body |
| 1 | 1 | Postcondition failed before publishing a result |
| −1 | 0 | Matched direct signed iteration |
| i64 MAX | 0 | Multiplication overflow |
| i64 MAX divided by 31 | 0 | Addition overflow |

Every failure left the output slot untouched and restored call depth.
Both contract failures retained the function, phase and seed in their
diagnostics. This was a focused arm64 macOS run with clang O2. The earlier
timings apply to the original contract-free inputs.

To repeat, build [emit_fold.rs](../benchmarks/bend2-law-v1/emit_fold.rs)
against `a6aeff1a1` and the compiler under test. The local run used
focused builds with the same parse and emit calls. Supply trusted absolute
paths and a fresh scratch directory in an isolated offline runner.

```sh
python3 -IB benchmarks/bend2-law-v1/contracted_fold.py \
  --before "$BEFORE" --after "$AFTER" --scratch "$SCRATCH"
```

## Does a countdown contract determine one result?

The earlier range guarantee proves the output is a 32-bit residue.
That leaves many permitted answers. In [exact-fold.spx](../scripts/graph_review/exact-fold.spx)
the wrapper specifies the low 32 bits of `2087100417 × seed + 4161258112`.
The body still calls the same 12-million-step loop. The checker derives
the coefficients from the graph independently of the wrapper's guarantee.

The [single-source review](../scripts/graph_review/REFINEMENT.md#review-affine-countdowns)
proved the wrapper and ruled out a second result for every one of the
2³² seeds. A separate module check proved all 11 obligations across
the loop, wrapper and two-call entry. Local replay for #3658 returned
a 316-byte verdict (110 o200k_base tokens) bound to a 6,830-byte receipt
(3,091 tokens). Counts include the newline and vary with tool identities.

A [two-step control](../scripts/graph_review/test_refinement_folds.py)
lets both concrete evaluators finish. Keeping both range guarantees
and changing the multiplier from 31 to 32 changed the entry result
from 19,344 to 20,608. Separately, weakening the exact entry guarantee
added a permitted result while the body remained unchanged. A private
second body returned 5 under the weaker guarantee. The paired review
reported the long shared-input replay as unknown at its execution limit.

These are SEMAPRAX graph and solver results for the earlier arithmetic
workload. They establish neither an independent kernel proof of the
translation nor a new timing comparison with Bend. The seed type remains
a constrained `i64`. The original checked-`u32` campaign is separate.

## Wide countdown products

The [wide comparison](../benchmarks/bend2-law-v1/wide_fold.py) changes
both occurrences of 2³² in the [serial source](../benchmarks/bend2-law-v1/fixtures/parallel-fold-v1/plain.spx)
to 281,474,976,710,597. The earlier emitter left each 12-million-step
loop intact. On the same source the [updated emitter](WHILE-LOOPS-V1.md)
still checks every source operation's bound. The loop's maximum sum
is 8,725,724,290,028,475, which fits in signed 64 bits. Applying the
combined multiplier directly to a large seed could overflow even
an unsigned 64-bit word.

The independent [graph check](../scripts/graph_review/FOLD-PROOF.md)
and replay gave scale 118,427,518,746,278 and offset 6,769,094,876,729.
The runner checked both constants against emitted C. The generated
shortcut replaces each fold with 47 rounds of modular addition and
doubling. Removing the guarded shortcut reproduced the earlier C
byte for byte. The original loop remains available for signed inputs
outside the residue interval and for traced execution.

| Local standalone C11 build | Median elapsed | Executable size |
| --- | ---: | ---: |
| Earlier checked loop | 80.898 ms | 34,216 bytes |
| Guarded wide product | 2.357 ms | 34,392 bytes |

The [receipt](../benchmarks/bend2-law-v1/evidence/wide-fold-v1.json)
records arm64 macOS and Apple clang 21.0.0 at O2. Each executable ran
once to warm up, then once in each of six alternating pairs. All 14
processes printed 143,826,940,747,700, matching an independent Python
iteration. Timings include startup, output and exit. They exclude
emission, compilation, the oracle and proof replay. The 34.3× ratio
measures eliminating work in this particular SEMAPRAX program. The
earlier Bend fixture uses a different modulus.

A separate [native probe](../benchmarks/bend2-law-v1/wide_fold.c)
confirmed six shortcut entries, including the largest admitted seed.
Four other inputs took the original loop. All ten results matched
direct signed iteration. Two additional cases raised multiplication
and addition overflow respectively. Both preserved the caller's
result sentinel and restored the starting call depth.

To repeat, use [emit_fold.rs](../benchmarks/bend2-law-v1/emit_fold.rs)
with the earlier emitter from #3630 and the updated one from #3666.
The local run used focused compiler builds and a cached graph compiler.
Use trusted absolute paths, Python 3.11 or later, clang on PATH and
a fresh private directory in an offline environment. Save stdout
outside that directory.

```sh
python3 -IB benchmarks/bend2-law-v1/wide_fold.py \
  --before "$BEFORE" --after "$AFTER" --compiler "$SPX" --scratch "$SCRATCH"
```

## The same wide countdown on both compilers

The [four programs](../benchmarks/bend2-law-v1/fixtures/shared-fold-v1)
each run two logical countdowns of 12 million steps. Starting with seeds
1 and 17, each update multiplies by 31, adds the decremented count and
takes the remainder by 8,796,093,022,151. The entry combines the two
results as `(3 × left + right) mod m`. Both compilers received a serial
program and one with an explicit pair of parallel calls.

The previous 48-bit modulus lets the product exceed the pinned
[Bend C runtime's Nat limit](https://github.com/bendlang/bend/blob/6dda2093ab084e21529e1906b3d0e55b8b5ebe50/bend2/comp.ts#L3353).
With the new 43-bit modulus, the largest update before reduction is
272,678,895,686,649. The final combination is at most 35,184,372,088,600.
Both fit below 2⁴⁸. Bend's [literal parser](https://github.com/bendlang/bend/blob/6dda2093ab084e21529e1906b3d0e55b8b5ebe50/bend2/bend.ts#L2301)
rejects a literal this large, so its program computes the constant as
4,194,304 × 2,097,152 − 57. The [source counts](../benchmarks/bend2-law-v1/evidence/shared-fold-tokens-v1.json)
include that helper, the SEMAPRAX declaration IDs and each final newline.

| Program | Median ms | Executable bytes | Source bytes | Source tokens |
| --- | ---: | ---: | ---: | ---: |
| SEMAPRAX serial | 2.510 | 34,120 | 345 | 126 |
| Bend serial | 89.163 | 71,272 | 480 | 174 |
| SEMAPRAX paired | 2.714 | 35,256 | 348 | 128 |
| Bend paired | 48.119 | 71,624 | 476 | 172 |

The [native receipt](../benchmarks/bend2-law-v1/evidence/shared-fold-v1.json)
records arm64 macOS and Apple clang 21.0.0 with the same C11, O3,
pthread and math library flags. Bend used two runtime threads. One
warmup per executable preceded eight blocks. Each program ran twice
in each position. All 36 processes printed 5,546,056,394,414 with
empty stderr, matching direct iteration in Python. Timings include
process launch, output and exit, excluding compilation and checking.

SEMAPRAX had a lower median in both schedules. Pairing reduced Bend's
median while SEMAPRAX ran fastest serially. The SEMAPRAX compiler
replaced each eligible loop with a bounded calculation. The checker
derived the same scale (3,195,552,188,529) and offset (7,398,985,711,336)
from both SEMAPRAX graphs. These are arithmetic checks on the leaf.
They do not prove scheduler behavior, compiler correctness or general
parallel throughput. We did not hand-specialize the Bend algorithm.

### Reproduce the comparison

Use the [measured runner](https://github.com/wavect/semaprax/blob/c3c6bb87e3282f3c56b6d5f8a942d9c5fa87ee4a/benchmarks/bend2-law-v1/shared_fold.py)
from #3668 for its exact digest. The subsequent edit only moves the
fixture path assignment below the imports. The run used focused drivers
from the SEMAPRAX tree at `1ace6d7d5`. One invoked the same parser and
C emitter as [emit_fold.rs](../benchmarks/bend2-law-v1/emit_fold.rs).
The graph driver also checked canonical round trips and graph equality.
Use a compiler supporting bounded parallel calls for `SPX`, a clean
Bend checkout at `6dda2093ab084e21529e1906b3d0e55b8b5ebe50`, Bun,
clang, Python 3.11 or later and an empty private scratch directory.
Run each command separately in a trusted offline environment.

```sh
D=benchmarks/bend2-law-v1
python3 -IB "$D/shared_fold.py" --scratch "$SCRATCH" --bend "$BEND" \
  --bun "$BUN" --emitter "$EMITTER" --compiler "$SPX" > "$REPORT"
python3 -IB "$D/shared_fold_tokens.py" --receipt "$REPORT"
python3 -IB "$D/test_shared_fold_tokens.py"
python3 -IB "$D/shared_fold_tokens.py" --receipt "$D/evidence/shared-fold-v1.json" \
  --verify "$D/evidence/shared-fold-tokens-v1.json"
```

Choose a fresh report path outside scratch. The tokenizer requires
tiktoken 0.12.0 with cached cl100k_base and o200k_base encodings. Both
gave the counts above. The [recount](../benchmarks/bend2-law-v1/shared_fold_tokens.py)
checks all four fixture hashes, proof bindings, run order, output and
medians before reporting. Exact replay also binds the native receipt
bytes. Recounting the supplied evidence does not rerun the binaries.

## Fixed increments on both compilers

What if the update adds 17 instead of the decreasing counter? The
[serial and paired programs](../benchmarks/bend2-law-v1/fixtures/fixed-fold-v1)
each apply `(31 × x + 17) mod 8796093022151` 12 million times to each
of two seeds, 1 and 17. The largest sum is 272678883686667, within
Bend's 48-bit Nat range. The [oracle](../benchmarks/bend2-law-v1/fixed_fold.py)
iterates both sequences, combines them as `(3 × a + b) mod 8796093022151`
and checks that dropping or exchanging the leaves changes the answer.
All 42 processes printed `5476800832516` with empty stderr.

| Program | Median ms (range) | Executable bytes | Source tokens |
| --- | ---: | ---: | ---: |
| SEMAPRAX serial before | 78.985 (78.779–79.388) | 33,432 | 127 |
| SEMAPRAX serial after | 1.949 (1.798–2.871) | 34,120 | 127 |
| Bend serial | 79.206 (79.023–80.030) | 71,272 | 176 |
| SEMAPRAX paired before | 41.459 (41.276–43.197) | 35,256 | 129 |
| SEMAPRAX paired after | 1.998 (1.916–2.279) | 35,256 | 129 |
| Bend paired | 41.684 (41.591–41.943) | 71,624 | 174 |

The earlier SEMAPRAX and Bend ranges overlap in both cases. The new
emitter eliminates work. These measurements include startup, output and
exit and say little about cost per iteration or useful parallel speedup.
The [native record](../benchmarks/bend2-law-v1/evidence/fixed-fold-v1.json)
includes one warmup per program and six timed blocks on arm64 macOS.
Each program occupies every position once and follows every other
program once within blocks. Apple clang 21 used `-std=c11 -O3 -pthread -lm`
throughout, with two runtime threads for Bend at `6dda2093ab0`.
Both encodings gave the same [source counts](../benchmarks/bend2-law-v1/evidence/fixed-fold-tokens-v1.json).

The two [graph proofs](../scripts/graph_review/FOLD-PROOF.md) recover
scale 3195552188529 and offset 2983625309786 for every seed in the
residue interval. The runner checks both against the generated C.
Removing the guarded shortcut reproduces the previous C byte for byte.
A separate untimed [probe](../benchmarks/bend2-law-v1/wide_fold.c)
checks six shortcut hits, four out-of-range fallbacks and two arithmetic
failures. Both failures preserve the output slot and report the original
operation. The proofs cover the fold, while the probe samples native
behavior.

Use the [setup above](#reproduce-the-comparison) with a fresh scratch
directory. Set `OLD` to the earlier emitter from `1ace6d7d5` and
`EMITTER` to the fixed-increment emitter. The local run reused the
earlier graph driver and emitter and built the new emitter separately.

```sh
python3 -IB "$D/shared_fold.py" --scratch "$SCRATCH" --bend "$BEND" \
  --bun "$BUN" --emitter "$EMITTER" --fixed-before "$OLD" --compiler "$SPX" > "$REPORT"
python3 -IB "$D/shared_fold_tokens.py" --receipt "$REPORT"
python3 -IB "$D/shared_fold_tokens.py" --receipt "$D/evidence/fixed-fold-v1.json" \
  --verify "$D/evidence/fixed-fold-tokens-v1.json"
```

### Reading packed integers

The [two programs](../benchmarks/bend2-law-v1/fixtures/packed-reads-v1)
decode a million little-endian integers from 32 values. For each
countdown value `i` from 1,000,000 to 1 they start at `i % 29`, read two
bytes for even values or four for odd values, and add the word modulo
65,521 to a running checksum modulo 1,000,003. A separate Python
[oracle](../benchmarks/bend2-law-v1/packed_reads.py) uses `int.from_bytes`
and sums complete 58-step periods plus the remainder. All 21 processes
printed `834776` with empty stderr.

| Program | Median ms (range) | Executable bytes | Source tokens |
| --- | ---: | ---: | ---: |
| SEMAPRAX before | 6.823 (5.558–9.271) | 33,432 | 368 |
| SEMAPRAX after | 6.527 (5.482–7.543) | 33,432 | 368 |
| Bend | 6.805 (5.709–9.044) | 71,336 | 569 |

The ranges overlap. These samples do not establish a speed advantage.
Inspection of the arm64 code showed a byte loop before and halfword
and word loads after. Both SEMAPRAX builds use the same formatted
source, a literal byte array and a borrowed slice. The
[checked read](PORTABLE-INDEXED-BYTE-DATA-V1.md) returns an option.
Bend initializes an array of 32 U32 values using the same formula
`(37 * index + 11) % 256`, threads it through each read and joins the
bytes explicitly. Its array indices wrap at capacity. Every window
fits, so the comparison exercises neither wrapping nor absent results.
The [token counts](../benchmarks/bend2-law-v1/evidence/packed-reads-tokens-v1.json)
include both complete programs, including initialization and the Bend
helpers for matching pairs. Both tiktoken 0.12.0 encodings agreed.

The [native record](../benchmarks/bend2-law-v1/evidence/packed-reads-v1.json)
includes startup, initialization, output and exit on arm64 macOS.
After one warmup per program, each of the six possible orders ran once.
All used Apple clang 21 with `-std=c11 -O3 -pthread -lm`. Bend at
`6dda2093ab0` used one runtime thread. The local offline run used
focused drivers for the C emitter from #3677 and #3698. For reproduction
use the [setup above](#reproduce-the-comparison) with a fresh directory,
`OLD` from `aa533b7cf` and `EMITTER` from `f4cdcf7ef`.

```sh
python3 -IB "$D/packed_reads.py" --scratch "$SCRATCH" --bend "$BEND" \
  --bun "$BUN" --emitter "$EMITTER" --before "$OLD" > "$REPORT"
python3 -IB "$D/shared_fold_tokens.py" --receipt "$REPORT"
python3 -IB "$D/shared_fold_tokens.py" --receipt "$D/evidence/packed-reads-v1.json" \
  --verify "$D/evidence/packed-reads-tokens-v1.json"
```

### Reducing the running checksum

The earlier timings left open how much the running sum cost. This
[second measurement](../benchmarks/bend2-law-v1/evidence/packed-reduction-v1.json)
keeps the [same two programs](../benchmarks/bend2-law-v1/fixtures/packed-reads-v1),
oracle, thread count, compiler flags and six orders. Both SEMAPRAX
emitters use the checked reads from #3698. The runner compares their
generated C byte for byte outside the new reduction and its fallback.

| Program | Median ms (range) | Executable bytes | Source tokens |
| --- | ---: | ---: | ---: |
| SEMAPRAX before | 5.586 (4.662–9.665) | 33,432 | 368 |
| SEMAPRAX after | 3.677 (3.364–5.257) | 34,280 | 368 |
| Bend | 6.087 (5.540–7.904) | 71,336 | 569 |

All 21 processes printed `834776`. The new code finished first in
each measured block, with some overlap between the SEMAPRAX ranges.
Its executable grew by 848 bytes. Each sample includes process startup,
initialization, output and exit on arm64 macOS with Apple clang 21.
The [token counts](../benchmarks/bend2-law-v1/evidence/packed-reduction-tokens-v1.json)
cover both complete inputs. These are local results for one checksum.

For a checked sum below twice the modulus, a single conditional
subtraction suffices. The compiler tests that bound at runtime after
checking addition. A first version left the full remainder in the loop
on this machine. Clang calculated it before choosing the answer.
Moving it to a separate cold function left a comparison and conditional
selection in the common path. Large sums still use the full remainder.
An application that regularly takes that path may pay extra for the
branch and call.

Use the [same setup](#reproduce-the-comparison) with a fresh directory,
Bend at `6dda2093ab0`, `OLD` from `f4cdcf7ef` and `EMITTER` from #3715.

```sh
python3 -IB "$D/packed_reads.py" --reduction --scratch "$SCRATCH" --bend "$BEND" \
  --bun "$BUN" --emitter "$EMITTER" --before "$OLD" > "$REPORT"
python3 -IB "$D/shared_fold_tokens.py" --receipt "$REPORT"
python3 -IB "$D/shared_fold_tokens.py" --receipt "$D/evidence/packed-reduction-v1.json" \
  --verify "$D/evidence/packed-reduction-tokens-v1.json"
```

## Caller-supplied counts

What if the compiler cannot see the trip count in the loop body? The
[SEMAPRAX](../benchmarks/bend2-law-v1/fixtures/runtime-fold-v1/run.spx)
and [Bend](../benchmarks/bend2-law-v1/fixtures/runtime-fold-v1/run.bend)
programs each run three countdowns. The first result supplies the last
seed and the second result changes the last count. Each step decrements
the count and replaces the accumulator with `(acc * 31 + count) % 1000003`.

| Program | Median ms (range) | Executable bytes | Source tokens (o200k / cl100k) |
| --- | ---: | ---: | ---: |
| SEMAPRAX before | 52.253 (49.598–53.116) | 34,232 | 129 / 129 |
| SEMAPRAX after | 2.301 (2.047–2.591) | 34,392 | 129 / 129 |
| Bend | 51.603 (50.043–53.937) | 71,272 | 120 / 119 |

All [21 processes](../benchmarks/bend2-law-v1/evidence/runtime-fold-v1.json)
printed `155020`, matching the independent recurrence. Each arm ran once
to warm up, then once in each of six orders on arm64 macOS with Apple
clang 21 at `-O3`. Times include startup, output and exit. Bend used one
thread. The speedup comes from eliminating iterations. The new executable
grew by 160 bytes and Bend used fewer
[source tokens](../benchmarks/bend2-law-v1/evidence/runtime-fold-tokens-v1.json)
under both encodings.

The [native emitter](../src/codegen/native_emit/expression/lexical_exit/affine.rs)
represents a block of h steps as `(x, t) → (a*x + b*t + c, t-h)` modulo m.
Doubling the block and applying the powers selected by the count takes
logarithmic time. The unmetered shortcut requires a residue seed, at
least 64 steps, no trace and a positive modulus at most 2³². Each residue
product plus one residue fits in 64 unsigned bits. Separately, the
largest unreduced source product plus the first decremented count or
fixed increment must fit in a signed word. Other inputs keep the checked
loop. Worker admission and function contracts stay unchanged.

The [untimed C probes](../benchmarks/bend2-law-v1/runtime_fold.c) call
both forms with runtime arguments. They check branch selection, the
signed limit, overflow status, call depth and the untouched output on
failure. A non-null trace pointer checks fallback selection only.

Use the [same setup](#reproduce-the-comparison) with a fresh directory,
Bend at `6dda2093ab0`, `OLD` from #3715 and `EMITTER` from #3731.

```sh
python3 -IB "$D/runtime_fold.py" --scratch "$SCRATCH" --bend "$BEND" \
  --bun "$BUN" --emitter "$EMITTER" --before "$OLD" > "$REPORT"
python3 -IB "$D/shared_fold_tokens.py" --receipt "$REPORT"
python3 -IB "$D/shared_fold_tokens.py" --receipt "$D/evidence/runtime-fold-v1.json" \
  --verify "$D/evidence/runtime-fold-tokens-v1.json"
```

## When a cancelled request finishes late

[Bend PR 2340](https://github.com/bendlang/bend/pull/2340) demonstrates
a proved event reducer and a TypeScript caller. The example assumes
fresh tickets. The [SEMAPRAX exercise](../examples/request-web/README.md)
also checks repeated starts after cancellation. A single verified
function decides the next state and the generated Wasm package exposes
that same persistent ID to Chromium. All 16 source obligations proved.
Replaying the uniqueness check used 112 o200k_base tokens. A changed
cancellation failed at the reducer and its caller. This is a comparison
of guarantees and integration paths. We reviewed the Bend PR without running it.

## Single-byte delimiters

The native [SEMAPRAX program](../benchmarks/bend2-law-v1/fixtures/delimiter-v1/scan.spx)
and [Bend program](../benchmarks/bend2-law-v1/fixtures/delimiter-v1/scan.bend)
find the first newline at or after each offset from 32,770 down to zero.
Both search two lines of 16,384 ASCII letters and a newline each. A miss
contributes the logical length. An independent backwards pass computed
the expected sum `805404675`. All [21 processes](../benchmarks/bend2-law-v1/evidence/delimiter-v1.json)
printed that value. The sum checks the aggregate and can miss compensating
errors. A separate SEMAPRAX C probe checked 72,524 individual searches.

| Local native build | Median ms (range) | Executable bytes | cl100k_base / o200k_base |
| --- | ---: | ---: | ---: |
| SEMAPRAX before | 72.014 (70.048–91.530) | 34,888 | 156 / 156 |
| SEMAPRAX after | 7.466 (6.903–13.292) | 34,936 | 156 / 156 |
| Bend PR 2407 | 7.194 (6.741–13.233) | 71,416 | 193 / 193 |

The one-byte path improved the median by a factor of 9.65. Bend's
median was slightly lower and the ranges overlap. The
[token counts](../benchmarks/bend2-law-v1/evidence/delimiter-tokens-v1.json)
cover both complete source files. SEMAPRAX used 37 fewer tokens despite
occupying 66 more bytes. Representation matters here. SEMAPRAX builds a
UTF-8 string by doubling and binds the delimiter once. Bend initializes
65,536 bytes of packed little-endian words and limits the search to the
same 32,770 bytes. Both optimized binaries import `memchr`.

We used [Bend PR 2407](https://github.com/bendlang/bend/pull/2407) at
`fb12d83788db5ee99726d1d3b5990e0db023b526` with one thread. The
[runner](../benchmarks/bend2-law-v1/delimiter.py) pins the Bend source
tree, checks its byte search and restricts changes between the SEMAPRAX
C units to the new dispatch, header and unused borrowed-view companion.
Apple clang 21 used `-std=c11 -O3 -pthread -lm` on arm64 macOS. After
one warm-up per build, each of the six possible orders ran once.
Timing includes startup, input construction, printing and exit. It
excludes compilation. This workload repeatedly scans overlapping suffixes.
The measurements say little about parsing a file in a single forward pass.

Use the [same setup](#reproduce-the-comparison) with the Bend revision
above and an empty scratch directory. Build the focused C emitters
from `e0f162d606` for `OLD` and `a42231d552` for `EMITTER`.
Token replay uses tiktoken 0.12.0 with cached encodings.

```sh
D=benchmarks/bend2-law-v1
python3 -IB "$D/delimiter.py" --scratch "$SCRATCH" --bend "$BEND" \
  --bun "$BUN" --emitter "$EMITTER" --before "$OLD" > "$REPORT"
python3 -IB "$D/shared_fold_tokens.py" --receipt "$REPORT"
python3 -IB "$D/shared_fold_tokens.py" --receipt "$D/evidence/delimiter-v1.json" \
  --verify "$D/evidence/delimiter-tokens-v1.json"
```

For the independent byte probe, choose a fresh executable path for `PROBE`.

```sh
{
  printf '#include <%s.h>\n' stdint stdbool stdlib string stdio
  cat src/codegen/native_emit/text_search.c "$D/byte_search_probe.c"
} | clang -x c -std=c11 -O2 -Wall -Wextra -Werror - -o "$PROBE" && "$PROBE"
```

## Reusing overlapping searches

We repeated the [same delimiter workload](#single-byte-delimiters) with
the same input files and Bend revision. The SEMAPRAX loop now
[remembers the last search interval](TEXT-TOOLKIT-V1.md#reusing-overlapping-searches).
For this descending sequence of single-byte searches, each step exposes
just one new byte. The previous implementation called `memchr` on the
entire remaining suffix each time. All [21 processes](../benchmarks/bend2-law-v1/evidence/delimiter-interval-v1.json)
printed `805404675`.

| Local native build | Median ms (range) | Executable bytes | cl100k_base / o200k_base |
| --- | ---: | ---: | ---: |
| SEMAPRAX single-byte dispatch | 9.149 (7.700–11.154) | 34,936 | 156 / 156 |
| SEMAPRAX interval reuse | 2.613 (2.356–3.564) | 34,936 | 156 / 156 |
| Bend PR 2407 | 8.447 (7.313–10.713) | 71,416 | 193 / 193 |

On this workload, the previous SEMAPRAX median was 3.50 times the new
median and Bend's was 3.23 times the new median. Both baselines also
varied between experiments. Compare within each run. The same Apple
clang 21 flags, one Bend thread and six balanced orders apply here.
The times include process startup, buffer construction, printing and exit
on arm64 macOS. Compilation is excluded. The
[source counts](../benchmarks/bend2-law-v1/evidence/delimiter-interval-tokens-v1.json)
include both complete programs.

The gain comes from reusing earlier results. Isolated search throughput
and single-pass parsing remain unmeasured here. Jumping beyond a hit
can require a new scan, and the extra branches and two words of local
state may cost more than they save on short inputs. The
[runner](../benchmarks/bend2-law-v1/delimiter_interval.py) pins all three
C files and checks that removing the helper, local and changed call and
undoing the shift in temporary numbers recovers the prior C exactly.
The separate [byte oracle](../benchmarks/bend2-law-v1/find_interval_probe.c)
checked 62,253 individual results and 810 invalid starts.

Use the [setup above](#single-byte-delimiters) with `OLD` from
`a42231d552`, `EMITTER` from `b8e0f04317`, an empty scratch directory,
and a fresh path for the probe executable.

```sh
D=benchmarks/bend2-law-v1
python3 -IB "$D/delimiter_interval.py" --scratch "$SCRATCH" --bend "$BEND" \
  --bun "$BUN" --emitter "$EMITTER" --before "$OLD" > "$REPORT"
python3 -IB "$D/shared_fold_tokens.py" --receipt "$REPORT"
python3 -IB "$D/shared_fold_tokens.py" --receipt "$D/evidence/delimiter-interval-v1.json" \
  --verify "$D/evidence/delimiter-interval-tokens-v1.json"
{
  "$EMITTER" "$D/fixtures/delimiter-v1/scan.spx"
  cat "$D/find_interval_probe.c"
} | clang -x c -std=c11 -O2 -Wall -Wextra -Werror -DSPX_NO_ENTRY_WRAPPER \
  - -o "$PROBE" && "$PROBE"
```

## Counting Unicode scalars

How much time does it take to count the characters in a mixed string
repeatedly? The [SEMAPRAX](../benchmarks/bend2-law-v1/fixtures/scalar-count-v1/scan.spx)
and [Bend](../benchmarks/bend2-law-v1/fixtures/scalar-count-v1/scan.bend)
programs build 4,096 copies of `aé日🙂`. Each copy has four scalars in
ten UTF-8 bytes. Both programs count the resulting 16,384 scalars 256
times and sum the counts. The [runner](../benchmarks/bend2-law-v1/scalar_count.py)
decodes independently specified bytes with Python. All
[21 observations](../benchmarks/bend2-law-v1/evidence/scalar-count-v1.json)
returned its expected `4194304`.

| Native program | Median ms (range) | Binary bytes | Source tokens (o200k / cl100k) |
| --- | ---: | ---: | ---: |
| SEMAPRAX byte loop | 4.253 (3.694–5.775) | 34,648 | 102 / 103 |
| SEMAPRAX eight-byte counter | 3.380 (2.460–3.767) | 34,648 | 102 / 103 |
| Bend Base tail-recursive count | 15.151 (14.092–19.467) | 71,528 | 104 / 105 |

On December 30, 2026, Apple clang 21 compiled all three C units with
`-std=c11 -O3 -pthread -lm` on arm64 macOS. After one warm-up per arm,
all six orders ran once. The new counter finished earlier in each
paired block. The median fell by 20.5% and the generated C grew by
690 bytes. The runner checks that reversing just the new helper and
its call restores the old C exactly. The [token counts](../benchmarks/bend2-law-v1/evidence/scalar-count-tokens-v1.json)
include both complete source files, including their final newlines.

The timing covers process launch through exit, including construction
and printing. SEMAPRAX doubles a string twelve times and scans UTF-8.
Bend uses `String.repeat` and the tail-recursive `String.ends_with.len`
from [Base](https://github.com/bendlang/bend/blob/fb12d83788db5ee99726d1d3b5990e0db023b526/bend2/base.bend#L2351-L2357)
on its character list. Representation and construction costs differ.
This measures one repeated count on one machine. It leaves substring
copying, grapheme segmentation and parallel speed unmeasured.

Use the [same offline setup](#reproduce-the-comparison) and the
[Bend tree from the delimiter run](#single-byte-delimiters).
Use a focused emitter with the previous byte loop from `b8e0f04317`
as `OLD` and one with the [new counter](STRING-OPS-V1.md#counting-scalars-in-native-text)
as `EMITTER`. Choose a fresh private directory for `SCRATCH` and an
output path outside it for `REPORT`. The last command authenticates
the recorded C identities and recomputes the token counts.

```sh
D=benchmarks/bend2-law-v1
python3 -IB "$D/scalar_count.py" --scratch "$SCRATCH" --bend "$BEND" \
  --bun "$BUN" --emitter "$EMITTER" --before "$OLD" > "$REPORT"
python3 -IB "$D/shared_fold_tokens.py" --receipt "$D/evidence/scalar-count-v1.json" \
  --verify "$D/evidence/scalar-count-tokens-v1.json"
```
