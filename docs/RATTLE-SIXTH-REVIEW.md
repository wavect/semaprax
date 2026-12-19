# Sixth Rattle review, 19 December 2026

Status: branch experiment record. Results apply only to the cases described here.

Audience: contributors, tool authors and reviewers.

**When the first 32 diagnostics describe one mistake, how does an agent
find the 33rd?** Our test case has 32 functions with the wrong return
type and a final reference to an unknown value. The ordinary SEMAPRAX
JSON stream gives a correct, complete answer in 6,506 bytes. The last
record is the only one with code `SPX-T202`. Reading a prefix alone
conceals it. This pass tests whether an agent can discover and retrieve
that error without losing its position or mistaking a filtered result
for a clean check.

[Rattle main][up] still contained the initial release at `3237c149`.
We screened the titles of 139 open issues and 111 open PRs, then read
selected reports, proposals and relevant pinned source. The open PRs
below describe possible changes. We did not run Rattle or reproduce
contributors' speedups. The [earlier reviews](RATTLE-OPT-V1.md) cover
the language design, proof architecture, backend parity, repair context,
contract changes, source projections and Unicode.

## Preserve evidence before choosing what to show

In [AnTT issue #161][161], two request predicates differ in whether
they consider the field `hard`. A counterexample depends on that field,
yet derived Boolean expressions take enough slots that the report omits
it. A client seeing only a count of hidden values cannot determine which
variable distinguishes the predicates.

Two proposals address different parts of the failure.

* [PR #201][201] promotes variables and record fields ahead of derived
  terms. This can make the first visible values more useful. A fixed
  ranking still cannot guarantee that a decisive field fits.
* [PR #189][189] moves the twelve-value display decision downstream,
  retaining the values the tactic supplies. The pinned tactic has
  [another limit of 24][rows]. Its [collection loop][shown] counts
  excess values without handing them all to the caller. A lossless
  renderer cannot reconstruct evidence already discarded upstream.

SEMAPRAX's parser can stop at one error. HIR can report multiple errors.
The guarantee here starts at what those producers actually emit. [#1044][1044]
introduces a [paged view](DIAGNOSTIC-WRITER-V1.md#single-source-check-pages)
of that ordered result. It does not enumerate proof witnesses or discover
new parser errors. It publishes global counts with every page, preserves
duplicate occurrences and indexes selected rows by their original ordinal.
The error at ordinal 32 remains at 32 when it is the only match. A filter
with zero matches still returns exit 1 if another code rejected the source.

```sh
semaprax check many.spx --diagnostics 4
semaprax check many.spx --diagnostics 4 --code SPX-T202
```

The first command reports both codes before the late row is visible.
The second retrieves the unknown value and its location. For an agent
that already knows the code, only the second command is needed. A consumer
requiring every row can follow `next` with the same filter. An oversized
individual row fails explicitly so the caller can request ordinary JSON.

## What makes a continuation valid?

[PR #255][255] raises a question about deduplicating unsuccessful
extensionality attempts during proof search. The [pinned code][asked]
includes an epoch in the key alongside lemma and term identifiers. The
author reports that search stage or case splits can change which premises
are available. We did not independently verify the proof-search example.
The transferable question is which changes can invalidate a previous
decision.

* The [SEMAPRAX proof cache](MODULAR-PROOF-TASK-CACHE-V1.md#storage-and-replay)
  already admits successful tasks only and replays against translated
  scripts, dependency identity, tool pin, scope and process limits. A
  stale entry requires fresh checking. This review leaves that logic alone.
* A diagnostic position depends on source bytes, literal path, selection,
  revision and the full emitted report. Even a same-length comment edit
  with identical diagnostics invalidates a cursor. Changing only page
  size is safe. [Tests][integration] also copy the source to another path,
  change the selected code and try a position at end of stream.
* Each call recomputes analysis. No cached failure, edit capability or
  persistent snapshot crosses the process boundary. Repeated pages pay
  for repeated compiler work. The response cap bounds bytes sent and
  leaves parsing, analysis and retained diagnostics outside that bound.

## How much context does each question need?

[#1046][1046] compares six fixed inputs at limits 4 and 64. The
[reader][reader] derives the binding from the unfiltered JSON stream and
exact source, decodes the string table, reconstructs the six legacy
fields and checks order, multiplicity, selection, counts, status and
revision. It checks every continuation, including multiple pages of the
repeated error. The controls reject wrong types, duplicate keys, missing
or repeated rows, reorderings, bad indexes, stale input and broken framing.

[PR #219][219] describes checking ordered readbacks during a replay
optimization. That distinction matters here. Matching a final count
would miss a swapped pair of spans. [PR #208][208] also illustrates how
floating point scoring can misclassify a threshold. Our [law cost
comparison][law] already uses integer cross-products. This trial reports
raw integer counts so readers can choose their own limits.

The [Linux trial][run] used two pinned vocabularies. Each response
includes its framing and final LF and is tokenized separately. For the
33-error source the results were as follows.

| Read | Calls | Bytes | cl100k | o200k |
| --- | ---: | ---: | ---: | ---: |
| Ordinary JSON, all 33 | 1 | 6,506 | 1,894 | 1,894 |
| First four only | 1 | 646 | 244 | 245 |
| Known late code | 1 | 330 | 134 | 136 |
| Discover then select | 2 | 976 | 378 | 381 |
| All 33, limit 4 | 9 | 5,620 | 2,104 | 2,113 |
| All 33, limit 64 | 1 | 3,621 | 1,277 | 1,278 |

**Choose the read based on the task.** If the caller knows the late
code, selection saved about 93% of response tokens on this fixture.
Discovering the code first still saved about 80%. These two reads
deliver a subset. For an equivalent complete result, one larger page
saved about 33% on both tokenizers. Nine small pages used fewer bytes
than ordinary JSON but cost about 12% more o200k tokens. Repeating
counts, digests and tables consumed the saving.

Small responses change the recommendation. In the table below each
cell counts o200k tokens for a complete read.

| Source | Ordinary JSON | Limit 4 | Limit 64 |
| --- | ---: | ---: | ---: |
| Verified | 56 | 128 | 128 |
| Two errors | 109 | 170 | 170 |
| Nine errors | 508 | 631 | 422 |
| 33 errors | 1,894 | 2,113 | 1,278 |
| Empty input | 66 | 138 | 138 |
| Unicode parse error | 83 | 155 | 155 |

Keep ordinary JSON for expected success and sparse errors. A caller
that needs every row should favor a large limit for dense reports.
Use a small limit for discovery when the caller can stop early.
The fixtures have repeated codes, one short path and related errors.
Unique explanations, path lengths and error mix can move the crossover.
[Raw counts][counts] include source hashes, executable identity and
vocabulary fingerprints. The compiler supplied no commit in its version
response, so the Actions run identifies the tested checkout. The
[reproduction guide][guide] explains the accounting. No request prompts,
latency, paid model runs or accepted repairs enter these figures.

## Separate terminal display from file identity

[Issue #64][64] requests machine-readable diagnostics and [PR #108][108]
proposes a structured response for a single build. [PR #241][241]
identifies control characters that can reach a terminal through a project
name. We reproduced a related SEMAPRAX problem by successfully checking a
source whose filename contained a line feed. One success record occupied
two terminal lines, even though shared diagnostic formatting already
escaped controls.

[#1045][1045] extends the [single-field renderer](HUMAN-DIAGNOSTICS-V1.md#check-and-build-status-fields)
to direct check and build fields. The tests compare the real JSON path,
the escaped human line, the separately emitted usage hint and the Wasm
artifact on disk. No generated program needs to run. The Project build
label is tested at its renderer.

[Issue #150][150] and [PR #210][210] concern an independent question of
which files a compiler may replace. Escaping displayed paths cannot
protect an aliased output. The [single-source native route][native]
already reserves a fresh file and rechecks parent and file identities
before publishing. This pass changes display only and makes no wider
guarantee about other artifact writers.

## Establish that the intended checks ran

The [Rattle shell test][wait] backgrounds cases and uses one bare wait.
[PR #171][171] describes how the expected text in a log can coexist with
an unexpected exit code. SEMAPRAX's focused job had a different way to
lose coverage. A renamed test can stop matching a Cargo substring while
other matching tests keep the command successful.

[#1047][1047] retains serial Cargo execution, preserves command failure
through the logging pipeline and checks the [explicit inventory][inventory]
against complete per-target results. The [verifier][verifier] requires
one successful occurrence of every name, the announced count and a
matching successful summary. It fails on new unmatched names as well.
Update the inventory deliberately when adding or renaming selected tests.
The parser targets uncolored serial libtest output with the pinned Rust
toolchain. A format change should produce a visible failure.

The [focused Linux run][run] at `9410b6289` confirmed all 45 named
Rust tests across four targets. Ten Python tests passed, including the
replay and workflow controls. The run also checked six formatter
responses and six edit lists. Token counting ran with a 1,400 MiB
memory cap, swap disabled and an isolated network after provisioning.
The final branch restores manual dispatch and retains offline byte
replay. The full quality gate, other hosts and broad release validation
remain untested in this pass.

[run]: https://github.com/wavect/semaprax/actions/runs/50543205513
[counts]: ../benchmarks/cross-language-v1/repair_context/diagnostic-cost.json
[guide]: ../benchmarks/cross-language-v1/repair_context/README.md#diagnostic-retrieval

[up]: https://github.com/anthropics/rattle/tree/3237c1496bb7566637d2bacf51c67d8c984d4e56
[rows]: https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/antt/crates/antt-tactics/src/grind/shown.rs#L21-L30
[shown]: https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/antt/crates/antt-tactics/src/grind/shown.rs#L229-L245
[asked]: https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/antt/crates/antt-tactics/src/grind/asked.rs#L141-L169
[wait]: https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/rattle/compiler/proving/proof-terms/tests/unsupported/check.sh#L14-L18
[integration]: ../tests/projections/diagnostic_pages.rs
[reader]: ../benchmarks/cross-language-v1/repair_context/diagnostic_cost.py
[law]: ../benchmarks/cross-language-v1/repair_context/law_cost.py
[native]: ../src/cli/build.rs
[inventory]: ../scripts/opt-formatter-tests.txt
[verifier]: ../scripts/verify_opt_checks.py
[64]: https://github.com/anthropics/rattle/issues/64
[150]: https://github.com/anthropics/rattle/issues/150
[161]: https://github.com/anthropics/rattle/issues/161
[108]: https://github.com/anthropics/rattle/pull/108
[171]: https://github.com/anthropics/rattle/pull/171
[189]: https://github.com/anthropics/rattle/pull/189
[201]: https://github.com/anthropics/rattle/pull/201
[208]: https://github.com/anthropics/rattle/pull/208
[210]: https://github.com/anthropics/rattle/pull/210
[219]: https://github.com/anthropics/rattle/pull/219
[241]: https://github.com/anthropics/rattle/pull/241
[255]: https://github.com/anthropics/rattle/pull/255
[1044]: https://github.com/wavect/semaprax/issues/1044
[1045]: https://github.com/wavect/semaprax/issues/1045
[1046]: https://github.com/wavect/semaprax/issues/1046
[1047]: https://github.com/wavect/semaprax/issues/1047
