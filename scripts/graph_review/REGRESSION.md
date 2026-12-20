# Replay one reduced property failure

Use `regression.py` to check whether a proposed repair returns on the exact
input where a postcondition failed. It requires a full
[property witness](../../docs/PROPERTY-WITNESS-V1.md), the original file,
the original options and two explicitly selected trusted programs. Use Python
3.11+ and absolute executable paths. Set `TMPDIR` to private scratch space.

From the repository root, collect a full receipt and then replay it.
Here `WITNESS` points to the built `property_witness` example, `SPX` to
the SEMAPRAX CLI and `RECEIPT` to a fresh file in the scratch directory.

```sh
dir=benchmarks/cross-language-v1/kodo/property_comparison
"$WITNESS" "$dir/broken.spx" probe.identity --range x=0..1000 \
  --max-cases 16 --seed 42 --max-probes 256 > "$RECEIPT"
python3 -I -B scripts/graph_review/regression.py "$dir/broken.spx" \
  --compiler "$SPX" --witness "$WITNESS" --receipt "$RECEIPT" \
  --root probe.identity --range x=0..1000 --max-cases 16 --seed 42 \
  --max-probes 256 --candidate "$dir/valid.spx"
```

The first command records the counterexample in ordinary reporting mode.
The second regenerates it in strict verification mode. Repeat `--range`
and supply `--product` or `--coupled` when the witness used those options.
Brief reports and suite receipts are outside this route.

| Exit | Meaning |
| --- | --- |
| 0 | `returned_on_case`. The candidate returned under the guarded contract. |
| 1 | Refused, including drift, changed interface, invalid receipt or an unreproduced original failure. |
| 2 | Invalid command arguments. |
| 3 | `reproduced` on the original alone, or `postcondition_failure` on the candidate. |
| 4 | `other_failure`, including an arithmetic failure or interpreter exhaustion. |

## Evidence and authority

The tool snapshots bounded source and evidence files, copies them under fixed
names in a private temporary directory and runs the supplied tools without
a shell. Only a fresh full witness matching the opaque receipt byte for byte
can supply arguments. It checks revision, source digest, parameter names,
postcondition index and an independent interpreter response bound to the
source, typed arguments and selected function. Files and executable identities
are checked again before the `semaprax.property-regression.v1` response.
No receipt selects a command, changes source or authorizes a repair.

This route accepts persistent, pure, by-value scalar functions in checked v10
and v15 module graphs. The reachable interface digest binds identities,
parameters, result, effects, call dependencies and contract trees. A function
used in a contract has its implementation bound too, including transitive
callees. Changing such a helper needs a separate review. Other implementation
bodies can change. Unrelated declarations are outside this guard.

The input above reduces to `101`. The interpreter reports contract domain
code 2 on the original and returns `101` on the repaired fixture.
`ensures_index` comes from the witness. The interpreter status alone cannot
identify a particular failed clause or callee. A successful replay covers only
this case and says nothing about untested values or native code generation.
