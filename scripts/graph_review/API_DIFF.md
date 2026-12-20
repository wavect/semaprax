# Checked interface observations and caller witnesses

This opt-in, read-only command compares caller-selected function IDs across two
fresh compiler-checked standalone module snapshots. It reports name, ordered
parameter names, types and ownership, return type and ownership, effect-set
additions and removals, and ordered requires/ensures changes. It never accepts a
supplied graph as authority and never executes candidate code.

Create `ids.json` as a JSON array of unique persistent function IDs to compare,
and `roots.json` as an array of caller-selected persistent function IDs whose
static impact should be traced. These are explicit inventories, not discovered
exports, tests, or an API compatibility declaration. Each ID must exist in at
least one snapshot. Empty inventories are permitted and marked explicitly.

Set `TMPDIR` to a private, existing directory on the external SSD for the
compiler snapshots and generated graph data.

```sh
python3 -I -B scripts/graph_review/api_diff.py --compiler "$SPX" --before old.spx --after new.spx --ids ids.json --roots roots.json > api-diff.json
python3 -I -B scripts/graph_review/api_diff.py --compiler "$SPX" --before old.spx --after new.spx --ids ids.json --roots roots.json --verify api-diff.json
SPX="$SPX" python3 -I -B -m unittest discover -s scripts/graph_review -p test_api_diff.py
```

Each changed interface row has its before and after signature, effect deltas,
and per-phase clause counts, ordered SHA-256 digests and changed indexes. An
added function and its clauses have their own row; a changed existing function
has a separate row even if both changes occur together. Clause hashes cover the
exact checked graph trees, including revision-scoped expression identities.
Thus a changed hash can reflect representation drift and does not establish
logical strengthening, weakening, equivalence or behavioral incompatibility.
An unchanged hash also does not establish correctness. The script makes no
semantic-version or compatibility decision.

Only changes to selected function signatures, effects, clauses, or their
presence seed the reverse call graph. Body-only edits are outside this API
view. The report provides separate shortest deterministic witnesses in each
snapshot: a seed has distance zero; a nonzero witness names its next callee.
Calls are static and may include dead branches and contract calls. A deleted
edge or function remains visible in the before witness. Non-function graph or
metadata changes set `noncall_change` and conservatively select every listed
root; they are not modeled precisely. A null witness can mean absent or not
reachable; presence fields disambiguate these cases.

Both source bytes, graph bytes, checked revisions, inventories and compiler
bytes are bound. The compiler and filesystem are trusted. Source, inventory,
or compiler drift observed before return causes refusal; this is not a lock or
an authenticity guarantee. The checked graph profile and finite limits match
`impact.py`: unsupported callable forms refuse rather than imply completeness.
`--verify` regenerates the full report from current inputs and compares exact
bytes before printing. Exit 0 means analysis completed, exit 1 is refusal and
exit 2 is invalid command syntax. No result authorizes a change, declares a
consumer safe, or permits skipping a quality gate.

For one stable ID, [compare declared contracts](CONTRACT_ORDER.md) to
distinguish narrowing and widening in the supported order fragment.
