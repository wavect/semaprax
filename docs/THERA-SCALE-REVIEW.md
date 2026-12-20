# Thera X · How much can an editor safely reuse?

Status: Comparative review.

Audience: compiler and agent tooling contributors.

Two changes matter when an agent returns to a project repeatedly. It can
keep the compiler open while checking that its view of disk is current.
And it can preview a rename against every caller before sending a single
edit to the client. The [live comparison](../benchmarks/cross-language-v1/thera/scale.json)
uses [Thera f2e29db](https://github.com/thera-lang/thera/blob/f2e29dbdab3b78ab5cda3c99d4e4434d8cf5b592/README.md) and a local SEMAPRAX debug build.
The [reproduction guide](../benchmarks/cross-language-v1/thera/SCALE.md)
separates deterministic results from wall-clock measurements.

## What to retain between requests

Thera [combines open buffers and a disk scan](https://github.com/thera-lang/thera/blob/f2e29dbdab3b78ab5cda3c99d4e4434d8cf5b592/pkgs/cli/lsp/analysis.thera#L519-L579).
A generation check prevents a scan that races an invalidation from
repopulating the cache. That handles a delivered event. A missed event
cannot advance the generation. The [watcher issue](https://github.com/thera-lang/thera/issues/121)
and [our previous replay](THERA-DISCOVERY-REVIEW.md) show why this matters.
When one closed call disappeared silently, Thera still returned two
callers. SEMAPRAX returned one. The servers agreed after notification.

The cost in SEMAPRAX was process startup and rebuilding a project for
each lookup. Even a small unchanged response previously required a new
compiler. With [resident checking](EDITOR-PROJECT-SESSION-V1.md), the
compiler holds one disk snapshot and two bounded serializations. It
rechecks the authenticated inputs on both sides of each request. A
failed recheck discards the reply. A base lookup can reopen the same
host-selected path. An in-flight edit cannot migrate to a new base.

For edited documents the compiler seeds a private frontend cache on
demand and stages each complete candidate separately. A failed candidate
never supplies the next candidate's sources. Omitting a buffer means
returning that member to disk. This separates broad verification from
narrow display, a problem also raised in [Thera #111](https://github.com/thera-lang/thera/issues/111).
The adapter may reuse the last edited result after a successful disk
poll only when the ordered source bytes still match.

## Repeated closed-file search

Each trial starts a fresh server, initializes it and asks for
`calculator.add` without opening any files. The first column of timings
includes server launch through the first answer. The next 16 queries
measure round trips over the same LSP connection. All four modes returned
the same provider range. Each cell gives two local runs in milliseconds.

| Profile | Start through first answer | Median subsequent lookup | Total for 16 subsequent lookups |
| --- | ---: | ---: | ---: |
| Standard, one-shot | 133.37 / 140.83 | 89.03 / 83.52 | 1,397.39 / 1,358.65 |
| Standard, resident | 112.31 / 110.31 | 1.79 / 1.63 | 28.45 / 26.13 |
| Wide, one-shot | 193.80 / 190.38 | 146.63 / 143.76 | 2,325.81 / 2,276.93 |
| Wide, resident | 166.86 / 162.30 | 1.92 / 1.88 | 30.86 / 30.10 |

These measurements compare two SEMAPRAX checking strategies. They do
not measure Thera latency. The driver uses a fixed order on one Apple
Silicon machine. A resident process retains memory between queries and
still reads authenticated inputs. The host can select it independently
of the larger source budget. See [server options](EDITOR-PROJECT-LSP.md).

## What fits and what crosses the pipe

The four-file scale fixture adds comments to two members for a total of
280,205 source bytes. This isolates byte volume while keeping symbol
count fixed. The default CLI refused the larger snapshot with exit 1
and empty stdout. The [wide profile](EDITOR-PROJECT-V1.md) verified it.
A second experiment renamed a consumer alias in memory and requested
that candidate by its own revision.

| CLI response | Full bytes | Exact unchanged bytes |
| --- | ---: | ---: |
| On disk | 285,589 | 381 |
| Edited consumer | 285,593 | 381 |
| Separate 16-file integration fixture | 1,103,764 | 381 |

The first two rows saved 99.87% of response bytes. They measure neither
input bytes nor model tokens. An overlay request still carries the
complete changed members. The 16-file case comes from the
[CLI test](../tests/cli_check_routing_v1/editor_project.rs).
A complete index must still fit its own budget. Wide mode supports
2 MiB combined, 256 KiB per member and 8 MiB messages. It intentionally
returns no partial navigation graph. Thera's [partial diagnostic proposal](https://github.com/thera-lang/thera/issues/120)
addresses a different problem, streaming independent diagnostic results.

## Rename across a provider and two consumers

Thera [resolves each reference in the dependency cone](https://github.com/thera-lang/thera/blob/f2e29dbdab3b78ab5cda3c99d4e4434d8cf5b592/pkgs/cli/lsp/analysis.thera#L685-L735),
excludes SDK sources and [uses its lexer and the declaring scope](https://github.com/thera-lang/thera/blob/f2e29dbdab3b78ab5cda3c99d4e4434d8cf5b592/pkgs/cli/lsp/rename.thera#L29-L91)
to refuse invalid names. Its [server distinguishes a collision from an unavailable edit](https://github.com/thera-lang/thera/blob/f2e29dbdab3b78ab5cda3c99d4e4434d8cf5b592/pkgs/cli/lsp/server.thera#L754-L779).
Our first live run exposed an unhelpful `null` on a known SEMAPRAX
collision. We added an error carrying the exact binding and replayed
the comparison.

The [probe](../benchmarks/cross-language-v1/thera/scale_rename.py)
opens three files at versions 7, 8 and 9. A fourth file with a different
`add` remains closed. Both providers already declare `subtract`.

| Observation | Thera | SEMAPRAX |
| --- | --- | --- |
| Rename `add` to `subtract` | `-32803` with reason | `-32803` with reason, kind, URI, version and range |
| Rename `add` to `increase` | 3 files, 3 edits | 3 files, 5 edits |
| Client edit representation | URI-keyed `changes` | Versioned `documentChanges` |
| Resolved callers after replay | 2 | 2 |
| Error diagnostics across the three changed buffers | 0 | 0 |
| Unrelated declaration or source files on disk altered | None | None |

SEMAPRAX also changes two matching import aliases. A distinct alias can
be renamed locally without editing the provider. The compiler checks
all unsaved replacements together. The adapter compares the predicted
declarations, IDs, imports, calls and shifted byte ranges with the
checked result. The conflict test verifies `subtract` in the provider
at version 7, line 9, characters 3–11, using zero-based coordinates.

This [rename route](EDITOR-PROJECT-RENAME.md) covers the direct-function
project inventory. It requires every affected file open and versioned.
Thera can propose edits to closed files and handles a broader set of
symbols. Neither result makes applying a multi-file edit atomic. The
client decides whether to apply it.

## Evidence and limits

Both new receipts reproduced byte for byte. The archived replay binds
the [eighth](../benchmarks/cross-language-v1/thera/workspace.json) and
[ninth](../benchmarks/cross-language-v1/thera/discovery.json) observations
to the new tools while preserving their historical pins. The
[paired corpus](../benchmarks/cross-language-v1/thera/tenth.json) covers
12 programs and eight controls. Each six-program source set still costs
430 `o200k_base` tokens for canonical SEMAPRAX and 366 for Thera.
The [compact authoring experiment](THERA-WORKFLOW-REVIEW.md) measures a
different representation. No result here establishes general performance
superiority or production machine-code correctness.

## OPT issues

- [#1994](https://github.com/wavect/semaprax/issues/1994) Admit larger complete editor snapshots with an explicit wide profile
- [#1995](https://github.com/wavect/semaprax/issues/1995) Verify larger unsaved project candidates together
- [#1996](https://github.com/wavect/semaprax/issues/1996) Bound the project editor index separately from paged references
- [#1997](https://github.com/wavect/semaprax/issues/1997) Revalidate an unchanged overlay by candidate revision
- [#1998](https://github.com/wavect/semaprax/issues/1998) Test authenticated wide snapshots and compact hits at real boundaries
- [#1999](https://github.com/wavect/semaprax/issues/1999) Prepare a checked function rename inside an editor project
- [#2000](https://github.com/wavect/semaprax/issues/2000) Keep project function and local alias renames distinct
- [#2001](https://github.com/wavect/semaprax/issues/2001) Return only complete version-bound project rename edits
- [#2002](https://github.com/wavect/semaprax/issues/2002) Recompile rename candidates against the authenticated project
- [#2003](https://github.com/wavect/semaprax/issues/2003) Exercise project rename over real UTF-8 and UTF-16 connections
- [#2004](https://github.com/wavect/semaprax/issues/2004) Keep the authenticated project editor compiler resident
- [#2005](https://github.com/wavect/semaprax/issues/2005) Serve reauthenticated disk polls without rebuilding the editor index
- [#2006](https://github.com/wavect/semaprax/issues/2006) Reject drift and reacquire a replaced project explicitly
- [#2007](https://github.com/wavect/semaprax/issues/2007) Reuse compiler frontend work for editor overlays
- [#2008](https://github.com/wavect/semaprax/issues/2008) Test resident editor parity and recovery through live pipes
- [#2009](https://github.com/wavect/semaprax/issues/2009) Expose opt-in wide manifest navigation in the language server
- [#2010](https://github.com/wavect/semaprax/issues/2010) Connect project navigation to the resident compiler
- [#2011](https://github.com/wavect/semaprax/issues/2011) Bound and reap the editor project process
- [#2012](https://github.com/wavect/semaprax/issues/2012) Recover editor navigation after silent project replacement
- [#2013](https://github.com/wavect/semaprax/issues/2013) Verify exact bytes for speculative project edits
- [#2014](https://github.com/wavect/semaprax/issues/2014) Exercise resident and wide editor profiles end to end
- [#2015](https://github.com/wavect/semaprax/issues/2015) Measure repeated manifest lookup with a resident compiler
- [#2016](https://github.com/wavect/semaprax/issues/2016) Demonstrate navigation above the standard editor byte ceiling
- [#2017](https://github.com/wavect/semaprax/issues/2017) Compare checked rename behavior with pinned Thera
- [#2018](https://github.com/wavect/semaprax/issues/2018) Replay historical project navigation against the new compiler and adapter
- [#2019](https://github.com/wavect/semaprax/issues/2019) Publish repeatable Thera project scale and rename evidence
- [#2020](https://github.com/wavect/semaprax/issues/2020) Explain project rename collisions at the conflicting binding
- [#2021](https://github.com/wavect/semaprax/issues/2021) Replay named collision failures through both language servers
