# Thera VI · Repair a batch without resending the program

Status: Comparative review.

Audience: compiler and agent tooling contributors.

The [fifth comparison](THERA-REPAIRS-REVIEW.md) charged both tools for
a second copy of every program. An editor can keep the files. This
study asks how much the agent must send to accept a correction and
which properties the compiler checks before the agent sees it.
The reference is [Thera f2e29db](https://github.com/thera-lang/thera/blob/f2e29dbdab3b78ab5cda3c99d4e4434d8cf5b592/README.md). The earlier
[execution](THERA-REVIEW.md), [authoring](THERA-INTEGRATED-REVIEW.md),
[workflow](THERA-WORKFLOW-REVIEW.md) and [diagnostic](THERA-FEEDBACK-REVIEW.md)
studies cover different questions.

## Six misspelled helper calls and one recheck

The session cut the measured exchange from **613 to 407** o200k_base
tokens on the original six programs and from **616 to 413** with
edited call arguments. That saves about a third of SEMAPRAX's
previous cost. With the initial programs counted once and all six
Thera corrections free, the margin is only 10–16 tokens.

Each pair below lists the original and edited corpus. The unit is
one entire six-program exchange. The archived driver counts both
commands and replies, including line endings, and encodes each
message separately using cached tiktoken vocabularies.

| Initial sources | Workflow | o200k_base | cl100k_base | Bytes |
| --- | --- | ---: | ---: | ---: |
| Sent twice | SEMAPRAX one-shot proposal and recheck | 613 / 616 | 608 / 611 | 1462 |
| Sent twice | Thera two directory checks | 711 / 711 | 709 / 709 | 2105 |
| Sent once | SEMAPRAX session and explicit acceptance | 407 / 413 | 403 / 409 | 915 |
| Sent once | Thera, free edits | 423 / 423 | 421 / 421 | 1239 |
| Preloaded | SEMAPRAX session and explicit acceptance | 159 / 165 | 157 / 163 | 327 |
| Preloaded | SEMAPRAX one-shot proposal, free edits | 128 / 131 | 126 / 129 | 294 |
| Preloaded | Thera, free edits | 131 / 131 | 128 / 128 | 373 |
| Sent once | SEMAPRAX session plus audit turns | 710 / 719 | 705 / 714 | 1618 |

The preloaded controls remove raw source and framing from the model's
bill while still running the tools on complete inputs. The free-edit
rows omit the cost of choosing, communicating and applying replacements.
The session charges for the approval including its full digest even
when a local editor supplies the opening frame. These assumptions can
change which route is cheaper. When an editor already has
both versions locally, the one-shot proposal and recheck are cheaper
than sending a session approval. Thera ties that route on the edited
o200k_base case and uses one fewer cl100k_base token there.

No row measures model reasoning, shell integration, latency or network
traffic. Both Thera checks run on the same six paths. The harness
supplies the known corrections. The session returns six proposed edits
which the harness compares to that same oracle before accepting them.

## What the two tools retain

Thera's [analysis session](https://github.com/thera-lang/thera/blob/f2e29dbdab3b78ab5cda3c99d4e4434d8cf5b592/pkgs/cli/session.thera#L1-L78)
shares parsed files, derived surfaces and resolved libraries across
requests. [Overlay changes](https://github.com/thera-lang/thera/blob/f2e29dbdab3b78ab5cda3c99d4e4434d8cf5b592/pkgs/cli/session.thera#L99-L214)
can invalidate affected dependencies. This helps an editor answering
many questions about a module with a large import graph. The batch
driver creates a session per invocation. Keeping a directory between
CLI checks saves source traffic even when compiler caches are cold.

SEMAPRAX's [sketch session](EDITOR-SKETCH-V1.md#keep-a-batch-open)
holds independent drafts, a generation and one optional proposed
correction. It shares the one-shot proposal algorithm, including the
full SHA-256 digest and unambiguous local-call constraint. An opening
response never changes the batch. Acceptance requires the digest
and current generation. A manual edit addresses one byte interval
in a specific generation. Both operations check every member before
replacing the private state. This is affordable for the admitted
16 members and 64 KiB of input. There is no incremental dependency
cache or publication authority. Use the existing project tools for
imports, persistent workspaces and commits.

The [driver](../benchmarks/cross-language-v1/thera/sessions.py) reads
each reply before sending the next request. It reconstructs the
corrected bytes independently, retries a spent approval, makes the
sixth member invalid and reads the accepted generation back. This
distinguishes a checked repair from a process that merely prints
success. Charging these audit turns changes the result as shown above.

## What to suggest while a call is incomplete

Thera's [signature help](https://github.com/thera-lang/thera/blob/f2e29dbdab3b78ab5cda3c99d4e4434d8cf5b592/pkgs/cli/lsp/signature_help.thera#L1-L63)
uses parser recovery, snaps whitespace to the preceding token and
clamps excess arguments for display. It can identify methods on a
resolved receiver. Its [completion tests](https://github.com/thera-lang/thera/blob/f2e29dbdab3b78ab5cda3c99d4e4434d8cf5b592/pkgs/cli/lsp/completion_test.thera#L114-L145)
also cover type receivers and bare names. Showing a plausible label
during a syntax error is useful even if the buffer cannot yet compile.

For SEMAPRAX we chose a stronger condition for returning an **edit**.
[Argument completion](EDITOR-COMPLETE-V1.md) inserts a temporary marker
and up to four right parentheses in memory to locate a direct call.
The marker only locates a slot. The compiler constructs each real
candidate from the original bytes and checks the full buffer. It
requires the intended caller, callee and argument interval, plus
the exact variant owner and case for a selected constructor.
A same-named case on another type cannot satisfy this check.
Example values may violate a precondition at run time. A surplus
argument, an unrelated error, a method call or an unsupported type
can yield no answer. Thera's broader live signature display remains
useful in those situations.

## How to decide whether a warning is fixable

Thera's [unused variable check](https://github.com/thera-lang/thera/blob/f2e29dbdab3b78ab5cda3c99d4e4434d8cf5b592/pkgs/cli/checker/checker.thera#L1794-L1824)
uses a reverse walk of later occurrences. It intentionally tolerates
name matches from inner scopes. Its [fix command](https://github.com/thera-lang/thera/blob/f2e29dbdab3b78ab5cda3c99d4e4434d8cf5b592/pkgs/cli/main.thera#L447-L522)
collects edits by owning file before writing, deduplicates diagnostics
and confines changes to named targets. This avoids applying offsets
against a partially edited file. The command can return success when
it has no applicable changes. Repeating the original check matters.

In the [live unused-binding case](../benchmarks/cross-language-v1/thera/sessions.json)
both strict checks exited 1. Thera's `check --fix` reported
`no fixes available` and returned 0. Its strict recheck still exited 1.
SEMAPRAX proposed `_hint` for `hint`, checked the complete candidate
and left the source unchanged. The driver explicitly installed the
preview in scratch and the strict recheck passed. This result is for
a single unreferenced literal binding. It says nothing about other
Thera fix rules.

SEMAPRAX [plans and previews](LINT-V1.md#preview-a-checked-repair)
separate detection, review and application. The compiler compares
all surviving warnings at their shifted locations after a full
candidate check. For instance, deleting a standalone read can turn
the only reference to a variable into a new unused-binding warning.
That invalidates the plan. Comments, possible captures, non-isolated
statements and uncertain cases can require manual work. A preview
regenerates edits from the current file, so even a formatting-only
change invalidates an earlier digest. The command never writes the file.

## How to ask one API question

Thera [attaches comments by adjacency](https://github.com/thera-lang/thera/blob/f2e29dbdab3b78ab5cda3c99d4e4434d8cf5b592/pkgs/cli/docs.thera#L1-L28)
and distinguishes [symbol references from inline examples and links](https://github.com/thera-lang/thera/blob/f2e29dbdab3b78ab5cda3c99d4e4434d8cf5b592/pkgs/cli/docs.thera#L362-L430).
SEMAPRAX exposes [a bounded lookup](DOC-PROJECTION-V1.md#exact-lookup-and-checked-references)
for an explicit persistent ID, including an individual member and its
owner. A project lookup authenticates its ordinary inventory first.
Selecting a module limits where a question originates. Links can still
resolve into other authenticated modules. A literal `[spx:ID]` in an
attached description names a declaration. Examples, escaped markers
and ordinary Markdown labels have separate rules. This small scanner
does not implement all of CommonMark.

A broken link is useful output. Its report includes the source ID,
description line and UTF-8 byte column. Missing identity, inadequate
reply space or invalid source on a lookup yields no partial declaration.
A reference resembling a path never authorizes reading that path.

The live reference fixtures hold the comment constant while changing
its target. The Thera column reports actual `check --fatal-warnings`
behavior. Its [reference checker](https://github.com/thera-lang/thera/blob/f2e29dbdab3b78ab5cda3c99d4e4434d8cf5b592/pkgs/cli/doc_check.thera#L196-L229)
looks up visible names. SEMAPRAX returns the target name and ID.

| Change to the original `value` function | Thera `[value]` | SEMAPRAX `[spx:calc.value]` |
| --- | --- | --- |
| None | Pass | Resolves to `value` |
| Rename to `amount` and keep the ID | One warning | Resolves to `amount` |
| Remove the declaration | One warning | Unresolved |
| Rename to `amount` and add a new `value` with a different ID | Pass | Still resolves to `amount` |

Reusing a name can make a stale reference look valid. A persistent
ID helps only while the project preserves that identity across the
rename. Changing the ID intentionally breaks the link. Both compilers
ignored an unknown reference inside an inline code span in every case.

## Delivery and evidence

- [#1906](https://github.com/wavect/semaprax/issues/1906) Recover checked argument help at an incomplete call.
- [#1907](https://github.com/wavect/semaprax/issues/1907) Validate example insertions against the actual call target.
- [#1908](https://github.com/wavect/semaprax/issues/1908) Resolve variant completions in the expected argument type.
- [#1909](https://github.com/wavect/semaprax/issues/1909) Make completion suggestions replayable and bounded.
- [#1910](https://github.com/wavect/semaprax/issues/1910) Promote actionable lint warnings to a failing check on demand.
- [#1911](https://github.com/wavect/semaprax/issues/1911) Plan conservative lint fixes in original UTF-8 coordinates.
- [#1912](https://github.com/wavect/semaprax/issues/1912) Recheck lint repairs and reject collateral changes.
- [#1913](https://github.com/wavect/semaprax/issues/1913) Preview lint fixes against the exact source revision.
- [#1914](https://github.com/wavect/semaprax/issues/1914) Look up bounded API documentation by persistent ID.
- [#1915](https://github.com/wavect/semaprax/issues/1915) Resolve API documentation in authenticated projects.
- [#1916](https://github.com/wavect/semaprax/issues/1916) Check explicit documentation links across declarations.
- [#1917](https://github.com/wavect/semaprax/issues/1917) Locate broken API links in bounded machine reports.
- [#1918](https://github.com/wavect/semaprax/issues/1918) Hold a sketch batch across bounded editor requests.
- [#1919](https://github.com/wavect/semaprax/issues/1919) Require explicit acceptance before advancing a sketch revision.
- [#1920](https://github.com/wavect/semaprax/issues/1920) Apply generation-checked byte edits to resident sketches.
- [#1921](https://github.com/wavect/semaprax/issues/1921) Measure both sides of resident sketch repair exchanges.
- [#1922](https://github.com/wavect/semaprax/issues/1922) Pin and replay the interactive comparison and execution controls.
- [#1923](https://github.com/wavect/semaprax/issues/1923) Compare reference drift and rename stability in both documentation checkers.

See [reproduction instructions](../benchmarks/cross-language-v1/thera/SESSIONS.md),
[transcripts](../benchmarks/cross-language-v1/thera/sessions.json)
and the [execution archive](../benchmarks/cross-language-v1/thera/sixth.json).
The paired outcomes exercise six programs in two forms. Eight extra
evaluation-order controls have only SEMAPRAX observations. Interpreter,
native and Wasm agreement on these inputs supplies regression evidence.
It cannot prove correctness of the production machine code or establish
a general advantage in developer productivity, latency or token use.
