"""Deterministic pure-scalar task graph inputs and an independent oracle.

``generate(shape, iterations)`` returns a ``Case`` with ``task_source``,
``sequential_source``, and integer ``expected``.  Shapes are ``wide`` (16
independent leaves reduced by a balanced tree), ``deep`` (31 dependent
leaves), and ``skewed`` (the wide topology with one expensive leaf).
``iterations`` is the literal step count of ``compute``.  The skewed shape
calls ``heavy`` once, which takes eight times as many steps.  All 31 calls
contribute to the joined value.  Both sources use exactly the same calls,
arguments, and declaration order; only the tasks block versus ordinary
immutable bindings differs.  No files are written.

Each leaf is a bounded countdown fold from docs/SCOPED-PAIR-V1.md: one i64
parameter and a literal step count of at most 16,777,216.  The update squares
the accumulator, so the native affine shortcut cannot replace the loop.

The Python oracle evaluates the graph and the loop directly, independently of
any SEMAPRAX runtime.  Every leaf seed is below the modulus, so the largest
intermediate is below 2**40.
"""

from dataclasses import dataclass


@dataclass(frozen=True)
class Case:
    task_source: str
    sequential_source: str
    expected: int


SHAPES = ("wide", "deep", "skewed")
_MODULUS = 1000003
_SKEW = 8
MAX_ITERATIONS = (1 << 24) // _SKEW


def _leaf(seed: int, steps: int) -> int:
    state = seed
    for count in range(steps - 1, -1, -1):
        state = (state * state + count % 97 + 13) % _MODULUS
    return state


def _fold(name: str, steps: int) -> str:
    return f'''@id("benchmark.{name}")
fn {name}(seed: i64) -> i64
{{
    let mut acc = seed;
    let mut count = {steps};
    while count > 0 {{
        count = count - 1;
        acc = (acc * acc + count % 97 + 13) % {_MODULUS};
        0
    }}
    acc
}}

'''


def generate(shape: str, iterations: int, repetitions: int = 1) -> Case:
    """Generate one matched pair; reject unknown shapes and unsafe sizes."""
    if shape not in SHAPES:
        raise ValueError("shape must be wide, deep, or skewed")
    if type(iterations) is not int or not 1 <= iterations <= MAX_ITERATIONS:
        raise ValueError(f"iterations must be an integer in 1..{MAX_ITERATIONS}")

    if type(repetitions) is not int or not 1 <= repetitions <= 100_000:
        raise ValueError("repetitions must be an integer in 1..100000")
    if repetitions != 1 and (shape != "deep" or repetitions * iterations > 100_000):
        raise ValueError("repeated runs require deep and at most 100000 iterations per leaf overall")

    steps = {"compute": iterations}
    if shape == "skewed":
        steps["heavy"] = iterations * _SKEW

    # Each tuple is a name, callee and arguments. Integers are literals and
    # strings name earlier results; both are legal direct task arguments.
    calls = []
    if shape == "deep":
        for i in range(31):
            calls.append((f"n{i}", "compute", (1 if i == 0 else f"n{i - 1}",)))
    else:
        for i in range(16):
            leaf = "heavy" if shape == "skewed" and i == 0 else "compute"
            calls.append((f"n{i}", leaf, (i + 1,)))
        level = [f"n{i}" for i in range(16)]
        next_index = 16
        while len(level) > 1:
            next_level = []
            for i in range(0, len(level), 2):
                name = f"n{next_index}"
                calls.append((name, "combine", (level[i], level[i + 1])))
                next_level.append(name)
                next_index += 1
            level = next_level

    values = {}
    for name, function, args in calls:
        inputs = [values[arg] if isinstance(arg, str) else arg for arg in args]
        if function == "combine":
            values[name] = sum(inputs) % _MODULUS
        else:
            values[name] = _leaf(inputs[0], steps[function])

    prelude = "module benchmark.task_graph;\n\n" + "".join(
        _fold(name, count) for name, count in steps.items()
    )
    if shape != "deep":
        prelude += f'''@id("benchmark.combine")
fn combine(left: i64, right: i64) -> i64
{{
    (left + right) % {_MODULUS}
}}

'''
    prelude += '''@id("benchmark.main")
fn main() -> i64
{
'''
    bindings = [f"let {name} = {function}({', '.join(map(str, args))});"
                for name, function, args in calls]
    result = calls[-1][0]
    task_source = prelude + "    tasks {\n" + "".join(
        f"        {binding}\n" for binding in bindings
    ) + f"        join {result}\n    }}\n}}\n"
    sequential_source = prelude + "".join(
        f"    {binding}\n" for binding in bindings
    ) + f"    {result}\n}}\n"
    expected = values[result]
    if repetitions > 1:
        # Feed the previous result into the next call. Constant independent
        # inputs would allow an optimizer to hoist the chain out of the loop.
        def repeat(source):
            inner = source.replace(
                '@id("benchmark.main")\nfn main()', '@id("benchmark.chain")\nfn chain(input: i64)'
            ).replace("compute(1);", "compute(input);")
            return inner + f"""\n@id("benchmark.main")
fn main() -> i64
{{
    let mut remaining = {repetitions};
    let mut result = 1;
    while remaining > 0 {{
        result = chain(result);
        remaining = remaining - 1;
        0
    }}
    result
}}
"""
        task_source, sequential_source = repeat(task_source), repeat(sequential_source)
        for _ in range((repetitions - 1) * len(calls)):
            expected = _leaf(expected, iterations)
    return Case(task_source, sequential_source, expected)
