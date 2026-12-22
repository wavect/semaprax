# Cross-project follow-up IX

Status: Follow-up study of selected workloads.

Audience: Compiler contributors and benchmark maintainers.

The [eighth pass](COMPARISON-EIGHTH-FOLLOW-UP.md) covered Wasm wrappers,
caller groups and two multiset operations. The
[AILANG review](AILANG-THIRTY-SECOND-REVIEW.md) checked individual
prepared packets. This pass tests what happens inside an expression,
across project files, at collection capacity and at the end of a
session. The results are local to the recorded tools and inputs.

## Wasm selector expressions · #2713 and #2714

The previous Lean wrapper machine accepted an evaluator for a selected
expression. In the [new proof](../proofs/wasm-select/STACK.md), the
machine gets the wrapper and helper bytes, two operands and the depth.
It decodes local reads, small i64 constants, six comparisons and structured
branches. Both arms must decode. Only the chosen arm executes. A structural
induction proves that the instruction sequence for an expression pushes its
value and continues with the remaining stack.

For each of five emitted modules, Lean checks the decoded code and proves
agreement with the reified checked graph for **every** pair of 64-bit inputs
and every initial 32-bit depth. The final depth is zero. Node separately
ran 64 boundary input pairs per module. Across the five artifacts, Lean
rejected 50 malformed bodies at decoding and 30 at execution. Each valid
comparison mutation had a witness where Lean and Node agreed on the
changed result. A fresh run reproduced the [receipt](../proofs/wasm-select/stack.json).
Changing the recorded boundary count caused replay to refuse with empty
stdout.

Python still extracts the two bodies and reifies the graph. The selected
instruction semantics, host behavior and source-to-graph path remain
trust assumptions. This narrows [#2528](https://github.com/wavect/semaprax/issues/2528)
for five programs. It does not establish correctness for every source
program, target, runtime or memory operation.

## Project arguments · #2717 and #2718

The [Thera comparison](THERA-INCREMENTAL-REVIEW.md) examined help at a
call site. In SEMAPRAX the explicit module group already supplied
parameter information, while a manifest project could navigate to a
callee without showing the same information at its caller.

[Project clients](EDITOR-PROJECT-LSP.md#signature-help-and-argument-hints)
now get the checked signature under the local alias and the provider's
stable identity. Nested calls select the innermost known signature.
An unsupported nested builtin suppresses the outer answer. Argument
hints are filtered to the requested range. Both paths use the verified
snapshot and detect stale sources and changed projections.

The [new suite](../scripts/editor_lsp/test_project_signatures.py) and
four related suites passed 23 tests, including open overlays, closed-file
changes and three negotiated position encodings. This covers direct
calls with explicit scalar signatures. Ambiguous argument lists may
produce no answer.

## Sorted duplicates · #2715 and #2716

The [Kōdo study](KODO-SIXTH-REVIEW.md) covered merging sorted runs.
Merge, union and symmetric difference produce different outputs when
values repeat. With three left copies and two right copies, merge emits
five, union emits three and symmetric difference emits one.

The [example](../examples/sorted-multiset/README.md) now computes the
last two counts before allocation. An 8,192-element union can be legal
even when the two input lengths add up to 8,193. An extra distinct value
at capacity causes a contract refusal. Both operations borrow the inputs.

The interpreter, native and private Wasm checks covered 13 accepted
programs and eight expected refusals. The native ledger also exercised
six forced allocation failures. Four boundary programs used a two-million
step interpreter budget including fixture construction and result checks.
The private Wasm host discards an aborted instance. This provides no
guest cleanup guarantee after a host exception.

## Complete schema sessions · #2719 and #2720

The [offline replayer](../scripts/json_schema/SLOT-REPLAY.md#replay-a-complete-session)
prepares each schema once, checks the complete pair of pinned streams,
and emits the same framed replies as live expanded mode. The expected
frame count catches truncation of both streams. Independent digests also
catch a coordinated permutation of valid request and reply pairs.
The tests exercise the 128-frame limit, final-packet corruption, source
drift, repeated slots, malformed bytes and live v6 and v7 sessions.
The four new tests and 21 related tests passed.

The [paired driver](../benchmarks/cross-language-v1/ailang/schema-paired/README.md#compiled-session-verdicts)
used the bundled [AILANG v1.3.0 library](https://github.com/sunholo-data/ailang/blob/5fade6d04ff42a0e2058635d2369507913cd11bf/std/jsonschema.ail#L979-L1004)
directly. It compiled the integer and string schemas once each.
Both implementations agreed with all twelve expected verdicts across
four groups. The SEMAPRAX offline and live expanded bytes matched.
Two runs produced the same [receipt](../benchmarks/cross-language-v1/ailang/schema-paired/session-replay.json).

| SEMAPRAX archival layout | Bytes | cl100k tokens | o200k tokens |
| --- | ---: | ---: | ---: |
| Separate packet bundles, each with a handshake | 2,307 | 1,142 | 1,151 |
| One retained session | 1,149 | 557 | 560 |

The 51.3% o200k reduction applies when each packet bundle would otherwise
carry its own setup, ready and confirmation lines. An archive that already
shares those lines has no such storage saving. The counts cover retained
wire messages only. The shared corpus compares verdicts with AILANG.
It establishes no comparative throughput, general schema coverage or
token advantage over AILANG.
