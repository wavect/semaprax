# Find all conflicting requirements and compare relaxations

A [single conflict](CONTRADICTION.md) can explain an impossible contract.
Removing a member of that conflict can leave another contradiction in
place. Use `conflict_sets.py` when deciding which changes to investigate.
It checks each proposed deletion against **all remaining requirements**
of one checked function and then projects the effect on its body and
postconditions. This read-only analysis never edits a source file.

Use the [scalar proof environment](BODY_PROOF.md), absolute paths and
private scratch space. Choose a persistent function ID.

```sh
conflicts() {
  "$PYTHON" -I -B scripts/graph_review/conflict_sets.py \
    --compiler "$SPX" --source "$SOURCE" --scratch "$SCRATCH" \
    --root "$STABLE_ID" "$@"
}
conflicts > "$SCRATCH/sets.json"
conflicts --verify "$SCRATCH/sets.json" --compact --max-bytes 4096
```

## Reading the result

Consider these requirements on an integer identity function promising to
return zero.

| Index | Requirement |
| --- | --- |
| 0 | `x >= 0` |
| 1 | `x < 0` |
| 2 | `x == 0` |
| 3 | `x != 42` |

Both `[0,1]` and `[1,2]` conflict. Removing only requirement 0 still
leaves `[1,2]`. There are two subset-minimal ways to restore a safe,
nonempty domain.

* Removing 1 admits zero. The hypothetical body meets its guarantee.
* Removing 0 and 2 admits negative inputs. The hypothetical body violates
  its guarantee.

The two choices are incomparable by inclusion. `minimum_deletions` is 1.
A small change can still weaken a contract dangerously. For example,
removing a nonzero guard can expose division by zero in the body.

The full report uses zero-based indices into `analysis.clauses`, the
ordered checked expression IDs for this revision. Both `conflicts` and
`choices` are ordered by cardinality, then by index sequence. Each
`choices` row records the removed indices, a concrete argument vector
in declaration order, and a hypothetical `projection`. The latter runs
the original scalar proof procedure on a private function node retaining
the other requirements. A refutation includes the first failing body or
postcondition obligation and a counterexample. An otherwise successful
body with no postcondition is incomplete.

A projection is solver evidence about that hypothetical function only.
Its counterexample has no interpreter replay against edited source.
A relaxation can admit inputs that callers or the author intended to
exclude. Check an actual candidate with the compiler and
[compare it to the original](AGAINST.md) before relying on any edit.

## Completeness and safety

The original body proof must establish an impossible domain. The search
enumerates at most eight top-level requirements (256 subsets), keeping
source order. Conjuncts inside an expression remain together. For each
subset, an already classified prefix either determines the result or
provides the conditions for checking the next requirement. An unreachable
suffix cannot alter an earlier conflict or evaluation fault. A reachable
requirement must be safe for **every** input admitted by the prefix.
The three counts partition the subsets into satisfiable, conflicting and
unsafe. An unsafe subset qualifies as neither a conflict nor a solution.

The search tests inclusion against all smaller qualifying sets. Deleting
a guard can leave unsafe intermediate sets, so checking immediate neighbors
alone would be insufficient. Every emitted witness is checked by substituting
its decoded Boolean and signed integer values into the retained safety and
truth conditions. This shares the scalar lowering and the trusted solver.
The search uses at most 511 initial solver queries, then one bounded scalar
proof per minimal deletion choice. It checks a 20-second elapsed budget
between queries and around projections. An in-progress solver call or
projection can finish after the deadline. The initial module proof and
tool identity checks are outside that budget.

An explained or satisfiable domain exits 0. Unknown answers, unsupported
targets in the scalar profile, unsafe original requirements or an expired
search return `inconclusive` and exit 4 with no partial choices. Invalid
input, stale evidence, drift or oversized output exits 2 without a report.
Only a full receipt can be passed to `--verify`. Replay recomputes the
proof and choices and compares the entire canonical receipt, including
source, compiler and tool identities. The compact view retains all sets,
counts and projection statuses with a full receipt digest. Both forms
are limited to 4 MiB and honor the selected output budget.
