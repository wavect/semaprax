"""Matched binary trees with U32 arithmetic and a separate result oracle."""

from textwrap import indent

_MOD = 1 << 32


def _check(depth: int, steps: int, skewed: bool) -> None:
    if not 0 <= depth <= 12 or not 0 <= steps * (8 if skewed else 1) < 1 << 30:
        raise ValueError("depth outside 0..12 or fold count outside checked square range")


def _fold(name: str, steps: int) -> str:
    return f'''@id("split.{name}")
fn {name}(seed: i64) -> i64
{{
    let mut acc = seed;
    let mut count = {steps};
    while count > 0 {{
        count = count - 1;
        acc = (acc * 31 + count * count) % 4294967296;
    }}
    acc
}}'''


def semaprax(depth: int, steps: int, skewed: bool, parallel: bool) -> str:
    _check(depth, steps, skewed)
    folds = _fold("fold", steps)
    leaf = "fold(seed)"
    if skewed:
        folds += "\n\n" + _fold("heavy_fold", 8 * steps)
        leaf = f"if seed == {1 << depth} {{ heavy_fold(seed) }} else {{ fold(seed) }}"
    calls = """let a = tree(smaller, left_seed);
let b = tree(smaller, right_seed);
let result_sum = combine(a, b);"""
    if parallel:
        block = "tasks {\n" + indent(calls + "\njoin result_sum", "    ") + "\n}"
    else:
        block = calls + "\nresult_sum"
    return f'''module split;

{folds}

@id("split.leaf")
fn leaf(seed: i64) -> i64
{{
    {leaf}
}}

@id("split.combine")
fn combine(left: i64, right: i64) -> i64
{{
    (left * 3 + right) % 4294967296
}}

@id("split.tree")
fn tree(depth: i64, seed: i64) -> i64
    requires depth >= 0 && depth <= 12
    decreases depth
{{
    if depth == 0 {{
        leaf(seed)
    }} else {{
        let smaller = depth - 1;
        let left_seed = seed * 2;
        let right_seed = left_seed + 1;
{indent(block, "        ")}
    }}
}}

@id("split.main")
fn main() -> i64
{{
    tree({depth}, 1)
}}
'''


def bend(depth: int, steps: int, skewed: bool, parallel: bool) -> str:
    _check(depth, steps, skewed)
    leaf = """def leaf(seed: U32) -> U32:
  fold(seed)"""
    if skewed:
        leaf = f"""def heavy_fold(seed: U32) -> U32:
  walk({8 * steps}n, seed)

def choose(heavy: Bool, seed: U32) -> U32:
  match heavy:
    case True{{}}:
      heavy_fold(seed)
    case False{{}}:
      fold(seed)

def leaf(+seed: U32) -> U32:
  choose(U32.is_eq(seed, {1 << depth}), seed)"""
    left, right = "tree(smaller, left_seed)", "tree(smaller, right_seed)"
    calls = f"a b = {left} {right}" if parallel else f"a = {left}\nb = {right}"
    return f'''import Base

def step(+n: U32, acc: U32) -> U32:
  ((acc * 31 : U32) + (n * n : U32) : U32)

def walk(count: Nat, acc: U32) -> U32:
  match count:
    case 0n:
      acc
    case 1n+(+rest):
      walk(rest, step(U32.from_nat(rest), acc))

def fold(seed: U32) -> U32:
  walk({steps}n, seed)

{leaf}

def combine(left: U32, right: U32) -> U32:
  ((left * 3 : U32) + right : U32)

def tree(depth: Nat, seed: U32) -> U32:
  match depth:
    case 0n:
      leaf(seed)
    case 1n+(+smaller):
      +left_seed = (seed * 2 : U32)
      right_seed = (left_seed + 1 : U32)
{indent(calls, "      ")}
      combine(a, b)

def main() -> IO(Unit):
  IO.print(U32.show(tree({depth}n, 1)))
'''


def _coefficients(n: int) -> tuple[int, int]:
    # Independent arithmetic over Python integers. The multiplier on the
    # seed is 31**n. Each squared countdown contributes j**2 * 31**j.
    offset, power = 0, 1
    for j in range(n):
        offset = (offset + j * j * power) % _MOD
        power = power * 31 % _MOD
    return power, offset


def expected(depth: int, steps: int, skewed: bool) -> int:
    _check(depth, steps, skewed)
    first = 1 << depth
    scale, offset = _coefficients(steps)
    rows = [(scale * seed + offset) % _MOD for seed in range(first, first * 2)]
    if skewed:
        scale, offset = _coefficients(steps * 8)
        rows[0] = (scale * first + offset) % _MOD
    while len(rows) > 1:
        rows = [(3 * a + b) % _MOD for a, b in zip(rows[::2], rows[1::2])]
    return rows[0]
