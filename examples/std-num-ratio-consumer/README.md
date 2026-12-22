# Round signed ratios with `std.num`

This consumer imports four stable IDs from the bundled `std.num` package.
The functions take a signed `i64` numerator and denominator and return an integer.

| Stable ID | Rule | `7 / -2` | `-5 / 2` |
| --- | --- | ---: | ---: |
| `std.num.ratio_floor` | Toward negative infinity | -4 | -3 |
| `std.num.ratio_ceiling` | Toward positive infinity | -3 | -2 |
| `std.num.ratio_trunc` | Toward zero | -3 | -2 |
| `std.num.ratio_nearest_even` | Nearest, with ties to even | -4 | -2 |

Each operation requires a nonzero denominator and rejects `MIN / -1`, whose
quotient is outside `i64`. Both conditions fail as `semaprax.contract.v1`
code 1. Both denominator signs, `MIN / 1` and `MIN / MIN` are admitted.
Nearest-even compares negative magnitudes so that neither negating `MIN`
nor doubling the remainder is necessary. The postconditions bound the
result. The table and tests specify the rounding decision.

Add `std.num = "^0.1.0"` under `[dependencies]` in a scalar Project
and import the needed identity.

```text
use function @id("std.num.ratio_nearest_even") from std.num as nearest_even;
```

The local wrappers expose the bundled functions through scalar web bindings.
The package source, examples and tests live under [`std/num`](../../std/num).

## Focused verification

Use a compiler rebuilt from the current `std/` sources, Python 3.11+ with
assertions enabled, Node, a native C compiler and a private scratch directory.
The focused script runs checks sequentially.

```sh
SPX=/absolute/current-head/semaprax TMPDIR=/absolute/external/scratch \
  python3 examples/std-num-ratio-consumer/verify.py
```

The script checks canonical formatting, linked stable-ID call edges and
relocation, the `SPX-T205` diagnostic for a Boolean divisor, and runtime
precondition failures at the imported declaration. It compares a finite
input set with Python `Fraction` on interpreter, native and fresh Core
Wasm output. Rebuild the compiler after changing the package. Regenerate
the standard-library catalogs with the dedicated ignored test documented
in [Standard Library v1](../../docs/STANDARD-LIBRARY-V1.md) using a private target directory.
