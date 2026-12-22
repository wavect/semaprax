# Checked filesystem capability paths

These opt-in, read-only tools report compiler-emitted filesystem operation
sites reachable by static calls from explicit persistent function roots. They
accept checked module graphs v10 and v15 without host operations, and v41
Filesystem v1 with `file_read` and `file_write_new`. Other graph profiles,
imports, dynamic calls, unknown host operations and unresolved call targets
refuse; no missing feature is represented as an empty result. Every v41
filesystem fact is checked against an operation expression and owner in the
same graph. For each root and exact token (`fs.read`, `fs.write`), a shortest
path and one expression/operation witness are selected deterministically.
Only the exact pure builtin `core.bytes.len` is admitted as a terminal call;
a declaration colliding with that identity refuses. Expression and statement
kinds are also checked against a closed subset, so unknown shapes refuse.
Cycles and disconnected functions are handled. Module `permit` and root
`uses` are separately reported as declarations; they are not inferred usage.

Declaration IDs must be unique across the admitted kinds. An owner and
expression ID identify a single host operation. Repeating that pair
under a different operation is ambiguous even if the filesystem facts
repeat the same change. The reader checks both inventories independently,
including functions that no requested root reaches.

Each root explores sorted direct calls in breadth-first order. The first
discovery records a predecessor and a depth. Operation and expression IDs
break ties within an owner. The traversal checks the depth of every new
branch even after finding all tokens, then reconstructs only the winning
paths. A call shared by several paths keeps its first shortest witness.

The observations describe retained static sites, including dead branches and
contract calls. They do not prove an operation executes, prove a declaration
is unused, enforce a policy, grant authority, establish behavioral compatibility,
or authorize publication. Other effects are outside the projection. Tokens
are literal strings; `fs.read` is distinct from `filesystem.read`.

```sh
printf '%s\n' '["filesystem.run"]' > "$SSD_TMP/roots.json"
python3 -I -B scripts/graph_review/capability_paths.py --compiler "$SPX" --source "$SOURCE" --roots "$SSD_TMP/roots.json" --scratch "$SSD_TMP" > "$SSD_TMP/capability-paths.json"
python3 -I -B scripts/graph_review/capability_paths.py --compiler "$SPX" --source "$SOURCE" --roots "$SSD_TMP/roots.json" --scratch "$SSD_TMP" --verify "$SSD_TMP/capability-paths.json"
```

For paired comparison provide two explicit policy files, JSON objects mapping
the same root IDs to arrays of distinct exact allowed tokens. A root may exist
in just one snapshot; absent from both refuses. Empty policies are explicit,
not discovered permissions. `added` and `removed` compare reachable effect
sets; `new_excess` and `resolved_excess` compare each side against its own
policy. A policy-only change can therefore create new excess without an added
site; `policy_changed` identifies it. Unchanged excess is not new. Old and new
witnesses, declarations, policy lists and module permits remain separate.

```sh
printf '%s\n' '{"filesystem.run":["fs.read"]}' > "$SSD_TMP/before-policy.json"
cp "$SSD_TMP/before-policy.json" "$SSD_TMP/after-policy.json"
python3 -I -B scripts/graph_review/capability_delta.py --compiler "$SPX" --before "$BEFORE" --after "$AFTER" --before-policy "$SSD_TMP/before-policy.json" --after-policy "$SSD_TMP/after-policy.json" --scratch "$SSD_TMP" > "$SSD_TMP/capability-delta.json"
python3 -I -B scripts/graph_review/capability_delta.py --compiler "$SPX" --before "$BEFORE" --after "$AFTER" --before-policy "$SSD_TMP/before-policy.json" --after-policy "$SSD_TMP/after-policy.json" --scratch "$SSD_TMP" --verify "$SSD_TMP/capability-delta.json"
```

Full receipts bind source bytes, checked graph bytes/revisions, policy or root
inventory bytes, and compiler bytes. The tools check the graph twice and
recheck inputs before return. `--verify` regenerates from the live arguments
and requires exact receipt bytes. They assume a trusted compiler and stable
filesystem; edit-and-restore races are not prevented. Finite source, graph,
node, root, site, path and output bounds refuse instead of truncating.

Focused tests, one at a time, with an SSD scratch directory and trusted built
compiler:

```sh
TMPDIR="$SSD_TMP" SPX="$SPX" python3 -I -B -m unittest discover -s scripts/graph_review -p test_capability_paths.py
TMPDIR="$SSD_TMP" SPX="$SPX" python3 -I -B -m unittest discover -s scripts/graph_review -p test_capability_delta.py
```
