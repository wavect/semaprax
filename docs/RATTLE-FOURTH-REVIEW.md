# Fourth Rattle review, 19 December 2026

Status: branch experiment record. Results apply only to the cases described here.

Audience: contributors, tool authors and reviewers.

**A compact answer is useful only if it preserves what the next tool needs.**
In the previous trial, two whitespace changes could exhaust a 4 KiB
replacement budget. In this pass, one legal declaration could become two
query rows. A commented Project could pass documentation checks and fail a
query over the same files. We fixed those cases and checked a separate
question about how three engines select a variant.

The [Rattle source][up] still pointed at the initial release during this
review. We read the source, fresh issue reports and two proposed changes.
We reproduced the SEMAPRAX failures ourselves. We did not reproduce the
reports with a Rattle executable. The [first](RATTLE-OPT-V1.md),
[second](RATTLE-SECOND-REVIEW.md) and [third](RATTLE-THIRD-REVIEW.md)
reviews cover the earlier work on proof search, compiler trust, contracts,
agent feedback, build reproducibility and release evidence.

## When two printers disagree

AnTT has a [direct printer][print] and a [separate representation and
layout path][show]. The latter documents a byte agreement goal for the core
syntax. Its [writer setup][writer] distinguishes names from field labels.
This distinction matters even for the string `1`. A numeric field label
may be bare where a named parameter would be confused with a numeral.
[Report 247][digits] describes a change of meaning on readback. [Report
248][path] describes a qualified name under a shadowing binder becoming
unreadable. A snapshot of typical output would miss both cases.

SEMAPRAX's text, JSON and Markdown intentionally encode different information.
The useful comparison is between their common facts. Here are the three
independently observed failures and their checks.

| Issue | Reproduction before the fix | What the branch checks |
| --- | --- | --- |
| [#1034](https://github.com/wavect/semaprax/issues/1034) | A decoded LF inside `@id` split a row. The next line of the annotation was mistaken for a function header. A tab in a Project identity added a column. | Remove the complete generated annotation before selecting the header. Escape backslashes and control characters at the display boundary. Match decoded JSON identity, filters, signature and graph revision across a format round trip. |
| [#1035](https://github.com/wavect/semaprax/issues/1035) | A backtick inside a contract ended an inline span. An ID containing LF, three backticks and LF closed a signature fence. | Choose delimiters from the longest run in each value, preserve boundary backticks and retain exact signature content. Check member IDs, Project text and the ordinary effects example byte for byte. |
| [#1038](https://github.com/wavect/semaprax/issues/1038) | A canonical multi-file Project with comments failed with `SPX-V213`. Removing the comments made the same query succeed. | Recompute the Project source revision from retained canonical bytes and the parsed program, as Project documentation does. A comment-only edit changes the affected revision and leaves the other match intact. Invalid input yields no rows. |

For a file containing an escaped newline in a stable ID, an agent should
select by the decoded ID and read JSON. The tabular rendering is meant for
inspection. Markdown description lines remain authored prose. Consumers
still need to handle untrusted markup. See the [query contract](UNIFIED-CLI-V1.md#semaprax-query),
[Markdown rules](DOC-PROJECTION-V1.md#markdown-rendering) and the
[executable fixtures](../tests/projections/fmt_comments.rs).

## Recovering distant edits without sending intervening code

[Issue #1036](https://github.com/wavect/semaprax/issues/1036) takes the
failure in the [original six replies][old] as a regression case. We kept
the single-range schema stable. An opt-in request now compares complete
serialized rows for a single trimmed range and for positional pairs of
lines. It chooses the smaller admitted row. Inserting a newline can change
all later offsets, so the line candidate is unavailable for unequal line
counts. Equal counts with shifted blocks can also cost more than a single
range. No quadratic edit search or claim of global minimality is involved.

```sh
semaprax fmt demo.spx --check --edits
```

Read the [wire contract](CANONICAL-COMMENTS-V1.md#bounded-multi-edit-preview)
before applying any result. Reject missing edits or a stale digest, then
verify the complete reconstruction. Limits apply per file. A large Project
can still produce a large reply. A successful reconstruction proves nothing
about concurrent writes to the path.

Each token pair below gives **cl100k_base / o200k_base**. The first
column of counts covers canonical source. The other two cover the entire
JSON response, including the final LF. Bytes refer to the new response.
All six [captured replies][trace] matched the [counted bytes][counts].
The old response marked omitted cannot reconstruct the file.

| Helpers | Drift | Whole file | Single range | New response | Bytes |
| ---: | --- | ---: | ---: | ---: | ---: |
| 1 | Local | 59 / 58 | 144 / 145 | 154 / 155 | 395 |
| 1 | Distant | 59 / 58 | 212 / 213 | 162 / 163 | 403 |
| 16 | Local | 584 / 568 | 147 / 148 | 157 / 158 | 398 |
| 16 | Distant | 584 / 568 | 825 / 826 | 160 / 161 | 405 |
| 128 | Local | 4,504 / 4,376 | 156 / 157 | 166 / 167 | 398 |
| 128 | Distant | 4,504 / 4,376 | 160 / 161 omitted | 172 / 173 | 405 |

At 128 helpers the two edits delete one space at bytes 7–8 and replace
bytes 9090–9094 with `2`. The inserted content totals **one byte**.
The new reply saves 4,203 o200k tokens (96.0%) versus the complete file
and avoids the old omission. With 16 helpers it reduces the original
826-token response to 161 tokens. For a single local change, the new
metadata costs ten extra tokens in each sample under both vocabularies.
For a one-helper file even the least expensive preview exceeds the
canonical file. Keep the existing single-range option for local edits
and prefer the new option when changes are far apart on larger inputs.

These are six deterministic synthetic responses. They do not measure
the prompt, tool framing, user edits, retry rate, model accuracy, latency,
provider billing, or Claude's tokenizer. The comparison assumes the
client already holds the exact original bytes.

## Case identity, syntax and execution

A call to Rattle's [core discriminant function][core] reaches an abort
if the compiler leaves its body in place. The [main elaborator][walk]
recognizes a variant read and selects a specialized callee. The
[reference call path][calls] prepares operands and emits a call through
the ordinary callee lookup. [Report 250][stage] attributes a Linux
stage0 failure to the difference. These source observations motivate
an execution check. They alone cannot establish what every bootstrapped
binary does.

The parser reports on [valueless control flow][control] and [open-ended
ranges][range] concern optional operands. The [parser][parser] distinguishes
a missing operand using the next token and explicitly checks the following
operator at a range boundary. SEMAPRAX has different grammar. We tested the
analogous risk of a grouping change altering dispatch or the first selected
failure. The earlier [grammar review](RATTLE-SECOND-REVIEW.md) covers
expressions where grouping deliberately changes the answer.

[Issue #1037](https://github.com/wavect/semaprax/issues/1037) varies all
four tags, two orders that move every tag by two positions, and grouped
versus ungrouped expressions. The match arms keep a fixed order. The
[generator](../benchmarks/cross-language-v1/repair_context/variant_cases.py)
assigns expected outcomes before invoking any engine.

| Selected case | Independent expectation | Error this can reveal |
| --- | --- | --- |
| Empty | Nested match returns 17 | Executing a dead wildcard arm would fail a precondition. |
| Number | Payload 23 yields 48 | Reading the wrong slot or grouping the addition before multiplication changes the result. |
| Pair | Payloads 7 and 3 yield 73 | Reversing fields gives 37. |
| Stop | The left call fails its precondition | Reversing evaluation would select a postcondition failure on the right. |

Each case checks persistent IDs, owner, case order and indices in the graph,
then requires byte-identical graph output after formatting and identical
canonical source across redundant grouping. We executed the interpreter,
the generated native executable and Core Wasm through a restricted Node
host. Each engine also had to reject an intentionally wrong result of 18.
Removing a match arm produced `SPX-M101`.

Two observations changed the harness during verification.

- Node's default Wasm reservation exceeded the child address-space limit.
  [Inline bounds checks][node] allowed execution with the limit unchanged.
  We make no speed claim from that configuration.
- The aggregate backend uses [raw selector 9][selectors] for a precondition
  and 10 for a postcondition. The [browser runtime][runtime] translates
  them to contract codes 1 and 2. A scalar-only oracle initially expected
  raw 1. The corrected test requires exactly 9, native exit 70 with the
  failed requirement and interpreter contract status 1.

The [verified release replay][release] exercised all 48 outcomes on Linux
using v0.10.1. The [recorded digests][variants] identify the compiler,
host tools, canonical bytes, graphs and executable artifacts. A case index
depends on declaration order. The identity used for review survives the
reordering. These observations cover neither an external ABI guarantee
for index values nor Rattle's bootstrap chain.

## What to prioritize in future comparisons

| Dimension | Evidence to carry forward | Decision |
| --- | --- | --- |
| Proof coverage | Rattle specifies a [trust boundary][trust] for verified programs. SEMAPRAX has [one exact scalar payload replay](../proofs/shifted-wasm/README.md) and finite backend checks here. | Keep proof obligations, assumptions and executable observations distinct. General compiler refinement remains a gap. |
| Library reuse | [Proposal 251][laws] pairs list operations with reusable laws, examples and discovery guidance. | Measure how often an author can reuse a checked law across modules. Count the cost of finding, instantiating and replaying it. Counting helper functions alone misses that work. |
| Performance and RAM | The [current interpreter][static] checks layout capacity, evaluates a constant, encodes it and fills memory. [Proposal 249][packed] specializes packed byte arrays under representation checks. | Separate cold initialization, steady execution, peak memory and output equality. The proposed speedup is workload-specific and has no measured SEMAPRAX counterpart here. |
| Agent cost | Query and documentation must preserve identity. Formatter replacement text can be tiny even when the response is expensive. | Prefer an already available canonical file on small inputs. Measure retries, refusals and reconstruction on representative edits before changing the default. |
| Release maturity | A source check, a published compiler run and a branch build identify different artifacts. | Keep each executable digest with its result. Require matched tasks, tool versions, host limits and assurance levels for any ranking. |

## Focused replay

From `benchmarks/cross-language-v1/repair_context`, supply an absolute
compiler path. The tokenizer run needs locally cached `cl100k_base` and
`o200k_base` assets with the pinned vocabulary fingerprints. The variant
check requires Clang and Node with support for inline Wasm bounds checks.

```sh
python3 -m unittest test_edits_cost
python3 formatter_cost.py --semaprax "$SPX" --verify-bytes
python3 edits_cost.py --semaprax "$SPX"
python3 variant_cases.py --semaprax "$SPX"
```

The [branch run][branch] at `60aa4a710` passed 35 focused Rust tests and
two Python reconstruction tests. It matched the six original responses,
reconstructed all six new responses twice with repeatable bytes and
counted them offline with tiktoken 0.12.0. We checked the recorded
response hashes against the captured lines. The [branch variant run][current]
also passed 48 outcomes. Comparing the release and branch records by
input, all 16 canonical sources, graphs, native binaries and Wasm modules
matched byte for byte. The branch compiler reported a null commit field.
The workflow checkout and executable digest identify that observation.

The token comparison and variant runs used Linux process groups capped
at 1,400 MiB with swap and networking disabled during measurement.
Provisioning and the single-job Rust build were separate. We did not run
the full quality gate. Later edits to reports and manual workflow triggers
are outside this tested commit. There is no general speed, correctness or
cost ranking against Rattle.

[branch]: https://github.com/wavect/semaprax/actions/runs/50538245007
[current]: ../benchmarks/cross-language-v1/repair_context/variant-branch-linux.json
[trace]: ../benchmarks/cross-language-v1/repair_context/edits-trace.jsonl
[counts]: ../benchmarks/cross-language-v1/repair_context/edits-cost.json

[up]: https://github.com/anthropics/rattle/tree/3237c1496bb7566637d2bacf51c67d8c984d4e56
[print]: https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/antt/crates/antt-text/src/print.rs#L648-L657
[show]: https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/antt/crates/antt-text/src/show.rs#L1-L14
[writer]: https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/antt/crates/antt-text/src/show.rs#L4154-L4164
[core]: https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/rattle/library/core/src/mem/discriminant.rt#L15-L20
[walk]: https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/rattle/compiler/elaborate/src/walk/variants.rt#L22-L36
[calls]: https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/rattle/reference/src/Elaboration/Calls.antt#L89-L102
[parser]: https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/rattle/compiler/syntax/src/parser/expressions.rt#L140-L168
[static]: https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/rattle/compiler/interpreter/src/machine/statics.rt#L137-L147
[digits]: https://github.com/anthropics/rattle/issues/247
[path]: https://github.com/anthropics/rattle/issues/248
[control]: https://github.com/anthropics/rattle/issues/245
[range]: https://github.com/anthropics/rattle/issues/246
[stage]: https://github.com/anthropics/rattle/issues/250
[laws]: https://github.com/anthropics/rattle/pull/251
[packed]: https://github.com/anthropics/rattle/pull/249
[old]: ../benchmarks/cross-language-v1/repair_context/formatter-cost.json
[variants]: ../benchmarks/cross-language-v1/repair_context/variant-linux.json
[node]: https://nodejs.org/api/cli.html#--disable-wasm-trap-handler
[selectors]: ../src/wasm/aggregate.rs
[runtime]: ../src/wasm/browser_runtime.js
[release]: https://github.com/wavect/semaprax/actions/runs/50538008723
[trust]: https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/rattle/docs/THREAT_MODEL.md
