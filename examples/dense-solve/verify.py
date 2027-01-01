"""Check the SEMAPRAX dense solver against exact rational arithmetic.

Set SPX to the CLI executable. Needs Python 3, a C11 compiler and Node.
"""

import os
import re
import shutil
import subprocess
import sys
from fractions import Fraction
from pathlib import Path
from tempfile import TemporaryDirectory

PROJECT = Path(__file__).resolve().parent
UNIT = Fraction(1, 2**53)
FLOOR = Fraction(1, 2**40)
TOLERANCE = 2.0**-44

APP = """module dense.app;
use type @id("dense.solve.solution") from dense.solve as Solution;
use function @id("dense.solve.solve") from dense.solve as solve;
permit { process.stdout.write }
"""

CASE = """

@id("dense.app.case-{index}")
fn case_{index}() -> i64
    uses {{ process.stdout.write }}
{{
    println("begin");
    let a = vec_of<f64>({a});
    let b = vec_of<f64>({b});
    let answer = solve({n}usize, a, b, {tolerance});
    let error: f64 = answer.backward_error;
    let rcond: f64 = answer.rcond;
    println(string_format("{{}} {{}} {{}}", answer.status, error, rcond));
    let count = vec_len<f64>(answer.x);
    let mut i = 0usize;
    while i < count {{
        let value: f64 = vec_get<f64>(answer.x, i);
        println(string_format("{{}}", value));
        i = i + 1usize;
        0
    }}
    0
}}
"""

PAGE = """import { readFileSync } from "node:fs";
import { instantiateBytes } from "./web/semaprax.js";
const { instance, output } = await instantiateBytes(readFileSync("web/app.wasm"), { args: [] });
const value = instance.exports.semaprax_main();
if (Number(value) !== 0) throw new Error(`main returned ${value}`);
process.stdout.write(new TextDecoder().decode(output().stdout));
"""


def run(*args, cwd=None):
    done = subprocess.run(
        [str(arg) for arg in args], cwd=cwd, text=True, capture_output=True, timeout=180
    )
    if done.returncode != 0:
        raise AssertionError((args, done.returncode, done.stdout, done.stderr))
    return done


def inverse(rows):
    """Gauss-Jordan over the rationals. Return None for a singular matrix."""
    n = len(rows)
    work = [list(row) + [Fraction(i == j) for j in range(n)] for i, row in enumerate(rows)]
    for k in range(n):
        pivot = next((i for i in range(k, n) if work[i][k]), None)
        if pivot is None:
            return None
        work[k], work[pivot] = work[pivot], work[k]
        head = work[k][k]
        work[k] = [value / head for value in work[k]]
        for i in range(n):
            factor = work[i][k]
            if i != k and factor:
                work[i] = [p - factor * q for p, q in zip(work[i], work[k])]
    return [row[n:] for row in work]


def norm(rows):
    return max(sum(map(abs, row)) for row in rows)


def equilibrated(rows):
    """Scale each row by the power of two that puts its maximum in [1, 2)."""
    scaled = []
    for row in rows:
        largest = max(map(abs, row))
        scale = Fraction(1)
        while largest and largest * scale >= 2:
            scale /= 2
        while largest and largest * scale < 1:
            scale *= 2
        scaled.append([value * scale for value in row])
    return scaled


def exact_backward_error(rows, side, x):
    size = max(map(abs, x))
    errors = []
    for row, right in zip(rows, side):
        rest = abs(right - sum(p * q for p, q in zip(row, x)))
        bound = sum(map(abs, row)) * size + abs(right)
        errors.append(rest / bound if bound else rest)
    return max(errors)


def check(name, n, a, b, status, text):
    lines = text.split("\n")
    assert lines.pop() == "", (name, text)
    code, error, rcond = lines[0].split()
    assert int(code) == status, (name, text)
    assert len(lines) - 1 == (n if status == 0 else 0), (name, text)
    if status != 0:
        return f"{name}: n={n} status={status} rcond={rcond}"

    rows = [[Fraction(value) for value in a[i * n : (i + 1) * n]] for i in range(n)]
    side = [Fraction(value) for value in b]
    exact = [sum(p * q for p, q in zip(row, side)) for row in inverse(rows)]
    x = [Fraction(float(line)) for line in lines[1:]]

    # The program rounds its residual. Its error stays within (n + 3) units,
    # doubled here for the rounding of the bound and of the quotient.
    reference = exact_backward_error(rows, side, x)
    slack = 2 * (n + 3) * UNIT
    assert abs(Fraction(float(error)) - reference) <= slack, (name, error, float(reference))
    assert reference <= Fraction(TOLERANCE) + slack, (name, float(reference))

    scaled = equilibrated(rows)
    condition = norm(scaled) * norm(inverse(scaled))
    estimate = 1 / Fraction(float(rcond))
    assert condition / 2 <= estimate <= condition * 2, (name, rcond, float(condition))

    # The forward bound for a row-wise backward error e is 2 K e / (1 - K e).
    product = condition * reference
    assert product < 1, (name, float(product))
    distance = max(abs(p - q) for p, q in zip(x, exact))
    assert distance <= 2 * product / (1 - product) * max(map(abs, exact)), (name, float(distance))
    return (
        f"{name}: n={n} backward_error={float(reference):.3g} "
        f"condition={float(condition):.3g} distance={float(distance):.3g}"
    )


def generated(n, seed):
    """Small integers from a fixed generator, with a zero first pivot.

    One cell of each row and column exceeds the sum of the others in its row.
    These cells lie off the diagonal, so the system is nonsingular but needs
    row exchanges.
    """
    values = []
    for _ in range(n * n + n):
        seed = (seed * 1103 + 12345) % 1000003
        values.append(float(seed % 19 - 9))
    values[0] = 0.0
    for i in range(n):
        values[i * n + (i + 1) % n] += 10.0 * n
    return values[: n * n], values[n * n :]


def hilbert(n):
    return [1.0 / (i + j + 1) for i in range(n) for j in range(n)], [1.0] * n


def cases():
    yield "exchange", 2, [0.0, 2.0, 1.0, 1.0], [4.0, 3.0], TOLERANCE, 0
    for n in (2, 4, 8, 16):
        a, b = generated(n, 7)
        yield f"generated-{n}", n, a, b, TOLERANCE, 0
    a, b = generated(8, 7)
    shifts = [2.0 ** (40 * (i % 3 - 1)) for i in range(8)]
    a = [value * shifts[i // 8] for i, value in enumerate(a)]
    b = [value * shifts[i] for i, value in enumerate(b)]
    yield "rescaled-8", 8, a, b, TOLERANCE, 0
    yield "hilbert-6", 6, *hilbert(6), TOLERANCE, 0
    yield "hilbert-12", 12, *hilbert(12), TOLERANCE, 5
    yield "singular", 2, [1.0, 2.0, 2.0, 4.0], [1.0, 2.0], TOLERANCE, 4
    yield "overflow", 2, [2.0**-512, 0.0, 0.0, 1.0], [2.0**512, 1.0], TOLERANCE, 6
    yield "unmet", 1, [49.0], [1.0], 0.0, 7


def engines(spx, app):
    """Run one generated program on every engine and require equal bytes."""
    run(spx, "fmt", app)
    profiled = run(spx, "run", app, "--step-profile", "1")
    steps = int(re.search(r"step profile: (\d+) steps", profiled.stderr).group(1))
    run(spx, "build", app, "--target", "native", "-o", app / "native")
    native = run(app / ("native.exe" if os.name == "nt" else "native"))
    run(spx, "build", app, "--target", "web", "-o", app / "web")
    web = run("node", app / "page.mjs", cwd=app)
    assert profiled.stdout == native.stdout, (profiled.stdout, native.stdout)
    assert profiled.stdout == web.stdout, (profiled.stdout, web.stdout)
    return profiled.stdout, steps


def reference_self_check():
    """Check the reference and the expected statuses without any compiler."""
    for name, n, a, b, _, status in cases():
        rows = [[Fraction(value) for value in a[i * n : (i + 1) * n]] for i in range(n)]
        scaled = equilibrated(rows)
        inverted = inverse(scaled)
        assert (inverted is None) == (status == 4), name
        if inverted is not None:
            rcond = 1 / (norm(scaled) * norm(inverted))
            assert (rcond < FLOOR) == (status == 5), (name, float(rcond))
    assert inverse([[Fraction(0), Fraction(2)], [Fraction(1), Fraction(1)]]) == [
        [Fraction(-1, 2), Fraction(1)],
        [Fraction(1, 2), Fraction(0)],
    ]


def main():
    reference_self_check()
    if sys.argv[1:] == ["--reference-only"]:
        print("reference checks passed")
        return
    spx = Path(os.environ["SPX"]).resolve()
    run(spx, "fmt", PROJECT, "--check")
    assert run(spx, "run", PROJECT).stdout == "1005167\n"
    run(spx, "test", PROJECT)
    with TemporaryDirectory() as scratch:
        app = Path(scratch) / "app"
        shutil.copytree(PROJECT / "src", app / "src")
        shutil.copyfile(PROJECT / "semaprax.toml", app / "semaprax.toml")
        (app / "page.mjs").write_text(PAGE)
        systems = list(cases())
        source = APP
        for index, (_, n, a, b, tolerance, _) in enumerate(systems):
            source += CASE.format(
                index=index, a=", ".join(map(repr, a)), b=", ".join(map(repr, b)),
                n=n, tolerance=repr(tolerance),
            )
        source += '\n@id("dense.app.main")\nfn main() -> i64 uses { process.stdout.write }\n{\n'
        source += "".join(f"    case_{index}();\n" for index in range(len(systems)))
        (app / "src/app.spx").write_text(source + "    0\n}\n")
        text, steps = engines(spx, app)
        prefix, *results = text.split("begin\n")
        assert not prefix and len(results) == len(systems), text
        for (name, n, a, b, _, status), result in zip(systems, results):
            pairs = (n**3 - n) // 3 + n * (n - 1) // 2 + n * n * (n - 1)
            summary = check(name, n, a, b, status, result)
            print(f"{summary} max_pairs={pairs} max_cells={n * n + 5 * n}", flush=True)
        print(f"All {len(systems)} systems matched across engines in {steps} interpreter steps.")


if __name__ == "__main__":
    if not __debug__:
        raise SystemExit("Run the verifier with Python assertions enabled")
    main()
