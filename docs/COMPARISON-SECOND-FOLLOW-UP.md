# Full boundary grids, wide policies and owned indexes

Status: Follow-up study of selected workloads.

Audience: Compiler contributors and benchmark maintainers.

This follow-up checks limits in the [previous audit](COMPARISON-FOLLOW-UP.md).
We reused the earlier project studies and ran new SEMAPRAX experiments
locally on Darwin arm64. No upstream compiler was rerun. The existing
0.11.0 compiler ran the finite grid and initial editor checks. We rebuilt
0.12.0 locally for the collection regressions and repeated the prefix
and mutation checks. Both executables report an unknown commit. The
receipts identify the tools by digest, including the separate local HIR
adapter. No result here establishes a ranking across the seven languages.

## Rattle and the eight-byte contract

In the [two-byte experiment](RATTLE-TWENTY-EIGHTH-REVIEW.md) a body
could claim that 0 and 256 had zero equal low bytes. The answer should
be one. The underlying error persists at full width. Checking only the
bytes below the answer allows a function to stop early.

The [new model](../scripts/graph_review/PREFIX-EIGHT.md) counts from
the least significant byte over **all distinct pairs of 64-bit words**.
Z3 ruled out three counterexamples. A weak answer cannot exceed the true
count. Every maximal answer equals that count. The count always satisfies
the repaired contract, which rules out a vacuous success. Deleting the
unequal-next-byte requirement at any position from 0 through 6 admits a
shorter answer. Once seven low bytes match, distinct words must already
differ in byte 7. See the [solver receipt](../benchmarks/cross-language-v1/rattle/prefix-eight.json).

The [separate interpreter check](../benchmarks/cross-language-v1/rattle/PREFIX_EXECUTION.md)
ran 16 signed examples covering every byte, including the sign bit and
negative remainders. Both versions of the intentionally faulty body
passed static checking. The weak contract let the body return zero for
0 and 256. The repaired contract stopped execution with a failed
postcondition. The [18 observations](../benchmarks/cross-language-v1/rattle/prefix-execution.json)
test the implementation on selected inputs. The universal claim applies
to the mathematical specification.

## Vera and Intent boundary testing

The [earlier trial](COMPARISON-FOLLOW-UP.md#a-failure-that-pairwise-testing-missed)
left 1,099 projected integer targets untested. The
[opt-in campaign](../scripts/graph_review/PAIR_CAMPAIGN.md) keeps the short
sampler intact and tests a complete finite grid when requested. Each of
four integer positions has five boundary values and one wildcard in the
target inventory, so 625 calls exercise 1,296 projections. Eight Boolean
calls cover 27 projections. The zero-argument entry adds one more call.

The sole failure occurred at `flags(false, true, true)`, which returned
one in its body despite promising zero. The interpreter selected
`semaprax.contract.v1` code 2. A campaign that cannot safely admit a
single vector for a function now reports incomplete even if every other
function returned.

The [campaign record](../benchmarks/cross-language-v1/vera/campaign-cost.json)
binds the full 152,596-byte receipt. The independent grid check reran
all 634 calls and verified each outcome and the exact receipt. The compact
summary keeps the failure and coverage counts in 1,161 bytes. It used
345 cl100k_base tokens and 347 o200k_base tokens, compared with 56,626
and 59,269 for the full receipt. The savings apply to response size.
Execution still requires one interpreter call per feasible vector.

## Kōdo and concrete mutation failures

The [earlier attribution check](COMPARISON-FOLLOW-UP.md) required a
zero-argument i64 root. The [argument-aware route](../scripts/graph_review/MUTATION_ARGS.md)
can now replay up to four Boolean or i64 arguments, including on roots
with Boolean results. It interprets the original function directly
and adds a private, zero-argument entry only to obtain a contract trace.
It rejects changes to the original functions in the expanded graph.

In the [regression](../scripts/graph_review/test_mutation_args.py), changing
`x + 0` to `x + 1` caused a failure at the helper when the helper promised
the identity function. With a weaker nonnegative guarantee the assertion
failed at the caller instead. Replacing the whole addition with a bare
variable also changed cleanup metadata. The reviewer refused that change
because it could no longer isolate a body-only mutation.

## AILANG and structured dependencies

The [previous comparison](AILANG-TWENTY-FIFTH-REVIEW.md) reached 64
output leaves with 16 inputs. [Wide policies](../scripts/graph_review/LINKED-WIDE.md)
mark the 64 inputs in four groups on a freshly checked interface. Every
group observes every sink. The caller gets one result with global
indexes and a single count for each actual boundary visit.

In the [64-by-64 experiment](../benchmarks/cross-language-v1/ailang/ifc/WIDE_INPUTS.md)
output i reads input i as a condition and input i + 1 as data, wrapping
at 64. Checking all 4,096 pairs found 128 routes. Exactly 64 were
permitted and 64 denied. The four traversals agreed with 256 separate
queries and the expected wiring. Both routes use the same underlying
analysis. Work units fell from 131,584 to 2,056. Those are traversal
counts, independent of elapsed time.

| Response | Bytes | cl100k_base | o200k_base |
| --- | ---: | ---: | ---: |
| 256 individual results | 569,050 | 215,229 | 217,000 |
| Full wide receipt | 82,115 | 22,782 | 23,455 |
| Compact wide receipt | 2,073 | 844 | 844 |

The [measurement](../benchmarks/cross-language-v1/ailang/ifc/wide-inputs-local.json)
uses tiktoken 0.12.0. The compact view retains all denied coordinates
and multiplicities with a full digest. Inspect the full receipt for
allowed routes and paths. These counts compare SEMAPRAX response formats.

## Intent and Thera editor work

Successful resident lint reviews built a UTF-16 position index to
validate the response and another to publish diagnostics. Both now
use one index when the source object and encoding agree. UTF-8 clients
still receive a separately indexed projection.

For [65,043 bytes of Unicode text](../benchmarks/cross-language-v1/intent/index-reuse-local.json)
the nine-sample medians were 9.38 ms and 4.77 ms. The two paths sent
identical diagnostic bytes. The [measurement](../benchmarks/cross-language-v1/intent/BURSTS.md#position-index-reuse-microbenchmark)
excludes startup, the compiler and transport. The [earlier latency
comparison](THERA-PARITY-REVIEW.md) therefore still stands. Thera's
whitespace control also used fewer tokens than formatted compact
SEMAPRAX. [Fresh-module drafts](THERA-INTEGRATED-REVIEW.md) have a
different cost and cannot replace persistent identities on edits.

## AiLangCore and a 100,000-key index

The [previous integer example](../benchmarks/cross-language-v1/ailangcore/range_index.spx)
accepted two same-typed maps. Passing them in the wrong order silently
changed the meaning of lookups. The [owned index](../benchmarks/cross-language-v1/ailangcore/OWNED_RANGE.md)
puts both segments behind one parameter. It checks the key domain on
edits and calculates ranks from the live lower length. Each physical
map holds 50,000 keys. The language still caps a single map at 65,536.

The new case and its reduced regressions uncovered four implementation errors.

1. The interpreter applied a vector-specific test to a borrowed Map
   field. It now validates the complete field path using the internal
   record profile for typed Map and Set fields. A separate nested-record
   test borrows both fields twice and rejects a wrong field type.
2. The native backend copied a pointer when a conditional returned a
   collection. The selected owner stayed live in the wrong slot, so a
   later transfer failed. The backend now emits the cleanup plan's
   transfer for the selected branch. The runtime liveness checks remain
   in place.
3. Native field access read the inline record copy even when the owner
   lived in a separate slot. Reads and calls now use the same validated
   path to that slot or its borrowed alias.
4. A nested Map or Set leaf could leave a function on the flat cleanup
   schema. Independent replay then refused its graph. Both schema
   selection and replay now count the typed collection lifecycle when
   choosing the nested schema. Supplying a flat plan still fails.

The [local receipt](../benchmarks/cross-language-v1/ailangcore/owned-range-local.json)
records **9,999,799,995** on the interpreter, native executable and web
Wasm. All three rejected insertion at 100,000. Rebuilding and running
the fixture again reproduced the receipt byte for byte. The separate
[collection tests](../tests/language/map_collections_v2.rs) checked the
allocation ledger at both `-O0` and `-O2`. The nested borrow returned
42 on each backend. Changing a Map argument to a Set produced
`SPX-T205`. Replacing the nested cleanup schema with a flat one produced
`SPX-H006`.

## What remains open

The [production correctness issue](https://github.com/wavect/semaprax/issues/2528)
requires checked evidence for all admitted programs and targets. These
regressions do not establish that claim. The [aggregate match issue](https://github.com/wavect/semaprax/issues/2541)
depends on a language change. The [v1 match contract](RFC-0002-ALGEBRAIC-DATA.md)
still requires the compiler to reject direct nominal aggregate results
from ordinary match arms. A wider label policy cannot add that syntax
or establish language-wide information-flow enforcement.
