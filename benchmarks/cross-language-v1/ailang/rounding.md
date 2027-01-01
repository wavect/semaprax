# Does adding one increase a binary64 number?

At 9,007,199,254,740,992 (2⁵³), the next larger representable binary64
number is two units away. Adding one lands halfway between them.
Round-to-nearest with ties to even returns the starting value.

The [AILANG input](rounding.ail) and [SEMAPRAX input](rounding.spx)
both fix the argument to 2⁵³ and promise `result > x`.

| Local observation | Outcome |
| --- | --- |
| AILANG 1.10.0, static | Verified one obligation, exit 0. The evidence identifies `float_sort: Real` and `runtime_equivalence: not_established`. |
| AILANG, unchecked run | Returned `9007199254740992.0`, exit 0. |
| AILANG, runtime checks | Reported a failed guarantee in `increment`, exit 1. |
| SEMAPRAX, binary64 contract check | Refuted the guarantee and replayed the failure on argument bits `4340000000000000`, exit 3. |

The real-number result follows from its stated model. The gap is relevant
when an agent needs a guarantee about the executable. The argument is finite
and ordinary. Excluding NaN and infinity cannot fix this rounding case.
The [SEMAPRAX regression](../../../scripts/graph_review/test_float_contracts.py)
also checks the true guarantee `result == x` under the same requirement.

One invocation of the released AILANG static checker took 0.07 seconds
and emitted 1,098 JSON bytes. The local SEMAPRAX development CLI immediately
after linking took 11.68 seconds elapsed, with 0.34 user and 0.22 system
seconds, and emitted 754 bytes including the replayed failure. The reason
for the wall-time gap was not isolated. These are individual observations
with different build profiles, solver work and replay requirements.

## Reproduce

Use private copies of both files. Run the static checks before adding
the AILANG entry point.

```sh
ailang check rounding.ail
ailang verify --json --strict --int-model=int64 rounding.ail
semaprax verify --contracts rounding.spx --solver "$PYTHON" --scratch "$TMPDIR" --explain
```

Append this line to the private AILANG copy.

```ailang
export pure func main() -> float { increment(9007199254740992.0) }
```

```sh
ailang run --entry main rounding.ail
ailang run --verify-contracts --entry main rounding.ail
```

The [manifest trial](manifest_names.md) describes the local hardware,
network-denied AILANG environment, solver versions and development build
profile. The SEMAPRAX [verification scope](../../../scripts/graph_review/VERIFY-CONTRACTS.md#verify-binary64-contracts)
covers the checked graph and interpreter. Native and WebAssembly execution
were outside this comparison.
