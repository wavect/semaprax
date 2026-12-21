"""Exercise the actual std.num importing Project against Python's exact Fraction operations."""

import json
import math
import os
import shutil
import subprocess
from fractions import Fraction
from itertools import product
from pathlib import Path
from tempfile import TemporaryDirectory

PROJECT = Path(__file__).resolve().parent
SPX = Path(os.environ["SPX"])
TMP = Path(os.environ["TMPDIR"])
MIN = -(1 << 63)
MAX = (1 << 63) - 1
HALF = 1 << 62
MODES = ("ceiling", "floor", "nearest_even", "trunc")
REFUSED = ((7, 0), (MIN, -1))


def oracle(n, d):
    value = Fraction(n, d)
    return n, d, math.ceil(value), math.floor(value), round(value), math.trunc(value)


def vectors(numbers, divisors):
    return [
        oracle(n, d) for n, d in product(numbers, divisors) if d and (n, d) != (MIN, -1)
    ]


def run(*args, status=0, data=None):
    child = subprocess.run(args, text=True, capture_output=True, timeout=60, input=data)
    if child.returncode != status:
        raise AssertionError((args, child.returncode, child.stdout, child.stderr))
    return child


def check_project(copy):
    run(SPX, "fmt", PROJECT, "--check")
    run(SPX, "check", PROJECT)
    assert "project tests passed" in run(SPX, "test", PROJECT).stdout
    query = ("--id", "ratio.", "--json")
    raw = run(SPX, "query", PROJECT, *query).stdout
    graph = json.loads(raw)
    assert graph["schema"] == "semaprax.project-query.v1"
    rows = {row["id"]: row for row in graph["matches"]}
    calls = ["ratio." + mode for mode in MODES]
    for row in rows.values():
        assert row["persistent"] and row["effects"] == []
    for name in calls:
        row = rows[name]
        assert row["module"] == "ratio.rounding"
        assert row["calls"] == ["std.num.ratio_" + name.removeprefix("ratio.")]
        assert "(n: i64, d: i64) -> i64" in row["signature"]
        assert row["called_by"] == ["ratio.app.main", "ratio.tests.main"]
    for caller in ("ratio.app.main", "ratio.tests.main"):
        assert rows[caller]["calls"] == calls

    shutil.copytree(PROJECT / "src", copy / "src")
    shutil.copyfile(PROJECT / "semaprax.toml", copy / "semaprax.toml")
    run(SPX, "fmt", copy)
    assert run(SPX, "query", copy, *query).stdout == raw
    entry = copy / "src/app.spx"
    bad = entry.read_text().replace("floor(n, d)", "floor(n, true)")
    entry.write_text(bad)
    error = json.loads(run(SPX, "check", copy, "--json", status=1).stdout)
    assert (error["code"], error["path"]) == ("SPX-T205", "src/app.spx")
    span = error["location"]
    assert bad[span["start"] : span["end"]] == "true"


def literal(value):
    return str(value) if value != MIN else "-9223372036854775807 - 1"


def check_entry(project, binary, refused=None):
    status = 1 if refused else 0
    interpreted = run(SPX, "run", project, "--json", status=status)
    outcome = json.loads(interpreted.stdout)["outcome"]
    run(SPX, "build", project, "--target", "native", "-o", binary)
    native = run(binary, status=70 if refused else 0)
    if refused:
        assert outcome["kind"] == "language_failure"
        reason = outcome["status"]
        assert (reason["domain_id"], reason["code"]) == ("semaprax.contract.v1", 1)
        failure = outcome["failure"]
        assert (failure["function"], failure["phase"]) == (refused, "requires")
        assert (
            "contract: requires" in native.stderr and f"in {refused}\n" in native.stderr
        )
        assert not native.stdout
    else:
        assert outcome == {"kind": "returned", "type": "i64", "value": "0"}, outcome
        assert native.stdout == "0\n" and not native.stderr


def check_callers(tmp, copy, cases):
    # Replace only the importing application. A failed ensures reports the exact row.
    entry = copy / "src/app.spx"
    imports = (PROJECT / "src/app.spx").read_text().split('@id("ratio.app.main")')[0]
    main = '@id("ratio.app.main")\nfn main() -> i64\n{\n'
    witness = """@id("ratio.app.witness")
fn witness(n: i64, d: i64, up: i64, down: i64, near: i64, zero: i64) -> bool
    ensures result
{
    ceiling(n, d) == up && floor(n, d) == down && nearest_even(n, d) == near && trunc(n, d) == zero
}

"""
    calls = "".join(
        "    witness(" + ", ".join(map(literal, row)) + ");\n" for row in cases
    )
    entry.write_text(imports + witness + main + calls + "    0\n}\n")
    run(SPX, "fmt", copy, "--check")
    check_entry(copy, tmp / "witness")
    for mode, (n, d) in product(MODES, REFUSED):
        entry.write_text(imports + main + f"    {mode}({literal(n)}, {d})\n}}\n")
        check_entry(copy, tmp / f"{mode}-{d}", "std.num.ratio_" + mode)


def verify(tmp):
    copy = tmp / "copy"
    check_project(copy)
    check_entry(PROJECT, tmp / "demo")
    cases = vectors(
        [MIN, MIN + 1, -7, -5, -1, 0, 1, 5, 7, MAX], [MIN, -3, -2, -1, 1, 2, 3, MAX]
    )
    neighbors = [sign * (HALF + offset) for sign in (-1, 1) for offset in (-1, 0, 1)]
    cases += vectors(neighbors, [MIN, MAX])
    check_callers(tmp, copy, cases)

    web = tmp / "web"
    run(SPX, "build", PROJECT, "--target", "web", "-o", web)
    edges = [MIN, MIN + 1, MAX - 1, MAX, -3, -2, -1, 0, 1, 2, 3]
    edges += neighbors
    large = vectors(edges, edges)
    small = vectors(range(-64, 65), range(-32, 33))
    rows = list(dict.fromkeys(cases + large + small))
    # Decimal strings keep all 64 bits intact across JSON transport.
    data = {
        "ids": ["ratio." + mode for mode in MODES],
        "rows": [list(map(str, row)) for row in rows + list(REFUSED)],
    }
    run("node", PROJECT / "wasm.mjs", web, data=json.dumps(data))
    print(
        f"{len(cases)} interpreter/native ratios, {len(rows)} Wasm ratios, "
        f"{len(MODES)} modes, {len(MODES) * len(REFUSED)} refusals per backend"
    )


if __name__ == "__main__":
    if not __debug__ or not SPX.is_absolute() or not TMP.is_absolute():
        raise SystemExit("Use absolute SPX and TMPDIR with Python assertions enabled")
    with TemporaryDirectory(dir=TMP) as scratch:
        verify(Path(scratch))
