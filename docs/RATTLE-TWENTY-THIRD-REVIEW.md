# Editor updates, Unicode positions and project identity

Status: Rattle review for the cases described below.

Audience: Compiler contributors and benchmark maintainers.

21 December 2026 · [Previous review](RATTLE-TWENTY-SECOND-REVIEW.md) · [Editor guide](../scripts/editor_lsp/README.md)

[Rattle main](https://github.com/anthropics/rattle/tree/3237c1496bb7566637d2bacf51c67d8c984d4e56)
still pointed to its initial release. I screened the titles of 214 open
pull requests and 265 open issues and inspected ten patches in detail.
The links below describe proposals and bug reports. Only the position
comparison runs upstream code. All costs compare SEMAPRAX configurations
or revisions on the same Mac.

## What an editor can rely on

| Upstream observation | SEMAPRAX change and test |
| --- | --- |
| [#905](https://github.com/anthropics/rattle/issues/905) reports Markdown sent to plaintext clients. [PR #1028](https://github.com/anthropics/rattle/pull/1028) negotiates markup. | [#2448](https://github.com/wavect/semaprax/issues/2448) fixes the reverse mismatch. All three routing paths use the first supported format. [Tests](../scripts/editor_lsp/test_hover_format.py) cover embedded fences, absent or unsupported choices and the rendered contract byte limit. |
| [#377](https://github.com/anthropics/rattle/issues/377) and [PR #1156](https://github.com/anthropics/rattle/pull/1156) distinguish the selected term from a nearby component. | [#2455](https://github.com/wavect/semaprax/issues/2455) restores the [mixed record regression](../scripts/editor_lsp/test_cache.py). Selecting a field name takes zero symbol requests. Calls and methods retain checked target identities, owners and use counts. |
| [PR #79](https://github.com/anthropics/rattle/pull/79) accepts alternate local file URIs. [PR #110](https://github.com/anthropics/rattle/pull/110) removes dot segments from returned locations. | [#2450](https://github.com/wavect/semaprax/issues/2450) prevents a request on a peer from silently using disk contents under another spelling. [Tests](../scripts/editor_lsp/test_project_aliases.py) cover aliases, collisions, unrelated buffers and recovery. |
| [PR #45](https://github.com/anthropics/rattle/pull/45) treats lone CR as a break. [PR #109](https://github.com/anthropics/rattle/pull/109) prevents large positions wrapping. | [#2449](https://github.com/wavect/semaprax/issues/2449) keeps strict [position checks](../scripts/editor_lsp/test_positions.py) with packed line boundaries and non-ASCII checkpoints. |
| [#1487](https://github.com/anthropics/rattle/issues/1487) asks how incremental consumers can share work. [PR #1460](https://github.com/anthropics/rattle/pull/1460) illustrates why the lifetime of a shared value matters. | [#2451](https://github.com/wavect/semaprax/issues/2451) shares one integer delta algorithm. [#2454](https://github.com/wavect/semaprax/issues/2454) shares position indexes within a checked project snapshot or a single group publication. |
| [#1451](https://github.com/anthropics/rattle/issues/1451) and [#1456](https://github.com/anthropics/rattle/issues/1456) describe lossy input handling. [PR #1467](https://github.com/anthropics/rattle/pull/1467) checks numeric overflow. [PR #331](https://github.com/anthropics/rattle/pull/331) covers parser diagnostics for non-ASCII text. | [#2452](https://github.com/wavect/semaprax/issues/2452) uses the editor's strict UTF-8 decoder before binding replies to requests. [Worker tests](../scripts/editor_lsp/test_worker.py) reject repeated keys, alternate encodings, isolated surrogates and excess nesting. Valid supplementary characters survive. |
| [#1458](https://github.com/anthropics/rattle/issues/1458) describes retaining a transient failure. [PR #1440](https://github.com/anthropics/rattle/pull/1440) refuses to proceed after stale proof cleanup fails. | [#2453](https://github.com/wavect/semaprax/issues/2453) fixes a [reproducible retry](../scripts/editor_lsp/test_session.py). A malformed diagnostic capability after module selection left a group, direct-only worker and inlay hints active on an empty retry. The server now installs preferences together after validation. |

Two distinctions matter here. A project may choose files only through the
host's authenticated manifest. Mapping alternate open URIs straight onto
members would make conflicting versions ambiguous. The adapter instead
withdraws project results while a local spelling collides. It only compares
paths lexically. See [the precise limits](EDITOR-PROJECT-LSP.md).
In the proof review, the [independent body cache](../scripts/graph_review/prove_body.py)
requires a proved row and proved obligations, and the [compatibility cache](../scripts/graph_review/against.py)
stores compatible results. Neither path showed the reported negative
caching behavior. This observation covers those two caches only.

## Position accuracy and storage

The [Rattle position implementation](https://github.com/anthropics/rattle/blob/bcb40c3088af614b4619dadd70413750ef3cc5ce/antt/crates/antt-lsp/src/position.rs)
and SEMAPRAX agreed on every one of **24,817 legal UTF-16 boundaries**
in 50,128 UTF-8 bytes. The driver checks both directions, including EOF.
A fixed seed mixes ASCII, combining marks, BMP and supplementary scalars,
CR, LF and CRLF. Positions inside CRLF or a scalar are excluded from that
comparison. Rattle clamps out-of-range positions. SEMAPRAX rejects invalid
edit boundaries to prevent moving an edit onto a different character.

The new index stores byte starts and ends of lines in unsigned integer
arrays. For UTF-16, each non-ASCII scalar contributes one pair of cumulative
byte and code-unit offsets. Binary search gives the correction at the line
start and at the requested offset. UTF-8 uses the immutable buffer directly
to detect continuation bytes.

| Existing source | Previous retained bytes | New retained bytes |
| --- | ---: | ---: |
| 262,144 LF bytes | 48,651,371 | 2,157,883 |
| 262,140 ASCII letters followed by one emoji | 21,386,247 | 927 |
| 87,381 repetitions of é and LF | 32,876,847 | 1,447,731 |

CPython 3.13 `tracemalloc` starts after allocating the source. Values
exclude temporary allocations released during construction, compiler
memory and the existing buffer. The previous index came from
[the parent revision](https://github.com/wavect/semaprax/blob/d8c1019541bbb237898602f3702e74c09599f617/scripts/editor_lsp/positions.py).

For a separate diagnostic experiment, a rejected project contained
30,000 repetitions of an emoji, ASCII a and CRLF. Sixteen diagnostics
each covered the emoji on a distinct line. With the new index in both
runs, the old report builder made 16 indexes and the new one made one.
Median elapsed time across five calls to `_reports` with freshly decoded
snapshots went from **217.56 ms to 13.74 ms**. Reports matched exactly.
The timer excluded snapshot decoding and compiler execution. The
[project](../scripts/editor_lsp/test_project.py) and [group](../scripts/editor_lsp/test_group.py)
regressions check construction counts and invalidation without timing thresholds.

## Response cost on a real editor connection

Following [the request for performance evidence](https://github.com/anthropics/rattle/issues/1468),
the [benchmark](../benchmarks/cross-language-v1/rattle/editor_updates.py)
runs two independent stdio sessions against the same local compiler.
It inserts blank lines before the first and last of 256 functions.
Both versions must pass checking. Applying the edits in reverse order
must reconstruct the new full vector. The two sessions must agree on
both complete vectors and result IDs.

| Delta response | Edits | Framed bytes | JSON body tokens, o200k_base |
| --- | ---: | ---: | ---: |
| Default single splice | 1 | 2,998 | 2,624 |
| Opt-in sparse edits | 2 | 231 | 88 |

This saves 96.6% of body tokens for this edit. The count excludes
initialization, requests and full responses. It measures the cost of
transmitting a response as model context. LSP clients normally consume
bytes directly. There is no Rattle throughput or token comparison here.

[The planner](../scripts/editor_lsp/highlighting.py) trims identical
integers at both ends. With the sparse option it can skip aligned
unchanged runs in the middle. It compares serialized sizes and falls
back to one edit for a length change, more than 64 splices or no saving.
Stale group peers force a full response. [Replay tests](../scripts/editor_lsp/test_highlighting.py)
include insertions, deletions and scattered replacements.

## Reproduce locally

From the repository root, use a Python 3.11+ environment with the
[locally cached token vocabulary](../benchmarks/cross-language-v1/rattle/README.md#retained-edit-experiments)
and an absolute compiler path in `SPX`. For the differential check, put
the linked unmodified `position.rs` in a private scratch directory
`PROBE`. Set `DEPS` to an existing Rust dependency directory and
`SERDE_JSON` to its matching serde_json rlib. No network access is needed.

```sh
bench=benchmarks/cross-language-v1/rattle
cp "$bench/editor_positions.rs" "$PROBE/"
rustc --edition 2021 -L "dependency=$DEPS" --extern "serde_json=$SERDE_JSON" \
  "$PROBE/editor_positions.rs" -o "$PROBE/editor_positions"
python3 -I -B "$bench/editor_updates.py" --compiler "$SPX" \
  --rattle-positions "$PROBE/editor_positions"
```

Omit the driver option to measure SEMAPRAX alone. To repeat the
previous retained-size measurement, export the earlier module into
the same scratch directory and pass its index to the same probe.

```sh
git show d8c101954:scripts/editor_lsp/positions.py > "$PROBE/old_positions.py"
PYTHONPATH="$PROBE:benchmarks/cross-language-v1" python3 -B -c \
  'from rattle.editor_updates import storage; import old_positions; print(storage(old_positions.Index))'
```
