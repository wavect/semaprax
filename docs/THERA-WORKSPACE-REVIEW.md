# Thera VIII · What can an editor safely reuse?

Status: Comparative review.

Audience: compiler and agent tooling contributors.

[The previous study](THERA-INCREMENTAL-REVIEW.md) checked joint edits in
a new compiler process. Here the editor keeps a project open, changes one
source, breaks an API and tries to continue. Independently, both real language
servers get the same sequence of requests for a broken and repaired program.

## When a result ID is enough

[Thera's diagnostic cache](https://github.com/thera-lang/thera/blob/f2e29dbdab3b78ab5cda3c99d4e4434d8cf5b592/pkgs/cli/lsp/analysis.thera#L322-L372)
stores the exact rendered report. It returns `unchanged` only when the
rendered items still match and the client presents the corresponding ID.
The [server's flush](https://github.com/thera-lang/thera/blob/f2e29dbdab3b78ab5cda3c99d4e4434d8cf5b592/pkgs/cli/lsp/server.thera#L779-L817) distinguishes
a body edit from an API change. Its workspace stream can update closed files
even when an editor responds to refresh by pulling only open documents.
[Issue 120](https://github.com/thera-lang/thera/issues/120) is a useful
reason to test the workspace request independently of a document pull.

[SEMAPRAX pull diagnostics](../scripts/editor_lsp/README.md#pull-diagnostics)
reuse the checked publication already held for a synchronized buffer.
A short ID refers to one accepted document and, for configured groups, a
specific vector of member generations. Even a provider edit that leaves
a consumer clean changes that consumer's ID. This can send an extra full
answer. It prevents an old ID from masking dependency changes or a close
and reopen with the same editor version.

The [LSP 3.17 protocol](https://microsoft.github.io/language-server-protocol/specifications/lsp/3.17/specification/#textDocument_pullDiagnostics)
allows partial progress. The adapter preflights every packet and finishes
each workspace request. It can retract a previous URI without opening it.
It leaves discovery to the client and disk access to the explicit Project
loader. Thera's held-open workspace stream and automatic discovery cover
a broader editor workflow. SEMAPRAX clients must pull again after a refresh.

We opened a program with one undefined name, pulled twice, repaired it
and pulled twice again. The control requests full reports each time.
The replay supplies the previous result ID. Counts cover four request
and response pairs with framing, excluding initialization and edit messages.
Each frame was tokenized independently.

| LSP profile | Full bytes | Reuse bytes | Full o200k_base | Reuse o200k_base | Reuse cl100k_base |
| --- | ---: | ---: | ---: | ---: | ---: |
| Thera | 1,228 | 1,141 | 374 | 350 | 344 |
| SEMAPRAX default | 1,544 | 1,295 | 510 | 416 | 410 |
| SEMAPRAX compact | 1,206 | 1,126 | 370 | 346 | 340 |

The first run exposed a 66-token gap. The default supplies a compiler
code, producer, source digest, version, byte span and help field. Code
actions depend on the exact diagnostic. For read-only pulls, the optional
`compact` profile sends the entire message, severity and range without
those fields. It is incompatible with versioned document edits.
[Tests](../scripts/editor_lsp/test_pull.py) compare the projected fields
and cover blocked buffers, retractions, group refresh and recovery.
The four-token margin over Thera is small. Thera includes a producer,
the filenames differ, and compact mode takes a client initialization
option. This measurement cannot predict a whole editor session.

## What survives a rejected API change

[Thera's session](https://github.com/thera-lang/thera/blob/f2e29dbdab3b78ab5cda3c99d4e4434d8cf5b592/pkgs/cli/session.thera#L97-L151) tracks changed
inputs and public surfaces. The hard case is a dependency absent from the
current edit. [Issue 121](https://github.com/thera-lang/thera/issues/121)
illustrates why a client cannot treat an open provider as the only input.

In the [new project session](PROJECT-OVERLAY-V1.md#keep-a-project-open)
a frame names the authenticated base and last accepted project. The compiler
stages edits on a private frontend cache and checks the project again before
releasing a response. There is one accepted state. A failed candidate cannot
become the starting point for the next command. Closing a buffer restores
its original disk content and retains the other edits.

The [calculator project](../examples/calculator-project/semaprax.toml)
has a provider and two consumers. The seven requests submit the unchanged
provider, edit its body, repeat it, break the imported ID, try a stale
revision, recheck the accepted edit and restore the original. Each valid
candidate and the broken import agreed with an independent cold check.
The stale request failed before candidate admission.

| Recorded work | Fresh overlays | Resident session |
| --- | ---: | ---: |
| Successful states | 5 | 5 |
| Seed builds | 5 | 1 |
| Modules parsed | 18 | 5 |
| Modules resolved | 18 | 5 |
| Monomorphic functions resolved | 98 | 21 |
| Additional cold module parses on successful states | 15 | 15 |
| All seven exchanges in bytes | 15,625 | 14,184 |
| All seven exchanges in o200k_base tokens | 4,864 | 4,619 |

The 72% reduction in module parses counts reported seeds and accepted
candidate builds. It excludes disk authentication, unsuccessful requests
without complete work counters and the separate cold comparison. Full
verification and link checks still run. Traffic fell by 5% with detailed
cold reports enabled. Neither ratio measures elapsed time.

## Finding the callers the editor cannot see

[Thera's reference query](https://github.com/thera-lang/thera/blob/f2e29dbdab3b78ab5cda3c99d4e4434d8cf5b592/pkgs/cli/lsp/analysis.thera#L645-L674)
resolves a symbol at the cursor. It [indexes dependency edges](https://github.com/thera-lang/thera/blob/f2e29dbdab3b78ab5cda3c99d4e4434d8cf5b592/pkgs/cli/lsp/analysis.thera#L592-L617)
before filtering the scan to the target's reverse dependencies. This matters
when a consumer has never been opened. [Its regression tests](https://github.com/thera-lang/thera/blob/f2e29dbdab3b78ab5cda3c99d4e4434d8cf5b592/pkgs/cli/lsp/analysis_test.thera#L131-L161)
also use a distinct same-spelled declaration.

The pinned server found two closed callers plus the open declaration.
Excluding declarations returned exactly those two calls. An unrelated
function of the same name was absent from both answers.

[SEMAPRAX project references](PROJECT-REFERENCES-V1.md) start with explicit
manifest authority and accept either a persistent identity or an exact
UTF-8 position. Both queries for `calculator.add` returned the same eight
sites, including quoted ID literals and import aliases. The driver
recomputes the domain-separated source digest and slices each original
token. Changing the provider body invalidated the previous cursor with
`SPX-G533`. The authenticated query covers explicit monomorphic functions
and direct calls, including contracts. It refuses unsupported inventories.

| SEMAPRAX request and response | Bytes | o200k_base |
| --- | ---: | ---: |
| One query by ID | 1,985 | 747 |
| One query by position | 1,986 | 751 |
| All four pages with an 850-byte response cap | 3,573 | 1,415 |

Use a single query when the result fits. Pagination bounds each response
but repeats the identity envelope and cursor. The Thera fixture measures
editor scope, so comparing its raw location count with these richer
project records would be misleading.

A CLI user can also search for an operation name as data. Regression
tests exercise `--name` and `--id` before and after the path for all six
operation names, including `references` and `symbol`.

## Completion, evidence and limits

[Thera's signature handler](https://github.com/thera-lang/thera/blob/f2e29dbdab3b78ab5cda3c99d4e4434d8cf5b592/pkgs/cli/lsp/server.thera#L673-L681)
uses cursor analysis. SEMAPRAX's new [standalone completion](EDITOR-COMPLETION-LSP.md)
shares one checked response between signature help and completion at the
same cursor. It omits implicit `self` from argument slots and validates
the proposed source digest before offering a plain insertion. The
[real editor tests](../scripts/editor_lsp/test_completion_live.py) include
UTF-8, UTF-16, CRLF and non-BMP text. Unsupported syntax or a blocked
change can leave the editor without a suggestion.

[Replay instructions](../benchmarks/cross-language-v1/thera/WORKSPACE.md)
cover the two [workspace runs](../benchmarks/cross-language-v1/thera/workspace.json)
and the [execution corpus](../benchmarks/cross-language-v1/thera/eighth.json).
The corpus exercises 12 paired programs and eight SEMAPRAX controls.
Matching observations on these inputs establish neither general language
superiority nor production machine-code correctness.

## OPT issues

- [#1944](https://github.com/wavect/semaprax/issues/1944) Keep one authenticated project open across editor checks
- [#1945](https://github.com/wavect/semaprax/issues/1945) Stage incremental project work on a private cache
- [#1946](https://github.com/wavect/semaprax/issues/1946) Edit or close resident project buffers by revision
- [#1947](https://github.com/wavect/semaprax/issues/1947) Explain work between accepted project revisions
- [#1948](https://github.com/wavect/semaprax/issues/1948) Test resident project recovery and disk drift over live pipes
- [#1949](https://github.com/wavect/semaprax/issues/1949) Use checked completion in a live editor buffer
- [#1950](https://github.com/wavect/semaprax/issues/1950) Show checked receiver signatures through signatureHelp
- [#1951](https://github.com/wavect/semaprax/issues/1951) Offer checked LSP edits for missing arguments and variant suffixes
- [#1952](https://github.com/wavect/semaprax/issues/1952) Verify real method assistance over both editor encodings
- [#1953](https://github.com/wavect/semaprax/issues/1953) Locate project declarations and imports by persistent identity
- [#1954](https://github.com/wavect/semaprax/issues/1954) Find direct project calls and contract sites across files
- [#1955](https://github.com/wavect/semaprax/issues/1955) Select project references at an exact source byte
- [#1956](https://github.com/wavect/semaprax/issues/1956) Page project references without admitting stale cursors
- [#1957](https://github.com/wavect/semaprax/issues/1957) Negotiate document pull diagnostics with exact result IDs
- [#1958](https://github.com/wavect/semaprax/issues/1958) Reconcile workspace diagnostic snapshots without URI reads
- [#1959](https://github.com/wavect/semaprax/issues/1959) Deliver bounded diagnostic progress without partial failures
- [#1960](https://github.com/wavect/semaprax/issues/1960) Invalidate dependent editor reports when a provider changes
- [#1961](https://github.com/wavect/semaprax/issues/1961) Exercise diagnostic pulls over live UTF-8 and UTF-16 streams
- [#1962](https://github.com/wavect/semaprax/issues/1962) Measure repeated pull traffic against pinned Thera
- [#1963](https://github.com/wavect/semaprax/issues/1963) Measure incremental project edits against fresh and cold checks
- [#1964](https://github.com/wavect/semaprax/issues/1964) Audit cross-file navigation cost and replay language agreement
- [#1965](https://github.com/wavect/semaprax/issues/1965) Preserve legacy query filters containing operation names
- [#1966](https://github.com/wavect/semaprax/issues/1966) Exercise pinned Thera references with closed consumers and a name collision
- [#1967](https://github.com/wavect/semaprax/issues/1967) Close the measured diagnostic traffic gap for read-only clients
