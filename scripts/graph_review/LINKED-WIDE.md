# Review up to 64 classified input leaves

Use this opt-in review when a checked record or variant has more than 16
input leaves. The [ordinary label reviewer](LINKED-LABELS.md) still accepts
16 and supports baseline comparisons and batches. Both routes require the
same [trusted HIR adapter](LINKED-REVIEW.md#run-one-question) and an explicit
policy. Neither changes compiler admission or grants access to data.

## Get the ordering from the compiler

Use absolute paths and an existing private scratch directory. Replace the
root ID with a persistent function ID from your source.

```sh
set -- --adapter "$ADAPTER" --source "$SOURCE" --scratch "$SCRATCH"
python3 -I -B scripts/graph_review/linked_wide.py "$@" --describe wide_inputs.root
```

By default the sink is the return value. For a call boundary add
`--argument FUNCTION_ID --index 0` to the description request. The
`interface` lists the leaves in selector order. Use the returned `template`
as your policy file. Preserve its schema, selectors and interface digest.
Fill every null label entry with a sorted list of distinct labels. An empty
list explicitly marks a public input. For every sink specify both modes,
for example `{"data":["internal"],"control":[]}`. This permits the internal
label as data only. Keep `require_visit` true to refuse an unobserved sink.

## Run and replay

```sh
python3 -I -B scripts/graph_review/linked_wide.py "$@" --policy "$POLICY" --compact
python3 -I -B scripts/graph_review/linked_wide.py "$@" --policy "$POLICY" --compact --verify "$RECEIPT"
```

Exit 0 means no violation was found. Exit 1 reports a forbidden route.
Exit 2 refuses an invalid, stale or oversized request with no receipt.
Save the exact output bytes, including the final LF, and replay using the
same output form. A compact result includes the full digest, visit counts,
route count and every denied row as
`[sink,source,mode,label,multiplicity]`. Use `--max-bytes` to bound the
chosen response. The full report must also fit 4 MiB. Policy input is
limited to 128 KiB.

## How to read the evidence

Each partition marks at most 16 consecutive input leaves and observes
all output leaves in one traversal of the same checked graph. The original
per-traversal caps still apply. The report retains local finding indexes
in `parts`. For part number p, starting at zero, add 16 × p to get the
global source ordinal in `evaluation.routes`. All parts must agree on
callee expansion, referenced declarations, module bindings and boundary
visit counts. A call observed in all four passes is still one visit.
Each route adds a Boolean permission to the five columns above.

The [64-by-64 study](../../benchmarks/cross-language-v1/ailang/ifc/WIDE_INPUTS.md)
also runs each sink separately against every partition and checks a
hand-derived pattern of data and control dependencies. This is a local
static analysis of supported programs. A successful review cannot
establish general noninterference.
