# Thera XI · Rename coverage, source size and direct latency

Status: Direct comparison of editor workloads.

Audience: Editor integrators and benchmark maintainers.

The [previous comparison](THERA-SCALE-REVIEW.md) measured repeated
SEMAPRAX requests against different SEMAPRAX configurations. This study
runs the two servers directly and separately checks the cost of writing
the same programs. It uses [Thera f2e29db](https://github.com/thera-lang/thera/tree/f2e29dbdab3b78ab5cda3c99d4e4434d8cf5b592)
and a single-worker local SEMAPRAX debug build on Darwin arm64.

## Which names can an editor change?

Thera [resolves references through the dependency graph](https://github.com/thera-lang/thera/blob/f2e29dbdab3b78ab5cda3c99d4e4434d8cf5b592/pkgs/cli/lsp/analysis.thera#L685-L735)
and [distinguishes file-scope collisions from local and member names](https://github.com/thera-lang/thera/blob/f2e29dbdab3b78ab5cda3c99d4e4434d8cf5b592/pkgs/cli/lsp/rename.thera#L29-L91).
Its [watcher issue](https://github.com/thera-lang/thera/issues/121) illustrates
why a disk event alone cannot establish that an edit still applies.

| SEMAPRAX selection | Evidence required before returning an edit |
| --- | --- |
| Project function or import alias | The checked candidate preserves all declaration IDs, the predicted call and import inventory, and the open document generations. Closed edits also require fresh disk checks. |
| Standalone parameter or immutable let | The checked program and candidate agree on the identities of every admitted declaration, reference and call. Preconditions and postconditions participate. |
| Explicit record field, payload or variant case | Exactly one Semantic Patch v2 plan covers the cursor. The requested operation passes the semantic delta check and matches the probed ranges. |

A provider rename can now change two closed consumers while preserving a
distinct alias and quoted IDs. The [live project test](../scripts/editor_lsp/test_project_rename_live.py)
replays edits over an unsaved provider and both disk files under UTF-8 and
UTF-16. It exercises one-shot and resident checking. A collision in a closed
file carries the conflicting range and a null version. An edit remains a
proposal. Clients opting into [closed edits](EDITOR-PROJECT-RENAME.md) must
reject later disk drift. The initiating document must be open.

[Standalone renames](EDITOR-LOCAL-RENAME.md) include a case where changing
a field must expand shorthand to preserve a local binding. The
[member tests](../scripts/editor_lsp/test_member_rename.py) cover selection
at declarations and uses. [Local tests](../scripts/editor_lsp/test_local_rename.py)
cover invalid names, stale versions, capture, contract references, comments
and strings. The supported profiles differ by scope. For example, these
changes do not add arbitrary cross-project type or field renaming.

## Source and token cost

Each column below covers one set of six programs. The six changed versions
produced identical totals. The [case results](../benchmarks/cross-language-v1/thera/canonical.json)
keep the two sets separate.

| Source profile | UTF-8 bytes | cl100k_base | o200k_base |
| --- | ---: | ---: | ---: |
| SEMAPRAX default | 1,089 | 430 | 430 |
| SEMAPRAX `fmt --compact` | 797 | 324 | 327 |
| Thera canonical | 1,089 | 366 | 366 |
| Thera horizontal whitespace control | 866 | 288 | 288 |

The [compact profile](CANONICAL-COMMENTS-V1.md#compact-formatter-profile)
saves 42 and 39 tokens respectively against canonical Thera. Thera's
whitespace control still saves 36 and 39 tokens against compact SEMAPRAX
despite using 69 more bytes. Byte count alone would give the wrong ranking.
The default SEMAPRAX layout remains unchanged. All twelve compact outputs
kept their IDs, passed the formatter check, ran with the expected result
and expanded byte-for-byte to the original canonical source. The upstream
token counts use the pinned corpus and control receipt.

## Direct editor timings

Each trial starts fresh servers in opposite order. The first request
includes launch, initialization and any provider open. Each cell below
gives trial 1 / trial 2 in milliseconds. Steady figures are medians over
16 additional requests per trial. [Raw observations](../benchmarks/cross-language-v1/thera/latency-local-timing.json)
include every sample and maximum. [Protocol evidence](../benchmarks/cross-language-v1/thera/latency.json)
records validated locations, tool digests and exact fixture digests.

| Request | Thera first | SEMAPRAX first | Thera steady | SEMAPRAX steady |
| --- | ---: | ---: | ---: | ---: |
| Open provider, one symbol | 5.43 / 6.32 | 108.11 / 113.78 | 0.243 / 0.243 | 1.610 / 1.646 |
| References in two closed callers | 82.99 / 78.52 | 105.23 / 104.23 | 11.897 / 11.226 | 1.619 / 1.659 |

Thera started faster and returned the open symbol faster. SEMAPRAX
returned both closed references faster on repeated requests. The symbol
fixture uses an unrelated function called `sum` with a distinct ID so both
servers return exactly one `add`. The references fixture keeps a second
unrelated `add` to test resolution. With all documents closed, SEMAPRAX
found the requested symbol and Thera returned no matches. That trial is
excluded from the speed comparison. These measurements cover the specific
server configurations and host. They are unsuitable for ranking compiler
backends or estimating latency on a large workspace.

## What reached linked machine code?

[Darwin validation](../proofs/darwin-thera/README.md) connects the checked
graphs of `clip` and `bucket` and the linked words of fresh-context probes
to independent return-value formulas. The checker found no counterexample
over the full signed 64-bit input domain. It found counterexamples for both
inverted conditions and refused six malformed sequences. All 128 boundary
executions passed. Lean separately proves the flag comparisons and the
bucket selection rule for arbitrary nonnegative thresholds. See the
[proof dependencies and exact words](../proofs/darwin-thera/checked.json).

The probes include unchanged production C inside a test driver. The
result covers the linked leaf templates, with explicit decoder and ABI
assumptions. Full production correctness still requires a general source
and lowering theorem, including effects, failures, memory, runtime
interactions and each supported target. That work remains open in
[#2528](https://github.com/wavect/semaprax/issues/2528).

[Reproduction commands](../benchmarks/cross-language-v1/thera/README.md#thera-xi)
and OPT issues [#2520](https://github.com/wavect/semaprax/issues/2520)–[#2527](https://github.com/wavect/semaprax/issues/2527)
and [#2529](https://github.com/wavect/semaprax/issues/2529) cover the measured changes.
