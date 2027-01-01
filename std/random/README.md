# Deterministic random samples

`std.random` is an explicit-state Park–Miller generator for reproducible
simulation. It does not obtain host entropy and is unsuitable for secrets.
Random bytes and UUIDs of the host are separate operations with their own
permit: see [Host Randomness v1](../../docs/HOST-RANDOMNESS-V1.md).
A valid state is an `i64` from 1 through 2147483646. `next_seed` returns the
next state. Pass it to the next call to continue the sequence.

For an inclusive integer interval, `range_supported(low, high)` accepts widths
from 1 through 2147483646. `range_state(seed, low, high, attempts)` accepts a
valid seed and an attempt limit from 1 through 64. Each attempt advances the
state and uses the digit `state - 1`. It rejects the upper tail that would
make the remainder buckets unequal. The return is a positive accepted state,
zero for unsupported bounds, or the negative of the last rejected state if the
attempt limit is exhausted. A negative result can be negated and passed as
the seed of a later retry. Rejected draws have already advanced the stream.
Call `range_value` only with supported bounds and a positive accepted state
from that range. It returns `low + (state - 1) % width`.

For example, with `std.random` in the project manifest, this complete module
samples the inclusive interval −5 through 4. The first draw from state 1 is
16807, so the accepted value is 1. Start the next sample with the returned state.

```semaprax
module example.random;
use function @id("std.random.range_state") from std.random as range_state;
use function @id("std.random.range_value") from std.random as range_value;

@id("example.main")
fn main() -> i64
{
    let state = range_state(1, -5, 4, 1);
    if state > 0 {
        range_value(state, -5, 4)
    } else {
        0
    }
}
```

`sample_bool(seed)` uses `(next_seed(seed) - 1) % 2 == 1`.
`sample_f64(seed, low, high)` requires a valid seed, finite bounds and
`low < high`. It uses `(next_seed(seed) - 1) / 2147483646.0` as its fraction.
The result is in `[low, high)`. If floating-point rounding places the computed
value outside that interval, the result falls back to `low`. The float and
boolean helpers return the sample, so use `next_seed(seed)` as the state for
the next draw.

The integer rejection rule balances the accepted digit buckets. Successive
Park–Miller states are correlated, so samples are not independent. Floating
rounding and the fallback can give representable values different frequencies.
Equal integer bounds form a supported interval of width one. Inverted bounds
and integer widths above 2147483646 are unsupported. Floating equal or
inverted bounds are not admitted.

The older `sample_below(seed, upper)` remains `next_seed(seed) % upper` for
compatibility. It can be biased when the upper bound does not divide the
number of states, and at its maximum upper bound of 2147483647 it cannot
return zero. Use the explicit-state range helpers when their supported bounds
and bounded rejection behavior fit the application.
