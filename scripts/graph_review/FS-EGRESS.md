# Review filesystem egress and policy changes

Use [fs_egress.py](fs_egress.py) to check a complete set of read and write
sites for a selected stable function. The reviewer supplies the labels and
decides which dependencies are acceptable. A source change can introduce
a new dependency. A policy change can also hide an existing violation.
The paired command checks those two changes separately.

This is local analysis of a [checked filesystem graph](FS-FLOW.md).
It does not run the program, intercept writes or grant capabilities.
A finding means a static dependency exists in the admitted model.
A clean review makes no general confidentiality guarantee.

## Start with a complete inventory

Use a trusted compiler, script checkout and Python executable. Set
`SOURCE`, `SPX` and `SCRATCH` to absolute paths. Use an existing private
directory for scratch space. The example uses the mixed read and write
helper in [the compiler fixture](test_capability_paths.py).

```sh
D=scripts/graph_review
python3 -I -B "$D/fs_flow_select.py" --compiler "$SPX" --scratch "$SCRATCH" \
  --source "$SOURCE" --function filesystem.run > "$SCRATCH/sites.json"
printf '%s\n' '{"schema":"semaprax.fs-egress-policy.v1","function":"filesystem.run","rules":[]}' \
  > "$SCRATCH/policy.json"

review_egress() {
  python3 -I -B "$D/fs_egress.py" --compiler "$SPX" --scratch "$SCRATCH" \
    --function filesystem.run --source "$SOURCE" --selection "$SCRATCH/sites.json" \
    --policy "$SCRATCH/policy.json" "$@"
}
review_egress > "$SCRATCH/full.json"
review_egress --verify "$SCRATCH/full.json" --max-bytes 1024
```

Both commands exit 3 for this fixture with an empty exception list.
The helper writes the payload and its length, producing two findings.
The reviewer must supply all sites, including reads with no path to a
write. No null or duplicate sites are allowed. A selector may rename the
generated labels while retaining the exact expression IDs, source digest,
revision and function. Use names meaningful to reviewers. Labels are
literal and cannot contain `*`.

## Allow only the intended dependency

Each rule selects one source, sink, dependency kind, argument role and
branch. Every other combination has a limit of zero. For example, this
policy accepts one direct payload-length witness. A payload witness still
causes a denial.

```json
{
  "schema": "semaprax.fs-egress-policy.v1",
  "function": "filesystem.run",
  "rules": [
    {
      "source": "source-0",
      "sink": "sink-0",
      "kind": "data",
      "role": "payload_length",
      "branch": null,
      "max_witnesses": 1
    }
  ]
}
```

| Kind | Role | Branch |
| --- | --- | --- |
| `data` | `path`, `path_length`, `payload` or `payload_length` | `null` |
| `control_value` | Same four argument roles | `null` |
| `control_site` | `execution` | `then`, `else`, `rhs_true` or `rhs_false` |

`max_witnesses` is an integer from 1 through 4,096. Remove a rule to
set its limit to zero. A count measures the number of static finding
rows for this combination. For example, calling the same read helper
twice can give two source invocation paths to one write. Reusing the
same result in two equivalent expressions can collapse to one shortest
witness per origin and kind. Multiple controlling conditions can each
contribute a row. Do not use these counts as limits on executions or
bytes. See [flow review](FS-FLOW.md) for model and work bounds.

## Compare a baseline

Use the candidate files as above and supply all three baseline files.

```sh
review_egress --before "$OLD_SOURCE" --before-selection "$OLD_SELECTION" \
  --before-policy "$OLD_POLICY" --deny-widening > "$SCRATCH/paired.json"
```

Both sides must use the same function and sets of labels. On identical
source bytes, the site assigned to a label must also be identical. On
different source bytes, pairing is an explicit assertion by the caller.
Review the selections independently. Ordinal labels can move between
edits. Different site sets with different labels require separate audits.

Each changed row carries the old and new count, limit and excess.
A route can acquire a witness and a more generous exception at the same
time. Raising a limit counts as widening even for an unused rule.
By default only excess in the candidate denies the review. Add
`--deny-widening` to deny any increase in a paired comparison. A previously
denied dependency that remains over its limit still denies the candidate.

| Exit | Result |
| --- | --- |
| 0 | `no_violation` under the requested policy |
| 3 | `deny` with `excess`, `widened` or both. The report remains available. |
| 2 | Refusal, including malformed inputs, incomplete coverage, unsupported graph, drift, stale evidence or an insufficient byte budget |

## Read and replay evidence

The full `semaprax.fs-egress.v1` report binds the compiler, Python,
analyzer files, policy and selection bytes, source, graph and revision.
Each side contains its full flow report and policy evaluation. The
evaluation lists unused rules separately. Every distinct source is
compiled twice to check stable graph bytes within a review. Identical
source snapshots share that check. Before publishing, the command
rereads the inputs and tool identities.

`--verify` regenerates the entire full receipt from live inputs and
compares exact bytes, including the final newline. Reuse the same flags
and provide an absolute full receipt path. The file cannot select tools
or inputs. As with other graph reviews, trust the local tools and stable
files during execution. Concurrent edit-and-restore races remain possible.

`--max-bytes` produces `semaprax.fs-egress-brief.v1` after verification.
It includes the decision, reasons, totals, widening count and full
receipt digest. Whole routes follow in order of excess, widening, other
changes and unchanged rows. `before` and `after` contain
`[finding_count, limit, first_finding_index]` or null for an absent route.
The index selects a representative in that side's `flow.findings`
array and is null for an unused rule. `omitted` counts excluded routes.
A brief cannot be used as a replay receipt.

The command caps each source, policy and selection at 1 MiB, each graph
at 16 MiB and full output at 4 MiB. Each selection admits at most 64
reads and 64 writes. Up to 4,096 unique rules are supported. A policy
with duplicate JSON keys, unknown labels or unsupported fields refuses.
