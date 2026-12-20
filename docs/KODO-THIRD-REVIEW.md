# What an agent can learn from a failed property

Status: Comparative review.

Audience: compiler and developer tooling contributors.

20 December 2026 · [First review](KODO-FIRST-REVIEW.md) · [Native replay](KODO-SECOND-REVIEW.md) · [Upstream snapshot](https://github.com/rfunix/kodo/tree/a39961b478b0b7999ef19307e6844f2fc1f9c81a)

The most useful result of this pass was a failure that looked successful to
a shell. On our seeded identity example, the pinned Kōdo test command printed
`FAILED` and 14 assertion pairs, then exited 0. A SEMAPRAX caller now has
two choices. Read a reproducible report, or add `--strict` to require a tested
property with no observed failure.

The inspected revision remained `a39961b`. The open discussions on
[handoff](https://github.com/rfunix/kodo/issues/35),
[resolver extensibility](https://github.com/rfunix/kodo/issues/41) and
[agent skills](https://github.com/rfunix/kodo/issues/57) suggest a practical
test for each feature. Can the next agent independently reproduce a finding
from the pinned inputs without inheriting the previous agent's permissions?
The first two reviews cover the broader toolchain, solver, benchmarks and
agent workflows. This pass follows specific inputs through the test runner,
contract checker, editor and repair paths.

## What the runners actually did

Kōdo's [property syntax and lowering](https://github.com/rfunix/kodo/blob/a39961b478b0b7999ef19307e6844f2fc1f9c81a/crates/kodoc/src/commands/test.rs#L108-L285)
let an author declare a range, seed and iteration count on a test.
`forall` becomes a loop with runtime generators. The
[runtime](https://github.com/rfunix/kodo/blob/a39961b478b0b7999ef19307e6844f2fc1f9c81a/crates/kodo_runtime/src/prop_ops.rs#L31-L83)
uses entropy for seed zero and an inclusive integer range. The
[shrink helpers](https://github.com/rfunix/kodo/blob/a39961b478b0b7999ef19307e6844f2fc1f9c81a/crates/kodo_runtime/src/prop_ops.rs#L153-L182)
halve an integer or choose false. The pinned checkout contained their
definitions and unit tests. I found no use by the generated test loop.
The paired run did not print a reduced input.

The [generated main](https://github.com/rfunix/kodo/blob/a39961b478b0b7999ef19307e6844f2fc1f9c81a/crates/kodoc/src/commands/test.rs#L658-L751)
counts failures and prints a summary, then returns Unit. The
[CLI](https://github.com/rfunix/kodo/blob/a39961b478b0b7999ef19307e6844f2fc1f9c81a/crates/kodoc/src/commands/test.rs#L1021-L1033)
sets `KODO_TEST_JSON` and forwards the child status. The
[runtime](https://github.com/rfunix/kodo/blob/a39961b478b0b7999ef19307e6844f2fc1f9c81a/crates/kodo_runtime/src/test_ops.rs#L311-L386)
prints a text test lifecycle. Both seeded runs produced the same human output
even with `--json`. The comparison rejects an unrelated compiler refusal,
a missing lifecycle or an assertion inconsistent with the defect. These
observations apply to the pinned local toolchain and fixtures.

The [two fixture pairs](../benchmarks/cross-language-v1/kodo/property_comparison/)
specify `identity(x) = x`. The deliberate defect returns `x - 1` above 100.
Kōdo ran 16 samples in [0, 1000] with seed 42. The first failing pair was
526 versus 527. SEMAPRAX used the same seed and case limit with its own
boundary-first i64 generator. It stopped on the ninth case at the maximum
signed value. It accepted 59 of 63 smaller probes and returned `101 → 100`.
Here 101 is the first failing input by construction. The general reducer
makes no global minimality guarantee.

The comparison uses a compiled Kōdo test and a SEMAPRAX scalar evaluator.
Inputs and execution mechanisms differ. A single example cannot establish
relative bug detection, proof strength or speed. The Kōdo report shows
the distribution of multiple failures. The SEMAPRAX report retains one
original and reduced tuple, exact clause, revision, source digest, limits and
stopping reason. Its [replay procedure](PROPERTY-WITNESS-V1.md) derives
everything from current source and caller options.

## Response cost

| Case and response | Bytes | cl100k_base | o200k_base |
|---|---:|---:|---:|
| Defect, Kōdo | 850 | 310 | 310 |
| Defect, SEMAPRAX full | 615 | 204 | 212 |
| Defect, SEMAPRAX brief | 129 | 33 | 36 |
| Valid, Kōdo | 86 | 30 | 30 |
| Valid, SEMAPRAX full | 435 | 164 | 166 |
| Valid, SEMAPRAX brief | 80 | 23 | 23 |

The [receipt](../benchmarks/cross-language-v1/kodo/property_comparison/local.json)
counts stdout and stderr separately, then sums the two streams per invocation.
These are tiktoken 0.12.0 vocabulary counts. Commands, input context, retries,
model reasoning and computation are excluded. Both tools produced the same
status and bytes on repeat runs in their respective default modes. The
SEMAPRAX `--strict` option changes the defect exit to 3 while leaving the
report identical. A fully filtered search, runtime problem, missing clause or
deferral yields exit 4 when no counterexample was established.

Use `--brief` when a caller already knows the request and only needs the
decision. The passing response gives the function ID, sample status and
counts. The failing response gives the function ID, clause and reduced tuple.
It omits source identity, generator settings, the original tuple and reduction
history. Only the complete report works as a replay receipt. Both brief
responses were rejected as evidence. Retain the full report when handing
work to another agent.

## Returning a collection without a helper

Kōdo's [sort](https://github.com/rfunix/kodo/blob/a39961b478b0b7999ef19307e6844f2fc1f9c81a/bench/vericoding/solutions/v019.ko)
and [merge](https://github.com/rfunix/kodo/blob/a39961b478b0b7999ef19307e6844f2fc1f9c81a/bench/vericoding/solutions/v020.ko)
state a postcondition on the length of the returned list. The previous
SEMAPRAX ports used an extra identity function with a precondition. A direct
length check used to fail because the provisional result has no source local.

The new [Vec rule](OWNED-BOUNDED-VEC-V1.md#length-of-the-provisional-result)
covers only an unprojected Copy-scalar vector result in a shared length call.
The compiler's existing result slot, call loan and cleanup plan remain in force.
An adversarial test exposed a second gap. Substituting capacity for length
in resolved HIR preserved the signature and loan shape. The vector validator
now rejects the substitution independently of the source checker. That check
uses the budgeted expression walker only on affected return types with
postconditions. No new graph operation or host import was needed.

| Complete file | Previous SEMAPRAX | Direct SEMAPRAX | Kōdo |
|---|---:|---:|---:|
| Bubble sort | 384 / 396 | 348 / 360 | 347 / 346 |
| Sorted merge | 489 / 505 | 464 / 480 | 368 / 368 |
| Sum | 873 / 901 | 812 / 840 | 715 / 714 |

Each pair shows cl100k_base / o200k_base. The [measured sources](../benchmarks/cross-language-v1/kodo/local-lengths.json)
shrank by 237 bytes and 61 tokens on each encoding. The remaining difference
is concentrated in merge. SEMAPRAX spells out typed capacity, indexed reads,
owner transfer on each push and two explicit example builders. The Kōdo
and SEMAPRAX drivers differ. These totals include each submitted driver and algorithm.

Sort checks the input length before consuming the vector. Merge borrows both
inputs. The independent oracle still verifies every example element because
length alone permits incorrect ordering. Both deliberately inflated lengths
now fail with postcondition status 2. A focused backend test checks empty
and populated results and a failed postcondition. It repeats native calls
four times per optimization level, checks balanced allocations and untouched
output on failure, and checks for leaked or double-dropped Wasm handles.

## Stale edits and navigation

Kōdo models [fix patches and multi-step plans](https://github.com/rfunix/kodo/blob/a39961b478b0b7999ef19307e6844f2fc1f9c81a/crates/kodoc/src/diagnostics.rs#L88-L142)
and [tests missing delimiters](https://github.com/rfunix/kodo/blob/a39961b478b0b7999ef19307e6844f2fc1f9c81a/crates/kodo_parser/src/tests.rs#L1926-L1958).
The SEMAPRAX [brace preview](../examples/brace_preview.rs) handles one
specific EOF block diagnostic. It checks the entire proposed source before
offering the one-byte insertion, binds both raw SHA-256 digests and never
edits the file. UTF-8 byte offsets include CRLF. A second missing brace,
a swallowed edit, a different diagnostic or an ill-typed candidate yields
no offer. Verification compares a fresh report with at most 64 KiB of caller
evidence. Source input is limited to 4 MiB.

Kōdo's [language server](https://github.com/rfunix/kodo/blob/a39961b478b0b7999ef19307e6844f2fc1f9c81a/crates/kodo_lsp/src/lib.rs#L153-L201)
maintains open document text. The SEMAPRAX VS Code extension invokes a
compiler on disk. A matching editor version alone cannot establish that the
saved file still contains the bytes used for offsets. The extension now
compares standalone bytes across queries and rechecks destinations after
selection, open and show. In a local VS Code host a delayed compiler response
was discarded after an external rewrite. A project destination snapshot
starts after the project query. These guards cannot detect a change that
is reversed between reads or certify every file the child read.

## Branch evidence

| OPT issues | Focused checks |
|---|---|
| [1160](https://github.com/wavect/semaprax/issues/1160), [1161](https://github.com/wavect/semaprax/issues/1161) | Ten property integration tests, 14 scalar widening tests, byte comparison against eleven pre-change v1 reports and exact replay controls. |
| [1162](https://github.com/wavect/semaprax/issues/1162), [1163](https://github.com/wavect/semaprax/issues/1163) | 34 navigation and explorer tests plus an isolated VS Code lens smoke test. |
| [1164](https://github.com/wavect/semaprax/issues/1164), [1165](https://github.com/wavect/semaprax/issues/1165) | Four compiler-backed brace tests plus live replay and no-write checks. |
| [1166](https://github.com/wavect/semaprax/issues/1166), [1167](https://github.com/wavect/semaprax/issues/1167) | Three result-length regressions and two existing scalar vector runtime tests. |
| [1168](https://github.com/wavect/semaprax/issues/1168) | Three collection controls, five audit tests, [44 prompt vectors](../benchmarks/cross-language-v1/kodo/local-audit.json) and [57 native observations](../benchmarks/cross-language-v1/kodo/local-native-prompts.json) across twenty tasks. |
| [1169](https://github.com/wavect/semaprax/issues/1169), [1170](https://github.com/wavect/semaprax/issues/1170), [1171](https://github.com/wavect/semaprax/issues/1171) | Two parser tests with negative controls, seven strict decision cases, live seeded comparisons, strict replay and brief rejection on both fixtures. |

The collection audit reuses the [previously executed Kōdo baseline](../benchmarks/cross-language-v1/kodo/local-baseline.json).
The SEMAPRAX scalar, collection and native prompt observations were regenerated
against the revised compiler. Property runs used the pinned Kōdo tools directly.
These are local focused checks on one Mac. The full quality gate, hosted
qualification, cross-host replication and production backend proofs remain
outside this evidence. The two examples are opt-in Cargo tools.

The [follow-up comparison](OPT-FOLLOW-THROUGH.md#comparing-the-same-work)
holds all eleven inputs fixed while running the original and broken functions
in both languages. It separates detection on shared inputs from generator coverage.
