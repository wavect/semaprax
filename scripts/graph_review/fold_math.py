"""Bounded arithmetic proof for a countdown affine fold, without a solver."""

I64_MAX = (1 << 63) - 1
MAX_COUNT = 1 << 24


# A tuple (a,b,c,k) represents x' = a*x + b*t + c (mod m),
# t' = t-k. Compose after(before(x,t)) and exponentiate by squaring.
def compose(after, before, modulus):
    a, b, c, k = after
    d, e, f, j = before
    return (
        a * d % modulus,
        (a * e + b) % modulus,
        (a * f - b * j + c) % modulus,
        k + j,
    )


def step(multiplier, modulus, increment):
    return (
        (multiplier % modulus, 1 % modulus, (-1) % modulus, 1)
        if increment is None
        else (multiplier % modulus, 0, increment % modulus, 1)
    )


def prove(count, multiplier, modulus, increment=None):
    """Return exact low-residue coefficients for every admitted initial seed.

    Each step decrements count, then sets acc to
    (acc * multiplier + count) % modulus, or adds the supplied fixed
    increment. Inputs must be literal integers.
    """
    if (
        type(count) is not int
        or type(multiplier) is not int
        or type(modulus) is not int
        or not 0 <= count <= MAX_COUNT
        or not 0 <= multiplier <= I64_MAX
        or not 1 <= modulus <= I64_MAX
        or (
            increment is not None
            and (type(increment) is not int or not 0 <= increment <= I64_MAX)
        )
    ):
        raise ValueError("fold arguments outside admitted bounds")
    # Every residue is an admitted seed; later counters are no larger.
    product_max = (modulus - 1) * multiplier if count else 0
    sum_max = (
        product_max + (count - 1 if increment is None else increment) if count else 0
    )
    if sum_max > I64_MAX:
        raise ValueError("fold arithmetic may overflow i64")

    result = (1 % modulus, 0, 0, 0)
    power = step(multiplier, modulus, increment)
    remaining = count
    while remaining:
        if remaining & 1:
            result = compose(power, result, modulus)
        remaining //= 2
        if remaining:
            power = compose(power, power, modulus)
    scale, term, constant, _ = result
    offset = (term * count + constant) % modulus
    proof = dict(
        count=str(count),
        multiplier=str(multiplier),
        modulus=str(modulus),
        seed_min="0",
        seed_max=str(modulus - 1),
        product_min="0",
        product_max=str(product_max),
        sum_min="0",
        sum_max=str(sum_max),
        result_min="0",
        result_max=str(modulus - 1),
        scale=str(scale),
        offset=str(offset),
    )
    if increment is not None:
        proof["increment"] = str(increment)
    return proof
