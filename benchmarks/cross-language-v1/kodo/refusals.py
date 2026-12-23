"""Exercise precondition refusals for the bounded Kodo comparison fixtures."""

import argparse
import json
from pathlib import Path
import re
import subprocess
import sys
import tempfile

sys.path.insert(0, str(Path(__file__).resolve().parent))
from verify import HERE, file_sha, require, sha, source_for  # noqa: E402

STATUS = b"single-file execution failed with language status semaprax.status.v1/semaprax.contract.v1/1 (a `requires` precondition was false)\n"
# Later interpreters name the clause, the arguments and the position as well.
LOCATED = (
    rb"  contract: requires [^\n]+ in [^\n]+\n  arguments: [^\n]+\n"
    rb"  source: probe\.spx:[1-9][0-9]*:[1-9][0-9]*\n"
)
PROBES = (
    ("v001", "minimum_i64", "abs_val(-9223372036854775807 - 1)"),
    ("v002", "inverted_bounds", "clamp(3, 10, 1)"),
    ("v004", "negative_left", "bounded_add(-1, 0)"),
    ("v004", "overflow", "bounded_add(9223372036854775807, 1)"),
    ("v005", "zero_divisor", "safe_div(1, 0)"),
    ("v005", "signed_overflow", "safe_div(-9223372036854775807 - 1, -1)"),
    ("v006", "negative", "factorial(-1)"),
    ("v006", "above_limit", "factorial(13)"),
    ("v007", "negative", "fib(-1)"),
    ("v007", "above_limit", "fib(93)"),
    ("v008", "zero_operand", "gcd(0, 1)"),
    ("v009", "negative_exponent", "power(2, -1)"),
    ("v009", "base_above_limit", "power(11, 1)"),
    ("v009", "exponent_above_limit", "power(2, 19)"),
    ("v010", "negative", "isqrt(-1)"),
    ("v010", "large_negative", "isqrt(-9223372036854775807)"),
)


def probe_source(source, expr):
    # The shared helper accepts literal-only calls. Spell i64::MIN as a
    # subtraction of representable literals so parsing reaches the contract.
    if expr == "abs_val(-9223372036854775807 - 1)":
        replacement = ("abs_val(0)", expr)
    elif expr == "safe_div(-9223372036854775807 - 1, -1)":
        replacement = ("safe_div(0, -1)", expr)
    else:
        return source_for(source, expr)
    result = source_for(source, replacement[0])
    old = ("    " + replacement[0] + "\n").encode()
    require(result.count(old) == 1, "probe placeholder")
    return result.replace(old, ("    " + replacement[1] + "\n").encode(), 1)


def verify_refusal(status, stdout, stderr):
    require(
        type(status) is int
        and status == 1
        and stdout == b""
        and re.fullmatch(re.escape(STATUS) + b"(?:" + LOCATED + b")?", stderr),
        "unexpected refusal",
    )
    return True


def verify(compiler: Path, root: Path):
    require(compiler.is_absolute() and compiler.is_file(), "absolute compiler required")
    require(
        root.is_absolute() and root.is_dir() and not any(root.iterdir()),
        "fresh root required",
    )
    rows = []
    for number, (name, label, expr) in enumerate(PROBES):
        fixture = HERE / (name + ".spx")
        original = fixture.read_bytes()
        require(len(original) <= 65536, "fixture limit")
        generated = probe_source(original, expr)
        work = root / str(number)
        work.mkdir()
        path = work / "probe.spx"
        path.write_bytes(generated)
        result = subprocess.run(
            [str(compiler), "run", path.name],
            cwd=work,
            stdin=subprocess.DEVNULL,
            capture_output=True,
            timeout=30,
            env={"LC_ALL": "C"},
        )
        verify_refusal(result.returncode, result.stdout, result.stderr)
        require(
            path.read_bytes() == generated and fixture.read_bytes() == original,
            "source drift",
        )
        rows.append(
            {
                "case": name,
                "probe": label,
                "call": expr,
                "fixture_sha256": sha(original),
                "source_sha256": sha(generated),
                "status": result.returncode,
                "stdout_sha256": sha(result.stdout),
                "stderr_sha256": sha(result.stderr),
            }
        )
    return {
        "schema": "semaprax.kodo-contract-refusals.v1",
        "compiler_sha256": file_sha(compiler),
        "cases": rows,
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--compiler", type=Path, required=True)
    args = parser.parse_args()
    with tempfile.TemporaryDirectory() as work:
        receipt = verify(args.compiler, Path(work).resolve())
    print(json.dumps(receipt, sort_keys=True, indent=2))


if __name__ == "__main__":
    main()
