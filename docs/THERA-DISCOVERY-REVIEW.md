# Thera IX · What happens to a closed caller?

Status: Comparative review.

Audience: compiler and agent tooling contributors.

The [eighth study](THERA-WORKSPACE-REVIEW.md) found that SEMAPRAX could
answer project queries on disk while its editor could see only open buffers.
The new [editor profile](EDITOR-PROJECT-LSP.md) lets a host point the
language server at one manifest. The same checked project now supplies
open and closed locations, unsaved edits, diagnostics and the call hierarchy.

We ran the actual language servers against [Thera f2e29db](https://github.com/thera-lang/thera/blob/f2e29dbdab3b78ab5cda3c99d4e4434d8cf5b592/README.md)
and the local SEMAPRAX build identified in the [receipt](../benchmarks/cross-language-v1/thera/discovery.json).
The [driver](../benchmarks/cross-language-v1/thera/discovery.py) waits for
each response before changing files. Both projects have a provider, two
callers and a second declaration also named `add`. Only the provider starts
open. File contents and line numbers differ between languages. The probe
checks each location against that project's bytes.

## Workspace search and identity

| Probe | Thera | SEMAPRAX |
| --- | --- | --- |
| Search `add` before opening the unrelated declaration | 1 symbol | 2 symbols |
| Repeat once both declarations are open | 2 symbols | 2 symbols |
| Ask for calls to the provider, excluding declarations | 2 closed callers | 2 closed callers |
| Prepare the provider's call hierarchy | Method unavailable, `-32601` | Both incoming calls found |
| Pull a closed consumer before, during and after a broken import | Clean, error, clean | Clean, error, clean |

Thera's [symbol search](https://github.com/thera-lang/thera/blob/f2e29dbdab3b78ab5cda3c99d4e4434d8cf5b592/pkgs/cli/lsp/server.thera#L728-L740)
filters the parses of open documents. Its [reference lookup](https://github.com/thera-lang/thera/blob/f2e29dbdab3b78ab5cda3c99d4e4434d8cf5b592/pkgs/cli/lsp/analysis.thera#L645-L674)
has broader scope. It resolves a symbol, indexes dependency edges and
[filters candidate files](https://github.com/thera-lang/thera/blob/f2e29dbdab3b78ab5cda3c99d4e4434d8cf5b592/pkgs/cli/lsp/analysis.thera#L592-L617)
before walking occurrences. The distinction explains why a closed caller
appeared in references while an unopened namesake did not appear in search.
Opening the namesake as a control ruled out a spelling mismatch.
[Upstream issue 122](https://github.com/thera-lang/thera/issues/122)
also identifies call hierarchy as a missing query.

The [SEMAPRAX compiler snapshot](EDITOR-PROJECT-V1.md) exposes the exact
authored sources and checked function sites under one revision. The
adapter joins aliases and call tokens to persistent IDs. Quoted ID literals
are valid cursor targets. A hierarchy item includes a binding to the disk
revision, candidate, graph and every open member's generation. A different
member can invalidate it. The [live tests](../scripts/editor_lsp/test_project_relations.py)
check both directions, forged items, repeated contract calls and recovery
after an invalid provider. A stale item returns no edges.

## The missing watcher event

Thera [walks client roots](https://github.com/thera-lang/thera/blob/f2e29dbdab3b78ab5cda3c99d4e4434d8cf5b592/pkgs/cli/lsp/workspace.thera#L1-L39),
prunes directories and merges open buffers over its [cached disk inputs](https://github.com/thera-lang/thera/blob/f2e29dbdab3b78ab5cda3c99d4e4434d8cf5b592/pkgs/cli/lsp/analysis.thera#L519-L580).
It checks the input generation before caching a scan, so an event during
the scan cannot silently repopulate the invalidated cache. A change that
never produces an event is a separate case, described by
[upstream issue 121](https://github.com/thera-lang/thera/issues/121).

We reproduced that distinction with one live process per language. After
the first query found two callers, the driver removed one call from a
closed file on disk. It queried again before sending any watcher message,
then sent `workspace/didChangeWatchedFiles` and repeated the query.

| Closed-file edit | Expected callers | Thera | SEMAPRAX |
| --- | ---: | ---: | ---: |
| Initial | 2 | 2 | 2 |
| Removed one call, no notification | 1 | 2 | 1 |
| Delivered the change event | 1 | 1 | 1 |
| Restored source and delivered another event | 2 | 2 | 2 |

The extra Thera result named the exact location of the removed call.
Both servers recovered with the event. This simulates a dropped event
directly. It does not depend on a particular editor's exclusion settings.

In SEMAPRAX the host supplies `--project`. The adapter sends the previous
disk revision to the compiler on each project request. The compiler checks
the declared files again before confirming reuse. A watcher message is
a refresh hint and cannot select another file. Changed open sources form
one overlay against that disk base. Previous answers cannot stand in for
a rejected or unauthenticated candidate.

This choice costs a compiler invocation and project validation on each
query. A matching revision saves response bytes. It does not skip the
disk check. Thera's broader directory discovery and background workspace
stream remain useful for projects without a manifest. Our profile needs
a valid disk project of 1–16 ordinary files, at most 256 KiB combined,
and the direct monomorphic function inventory. It does not infer a root,
track undeclared files or resolve arbitrary dynamic calls.

## What an agent pays for small edits

Thera's [editor synchronization](https://github.com/thera-lang/thera/blob/f2e29dbdab3b78ab5cda3c99d4e4434d8cf5b592/pkgs/cli/lsp/server.thera#L904-L925)
advertises full text. Its [session](https://github.com/thera-lang/thera/blob/f2e29dbdab3b78ab5cda3c99d4e4434d8cf5b592/pkgs/cli/session.thera#L97-L151)
can still reuse parsed state. Transmitting less text and reusing compiler
work are separate questions. The following comparison measures only the
SEMAPRAX project CLI. It does not claim Thera accepts this protocol.

We replayed the same [seven calculator steps](THERA-WORKSPACE-REVIEW.md#what-survives-a-rejected-api-change)
with independent cold comparisons enabled. [Byte replacements](PROJECT-OVERLAY-V1.md#send-exact-range-edits)
name the last accepted revision and include the exact old text. A rejected
API change and a stale frame leave the accepted source available for the
next edit. The driver requires full-buffer and range responses to match
byte for byte. It reconstructs compact evidence digests over those same
bytes including LF and checks every requested readback.

| Seven-step session | Bytes | Request tokens | Reply tokens | Total tokens |
| --- | ---: | ---: | ---: | ---: |
| Full buffers and full replies | 14,184 | 1,805 | 2,814 | 4,619 |
| Ranges and full replies | 11,167 | 797 | 2,814 | 3,611 |
| Ranges and compact replies | 4,856 | 799 | 1,034 | 1,833 |
| Compact plus the rejected API report | 5,621 | 860 | 1,246 | 2,106 |
| Compact plus every full report | 14,987 | 1,215 | 3,848 | 5,063 |

Counts use `o200k_base` including the command and both directions.
For this trace, compact replies with range edits saved 60.3%. Retrieving
one full report still saved 54.4%. When every report is needed, request
full replies with the ranges from the start. Fetching every report after
its summary costs more than either full-reply route. Only the most recent
report can be fetched on the authenticated session. See the
[readback protocol](PROJECT-OVERLAY-V1.md#compact-replies-and-full-evidence).

## Evidence and bounds

[Reproduction instructions](../benchmarks/cross-language-v1/thera/DISCOVERY.md)
include a complete rerun of the eighth study. The earlier hashes stay
pinned. The new driver requires all observations except tool identity to
remain identical. The [execution receipt](../benchmarks/cross-language-v1/thera/ninth.json)
covers 12 paired programs and eight SEMAPRAX controls. These local runs
measure observable behavior on the fixtures. Neither latency on large
projects nor general machine-code correctness follows from them.

## OPT issues

- [#1968](https://github.com/wavect/semaprax/issues/1968) Discover declared project sources through an explicit editor manifest
- [#1969](https://github.com/wavect/semaprax/issues/1969) Check all open project buffers before returning editor facts
- [#1970](https://github.com/wavect/semaprax/issues/1970) Separate rejected editor candidates from verified navigation
- [#1971](https://github.com/wavect/semaprax/issues/1971) Project all direct function sites for one editor snapshot
- [#1972](https://github.com/wavect/semaprax/issues/1972) Recheck editor snapshot identity and bound unchanged reports
- [#1973](https://github.com/wavect/semaprax/issues/1973) Authorize editor workspace discovery only through the host
- [#1974](https://github.com/wavect/semaprax/issues/1974) Search symbols in unopened project members
- [#1975](https://github.com/wavect/semaprax/issues/1975) Navigate to definitions and references in unopened project files
- [#1976](https://github.com/wavect/semaprax/issues/1976) Recheck editor navigation after unsaved and external edits
- [#1977](https://github.com/wavect/semaprax/issues/1977) Prove closed-file navigation over the real editor transport
- [#1978](https://github.com/wavect/semaprax/issues/1978) Edit resident projects by small exact UTF-8 replacements
- [#1979](https://github.com/wavect/semaprax/issues/1979) Commit mixed range edits and full buffers together
- [#1980](https://github.com/wavect/semaprax/issues/1980) Return compact resident reports without losing evidence
- [#1981](https://github.com/wavect/semaprax/issues/1981) Retrieve the exact most recent session report by digest
- [#1982](https://github.com/wavect/semaprax/issues/1982) Verify resident patches and report recovery on live pipes
- [#1983](https://github.com/wavect/semaprax/issues/1983) Prepare call hierarchy items across an authenticated project
- [#1984](https://github.com/wavect/semaprax/issues/1984) Find incoming calls from closed consumers and contracts
- [#1985](https://github.com/wavect/semaprax/issues/1985) Navigate outgoing calls across imports with stale-item protection
- [#1986](https://github.com/wavect/semaprax/issues/1986) Show persistent identity in project hover and highlights
- [#1987](https://github.com/wavect/semaprax/issues/1987) Publish compiler diagnostics for whole project overlays
- [#1988](https://github.com/wavect/semaprax/issues/1988) Pull current project diagnostics for unopened files
- [#1989](https://github.com/wavect/semaprax/issues/1989) Refresh project diagnostics when inputs change
- [#1990](https://github.com/wavect/semaprax/issues/1990) Replay workspace discovery against both real language servers
- [#1991](https://github.com/wavect/semaprax/issues/1991) Measure resident patch and evidence costs and verify replay
- [#1992](https://github.com/wavect/semaprax/issues/1992) Keep the prior editor measurements reproducible after server changes
- [#1993](https://github.com/wavect/semaprax/issues/1993) Measure missed watcher events against both running language servers
