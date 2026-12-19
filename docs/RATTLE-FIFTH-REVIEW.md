# Fifth Rattle review, 19 December 2026

Status: branch experiment record. Results apply only to the cases described here.

Audience: contributors, tool authors and reviewers.

**A client that already holds an entire Project can avoid receiving the
same paths and digests for every edit.** A client that has only one source
needs a different response. This review tests that distinction and checks
how Unicode travels from source through diagnostics, graphs and execution.

[Rattle main][up] still pointed at the initial release during this pass.
New material included two lexer reports and an open proposal to reproduce
the AnTT checker. We read the pinned scanner, character policy, literal
reader, dialect documentation, bootstrap code and proposal. Upstream issue
reports describe their authors' observations. We did not independently run
Rattle. The [four earlier reviews](RATTLE-OPT-V1.md) cover proof search,
contract compatibility, target and release evidence, repair context,
grammar, backend agreement and the original formatter measurements.

## What should remain identical after moving a checkout?

[Issue 181][hand] asks how one developer can repeat a check performed
elsewhere. Rattle's [bootstrap script][steps] selects an allocator with a
path based on the working directory. [Proposal 252][proposal] identifies
that dependency path and embedded Cargo registry locations as sources of
build variance. Its author proposes a relative dependency and path remapping,
a standalone checker build and a separate verification step. The proposal
documents remaining differences in profiles and targets. A hash can identify
the artifact tested. Trust in that artifact still depends on the build,
the kernel, its inputs and the assumptions used by the theorem.

The SEMAPRAX problem here occurs later. Even when compiler and source bytes
are identical, the old formatter reply includes a path per change. A second
checkout can receive a different response to the same formatting problem.
The [fourth review](RATTLE-FOURTH-REVIEW.md) measured one file. It did not
test repeated path metadata or a Project-wide budget.

### Choosing a formatter reply

| What the consumer holds | Command suffix | Consequence |
| --- | --- | --- |
| A small file it can easily reread | `--check` | Human drift report. No replacement content. |
| One original file and a local change | `--check --json` | One range and two digests per changed file. Distant edits can exceed the replacement limit. |
| One original file with distant changes | `--check --edits` | A choice between one range and a list of line edits, with independent per-file checks. |
| Exact manifest and all its sources in order | `--check --batch` | One inventory digest pair and file indices. One stale file invalidates the response, even when that file has no edits. |

[Issue #1041](https://github.com/wavect/semaprax/issues/1041) implements
the [batch contract](CANONICAL-COMMENTS-V1.md#project-batch-preview).
A response never needs to say the checkout name. The manifest already
names the files. A row such as `[2,[[7,8,""]]]` deletes byte 7 from the
third source, subject to both inventory checks. Length framing distinguishes
the pair `a` and `bc` from `ab` and `c`. The ordered manifest is part of
both hashes. The client cannot infer the selected paths from a response
alone. It also cannot recover a missing file from an edit.

A single shared limit of 64 edits and 4,096 inserted UTF-8 bytes keeps the
edit budget independent of file count. JSON framing and escaping still cost
bytes. Greedy choice can exhaust that budget even if a different combination
would have fit. The formatter refuses the entire change list in that case.
Use the per-file response for independent recovery. Neither preview writes
files or authorizes a transaction.

### What changes the cost?

[Issue #1042](https://github.com/wavect/semaprax/issues/1042) uses an
[independent consumer][reader] to reconstruct each changed file from
the original bytes. It checks ordered indices and scalar boundaries before
returning the reconstructed inventory. Malformed, stale, oversized and
partial responses have negative controls. The compiler supplies the
reference canonical bytes. The [measurement script][measure] formats
synthetic inputs with one extra space after `module` in one file or in
every file. Each command runs twice and input bytes are checked after
the previews.

Each pair below gives **cl100k_base / o200k_base** tokens in the complete
response. The [12 recorded observations][data] include byte counts and
SHA-256 digests. Both vocabularies were checked against pinned fingerprints
with tiktoken 0.12.0. All 12 batches reconstructed the reference files,
and all six pairs of batch responses matched byte for byte across roots.

| Sources | Changed | Per-file, short root | Per-file, long root | Batch, either root | Batch bytes |
| ---: | ---: | ---: | ---: | ---: | ---: |
| 2 | 1 | 163 / 166 | 175 / 178 | 115 / 116 | 257 |
| 2 | 2 | 281 / 286 | 305 / 310 | 125 / 126 | 272 |
| 8 | 1 | 163 / 166 | 175 / 178 | 119 / 118 | 257 |
| 8 | 8 | 1,016 / 1,036 | 1,112 / 1,132 | 181 / 180 | 362 |
| 16 | 1 | 163 / 166 | 175 / 178 | 128 / 128 | 258 |
| 16 | 16 | 2,003 / 2,041 | 2,195 / 2,233 | 256 / 256 | 489 |

The largest dense case saved **87.5%** of o200k response tokens at the
short root, and **88.5%** at the long root. One change among 16 sources
saved **22.9%** at the short root. Changing directories alone added 12
tokens per changed file to the legacy reply under each vocabulary.
The sparse batches have nearly constant byte length, yet their token
counts differ because the complete inventory hashes differ. Counting
bytes alone would miss this variation.

The two directories under the isolated Linux root `/tmp/opt-project`
are `p` and `worktrees/review-of-this-change/longer-checkout/demo`.
The initial reader expected the legacy path to stay relative. The trial
refused the first row. The [CLI normalizes Project paths][normalize]
to absolute paths, so the corrected reader requires the exact absolute
path under the chosen root. Neither response is rewritten for counting.
Only the root spelling changes within each pair. The baseline uses the
exact path-based edit response, including all digests. Both measurements
include the terminal LF. The client has the manifest and all sources before
making the request. Fetching them just to use a batch could cost more than
the preview saves. No model prompt, cached-input discount, paid request,
Claude tokenizer or editing success rate is represented. This is a formatter
trial, separate from semantic Project authentication or checker-binary
reproducibility.

## Which characters belong in an identifier?

In the [pinned scanner][scanner], the non-word branch tests for quoted
tokens and block comments, then classifies a leading byte of at least
0x80 as unknown. [Report 253][ident] gives examples involving Greek,
Cyrillic, mathematical and combining characters. The [Rust dialect
guide][dialect] explains how file selection changes typing and proof
obligations. A familiar dialect name can also create expectations at the
scanner boundary, before those later rules even apply.

SEMAPRAX's identifier alphabet remains `[A-Za-z_][A-Za-z0-9_]*`.
[Issue #1039](https://github.com/wavect/semaprax/issues/1039) adds the
code point and spelling advice to `SPX-P001` when applicable. It retains
the original message, byte interval and scalar column. A selected formatting
character prompts inspection instead of a guessed replacement. This matters
after an emoji where offset, scalar column and UTF-16 column can all differ.
A maintainer can choose a local name without changing external identity.
There is no silent normalization or promise of Unicode identifier support.

### A file can compile and still be difficult to review

Rattle's [file policy][policy] covers selected control and directional
characters even inside comments. The SEMAPRAX scanner retains comment
text, and escaped diagnostic fields cannot reveal every hidden character
in a file. [Issue #1043](https://github.com/wavect/semaprax/issues/1043)
adds [a bounded offline review](SOURCE-CONTROL-CHARACTERS.md) across the
whole input. It reports code points, categories and coordinates without
including filenames or snippets. A cursor binds each page to the exact
source. This costs a full bounded rescan for each page. A legitimate emoji
joiner can be flagged. No finding implies an automatic safe deletion.

### Where does a literal change meaning?

[Report 254][chars] describes a difference from Rust for raw tabs and
line feeds in single quotes. The [scanner][quoted] identifies a quoted
token. The [literal reader][read] extracts the character body and delegates
byte literals to a [byte decoder][byte] whose one-byte branch returns
the byte. The file policy allows layout tabs and LF. These are separate
decisions. A token can be well formed according to one rule without
satisfying another language's literal grammar.

[Issue #1040](https://github.com/wavect/semaprax/issues/1040) checks
SEMAPRAX's own one-scalar rule. The [harness][scalars] compares raw and
escaped NUL, tab, LF, CR, a combining acute accent, U+1F600 and U+10FFFF.
A standalone combining accent is one scalar. An ASCII letter followed by
that accent is two, even if they look like one glyph. The source generator
uses the numeric value to choose an expected result and the graph reader
checks the literal payload independently. Each backend receives the
original file before formatting.

The [execution record][scalar-data] reports 42 successful checks over
14 source files and three engines on Linux. All seven pairs yielded
identical canonical bytes, graph bytes, native executable hashes and
Wasm hashes. Both comments survived formatting. Each engine rejected
an intentionally wrong expected value on the NUL program. Both `check`
and the read-only formatter rejected eight malformed spellings with
`SPX-P007` (invalid escape or scalar) or `SPX-P008` (wrong scalar count).
This is a finite test of SEMAPRAX characters. It does not extend to Rust
byte literals or every possible sequence of Unicode scalars.

## What these results can establish

The [streaming UTF-8 discussion][utf] asks whether a verification strategy
changes machine code and execution costs on a particular workload. Source
review, token counts, executable identity and runtime speed need separate
measurements. The character review reads up to 4 MiB and retains decoded
text. It is unsuitable as evidence for constant-space streaming. A pair
of matching programs is useful regression evidence. A proof covering the
compiler and its modeled environment would be a stronger result. That
remains a gap in the [earlier assurance comparison](RATTLE-SECOND-REVIEW.md).

## Verification and replay

The [initial Linux job][compiler-run] at `36e4a4208` passed 39 selected
Rust tests, five independent Python replay tests, both earlier six-case
formatter checks and the separate character execution step. The overall
job failed at the path assertion described above. The [source review
job][controls-run] at `85e79052d` passed four tests. The
[benchmark rerun][batch-run] at `363ac4bde` passed the corrected benchmark and all five Python checks.
The [replay guide][guide] identifies the inputs and commands.

The offline measurements ran in separate Linux process groups with a
1,400 MiB memory limit and no swap or network. Toolchain provisioning
and compilation were separate. Both compiler binaries are identified
by their own digest in the results. The embedded commit field was null,
so the checkout comes from the workflow. No full gate ran. These are
branch observations, with no change to release or completion status.

[normalize]: ../src/cli/project.rs
[scalar-data]: ../benchmarks/cross-language-v1/repair_context/scalar-spellings.json
[compiler-run]: https://github.com/wavect/semaprax/actions/runs/50540100877
[controls-run]: https://github.com/wavect/semaprax/actions/runs/50540337678
[batch-run]: https://github.com/wavect/semaprax/actions/runs/50541267583
[guide]: ../benchmarks/cross-language-v1/repair_context/README.md

[up]: https://github.com/anthropics/rattle/tree/3237c1496bb7566637d2bacf51c67d8c984d4e56
[hand]: https://github.com/anthropics/rattle/issues/181
[proposal]: https://github.com/anthropics/rattle/pull/252
[ident]: https://github.com/anthropics/rattle/issues/253
[chars]: https://github.com/anthropics/rattle/issues/254
[utf]: https://github.com/anthropics/rattle/issues/113
[data]: ../benchmarks/cross-language-v1/repair_context/batch-cost.json
[reader]: ../benchmarks/cross-language-v1/repair_context/batch_replay.py
[measure]: ../benchmarks/cross-language-v1/repair_context/batch_cost.py
[scalars]: ../benchmarks/cross-language-v1/repair_context/scalar_spellings.py
[steps]: https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/rattle/bootstrap/steps.sh#L53-L61
[scanner]: https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/rattle/compiler/syntax/src/scan.rt#L30-L47
[quoted]: https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/rattle/compiler/syntax/src/scan.rt#L187-L207
[policy]: https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/rattle/compiler/syntax/specs/Characters.antt#L19-L33
[read]: https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/rattle/compiler/syntax/src/literal.rt#L52-L69
[byte]: https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/rattle/compiler/syntax/src/literal.rt#L193-L205
[dialect]: https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/rattle/tests/dialect/README.md#L1-L14
