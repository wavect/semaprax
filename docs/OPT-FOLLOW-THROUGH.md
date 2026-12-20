# What changed after the AILANG, Kōdo and Rattle reviews

Status: Engineering follow-up.

Audience: compiler contributors tracking review findings.

[Draft PR #1022](https://github.com/wavect/semaprax/pull/1022) · [OPT tracker](https://github.com/wavect/semaprax/issues?q=label%3AOPT)

The [third AILANG comparison](AILANG-THIRD-REVIEW.md) covers #1276–1292.
This follow-up revisits unresolved findings from that work and earlier reviews.
A result below applies to the inputs and tool identities in its linked evidence.
The editor, SMT, shared-input and latency observations use the compiler sources
at [d69304718](https://github.com/wavect/semaprax/commit/d69304718). These
measurements precede the native runner compatibility change in #1321.
The AILANG comparisons and complete disassembly likewise identify their
earlier tools by digest. A new build requires a new measurement.

## Where an agent can spend fewer tokens

| Question | Route | Evidence and trade-off |
| --- | --- | --- |
| Which declaration does this call use? | `editor-buffer at OFFSET` | At 128 calls, the [VS Code provider](../benchmarks/cross-language-v1/kodo/site_cost/local-provider.json) received 326 bytes instead of 9,065. The editor still sent the 3,500-byte source. |
| Can 128 type mismatches be repaired together? | `editor-buffer suggest`, then preview only if needed | The [checked comparison](AILANG-THIRD-REVIEW.md) measured 1,966 vs 5,235 response tokens. One suggestion cost 147 tokens vs 111 for the diagnostic. |
| What did the property search find? | [Targeted witnesses](PROPERTY-WITNESS-V1.md#opt-in-targeted-witnesses) with `--brief` or `--junit` | Retain the full receipt. Regenerate it with `--verify` before projecting a summary. An incomplete product search stays inconclusive. |
| Which file operations need review? | [Exact capability inventory](../scripts/capability_inventory/README.md) and [call sites](../scripts/graph_effects/README.md#separate-file-read-site-inventory) | The first records literal declarations. The second follows checked call paths. Neither grants file access or predicts physical read counts (#1299–1300, #1302). |

The editor comparison (#1296–1298) measures a real definition provider against
the full symbol projection with the same compiler and source. Both pinned
tokenizers count 108 selected-site tokens. The full response costs 2,594
`o200k_base` tokens or 2,593 `cl100k_base` tokens. These exclude transport,
input, latency and model billing. A rename operation still needs to validate
all its edits. Earlier evidence that some Kōdo algorithms use fewer source
tokens continues to apply. A smaller reply does not shorten a source program.

### Editor authority and stale answers

A [real installed-policy test](../editors/vscode/test/strict-law/README.md)
caught two gaps in the simulated tests. Generic queries correctly refuse
a selected strict-law root with `SPX-LW150`. The editor now requests an
[explicit inspection](HOST-STRICT-LAW-POLICY-V1.md) and validates the same
declarations that the pre-install query returned. Results containing laws use
schema v2. A filtered result without laws uses v1. The route exposes no
executable revision or solver authority. Source and selected-revision drift
invalidate earlier navigation results (#1303, #1309, #1313). Filesystem
observations cannot rule out every change-and-restore race.

## Which checks can reject an unsafe assumption?

[Command budgets](HOSTED-COMMAND-BUDGETS-V1.md) extend earlier static estimates.
Native and Core Wasm entry points opt into four per-invocation limits (#1307–1308).
The focused test matrix exercised nine policies, two input lengths and both
`-O0` and `-O2` for 36 native executions. Node invoked each Wasm instance four
times for 36 calls, including recovery after denial. A failed operation
prevents publication of staged output. Per-function policies and event
observations belong to the hosted interpreter. Compiled wrappers require
the documented ABI and host assumptions. No physical side effect can be
undone by withdrawing a transcript.

For contracts, start with [constant folding](../scripts/graph_review/CONTRACT_ORDER.md)
or the [periodic checker](../scripts/graph_review/PERIODIC.md) when applicable.
The [bounded SMT adapter](../scripts/graph_review/SMT.md) compares up to four
integer parameters and a result (#1301, #1312). It guards signed arithmetic
and checks short-circuit definedness. An actual [solver replay](../scripts/graph_review/smt-local.json)
found `(2, 0)` after `x + y < 3` became `x + y < 2`. The old interpreter
returned zero and the new one refused the precondition. All eight queries
finished. The example uses `[-3, 3]` on every argument and the result.
Compatibility is bounded to that box, and unsatisfiability relies on the
chosen solver. A permitted result need not be returned by an implementation.
The nested remainder guard (#1319) binds each compound input once, caps
solver requests at 1 MiB and covers 100 nested remainders plus a live negative
counterexample.

The [review coordinator](../scripts/graph_review/COORDINATE.md) (#1316)
separates snapshot preparation from interface and caller review. Independent
workers receive explicit actions. Receipt contents cannot run shell commands,
choose tools or publish source. Joining workers replays their evidence.
The [four-task receipt](../scripts/graph_review/local-coordination.json) was
identical for a serial pass and separately completed worker steps.
[Example discovery](../scripts/guide_examples/README.md#runnable-local-supplement)
adds opt-in lessons on floating-point records, ring-buffer arithmetic and
consuming iterators (#1315). The compiler checked all three canonical examples
and they returned 7, 0 and 10 respectively. The coordinator works locally,
and the lessons cover the three examples above.

## Comparing the same work

Earlier [Kōdo measurements](KODO-EIGHTH-REVIEW.md) executed real native programs.
The [complete listings](../benchmarks/cross-language-v1/kodo/batched_native/local-complete.json)
now cover all eight arms through EOF, including three listings above 96 MB
(#1310). Each binary passed its independent checksum first. Whole-binary
instruction counts include runtime support and cannot estimate hot-path cost.
The pair with the shorter square-root algorithm still illustrates why a
source-token win and a speed win should be reported independently.

[Shared property inputs](../benchmarks/cross-language-v1/kodo/property_comparison/SHARED.md)
address the different generators in the [third Kōdo review](KODO-THIRD-REVIEW.md).
The [targeted reports](../benchmarks/cross-language-v1/kodo/property_comparison/TARGETED.md)
and shared replay answer separate questions about search and fixed cases
(#1304–1306, #1314). On [11 shared inputs](../benchmarks/cross-language-v1/kodo/property_comparison/local-shared.json)
both languages passed every case with the valid function and caught the same
four defects with the broken version. Kōdo exposed an assertion failure and its
operands. SEMAPRAX withheld the result after the failed postcondition. The
fixed cases make no claim about random generator quality.

The [direct Rattle comparison](RATTLE-SIXTEENTH-REVIEW.md) already ran both
experimental module and Rattle executables. Among 81 paired observations the
experimental target was faster 40 times and slower 41 times. Those data do
not support a speed advantage over Rattle. The experiment shares its x86 model
and runtime with the pinned upstream. Its results cannot be transferred to
a different production backend.

## Can a 100-caller edit finish in 100 ms?

The [earlier developer build](RATTLE-TWENTIETH-REVIEW.md) missed every
100-caller target. [OPT #1311](https://github.com/wavect/semaprax/issues/1311)
compares unoptimized developer code generation to an opt-in
[optimized build](../benchmarks/cross-language-v1/rattle/README.md#paired-edit-latency-on-an-opt-in-optimized-developer-profile)
of the same source. The build retains assertions and overflow checks and costs
16m 10s from a fresh target with one job on this Mac.

| Scalar callers | Dev median | Optimized median | Optimized p95 | Optimized maximum | Within 100 ms, dev → optimized |
| --- | ---: | ---: | ---: | ---: | ---: |
| 1 | 12.528 ms | 2.526 ms | 3.055 ms | 3.069 ms | 30/30 → 30/30 |
| 100 | 413.555 ms | 73.739 ms | 80.014 ms | 92.255 ms | 0/30 → 30/30 |

The [raw observations](../benchmarks/cross-language-v1/rattle/local-agent-refresh.json)
alternate which compiler goes first. All 60 paired edits returned matching
bytes. The stale-base control required `SPX-G530` followed by successful
recovery. These are warm service round trips. They do not measure initial
compilation, remove cleanup validation or establish a service-level guarantee.

## How far does the release proof reach?

The [Lean replay](../proofs/postfix/README.md#historical-helper-success-and-return-replay)
checks extracted symbol bytes from three pinned historical Linux ELF images.
It checks addition, multiplication by nine and negation lowered by a subtraction
helper. Each has 12 instruction forms along the successful path (#1293–1295).
A mutated store, branch displacement, register order, return byte or overlapping
stack slot is a refusal control. The model requires ordinary user mode including
disabled CET, mapped and aligned memory, a low canonical target and the stated
restart assumptions. The stack data after the store are an explicit premise.

The [joined theorem](../proofs/postfix/HelperPath.lean) (#1317) starts at
the arithmetic instruction. It checks the taken no-overflow edge, stored
eight-byte result, status clear, branch target, scratch-slot removal, saved
registers, zero return status, stack pointer and final return target.
[Published observations](../proofs/postfix/helper-finish-observations.json)
include just the three 622-byte symbols as hex (#1320). Replaying those
symbols independently reproduced the ELF run's Lean sources, theorem
inventories and axiom lists. The replay rejects a changed symbol before
using it and never executes the ELF.

These helper results do not prove instruction fetch, the caller, error handlers,
loader, libc, all code emitted by Clang, or whole-production-backend correctness.
The archived evidence belongs to the pinned release. No current macOS binary is
being represented as the historical Linux executable.

## Verification boundary

The local checks ran one at a time under a RAM and swap monitor. No full
or widening quality route ran. The ordinary Rust library test build reached
the memory cutoff before it could exercise the private linker regression
from the [nineteenth Rattle review](RATTLE-NINETEENTH-REVIEW.md).

The [focused Linux job](../.github/workflows/opt-linker.yml) uses one build
job and one test thread. After fetching locked dependencies it runs
`python3 -I -B scripts/opt_linker_test.py --focused-copy` in a clean checkout.
The [driver](../scripts/opt_linker_test.py) clones the checked-out commit
locally into temporary storage. It exposes the private helpers there, records
the hashes of three original test functions, and calls their unchanged bodies
through a tiny Cargo example. It requires one exact passing test per invocation.
The [offline controls](../scripts/test_opt_linker_test.py) cover body preservation,
test selection, memory pressure and swap growth. The historical emitter stays
unchanged. The compiled command budget selects a separate runner entry point.

[The first executable run](https://github.com/wavect/semaprax/actions/runs/50603726251)
caught a fixture bug. The single-module input failed with `SPX-G170` before
either path ran. The [corrected fixture](../src/workspace_graph/tests.rs)
keeps this refusal and adds a second module for each scalar and generic
comparison (#1322). With the valid workspace, both linkers must agree on
the empty, selected, main and missing root sets. The missing root must
produce identical `SPX-W115` diagnostics and every success must validate.
The saved entry must remain unchanged after each call.

[Ubuntu 24.04 with Rust 1.97.1](https://github.com/wavect/semaprax/actions/runs/50604472699)
passed all three exact checks at [7344bd151](https://github.com/wavect/semaprax/commit/7344bd151cf6f5317e7ad722f30670d7a82e0e85).
The linker checked both paths (#1318). The emitter checks confirmed opt-in
settlement, byte-identical ordinary C output and a drop from two validations
to one for three programs (#1321). The minimum sampled available memory
was 8,432,388 KiB and final swap use was 84 KiB. The job is now manual.
The ordinary library test image and the complete suite remain unverified.
The local benchmarks establish neither cross-host reproducibility nor an
overall language ranking.
