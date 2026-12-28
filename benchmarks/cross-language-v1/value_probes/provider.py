"""Cross-module tuple positions and ordered scalar arguments."""

import random


def fixture(seed: int) -> tuple[dict[str, str], int]:
    rng = random.Random(seed)
    x, y = rng.sample(range(1, 5), 2)
    odd_first = rng.choice((False, True))
    reverse_args = rng.choice((False, True))
    fields = "odd, even" if odd_first else "even, odd"
    args = "pair.1, pair.0" if reverse_args else "pair.0, pair.1"

    # Distinct digits by parity, even when both input positions are swapped.
    # Each reversal exchanges the tens and units positions.
    even, odd = 2 * x, 2 * y + 1
    expected = 10 * odd + even if odd_first != reverse_args else 10 * even + odd

    return {
        "semaprax.toml": '''schema = "semaprax.manifest.v1"

[package]
name = "pairs"
version = "0.1.0"

[modules]
entry = "pairs.app"
sources = ["src/app.spx", "src/consumer.spx", "src/provider.spx", "src/tests.spx"]
tests = ["pairs.tests"]

[exports]
web = ["pairs.main"]
''',
        "src/app.spx": f'''module pairs.app;
use function @id("pairs.combine") from pairs.consumer as combine;
use function @id("pairs.make") from pairs.provider as make;

@id("pairs.main")
fn main() -> i64
{{
    let pair: (i64, i64) = make({x}, {y});
    combine({args})
}}
''',
        "src/provider.spx": f'''module pairs.provider;

@id("pairs.make")
fn make(x: i64, y: i64) -> (i64, i64)
{{
    let even = x * 2;
    let odd = y * 2 + 1;
    ({fields})
}}
''',
        "src/consumer.spx": '''module pairs.consumer;

@id("pairs.combine")
fn combine(tens: i64, units: i64) -> i64
{
    tens * 10 + units
}
''',
        "src/tests.spx": '''module pairs.tests;

@id("pairs.tests.main")
fn main() -> i64
{
    0
}
''',
    }, expected
