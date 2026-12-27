# Can individually redundant clauses matter together?

Run a read-only review of one persistent function in a trusted, checked
standalone module. Supply an absolute compiler path and a private `TMPDIR`.

```sh
python3 -IB scripts/graph_review/joint_strength.py --compiler "$SPX" \
  --source "$SOURCE" --function demo.copy
SPX="$SPX" python3 -IB -m unittest discover -s scripts/graph_review -p test_joint_strength.py
```

The `semaprax.joint-strength.v1` report binds source, checked graph, revision,
compiler, review scripts, function and signature. `individual` contains the
existing [strength analysis](AGAINST.md). Each list in `joint` considers
only its individually redundant clauses. Indices start at zero. Essential
and vacuous clauses stay in place. The two questions are independent.

- For `requires`, does removing every candidate admit a new input? Keep
  postconditions fixed. A newly admitted input can lack a feasible result.
- For `ensures`, does removing every candidate permit a new input/result
  pair? Only inputs satisfying the original preconditions count.

A `widens` row gives a minimum-cardinality removal set in `minimum` and
the first representative `witness` for it, with positional `args` and,
for postconditions, a candidate `result`. For two copies of
`ensures result == x` on an otherwise unconstrained identity function,
either copy alone preserves the promise. Removing both permits a different
result. `unchanged` means even dropping all candidates leaves that relation
intact. `no_candidates` means none qualified. `empty_domain` takes precedence
when the original requirements admit no input. Infeasibility on some
admitted input remains visible in `individual.status`.

## Why the minimum is exact in this profile

For any rejected valuation, let F contain exactly the indices of its false
clauses. Deleting D admits the valuation if and only if D contains F.
If any member of F is ineligible, no candidate deletion can admit it.
Otherwise F itself is the smallest deletion for that valuation. Minimize
these nonempty sets by cardinality, then by ascending index lists in
lexicographic order. Every removal that widens the relation must admit
at least one such valuation, so no smaller removal can widen it.

The [scalar order cells](AGAINST.md#finite-analysis-over-the-full-scalar-order-domain)
preserve every clause's truth at once, including ties and signed endpoints.
This also covers [checked constant arithmetic](CONTRACT_ORDER.md#constant-only-arithmetic).
Both lists are validated before enumeration. Two full strength bounds are
charged up front against one eight-million-unit limit, even with no candidates.
Exit 0 means the review completed. Unsupported input, drift or exhausted
budgets exit 1 without a report. Invalid CLI syntax exits 2.

This analysis never edits the contract or runs the function. A witness
describes permitted behavior. It grants no authority and establishes no
body correctness, intended policy or cost advantage. The [threat model](THREAT_MODEL.md)
applies to the trusted compiler and local tools.
