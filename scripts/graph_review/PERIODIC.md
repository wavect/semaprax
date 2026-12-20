# Checking signed divisibility predicates by residue class

This read-only analysis asks whether the selected checked function satisfies
its own postconditions throughout a small periodic fragment. The compiler
produces a fresh standalone graph from exact source bytes. Set `TMPDIR` to
an existing private directory on the SSD before invoking the runner.

```sh
case_dir=benchmarks/cross-language-v1/ailang/calendar
python3 -I -B scripts/graph_review/periodic.py --compiler "$SPX" \
  --source "$case_dir/calendar.spx" --predicate date.leap --consumer date.days \
  > "$TMPDIR/classes.json"
python3 -I -B scripts/graph_review/periodic.py --compiler "$SPX" \
  --source "$case_dir/calendar.spx" --predicate date.leap --consumer date.days \
  --verify "$TMPDIR/classes.json"
SPX="$SPX" python3 -I -B -m unittest discover -s scripts/graph_review -p test_periodic.py
```

The predicate accepts one signed i64, returns bool and has no precondition,
effects or calls. An optional i64 consumer takes a bounded first argument
and the unrestricted signed argument second. Its sole precondition must be
an inclusive range on the first argument with nonnegative literal endpoints.
Its body must call the selected predicate with the second argument. All
selected functions must have explicit IDs and at least one postcondition.
Every checked postcondition must mention the result. Even this restriction
allows tautologies. The postcondition's usefulness is a separate question.

## Why finitely many evaluations suffice for this model

The only permitted use of the unrestricted input is `y % d == 0` or
`y % d != 0` with a positive i64 literal `d`, or passing `y` unchanged
to that predicate. Truncating signed remainder and Euclidean remainder
are zero for exactly the same multiples of `d`, including at the signed
minimum. This argument would fail for a comparison to a nonzero remainder.
The checker rejects those comparisons and all other arithmetic.

Let `P` be the least common multiple of every admitted divisor in both bodies
and all postconditions. Every signed input has a representative in
`0 .. P-1` with identical divisibility answers. Literals, comparisons,
Boolean connectives, empty-statement blocks and conditionals preserve equality
of these answers by structural induction. The bounded input is held fixed.
The predicate is checked first and its return value is reused when checking
the consumer. All operations in the admitted model are total and pure. Both
branches are checked for admission, including unreachable branches. No
representative is discarded because of a failed precondition.

The checker refuses unrecognized syntax, a missing or empty bounded range,
periods outside 2 through 4,096, widths above 256, excessive expressions
and more than 65,536 combined cells. A successful `all_classes_checked`
report commits to the table of values and exits 0. On a violating class
the first representative must also fail a postcondition in the live
interpreter. The counterexample report exits 3. Other refusals exit 1 or
2 for command usage. Replay recomputes from live inputs and compares the
entire receipt. A receipt carries no authority.

This is a finite model check over the compiler graph and a small Python
evaluator. It assumes the trusted compiler, expression representation and
implementation of this translation. It neither extends the
[SMT discharge grammar](../../docs/SMT-DISCHARGE-V1.md) nor issues a solver
certificate. It supplies no general backend correctness claim or permission
to remove guards. In particular, proving a range of 28–31 does not establish
the exact length of any month.
