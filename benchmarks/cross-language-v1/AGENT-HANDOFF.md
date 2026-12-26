# What an agent sends and what the checker repeats

These local comparisons used the macOS arm64 CLI built at `d3f1ffe1e`
and the measurement scripts at `e80267f1b`. They measure three SEMAPRAX
workflows. No competitor binary, model or generated program ran. The
older language studies retain their original revisions and results.

## Library discovery

The [Thera study](../../docs/THERA-INTEGRATED-REVIEW.md) considered an
agent that knows what an operation does but lacks its ID. On the same
six queries, `help library pick:<words>` returns a unique card directly
when it fits the search budget. For every other query the first page
matches `find:<words>:0` byte for byte. Both routes request each
remaining card by its exact ID. A missing match ends the search.

| Query | Commands, find → pick | Bytes, find → pick | Tokens, find → pick |
| --- | ---: | ---: | ---: |
| `strings+has` | 2 → 1 | 266 → 179 | 73 → 49 |
| `file+read` | 2 → 1 | 275 → 200 | 82 → 58 |
| `vector+push` | 2 → 1 | 280 → 179 | 78 → 52 |
| `get` | 4 → 4 | 720 → 718 | 209 → 207 |
| `json+decoded_token_eq` | 3 → 3 | 629 → 627 | 171 → 169 |
| `Map.has` | 1 → 1 | 64 → 62 | 21 → 19 |
| **Total** | **14 → 11** | **2,234 → 1,965** | **634 → 554** |

The [receipt](thera/pick.json) counts each request and reply separately,
including the request's final LF. Both vocabularies gave these totals.
Twenty distinct invocations supplied the data. Both routes pay for the
same five exact fallback calls. For the three queries without a unique
match the entire saving is the shorter command. If the ID is known,
ask for it directly.

## Sending source back to an agent

Tacit separates a [compact authoring syntax](https://github.com/weetster/tacit/blob/9d9c584518dd2d326836b89637ee19e225a421ac/plans/candidates/authoring-bpe-compact.md)
from a [read-only inspection view](https://github.com/weetster/tacit/blob/9d9c584518dd2d326836b89637ee19e225a421ac/plans/inspection-view.md).
Its canonical representation uses [content-based identity](https://github.com/weetster/tacit/blob/9d9c584518dd2d326836b89637ee19e225a421ac/README.md#what-makes-tacit-novel).
In SEMAPRAX, a body edit can preserve a declaration's explicit ID.
The [packet command](../../docs/SOURCE-PACKET-V1.md) carries those IDs
in both directions. Its small scalar profile excludes comments, effects,
contracts and noncanonical layouts. For those files send the original
source. A successful round trip says nothing about whether a body meets
its caller's requirements.

The [two saved batches](ailang/model-bank/suite/paired/transport/compact/direct/round-trip.jsonl)
contain four sources each. Each batch was unpacked and packed once.
The installed commands agreed with the independent Python codec on all
ordered sources and compact packets. Counts cover only the two complete
JSON payloads, excluding tool instructions, requests and model overhead.

| Batch | Source → packet bytes | cl100k_base | o200k_base |
| --- | ---: | ---: | ---: |
| Haiku | 1,055 → 748 | 387 → 253 | 387 → 254 |
| Sonnet | 1,008 → 701 | 360 → 226 | 360 → 227 |
| **Total** | **2,063 → 1,449** | **747 → 479** | **747 → 481** |

## Rechecking identical scalar terms

The [Vera startup comparison](../../docs/VERA-PARALLEL-REVIEW.md) found
a large setup cost. This experiment isolates one component of the initial
proof inventory. The [driver](vera/reflexive.py) takes three fresh graphs
of eight identity functions and a constant entry point. For each graph
it compares the earlier literal-only shortcut with the additional rule
for a negated equality between structurally identical Boolean or 64-bit
bit-vector terms. The checker still establishes safe evaluation separately.

| Cold graph | Fresh solver instances | Outcome |
| --- | ---: | --- |
| Unchanged | 36 → 27 | Nine proved |
| `score6` returns zero | 36 → 28 | `probe.score6` refuted on a nonzero argument |
| Same body with guarantee weakened to true | 34 → 26 | Nine proved under the changed specification |

The [proof receipts](vera/reflexive.json) bind the graphs and complete
ordered results. Every result, including the witness, matched the earlier
rule byte for byte. The last row shows why a repair still needs a trusted
contract baseline. These counts do not measure startup time or warm edits.

## Reproduce

From the repository root set `SPX` to an absolute CLI path, `TMPDIR` to a
private scratch directory and `PY` to a Python 3.13 environment with
`z3-solver==5.5.0.0` and `tiktoken==0.12.0`. Set `TIKTOKEN_CACHE_DIR`
to an absolute directory holding the [two pinned vocabularies](thera/corpus.py).
Run each command separately. The executable and tool digests identify the
local build and can differ on another host.

```sh
lab=benchmarks/cross-language-v1
"$PY" -I -B "$lab/thera/pick.py" --compiler "$SPX" --scratch "$TMPDIR"
"$PY" -I -B "$lab/ailang/model-bank/suite/paired/transport/compact/direct/unpack_installed.py" "$SPX" --round-trip
"$PY" -I -B "$lab/vera/reflexive.py" --compiler "$SPX"
```

## Replaying the two-literal safety comparison (#3150)

The same `vera/reflexive.py --compiler "$SPX"` command now checks four
passes on each cold graph. `fresh` uses a new solver for every query.
`literal_only` and `reflexive` retain the predicates before and after
#3123, respectively. `literal_pair` adds only the exact negated conjunction
of two literal truths under the [body proof rules](../../scripts/graph_review/BODY_PROOF.md).
The original [#3123 receipt](vera/reflexive.json) remains tied to its
recorded compiler, driver and tool hashes.

The driver requires byte-identical complete ordered proof rows across all
four passes, including domain witnesses, the broken body's nonzero
counterexample and the verdict under the weaker contract. It records one
digest of those shared rows per case. The expected remaining queries are
one domain witness per function and one counterexample for the broken
body. Compare the source, graph and proof digests separately from tool
identity when repeating the measurement. A changed driver or checker
changes its own binding even if every proof row matches. Solver counts
alone establish neither elapsed time savings nor contract compatibility.

The [four-way receipt](vera/literal-pair.json) uses the compiler built
from `ac5778b19` with Z3 5.5.0.0. The ordered proof digests, source,
graphs and both earlier counts matched the #3123 receipt in every case.

| Nine functions | Fresh solver for every query | Literal only | Reflexive equality | With literal pair |
| --- | ---: | ---: | ---: | ---: |
| Unchanged | 44 | 36 | 27 | 9 |
| Broken body | 44 | 36 | 28 | 10 |
| Weakened contract | 44 | 34 | 26 | 9 |

The nine domain witnesses remain in every case. The tenth query on the
broken body still refuted `probe.score6` with the same nonzero argument.
