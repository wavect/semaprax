# Paired checked-call impact

This standalone Python 3.11+ helper compares two source modules with a caller's
trusted absolute SEMAPRAX compiler. It uses freshly generated checked graphs,
never a supplied graph or handoff as authority. It is read-only and does not
execute tests or authorize skipping a quality gate.

Create `roots.json` as a JSON array of unique persistent function IDs, for
example `["app.test_sort", "app.test_parse"]`. These are caller-declared
entry points, not discovered or authenticated tests. An ID may exist in only
one revision, but an ID absent from both is refused. Empty inventories are
allowed and explicitly marked `inventory_empty`; they do not mean success.
Exact inventory bytes, including whitespace, are bound to the receipt.

```sh
python3 -I -B scripts/graph_review/impact.py --compiler "$SPX" --before old.spx --after new.spx --roots roots.json > impact.json
python3 -I -B scripts/graph_review/impact.py --compiler "$SPX" --before old.spx --after new.spx --roots roots.json --verify impact.json --max-bytes 4096
SPX="$SPX" python3 -I -B -m unittest discover -s scripts/graph_review -p test_impact.py
```

The full `semaprax.checked-call-impact.v1` result binds both source bytes,
compiler executable bytes, graph bytes, checked revisions and inventory bytes.
Functions added or removed, and any change to an ordinary checked function
node, seed reverse call reachability independently in each revision. This
includes body, signature, effects and contract representation changes, but may
also flag representation-only changes. Each root is `selected` if it reaches
a seed in either graph. Changes in non-function graph nodes or graph metadata
select every supplied root and set `noncall_change`; they are not modeled as
precise call dependencies. All supplied roots appear in the report, including
unselected roots and those existing in only one revision.

`old` and `new` are maps of affected function ID to `{seed, distance, next}`.
A zero-distance seed has null `next`; otherwise `next` identifies an actual
callee at the next lower distance in that same map. Follow these links to
reconstruct one deterministic shortest static witness without repeating
potentially quadratic path arrays. Cycles, removed calls, and removed
functions are handled separately in each revision. A null root witness means
no path was found in that revision, and does not distinguish an absent root
from an unaffected root. The root rows carry a global selection flag;
`noncall_change` explains selection without a call witness.

The graph profile and boundaries are inherited from module graph review:
compiler graphs v10, v15 or admitted v81; persistent ordinary functions;
validated direct calls; no unresolved targets; and unsupported templates or
instances cause refusal. Inventory, source, graph, function count and final
report have finite limits. Source, inventory and compiler drift observed
before return causes refusal. The compiler and filesystem are trusted: the
helper is not an authenticity or locking mechanism. Call edges include static
contract and body calls as emitted by the compiler; dead branches may appear.
This is not general type, global state, dynamic behavior or execution impact,
and an unselected entry is not proven unaffected or safe.

`--verify` takes only a full original receipt and compares exact bytes against a
fresh computation using the live arguments. It occurs before `--max-bytes`.
The brief binds that full receipt and all input identities, retains total,
selected and unselected counts and `noncall_change`, and emits an ID-ordered
prefix of selected root rows with an `omitted` count. The byte limit includes
LF; if the header cannot fit, the command refuses. A brief is not a full
receipt and cannot be passed to `--verify`. Exit 0 means the read-only analysis
completed; exit 1 means refusal; exit 2 means invalid command syntax. Neither
selected nor unselected is a test result.

## Packed impact brief

Use `--packed` with `--max-bytes` to fit more affected roots in a response.
The default brief and complete receipt are unchanged. Supply the original
full receipt for replay, including when you request a packed response.

```sh
python3 -I -B scripts/graph_review/impact.py --compiler "$SPX" \
  --before old.spx --after new.spx --roots roots.json \
  --verify impact.json --packed --max-bytes 4096
```

The newline-terminated JSON array carries these fields in order.

```text
["semaprax.checked-call-impact-packed.v1", "none", receipt,
 before, after, compiler, inventory, inventory_empty, noncall_change,
 total, selected, unselected, omitted, roots]
```

Each snapshot is `[source,graph,revision]`. Each root is selected.
The first root and every changed witness pair use `[id,old,new]`.
A witness is either null or `[seed,distance,next]`. A bare ID string
repeats both witnesses from the previous selected row. A change to either
witness ends the run. The state starts empty in every response.
An empty result contains no row state. The omitted count gives the number
of selected rows outside the prefix, including when no row fits.

The [round-trip tests](test_impact_packed.py) expand the packed prefix
into the named brief and check the exact byte where each next row fits.
This representation carries no execution authority.

## Opt-in execution of selected assertions

Generate a full impact receipt first. The separate runner accepts the same live
paths and that exact full receipt:

```sh
python3 -I -B scripts/graph_review/run_impacted.py --compiler "$SPX" --before old.spx --after new.spx --roots roots.json --verify impact.json
SPX="$SPX" python3 -I -B -m unittest discover -s scripts/graph_review -p test_run_impacted.py
```

The runner regenerates and compares the full impact before taking any selected
IDs from the fresh report. The receipt is opaque and supplies no arguments,
paths or executable instructions. At most 16 selected roots are admitted;
otherwise no assertions run and the report says `limit_exceeded`. A root must
exist in the candidate, have no parameters, at least one postcondition, a
persistent ID and scalar return, and its checked call tree must be persistent,
pure and scalar. Removed and unsupported roots are reported individually. The
ordinary checked interpreter runs each eligible root with zero arguments and
normal compiler-owned bounds; all input and compiler bytes are rechecked around
execution. The checked graph and interpreter envelope are independently bound
to the candidate. A caller must trust the compiler and filesystem; these
checks do not provide locking or authenticate binaries.

The `semaprax.impacted-assertions.v1` result lists `returned`,
`postcondition_failed`, `runtime_failed`, `fuel_exhausted`,
`call_depth_exceeded`, `unsupported` and `removed` cases. Exit 0 means every
selected eligible assertion returned; exit 3 reports a failure, even if another
case is inconclusive; exit 4 denotes zero selection, an over-limit selection,
or another inconclusive case; exit 1 denotes refusal, including stale receipt
or observed input drift. Selection and successful returns cover only the exact
explicit roots and zero-argument checks, not all tests, inputs or behavior. The
report never grants approval or permission to skip any gate.
