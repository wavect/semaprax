# Cross-project follow-up VIII

Status: Follow-up study of selected workloads.

Audience: Compiler contributors and benchmark maintainers.

The [previous pass](COMPARISON-SEVENTH-FOLLOW-UP.md) checked selected
expressions and streamed project references. This pass tests the instructions
around those expressions and the completeness of caller and callee groups.
It also revisits byte operations and sorted collections. These are local
capability and correctness checks. They do not measure a speed or token lead.

## What executes around a Wasm expression · #2697 and #2698

Previously Python recognized a fixed wrapper and guard. Lean started with
an abstract depth reset. The [new replay](../proofs/wasm-select/REACHABLE.md)
passes both extracted function bodies to a Lean decoder. Its stack interpreter
executes the decoded operations and evaluates the expression with the helper's
local arguments. Each theorem covers every pair of 64-bit inputs and every
incoming 32-bit depth. Under the model, execution avoids the failure import,
returns the checked graph value and leaves depth zero.

The [receipt](../proofs/wasm-select/reachable.json) matched all five previous
case records and reproduced byte for byte on a second fresh build. An
incorrect receipt was refused without output. Lean rejected seven altered
instruction sequences per case. The unmodified modules passed 320 boundary
executions. Separate test copies exposed the private global so Node could
set eight incoming depths and inspect the result.

| Code in the test copy | Observed outcome for all eight initial depths |
| --- | --- |
| Unchanged function bodies | Returned with depth 0 |
| Reset to one | Returned with depth 1 |
| Add instead of subtract at exit | Returned with depth 2 |
| Reversed unsigned guard | Called the failure import with code 18 at depth 1 |

This removes the earlier manual step connecting fixed guard bytes to a
depth formula. The expression is still one evaluation step, checked against
its encoding. Source-to-graph projection, module extraction, instruction
semantics, ABI and host remain trusted. [#2528](https://github.com/wavect/semaprax/issues/2528)
still requires general compiler correctness across all admitted programs.

## Project call hierarchy · #2699 and #2700

The [Thera study](THERA-DISCOVERY-REVIEW.md) examined navigation through
closed files. A checked project could contain more than 256 caller groups
yet the hierarchy adapter refused that result. A [project client](EDITOR-PROJECT-LSP.md)
can now request up to 4,096 complete peer groups using a partial result
token. Batches hold at most 64 groups. Preflight checks the complete
8 MiB response budget before sending anything. Calls from one peer stay
together. The original 256-group limit remains for ordinary requests.

The [live test](../scripts/editor_lsp/test_project_hierarchy_progress.py)
retrieved 262 distinct callers across an unsaved overlay and a closed
file. After a disk-only change to a caller, the same provider item failed
with content modified before any progress. Snapshot tests exercised 260
peers in both directions, repeated ranges, UTF-8 and UTF-16 positions,
forged items, stale state, invalid tokens and overflow. Twenty-two tests
passed across six focused editor suites.

## Raw byte delimiters · #2701 and #2702

The [AiLangCore text review](AILANGCORE-TEXT-REVIEW.md) distinguishes
binary data from Unicode text. The [byte search Project](../examples/byte-search-project/README.md)
locates a byte sequence from an inclusive offset, including overlapping
matches, NUL and malformed UTF-8. It bounds the needle at 256 bytes and
uses constant extra space. The caller can distinguish an oversized needle
from an absent match.

The interpreter and native executable passed 15 cases. Thirteen also
fit the unsigned web offset. Wasm passed 3,854 searches, including all
256 byte values, plus eight malformed frame checks. Negative offsets
were checked directly only on interpreter and native. The verifier
checked canonical formatting, graph relocation, input preservation and
the exact `SPX-T205` location for a Boolean offset.

## Sorted duplicate counts · #2703 and #2704

The [Kōdo comparison](KODO-SIXTH-REVIEW.md) covered sorted merge.
The [multiset Project](../examples/sorted-multiset/README.md) instead
consumes a right-hand occurrence at most once while borrowing both inputs.
Intersection keeps matched left values. Difference keeps unmatched ones.
Both run in linear time, with result capacity bounded by the left length.

All three execution routes agreed on eleven successful programs, including
an 8,192-element difference, and rejected each unsorted side. A Python
counter provided independent multiplicities. The native ledger checked
four forced allocation failures and the absence of leaked payloads.
The private Wasm host checked fresh ownership and drops on two successive
successful calls. A throwing precondition import aborts the instance, so
guest cleanup after that exception is outside this evidence.

## Focused reproduction

Use the individual verifier instructions linked above. For editor checks,
export the absolute compiler path in `SPX` and an absolute private scratch
directory in `TMPDIR`. Run each command separately from the repository root.

```sh
python3 -B -m unittest discover -s scripts/editor_lsp -p test_project_hierarchy_progress.py -v
python3 -B -m unittest discover -s scripts/editor_lsp -p test_project_reference_progress.py -v
python3 -B -m unittest discover -s scripts/editor_lsp -p test_project_relations.py -v
python3 -B -m unittest discover -s scripts/editor_lsp -p test_project_live.py -v
python3 -B -m unittest discover -s scripts/editor_lsp -p test_project_session.py -v
python3 -B -m unittest discover -s scripts/editor_lsp -p test_session.py -v
```

Verification used the existing private compiler and matching Rust library.
The full quality gate and full Rust suites were not run.
