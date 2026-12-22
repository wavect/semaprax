# Cross-project follow-up X

Status: Follow-up study of selected workloads.

Audience: Compiler contributors and benchmark maintainers.

A [three-argument function](../benchmarks/cross-language-v1/intent/triple.spx)
passed every single-value and pair obligation while returning the wrong
answer for one combination. The stronger audit found the defect. This
pass also generalizes the previous Wasm model proof, adds project call
replacements and extends raw byte search to field boundaries.

## Why pair coverage missed the fault · #2727–#2729

The [Intent comparison](INTENT-INTERACTIONS-REVIEW.md) found faults at
a midpoint and a corner. Here the function promises to return `x` over
0 through 100. It adds one only when `x = 1`, `left = true` and
`right = false`. There are 404 admissible argument tuples. The planner
takes four integer boundary ranks and both values of each Boolean.

| Strength | Calls | Single values covered | Pairs covered | Triples covered | Result |
| --- | ---: | ---: | ---: | ---: | --- |
| 2 | 9 | 8/8 | 20/20 | Unrequested | Covered |
| 3 | 16 | 8/8 | 20/20 | 15/16 | Counterexample |

Both runs used `--max-cases 16`. The separate guided search saw no
counterexample. The interpreter replayed the failing postcondition at
`(1, true, false)`. That call was planned but earned no coverage.
Other successful calls already covered every pair in the failed triple.

The [planner](../scripts/verification_audit/PAIRS.md#detect-a-three-way-failure)
also accepts strength four. An independent enumerator checked projections
and deterministic budget prefixes on a small five-axis domain. In a
[before-and-after review](../scripts/verification_audit/BOUNDARY-DELTA.md#keep-higher-order-witnesses-in-scope)
changing the body to return `x` earned `repaired`. Raising the lower
bound to 2 earned `masked_failure` because the old witness was retained.
Changing the strength during replay was refused even when the inputs
were identical. Finite boundary observations cannot rule out other faults.

| Local report | Bytes | cl100k tokens | o200k tokens |
| --- | ---: | ---: | ---: |
| Full pair audit | 7,780 | 2,930 | 2,977 |
| Full three-way audit | 12,589 | 4,606 | 4,683 |
| Verified three-way brief | 599 | 199 | 197 |

To reproduce, save both full reports and the verified brief from the
planner example. Count each exact UTF-8 reply including its final LF
using tiktoken 0.12.0 `encode_ordinary` with `cl100k_base` and
`o200k_base`. The digest strings can change token counts across builds.
The brief keeps the first failure, level totals and evidence digest.
It requires the full record for replay. These are SEMAPRAX report costs,
with no competing tool or wall-clock time in the denominator.

## Selector trees beyond five examples · #2723 and #2724

The [previous proof](COMPARISON-NINTH-FOLLOW-UP.md) checked individual
emitted selector functions against reified graphs. The new
[Lean proof](../proofs/wasm-select/ROUNDTRIP.md) shows that the model
encoder and decoder agree on every finite tree built from argument reads,
literals 0–63 and six comparisons with nested selections. The induction
keeps the following instruction bytes intact when parsing an operand.
A branch consumes its own delimiters, leaving the enclosing branch intact.

In the modeled wrapper, executing those bytes returns the expression
value and restores depth to zero for every pair of 64-bit inputs and
every incoming 32-bit depth. The focused Lean check passed eight controls,
including an invalid literal in an untaken branch. This proof assumes the
modeled encoder and fixed helper layout. Production graph lowering, full
module extraction and other targets remain beyond this result and
[#2528](https://github.com/wavect/semaprax/issues/2528) remains open.

## Choosing a project callee · #2721 and #2722

[Thera's completion study](THERA-SESSION-REVIEW.md#what-to-suggest-while-a-call-is-incomplete)
distinguished parser recovery from an edit ready to apply. After the
previous pass SEMAPRAX could show a project call signature without
offering verified replacements. [Project completion](EDITOR-PROJECT-LSP.md#checked-callee-completion)
now offers same-signature local functions and visible aliases from
closed providers. The caller must be open and the call checked.
Each alternative gets a separate check against the complete project.
Identity shifts, the changed target and the final disk and editor
versions are checked before returning text edits.

The five editor suites passed 18 tests. The live checks replayed edits
and covered UTF-8, UTF-16 and UTF-32. No proposed function executes.
A matching scalar signature alone cannot ensure the replacement's
preconditions hold at runtime. Incomplete project syntax and automatic
imports are outside this operation.

## Splitting binary records · #2725 and #2726

[AILANG's string library](https://github.com/sunholo-data/ailang/blob/9c6c8959b60d167857ad61da893caf8cb045e61e/std/string.ail#L75-L78)
provides text splitting. The [AiLangCore study](AILANGCORE-TEXT-REVIEW.md)
motivated keeping raw byte and text offsets distinct. The
[byte search Project](../examples/byte-search-project/README.md)
now gives the number of fields and their half-open offsets without
allocating substrings. Consecutive and trailing separators preserve empty
fields. A match consumes the entire delimiter, including when another
match could overlap it. An empty delimiter is refused.

The interpreter and native code passed 12 split fixtures. Web Wasm
passed 524 split cases alongside 3,854 searches and 32 malformed index
checks. Indexed field requests rescan from the start. A caller walking
every field can advance a cursor with the existing search operation.
These are local correctness checks on an example library.
