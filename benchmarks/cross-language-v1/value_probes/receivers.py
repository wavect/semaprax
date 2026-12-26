"""Small deterministic probes for mutable class receivers and scalar generics."""

import random


def fixture(seed: int) -> tuple[str, int]:
    """Return one effect-free program and its independently calculated value."""
    rng = random.Random(seed)
    lines = [
        """module probe.receivers;

@id("probe.relay")
fn relay<T>(value: T) -> T { value }

@id("probe.counter")
class Counter {
    @id("probe.counter.n")
    n: i64,
    @id("probe.counter.push")
    fn push(self: Counter, digit: i64) -> i64 {
        self.n = 2 * self.n + digit;
        self.n
    }
}

@id("probe.main")
fn main() -> i64 {"""
    ]
    expected = 0
    # Exercise both bool values in every program. The receivers get the same
    # two distinct digits in opposite orders, interleaved within each case.
    for i, flag in enumerate(rng.sample([True, False], 2)):
        x, y = rng.randrange(2), rng.randrange(2, 4)
        a, b = rng.sample([1, 2], 2)
        lines.extend([
            f"    let mut left{i} = Counter {{ n: {x} }};",
            f"    let mut right{i} = Counter {{ n: {y} }};",
            f"    let digit{i} = relay<i64>({a});",
            f"    let flag{i} = relay<bool>({str(flag).lower()});",
            f"    let first{i} = left{i}.push(digit{i});",
            f"    right{i}.push({b});",
            f"    left{i}.push({b});",
            f"    right{i}.push(digit{i});",
            f"    let extra{i} = if flag{i} {{ left{i}.n }} else {{ right{i}.n }};",
            f"    let score{i} = first{i} + left{i}.n + right{i}.n + extra{i};",
        ])
        # Closed forms retain the first return and both final states without
        # replaying the method calls. Each positive score is at most 4+9+17+17.
        left = 4 * x + 2 * a + b
        right = 4 * y + 2 * b + a
        expected += 2 * x + a + left + right + (left if flag else right)
    lines.extend(["    score0 + score1", "}"])
    return "\n".join(lines) + "\n", expected
