# Review labelled inputs against checked interfaces

For more than 16 input leaves, use the separate
[wide interface reviewer](LINKED-WIDE.md).

Use this opt-in local check to ask which labelled inputs can reach each
result field or each leaf of a named argument. The same label can be
permitted for data and forbidden for control, or vice versa. A source
can carry multiple labels. A dependency is allowed only if **all** its
labels are allowed in the observed mode.

## Describe the boundary first

Build the [trusted adapter](LINKED-REVIEW.md#run-one-question) with
the current sources. Its new `--interfaces` option preserves scalar
types and parameter names alongside the ordinary structured projection.
Use absolute paths and private scratch space. The following example
selects a helper that returns its first argument. Only its second
argument receives the private input.

```sh
D=scripts/graph_review
P="$PWD/benchmarks/cross-language-v1/ailang/ifc/interfaces-project/semaprax.toml"
set -- --adapter "$SPX_LINKED_HIR" --source "$P" --scratch "$SCRATCH"
"$PYTHON" -I -B "$D/linked_labels.py" "$@" --describe ifc.interfaces.first_public \
  --argument ifc.interfaces.gate --index 0 > "$SCRATCH/interface.json"
```

Omit both argument options to select the root return. Inspect
`interface.sources` and `interface.sinks`. Source positions follow
parameter order, then stable field IDs in lexical order. A variant's
tag comes before its payloads, ordered by case and field ID. Paths
traverse nested values in that same order. The interface digest binds
the selectors and both endpoint signatures, including exact types,
module identities in Projects, field names, declaration order and
payload-free cases. Changing a helper body leaves the policy reusable
if the interface is unchanged. The full receipt still binds the changed
projection and Project graph.

## Classify every leaf

The generated template deliberately contains nulls. Fill every slot.
An empty classification list explicitly marks an input as public. Empty
allowance lists permit no labels. The following example protects the first
source with two labels and marks the second public.

```sh
jq '.template | .labels = [["email","private"],[]] | .allow = [{"data":[],"control":[]}]' \
  "$SCRATCH/interface.json" > "$SCRATCH/policy.json"
"$PYTHON" -I -B "$D/linked_labels.py" "$@" --policy "$SCRATCH/policy.json" \
  --compact > "$SCRATCH/brief.json"
"$PYTHON" -I -B "$D/linked_labels.py" "$@" --policy "$SCRATCH/policy.json" \
  --compact --verify "$SCRATCH/brief.json"
```

This example exits 0 after one visit to the gate. Try
`ifc.interfaces.first_secret` with its own fresh template and the same
classifications. The first input now reaches the gate as data. The review
exits 1 and reports both labels. Adding only `email` to the data allowance
still leaves `private` forbidden.

Each list contains up to 64 sorted, unique labels. Each label is 1–64 ASCII
characters, starts with a letter or digit and may also contain dots,
hyphens and underscores. A missing key, null slot, wrong number of entries
or duplicate JSON key refuses review. Set `require_visit` to false only
when zero visits are acceptable, for example when a known variant
constructor omits a payload. A visit is a static path observation.

Use `{"schema":"semaprax.linked-label-batch-policy.v1","policies":[...]}`
for up to 64 complete policy objects over one subject. The reviewer
preserves the input order, shares a checked projection and evaluates each
policy separately. Any refusal prevents the entire batch from returning
a decision.

## Compare two revisions

```sh
"$PYTHON" -I -B "$D/linked_labels.py" --adapter "$SPX_LINKED_HIR" --scratch "$SCRATCH" \
  --source "$NEW" --policy "$NEW_POLICY" --before "$OLD" --before-policy "$OLD_POLICY" \
  --deny-widening --deny-increase --compact
```

Omit `--before-policy` to use the candidate policy on both inputs. Use the
same source twice to compare only policy changes. Pairing requires the same
checked interface for each row in the same order. A signature change needs
a fresh classification and a separate review.

- A forbidden candidate route always denies. A past denial alone does not.
- `--deny-widening` also denies a removed classification, added permission
  or dropped visit requirement, even when the change affects no current flow.
- `--deny-increase` denies any increased labelled route count, including
  an allowed route. This can result from newly classified data as well as a
  change in code. The comparison uses counts per route. A path change with
  the same counts requires inspection of the full witnesses.

## Read and replay the result

Exit 0 means no violation under the supplied policy, 1 means denial and
2 means refusal without a receipt. A full report contains the source and
tool digests, interface, policy, visits, expression paths, calls and
evaluation. Routes are `[sink,source,mode,label,count,allowed]`. Indices
are zero-based positions in the corresponding selector lists.

The compact response contains a full-report digest and one row per policy.
Each row is `[reasons,after,before,delta]`. A side is
`[visit_counts,distinct_route_count,violations]`. Violations retain every
forbidden route without the final boolean. An absent baseline and its
delta are null. The shared policy order identifies the questions.

- `delta.changes` contains `[sink,source,mode,label,old_count,new_count,old_allowed,new_allowed]`.
  An absent route has count zero and permission null.
- `delta.visits` contains `[sink,old_count,new_count]`.
- `delta.widened` contains `[kind,index,mode,label]`. A dropped classification
  names the source, an added allowance names the sink and mode, and a
  dropped visit requirement applies to the whole policy. Unused fields are null.

Use `--verify` with the original options and the same representation.
The command recomputes all decisions and compares exact receipt bytes.
A supplied receipt never selects a compiler, input or policy. A
`--max-bytes` budget too small for the entire result refuses output.

## Scope

The [structured profile](STRUCTURED-REVIEW.md#coverage-and-limits) applies.
The label policy is limited to 128 KiB, the full report to 4 MiB, and each
review to 16 source leaves and 64 sink leaves. All endpoints need supported
data signatures. Empty records refuse expansion. A batch has a shared
100,000-unit expression, path and shape budget per snapshot. The single
traversal shares calls and separates each sink's findings. It never needs
a duplicate policy for each sink.

Local tools and stable files are trusted. Rechecking inputs detects drift
but cannot exclude a concurrent edit and restore. The analysis models the
supplied input labels, observes possible control and data dependencies and
can report equal branches conservatively. It does not infer a sensitivity
policy, enforce runtime egress, grant declassification, or certify absence
of all information channels.
