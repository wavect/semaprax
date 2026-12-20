# Review the structure of one checked module

Use a trusted compiler, a private scratch directory and absolute paths.
Choose a persistent function ID as the reachability root.

```sh
module_structure() {
  "$PYTHON" -I -B scripts/graph_review/module_shape.py \
    --compiler "$SPX" --scratch "$SCRATCH" --source "$SOURCE" \
    --root app.main "$@"
}
module_structure > "$SCRATCH/full.json"
module_structure --verify "$SCRATCH/full.json" --max-bytes 768
module_structure --before "$BEFORE" > "$SCRATCH/diff.json"
module_structure --before "$BEFORE" --verify "$SCRATCH/diff.json" --max-bytes 2048
```

The tool compiles each input independently and requires a complete
[policy inventory](policy.py). Missing roots, duplicate or transient function
IDs, unresolved calls and unsupported callable forms such as templates stop
the report. Reachability follows local calls. Recursion is determined for
every function, even outside the root's component. A component containing
multiple functions counts as mutual recursion, including any members with a
self-edge. A singleton with a self-edge counts as self-recursive.

Histograms overlap. A function can be disconnected, recursive and effectful
at once. Counts describe functions, so two calls to the same helper count
once under `calls-local`. The contract categories separate missing contracts,
requirements alone, literal-only postconditions and nonliteral postconditions.
No category establishes the strength of a contract or the intent of a function.

Each full report binds the sources, graphs, tool files and compiler. In a
comparison, `changes` identifies added, removed and changed observations in
stable ID order. Body edits can preserve every observation. Check the source
and graph digests for exact identity. `metadata_changed` compares the remaining
graph fields and non-function nodes excluding the revision, independently of
the observed rows.

The byte budget keeps totals, the full report digest and the longest prefix
of complete rows that fits. Each row gives the ID and observations or, for a
diff, the ID, kind and two observations with `null` on an absent side.
`omitted` counts remaining rows. Only the full report is valid input to
`--verify`. Refusal, including an undersized budget, returns exit 2 without a
report. The tool grants no authority and writes no edits.
