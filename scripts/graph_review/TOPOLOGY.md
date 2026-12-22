# Filesystem capability topology review

`capability_topology.py` compares checked static filesystem call topology from explicit persistent roots and explicit before/after policies. It reports, per root and exact effect token, every direct function edge on a static walk from the root to an operation owner, plus operation counts grouped by persistent owner and operation. Cycles are included. Duplicate call sites collapse to one edge; separate operation sites contribute to counts. A dead branch or contract call retained in the checked graph is included. Disconnected functions are excluded from a root's projection. A reachable function without a persistent identity refuses: expression identities are revision-scoped and never compared across revisions.

For example, if `a` calls `b` and `c`, both call `d`, and `d` reads, removing `c -> d` changes the topology even though the shortest witness `a -> b -> d` remains. It removes both `a -> c` and `c -> d` from the effect-bearing edge set. An unchanged topology does not establish unchanged execution, call-site multiplicity, site identity, or behavior. Cycles mean an edge can occur on a walk even when it is not on a simple path. Owner counts can remain equal after sites are replaced.

The report distinguishes added/removed effect tokens, edge and count changes, policy changes, and excess relative to each policy. An effect made excessive solely by a policy change appears in `new_excess` without an added effect or topology change. No result grants authority, enforces policy, proves execution, or proves absence of other effects. Only the closed graph and filesystem profiles accepted by `capability_paths.py` are admitted; unsupported shapes, unknown calls, size and work limits refuse instead of truncating.

```sh
python3 -I -B scripts/graph_review/capability_topology.py --compiler "$SPX" --before "$BEFORE" --after "$AFTER" --before-policy "$BEFORE_POLICY" --after-policy "$AFTER_POLICY" --scratch "$SSD_TMP" > "$SSD_TMP/topology.json"
python3 -I -B scripts/graph_review/capability_topology.py --compiler "$SPX" --before "$BEFORE" --after "$AFTER" --before-policy "$BEFORE_POLICY" --after-policy "$AFTER_POLICY" --scratch "$SSD_TMP" --verify "$SSD_TMP/topology.json"
```

Policies map the same persistent roots to arrays of distinct exact allowed tokens, as in [capability paths](CAPABILITY-PATHS.md). Roots may be absent from one snapshot but not both. The full receipt binds source, checked graphs, policy bytes, compiler and review tool digests; graphs are checked twice and input and tool bytes are rechecked. Verification regenerates and compares the complete bytes. A trusted compiler and stable filesystem are assumed; edit-and-restore races are not prevented. `--compact` returns a digest of the complete report and per-root change indicators; regenerate in the same mode for verification. `--max-bytes` refuses output beyond the requested bound, never truncates it.

Within one checked snapshot, the traversal counts operations by owner
once and keeps a separate reverse search for each effect. Only operation
owners visible from a requested root start a search. Each reverse search
expands a function at most once. Every result still restricts counts and
edges to the current root's forward reachability. If a reachable edge
points to a previously indexed function that reaches an operation, the
current root also reaches that operation through the edge. This keeps
cycles and alternate routes without importing another root's counts.
The work cap charges actual vertex and edge visits.

Run this focused check with a private scratch directory and trusted compiler.

```sh
TMPDIR="$SSD_TMP" SPX="$SPX" python3 -I -B -m unittest discover -s scripts/graph_review -p test_capability_topology.py
```
