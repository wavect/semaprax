"""Replay scalar boundary contracts on interpreter, native and Core Wasm."""

import argparse
import json
import math
import os
from pathlib import Path
import sys
import tempfile

HERE = Path(__file__).resolve().parent
PARENT = HERE.parent
ROOT = HERE.parents[3]
sys.path.insert(0, str(PARENT))
sys.path.insert(0, str(ROOT / "benchmarks/cross-language-v1/repair_context"))
from common import run, run_ok  # noqa: E402
from measure_source import PINNED_TOKENIZERS, TokenCounter, cost  # noqa: E402
from refusals import PROBES, STATUS, probe_source  # noqa: E402
from verify import file_sha, require, sha, source_for  # noqa: E402

RUNNER = ROOT / "proofs/rattle-list/wasm_runner.mjs"
FLAG = "--disable-wasm-trap-handler"
# Cases are independent oracle facts, not values taken from a compiler receipt.
SUCCESS = (
    ("v001", "abs_val(-9223372036854775807)", 9223372036854775807),
    ("v002", "clamp(5, 5, 5)", 5),
    ("v003", "max_two(-8, -3)", -3),
    ("v004", "bounded_add(9223372036854775807, 0)", 9223372036854775807),
    ("v005", "safe_div(-7, 2)", -3),
    ("v006", "factorial(12)", math.factorial(12)),
    ("v007", "fib(92)", 7540113804746346429),
    ("v008", "gcd(1, 1)", 1),
    ("v009", "power(10, 18)", 1000000000000000000),
)
ROOTS = (
    0,
    1,
    2,
    3,
    4,
    8,
    9,
    15,
    24,
    25,
    26,
    999999,
    1000000,
    1000001,
    9223372030926249000,
    9223372030926249001,
    9223372030926249002,
    9223372036854775807,
)


def steps(n, fixed):
    """Independent integer trace; no generated target code is consulted."""
    require(type(n) is int and 0 <= n <= 9223372036854775807, "sqrt domain")
    if n == 0:
        return 0, 0
    value = n // 2 + 1
    count = 0
    for _ in range(10 if fixed else 0):
        value = (value + n // value) // 2
        count += 1
    while value > n // value:
        nxt = (value + n // value) // 2
        require(0 < nxt < value and count < 128, "sqrt convergence")
        value = nxt
        count += 1
    return value, count


def validate_outcome(lane, result, want, identity):
    if lane == "wasm":
        require(result.status == 0 and not result.stderr, "wasm runner failed")
        value = json.loads(result.stdout)
        if want is None:
            require(
                value.get("status") == "contract_fail"
                and type(value.get("code")) is int
                and value["code"] == 1,
                "wasm expected requires failure",
            )
        else:
            require(
                value.get("status") == "returned"
                and value.get("values") == [str(want)],
                "wasm result mismatch",
            )
    elif want is not None:
        require(
            result.status == 0
            and result.stdout == f"{want}\n".encode()
            and not result.stderr,
            lane + " result mismatch",
        )
    elif lane == "interpreter":
        require(
            result.status == 1 and not result.stdout and result.stderr == STATUS,
            "interpreter expected requires failure",
        )
    else:
        require(
            lane == "native"
            and result.status == 70
            and not result.stdout
            and result.stderr.startswith(
                b"SEMAPRAX contract failure\n  contract: requires "
            )
            and (" in " + identity + "\n  arguments: ").encode() in result.stderr,
            "native expected requires failure",
        )


def run_one(compiler, node, work, source, want, identity):
    work.mkdir()
    path = work / "probe.spx"
    path.write_bytes(source)
    native = work / "app"
    package = work / "package"
    for target, output in (("native", native), ("wasm", package)):
        run_ok(
            [str(compiler), "build", path.name, "--target", target, "-o", str(output)],
            work,
            timeout=90,
        )
    wasm = package / "app.wasm"
    lanes = {
        "interpreter": [str(compiler), "run", path.name],
        "native": [str(native)],
        "wasm": [str(node), FLAG, str(RUNNER), str(wasm), "1"],
    }
    observations = {}
    for lane, command in lanes.items():
        result = run(command, work, timeout=30, max_stdout=65536)
        validate_outcome(lane, result, want, identity)
        observations[lane] = {
            "status": result.status,
            "stdout_sha256": sha(result.stdout),
            "stderr_sha256": sha(result.stderr),
        }
    require(path.read_bytes() == source, "source drift")
    return {
        "source_sha256": sha(source),
        "native_sha256": file_sha(native),
        "wasm_sha256": file_sha(wasm),
        "observations": observations,
    }


def compare(compiler, node, scratch):
    require(
        all(p.is_absolute() and p.is_file() for p in (compiler, node)),
        "absolute executables required",
    )
    require(
        scratch.is_absolute() and scratch.is_dir(),
        "absolute scratch directory required",
    )
    os.environ["TMPDIR"] = str(scratch)
    tempfile.tempdir = str(scratch)
    tools = {
        "compiler": file_sha(compiler),
        "node": file_sha(node),
        "runner": file_sha(RUNNER),
    }
    original_path, alt_path = PARENT / "v010.spx", HERE / "v010.spx"
    original, alternative = original_path.read_bytes(), alt_path.read_bytes()
    old = b"let mut i = 0; while i < 10 { value = (value + n / value) / 2; i = i + 1; 0 } while value > n / value"
    new = b"while value > n / value"
    require(
        original.count(old) == 1 and original.replace(old, new) == alternative,
        "alternative differs outside fixed Newton loop",
    )
    counter = TokenCounter()
    pins = [counter.identity(t) for t in PINNED_TOKENIZERS]
    require(
        all(pin["package_version"] == "0.12.0" for pin in pins), "tokenizer version"
    )
    costs = {
        "original": cost(counter, original),
        "alternative": cost(counter, alternative),
    }
    cases = []
    for task, expr, answer in SUCCESS:
        fixture = (PARENT / (task + ".spx")).read_bytes()
        cases.append((task, "original", expr, answer, source_for(fixture, expr)))
    # i64::MIN has no standalone positive literal spelling; preserve the
    # same checked subtraction used by the existing MIN refusal controls.
    minimum_division = source_for((PARENT / "v005.spx").read_bytes(), "safe_div(0, 1)")
    require(minimum_division.count(b"safe_div(0, 1)\n") == 1, "minimum placeholder")
    minimum_division = minimum_division.replace(
        b"safe_div(0, 1)\n", b"safe_div(-9223372036854775807 - 1, 1)\n", 1
    )
    cases.append(
        ("v005", "original", "safe_div(MIN, 1)", -9223372036854775808, minimum_division)
    )
    for task, label, expr in PROBES:
        fixture = (
            alternative if task == "v010" else (PARENT / (task + ".spx")).read_bytes()
        )
        cases.append(
            (
                task,
                "alternative" if task == "v010" else "original",
                label,
                None,
                probe_source(fixture, expr),
            )
        )
    trace = []
    for n in ROOTS:
        old_value, old_steps = steps(n, True)
        value, alt_steps = steps(n, False)
        require(
            value == old_value == math.isqrt(n) and alt_steps <= old_steps,
            "sqrt oracle",
        )
        trace.append(
            {
                "input": str(n),
                "result": str(value),
                "original_iterations": old_steps,
                "alternative_iterations": alt_steps,
            }
        )
        for label, fixture in (("original", original), ("alternative", alternative)):
            expr = f"isqrt({n})"
            cases.append(("v010", label, expr, value, source_for(fixture, expr)))
    results = []
    with tempfile.TemporaryDirectory(prefix="scalar-boundaries-", dir=scratch) as root:
        root = Path(root)
        for number, (task, label, case, want, source) in enumerate(cases):
            identity = {
                "v001": "abs_val",
                "v002": "clamp",
                "v003": "max_two",
                "v004": "bounded_add",
                "v005": "safe_div",
                "v006": "factorial",
                "v007": "fib",
                "v008": "gcd",
                "v009": "power",
                "v010": "isqrt",
            }[task]
            results.append(
                {
                    "task": task,
                    "variant": label,
                    "case": case,
                    "expected": None if want is None else str(want),
                    **run_one(
                        compiler,
                        node,
                        root / str(number),
                        source,
                        want,
                        task + "." + identity,
                    ),
                }
            )
    require(
        original_path.read_bytes() == original
        and alt_path.read_bytes() == alternative
        and tools
        == {
            "compiler": file_sha(compiler),
            "node": file_sha(node),
            "runner": file_sha(RUNNER),
        },
        "source or tool drift",
    )
    return {
        "schema": "semaprax.kodo-scalar-boundaries.v1",
        "tools": tools,
        "tokenizers": pins,
        "source_cost": costs,
        "sqrt_trace": trace,
        "cases": results,
    }


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    for name in ("compiler", "node", "scratch"):
        parser.add_argument("--" + name, type=Path, required=True)
    args = parser.parse_args()
    print(
        json.dumps(
            compare(args.compiler, args.node, args.scratch), indent=2, sort_keys=True
        )
    )
