# Review one function and its transitive dependencies

Use Python 3.11+ with a caller-selected trusted SEMAPRAX executable. From
the repository root, set `SPX` to its absolute path. Supply a persistent
function ID and a standalone module. The caller chooses all paths.

```sh
python3 -I scripts/graph_review/review.py examples/effects.spx --compiler "$SPX" --root app.main > review.json
python3 -I scripts/graph_review/review.py examples/effects.spx --compiler "$SPX" --root app.main --verify review.json
python3 -I scripts/graph_review/review.py examples/effects.spx --compiler "$SPX" --root app.main --max-bytes 512
SPX="$SPX" python3 -I -B -m unittest discover -s scripts/graph_review -v
```

`semaprax.graph-review.v1` binds the raw UTF-8 module, executable bytes,
compiler graph bytes, semantic revision and requested root. It uses a private
temporary copy under a fixed name. Only compiler-generated module graphs
v10 and [v15](../../docs/WHILE-LOOPS-V1.md#graph-projection) are supported.
Missing targets, unsupported schemas, malformed checked facts and source
changes detected at the end of the read fail the request. The tool assumes a
stable trusted local executable and filesystem. It does not lock the source,
authenticate authors or protect against a malicious compiler.

Each reachable function appears once in breadth-first order. Sorted direct
calls break shortest-path ties. A path is a static witness in the compiler's
call inventory. Effects are declared, branches may be dead and calls are
not execution counts. An empty contract list is visible as a zero count.

- Clause occurrences retain phase, zero-based ordinal and checked expression
  ID. Literal `requires false` blocks admission. Literal true does nothing
  in either phase. Literal `ensures false` restricts successful return.
  Other expressions are unexamined, with no solver or proof implication.
- For functions with no preconditions, `divisors` asks for review of
  i64 `/` and `%` by a direct, unprojected parameter. Each site identifies
  the expression and parameter. An internal guard may already suffice.
  This search descends scalar operators, calls, if branches, blocks,
  assignments, bindings and loops. Other shapes are opaque. An existing
  precondition suppresses this question even if unrelated to division.
  An empty result never certifies arithmetic safety.

`--max-bytes` selects `semaprax.review-brief.v1`. Each row keeps the
witness path, declared effects, contract counts and finding counts.
It omits individual expression IDs and direct edge lists. Priority order is
impossible admission, divisor question, restrictive postcondition, no-op,
unexamined and no clauses. Ties use witness length then ID. The first
non-fitting row ends the prefix. `omitted` counts whole functions excluded,
including when only the header fits. Totals cover the complete inventory.
The budget includes the final LF and must fit the header.

For either format, `--verify` with the original options compares every byte
to a fresh local computation. Packets never supply commands or parameters.
The brief binds the full report by SHA-256. A match grants no approval or
publication authority. Identical projections from different budgets match.
Recompute without a budget to inspect the full evidence.

The source limit is 1 MiB, compiler graph read limit 16 MiB, report and
handoff limit 4 MiB, function cap 4,096 and path cap 256 IDs. The trusted
compiler has a 60-second timeout. Its temporary output may occupy more
disk space before the graph read limit is enforced. A compact response
reduces transmitted bytes, not compiler work.

### Packed review

Add `--packed` to `--max-bytes` to encode the same brief as positional JSON.
The top array is `["sr1","none",digest,root,omitted,divisorSites,counts,rows]`.
The digest is the full report SHA-256 in unpadded URL-safe base64. Each row
is `[path,effects,requires,ensures,divisorSites,counts]`. Paths and effects
remain JSON arrays of strings. Both count vectors contain four integers in
the order impossible admission, restrictive postcondition, no-op and
unexamined. Use ordinary JSON string decoding. No delimiter splitting is
needed. The reference decoder in `test_review.py` checks equality with
the named JSON projection. Verification compares fresh bytes without
decoding the supplied packet. Use identical flags for a replay.
