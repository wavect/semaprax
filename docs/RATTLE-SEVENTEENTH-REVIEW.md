# Lossless diagnostics for agents and editors

Status: Comparative review.

Audience: compiler and agent tooling contributors.

20 December 2026 · [Prior review](RATTLE-SIXTEENTH-REVIEW.md) · [Wire format](DIAGNOSTIC-WRITER-V1.md#single-source-diagnostic-runs) · [Compiler code](../src/cli_driver/source_execution/diagnostic_pages.rs)

Rattle’s default branch still points to its [initial release](https://github.com/anthropics/rattle/commit/3237c1496bb7566637d2bacf51c67d8c984d4e56).
This pass screened 75 open issues and 75 open pull requests ordered by
recent activity. It also checked the patches for #189, #201, #242, #259
and #269. These are proposals. Their reported timings do not establish
performance on SEMAPRAX. This review tests three questions in the product.

* Can an agent get every diagnostic at a lower token cost, including the
  last one and every source location?
* Can an editor distinguish a genuine successful check from an ambiguous
  response that happens to say `verified`?
* How much index storage is needed for common ASCII source and mixed
  Unicode lines?

## Lessons from upstream

| Evidence | Decision for SEMAPRAX |
| --- | --- |
| [Issue #161](https://github.com/anthropics/rattle/issues/161) describes a decisive value disappearing behind a display limit. [PR #201](https://github.com/anthropics/rattle/pull/201) changes ranking. [PR #189](https://github.com/anthropics/rattle/pull/189) retains values passed from the tactic and caps only text. | Preserve every emitted occurrence and its global ordinal. Select a code when the question is narrow. Test a complete read against ordinary JSON before counting tokens. |
| [Issue #64](https://github.com/anthropics/rattle/issues/64) asks for structured feedback. [PR #241](https://github.com/anthropics/rattle/pull/241) concerns presentation of control characters. | Treat message transport, parsing and display as separate contracts. A duplicate member name must fail even when the JSON decoder could choose a plausible value. |
| [Issue #164](https://github.com/anthropics/rattle/issues/164) identifies repeated position scans. [PR #242](https://github.com/anthropics/rattle/pull/242) retains line starts and lazily fills a table with marks at roughly 1 KiB intervals. | The [earlier index](RATTLE-SECOND-REVIEW.md) already bounded scans. Eliminate redundant checkpoints where byte offsets and UTF-16 columns are identical. |
| [Issue #268](https://github.com/anthropics/rattle/issues/268) and [PR #269](https://github.com/anthropics/rattle/pull/269) show how an unused allocation can disappear in a release build. | Measure live vector capacity while using the index for conversions. Keep the process memory monitor separate. |
| [PR #259](https://github.com/anthropics/rattle/pull/259) retains facts discovered while reading changed modules. | Avoid many complete compiler invocations on repeated rows. Keep fresh analysis on continuation so an edit invalidates the response. A persisted project cache needs its own invalidation proof. |

The distinction between finding and reporting a failure matters. The
[previous analysis](RATTLE-SIXTH-REVIEW.md) traced a second producer
limit in the pinned AnTT tactic. Our guarantee starts with diagnostics
the SEMAPRAX parser and HIR actually emit. A parser that stops at one
error still reports one error. The new view cannot discover unreported
proof witnesses.

## Compact complete reads

`semaprax check many.spx --diagnostics runs` shares the ordinary check
analysis and the existing diagnostic writer. Runs preserve multiplicity.
Two patterns mattered in practice. An expression can refer to the same
unknown variable at regular byte offsets. Generated functions can also
fail with messages that differ only by a sequence number. Matching just
the code would silently replace distinct function names. Matching only
identical text missed the [original 33-error fixture](RATTLE-SIXTH-REVIEW.md#how-much-context-does-each-question-need).

The [encoding](DIAGNOSTIC-WRITER-V1.md#single-source-diagnostic-runs)
can express a signed step in each location component, with either
identical text or one consecutive decimal field. Changed punctuation,
zero-padded numbers, skipped ordinals and changing location strides
stop a run. At most 4,096 expanded occurrences and 32,768 response
bytes are permitted per call. Code selection keeps global counts
and the overall exit status. A cursor cannot move between formats,
sources, paths or selections.

### Cost of reading the complete report

The [measurement record](../benchmarks/cross-language-v1/repair_context/diagnostic-run-cost.json)
counts each response separately, including the final newline and every
continuation. Each pair gives `cl100k_base` and `o200k_base` tokens.
Ordinary JSON had the same count under both tokenizers on these inputs.
The last column counts requests for numeric pages and runs respectively.
Ordinary JSON took one request in every case.

| Fixture | Diagnostics | JSON | Pages of 128 | Runs | Calls |
| --- | ---: | ---: | ---: | ---: | ---: |
| Verified | 0 | 56 | 128 / 128 | 125 / 124 | 1 / 1 |
| Parse error | 1 | 83 | 153 / 155 | 159 / 160 | 1 / 1 |
| 8 repeated failures and a late error | 9 | 508 | 420 / 422 | 189 / 190 | 1 / 1 |
| 32 repeated failures and a late error | 33 | 1,894 | 1,277 / 1,278 | 223 / 224 | 1 / 1 |
| 512 repeated failures and a late error | 513 | 30,229 | 19,458 / 19,463 | 267 / 267 | 5 / 1 |
| Alternating codes | 64 | 3,602 | 2,301 / 2,303 | 2,304 / 2,304 | 1 / 1 |
| Irregular names | 512 | 29,015 | 18,123 / 18,127 | 17,941 / 17,943 | 4 / 2 |
| Across the occurrence limit | 4,097 | 248,359 | 164,809 / 164,842 | 450 / 452 | 33 / 2 |

Choose ordinary JSON for a clean check or a single parse error. Page
metadata dominates those responses. For the 33-error fixture, pages
of four took nine calls and 2,113 o200k tokens. A single run page
took 224 tokens, an 88.2% reduction from JSON. Filtering for `SPX-T202`
took 137 tokens but answered a narrower question.

The alternating fixture produced no runs and cost one more o200k token
than a page of 128. Irregular names also produced no runs. Their modest
savings over numeric pages come from fewer page boundaries. The large
reductions depend on regularity in generated code. These results compare
SEMAPRAX response formats only. They measure neither prompt costs nor
the time or model effort needed to complete a repair.

## Editor correctness

[The check adapter](../editors/vscode/diagnostics.js) previously relied
on normal JSON parsing. For example, a record with two `severity` members
could become a warning even if the first one said error. The editor now
uses the existing bounded parser, compares decoded member names at each
nesting level and rejects mixed diagnostic and verification fields.
A verification record must end the stream. A rejected check leaves prior
diagnostics visible with a failure indication. The [30 focused tests](../editors/vscode/test/diagnostics.test.js)
include escaped duplicate names, duplicate location fields and a valid
warning before verification.

## Index storage

The [Rust position index](../src/diagnostic.rs) stores no
checkpoints on ASCII-only lines. On a long ASCII prefix followed by
Unicode, the prefix boundary is sufficient. Thereafter the index
retains a checkpoint every 64 scalars. A short mixed line without
a checkpoint contains fewer than 64 scalars. Inspecting at most the
first 64 bytes separates it from a long ASCII line. Conversions
still reject split UTF-8 scalars, surrogate interiors and CRLF interiors.

| Local fixture | Source bytes | Previous capacity | New capacity |
| --- | ---: | ---: | ---: |
| One ASCII line | 65,536 | 16,480 B | 96 B |
| ASCII prefixes, CRLF and emoji | 133,649 | 65,728 B | 704 B |
| Dense Unicode | 32,768 | 4,192 B | 4,192 B |

[Five focused tests](../tests/workspace/editor_positions.rs) compare
conversions against an independent UTF-16 oracle. They reconstruct the
previous vector allocation pattern and cover prefix lengths around 64,
short emoji lines and out-of-range values. The reported numbers exclude
the borrowed file, allocator overhead and editor process memory. They
are local macOS arm64 results. They imply no direct timing comparison
with Rattle’s language server.

## Reproduction

Set `SPX` to the absolute path of a compiler with the new check mode.
Use the benchmark Python environment with both pinned vocabularies
already cached. Run the focused checks in sequence.

```sh
cd benchmarks/cross-language-v1/repair_context
python3 -B -m unittest test_diagnostic_cost
python3 -B diagnostic_runs.py --semaprax "$SPX" --compare diagnostic-run-cost.json
```

The [benchmark](../benchmarks/cross-language-v1/repair_context/diagnostic_runs.py)
checks the expanded rows, continuation chain, totals, report digest and exit
status against ordinary JSON before counting. It compares all eight cases
and tokenizer identities with the archive. Compiler identity is recorded
separately so another build can reproduce the measurements. The archived
local debug build reported version 0.11.0 and no commit ID. A second run
using the same executable reproduced the record byte for byte.
