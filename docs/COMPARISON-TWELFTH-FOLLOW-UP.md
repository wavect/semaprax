# Cross-project follow-up XII

Status: Follow-up study of selected workloads.

Audience: Compiler contributors and benchmark maintainers.

The [previous comparison](COMPARISON-ELEVENTH-FOLLOW-UP.md) found a
three-way failure on all three backends. How can a reviewer tell whether
an edit fixes it, excludes it or permits the wrong answer? This run
connects the [Intent interaction study](INTENT-INTERACTIONS-REVIEW.md)
and [Rattle repair review](RATTLE-TWENTY-FIFTH-REVIEW.md) to a common
execution schedule. It also checks the Wasm private entry, incomplete
project calls and editor offsets.

## When a passing candidate hides a defect · #2744–#2746

The [paired backend review](../scripts/verification_audit/BACKEND-DELTA.md)
takes the union of both revisions' boundary calls and guided witnesses.
It compares the direct interpreter result with three executions of each
call through a wrapper. An old failure that becomes a successful return
also faces the original postcondition.

The [two-value example](../scripts/verification_audit/BACKEND-DELTA.md#run-a-two-value-example)
promises to return its input but returns 2 at input 1. Every row below
had four matching observations across the two revisions and two inputs.
Here agreement includes agreement on a contract failure.

| Candidate edit | Decision | What the review caught |
| --- | --- | --- |
| Return the input | `repaired` | Both values satisfy the old promise |
| Allow only 0 | `masked_failure` | The old postcondition failure becomes a precondition rejection |
| Permit any result at least as large as the input | `original_violation` | The output is still 2 at input 1 |

A separate test used the correct body on both sides. Relaxing the same
postcondition changed no observed answer. With 24 result challenges
available, the graph evaluator still found a newly allowed answer and
reported `weakened`. These proposed values have no execution authority.
With identical sources and a challenge budget of one, the review reported
`incomplete`. Removing the Node executable from the tool selection also
produced `incomplete` across all four observations.

### Cost of the review response

The repair example used `--max-cases 2` and replayed the full report
before emitting the brief under `--max-bytes 2048`. Counts include the
final newline. Token counts use tiktoken's `encode_ordinary`.

| Representation | Bytes | cl100k_base | o200k_base |
| --- | ---: | ---: | ---: |
| Full | 12,152 | 4,892 | 4,999 |
| Brief | 1,183 | 378 | 383 |

This single local fixture used about 92% fewer output tokens. The brief
retained the decision, coverage, original contract check and example.
Exact replay still requires the full evidence and fresh builds. This
measurement compares SEMAPRAX report formats only.

## Which function did private main actually call? · #2742–#2743

The [v2 module proof](../proofs/wasm-select/MODULE.md#private-entry)
checks the previously unexamined body of function 8. For each of five
emitted files Lean decodes the direct call, checks its arguments against
the graph and proves that the private entry starting at depth zero
produces the modeled result and restores depth. The public selector
proof remains in scope.

The [receipt](../proofs/wasm-select/module.json) records 26 refused
controls per file, including edits to the guard, local variable and call
target. Changing the first argument from 4 to 12 gave a valid program
with a different result in all five cases. Node ran instrumented copies
with temporary exports and checked both successful depth restoration
and guard failures. A second replay reproduced the receipt byte for byte
and refused an altered count.

The private entry accepts two nonnegative one-byte signed immediates.
Graph extraction, the modeled runtime and the proof infrastructure remain
trusted. [General production compiler correctness](https://github.com/wavect/semaprax/issues/2528)
remains open.

## Editing partial calls · #2739

The [Thera comparison](THERA-INCREMENTAL-REVIEW.md) examined assistance
while typing. The project editor now [completes a partial callee](EDITOR-PROJECT-LSP.md#completing-a-partial-callee)
such as `mul(6, 7)` while preserving the arguments. It checks each trial
against every open member and the authenticated disk revision. Visible
names come from the saved project. A new unsaved alias cannot seed a
suggestion. The client decides whether to apply it.

## Converting editor offsets · #2740–#2741

The [AILANG editor study](AILANG-THIRTY-SECOND-REVIEW.md) used different
units for source locations. The [Unicode project](../examples/unicode-cursor-project/README.md#convert-editor-offsets)
now converts between UTF-8 bytes and UTF-16 code units. In `a😀b`, UTF-16
position 3 means byte 5. Position 2 would split the surrogate pair and
is rejected. A malformed suffix invalidates the entire input.

The focused verifier checked 40 round-trip boundaries, 10 valid and 137
malformed text fixtures and 49 compact requests. The conversions belong
to the example project and work on a caller-supplied slice.
