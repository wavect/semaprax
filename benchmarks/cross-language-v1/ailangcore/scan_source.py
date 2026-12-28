"""Matched sorted map scans with a cold ASCII payload and an independent oracle."""

MODULUS = 1_000_000_007


def _dimensions(rows: int, repeats: int) -> None:
    if not (1 <= rows <= 8192 and 1 <= repeats <= 8192):
        raise ValueError("rows and repeats must each be in 1..8192")


def phases(rows: int) -> tuple[int, int]:
    """Weight each sorted rank directly. Only the first value changes."""
    _dimensions(rows, 1)
    before = sum(
        key * pow(257, rows - key, MODULUS) for key in range(1, rows + 1)
    )
    after = before + rows * pow(257, rows - 1, MODULUS)
    return before % MODULUS, after % MODULUS


def expected(rows: int, repeats: int) -> int:
    """Weight each pass in execution order."""
    _dimensions(rows, repeats)
    before, after = phases(rows)
    weights = sum(pow(263, i, MODULUS) for i in range(repeats))
    return (before * pow(263, repeats, MODULUS) + after) * weights % MODULUS


def source(mode: str, rows: int, cold: int, repeats: int) -> str:
    """Emit two phases of repeats scans each. Resource limits still apply."""
    _dimensions(rows, repeats)
    if not 0 <= cold <= 131_072:
        raise ValueError("cold must be in 0..131072 bytes")
    if mode == "values":
        visit, field = "r in m.values()", "r.hot"
    elif mode == "keys":
        visit, field = "k in m.keys()", "m[k].hot"
    else:
        raise ValueError("mode must be values or keys")

    # Reverse insertion separates physical and sorted order. Both Horner folds
    # reduce after each step, keeping every intermediate below 264 * MODULUS.
    return f'''module scan;

@id("scan.row")
record R {{
    @id("scan.hot") hot: i64,
    @id("scan.cold") cold: string,
    @id("scan.x") x: i64,
    @id("scan.y") y: i64,
    @id("scan.z") z: i64,
}}

@id("scan.pass")
fn scan(m: Map<i64, R>) -> i64 {{
    let mut h = 0;
    for {visit} {{
        h = (h * 257 + {field}) % {MODULUS};
    }}
    h
}}

@id("app.main")
fn main() -> i64 {{
    let mut m: Map<i64, R> = {{}};
    for i in 0..{rows} {{
        let k = {rows} - i;
        m[k] = R {{ hot: k, cold: "{'x' * cold}", x: i, y: k + 1, z: k * k }};
    }}
    let mut total = 0;
    for _ in 0..{repeats} {{
        total = (total * 263 + scan(m)) % {MODULUS};
    }}
    m[1].hot = {rows + 1};
    for _ in 0..{repeats} {{
        total = (total * 263 + scan(m)) % {MODULUS};
    }}
    total
}}
'''
