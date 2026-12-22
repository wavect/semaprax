# Concrete argument mutation replay

Choose a pure persistent root with up to four value parameters of type
`bool` or `i64` and a result of either type. Supply a checked baseline
and a candidate whose only change is the body of one reachable helper.
Contract dependencies must stay identical. Use canonical signed decimal
integers or `true` and `false`. The baseline must return.

```sh
python3 -I -B scripts/graph_review/mutation_args.py \
  --compiler /absolute/path/to/semaprax \
  --baseline /absolute/path/to/base.spx \
  --candidate /absolute/path/to/candidate.spx \
  --root demo.root --target demo.helper --arg 2 --arg true \
  --scratch /absolute/path/to/private-scratch > /absolute/path/to/receipt.json
```

The interpreter accepts concrete arguments directly. The contract trace
requires a zero-argument i64 entry, so the tool adds a private caller and
checks the new graph against the original. It records both source,
graph and revision digests. A failure is attributed only when the
complete trace agrees with the direct outcome and identifies exactly
one failed postcondition in the reachable graph. A Boolean return is
converted to 1 or 0 only in the private caller.

Use `--verify /absolute/path/to/receipt.json` to rerun the analysis and
require exact receipt bytes. Exit 0 means the failure was attributed to
the root or a callee. Exit 4 reports another candidate outcome. Exit 2
refuses invalid input, drift, a stale receipt or an unsupported trace.
The report describes one argument vector and grants no authority.

For the focused live tests, use an existing compiler and private scratch
directory.

```sh
cd scripts/graph_review
SPX=/absolute/path/to/semaprax TMPDIR=/absolute/path/to/private-scratch python3 -B -m unittest test_mutation_args
```
