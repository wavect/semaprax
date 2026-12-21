# Eight-byte prefix contract model

This standalone experiment models two **distinct unsigned 64-bit words** as
Z3 bit-vectors. Byte zero is least significant. The weak contract admits a
result in 0..7 whenever all bytes below that result match. The maximal
contract additionally requires the byte at the result to differ. The solver
checks universally that the weak answer never exceeds the true prefix, that
the maximal answer equals it, and that this answer always satisfies the
maximal contract. These are UNSAT checks of the negated propositions. Z3 is
trusted and a timeout or unknown result fails the run.

Eight fixed cases put the first unequal byte at each position. An independent
Python byte extraction checks each case. The solver checks the maximal answer
and its uniqueness. For each of positions 1 through 7, removing the clause at
the preceding position admits a shorter answer. The complete contract rejects
it. Clause 7 has no corresponding weakening witness because for distinct words a
prefix of length 7 already implies that byte 7 differs.

Run using a Python environment with `z3-solver` installed.

```sh
python3 -I -B scripts/graph_review/prefix_eight.py > /absolute/path/prefix-eight.json
python3 -I -B scripts/graph_review/prefix_eight.py --verify /absolute/path/prefix-eight.json
python3 -I -B scripts/graph_review/test_prefix_eight.py
```

The compact deterministic JSON records the solver version, fixed witnesses
and outcomes. Replay recomputes every query and compares the complete receipt.
A different solver version requires a fresh receipt. It never trusts a receipt
to select code or execute a command. The experiment
establishes properties of a mathematical model. The [SEMAPRAX execution
check](../../benchmarks/cross-language-v1/rattle/PREFIX_EXECUTION.md) runs
concrete examples separately. Neither proves generated code correct.
