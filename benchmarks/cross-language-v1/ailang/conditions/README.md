# Calendar condition pairs and lazy RHS witnesses

This experiment supplements the existing 400-year calendar comparison. It
keeps the original calendar function bodies and contracts and replaces only
`main` in private source snapshots. The selected years 1, 4, 1900 and 2000
supply logical independence pairs for the leap decision's three Boolean
conditions. They test divisibility by 4, non-divisibility by 100, and divisibility by 400. Each
pair changes its selected leaf and the decision while holding the other two
leaf values fixed. One compact returned integer records all four years' three
leaf values and actual calls to the original `leap` function. The interpreter,
native binary, Core Wasm and AILANG evaluator must each return the exact packed
value. Source rewriting refuses if the exact original predicate or entrypoint
has drifted.

Year pairs (1, 4), (4, 1900) and (1900, 2000) isolate the three
conditions in order. All four executions returned 47316. The generated
entry point evaluates the leaf probes independently. The
`evaluated_by_lazy_semantics` masks reconstruct which operands the
language rules select. They cannot establish which instructions executed
inside `leap` or certify general MC/DC coverage.

## Check that lazy evaluation can fail

Two six-case matrices run parameterized `&&` and `||` guards. One right
operand requires a nonzero argument. The second divides by the argument.
For each operator and operand, skipping zero must succeed, reaching zero
must fail for the expected reason, and reaching one must succeed. The
[local run](local.json) records 13 programs on four execution paths. The
four reached failures per path are positive evidence of test sensitivity.

AILANG runs with `--verify-contracts`. Its evaluator choice remains internal
to the CLI. SEMAPRAX runs through its interpreter, a generated native
executable and Core Wasm under the Node harness. For division by zero,
Wasm calls the host division helper and the harness reports its exception as
a trap. The contract check has a distinct failure code. No missing lane
can count as a pass. These controls do not establish AILANG VM coverage.

Use trusted absolute compiler, AILANG v1.1.0, Node and Z3 paths and an existing
private SSD scratch directory. Cases and builds run serially. No full gate is
invoked. The report binds source, binary and tool hashes and stores exact output
hashes and normalized statuses. Offline controls reject changed source,
misreported witnesses and missing lanes.

```sh
python3 -I -B -m unittest discover -s benchmarks/cross-language-v1/ailang/conditions -p test_measure.py
python3 -I -B benchmarks/cross-language-v1/ailang/conditions/measure.py --compiler "$SPX" --ailang "$AILANG" --node "$NODE" --z3 "$Z3" --scratch "$SSD_SCRATCH" > "$SSD_SCRATCH/conditions.json"
```
