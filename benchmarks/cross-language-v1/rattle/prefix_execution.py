"""Run checked SEMAPRAX witnesses for an eight-byte prefix contract."""

import argparse
import hashlib
import json
from pathlib import Path
import subprocess
import sys
import tempfile

MASK = (1 << 64) - 1


def expected(a, b):
    ua, ub = a & MASK, b & MASK
    if ua == ub:
        raise ValueError("equal words have no differing byte")
    for i in range(8):
        if ((ua >> (8 * i)) & 255) != ((ub >> (8 * i)) & 255):
            return i
    raise AssertionError("unreachable")


def literal(n):
    if n == -(1 << 63):
        return "(0 - 9223372036854775807 - 1)"
    return str(n)


def byte(word, position):
    value = word
    for _ in range(position):
        value = f"shift_word({value})"
    return f"low({value})"


def source(a, b, repaired, wrong):
    guarantees = "".join(
        f"    ensures result <= {i} || {byte('a', i)} == {byte('b', i)}\n"
        for i in range(7)
    )
    if repaired:
        guarantees += "".join(
            f"    ensures result != {i} || {byte('a', i)} != {byte('b', i)}\n"
            for i in range(8)
        )
    body = "7"
    for i in reversed(range(7)):
        body = f"if {byte('a', i)} != {byte('b', i)} {{ {i} }} else {{ {body} }}"
    if wrong:
        body = f"if a == 0 && b == 256 {{ 0 }} else {{ {body} }}"
    return f"""module prefix;

@id("prefix.low")
fn low(word: i64) -> i64
{{
    let rem = word % 256;
    if rem < 0 {{ rem + 256 }} else {{ rem }}
}}

@id("prefix.shift_word")
fn shift_word(word: i64) -> i64
{{
    if word < 0 && word % 256 != 0 {{ word / 256 - 1 }} else {{ word / 256 }}
}}

@id("prefix.match")
fn matching(a: i64, b: i64) -> i64
    requires a != b
    ensures result >= 0
    ensures result < 8
{guarantees}{{
    {body}
}}

@id("app.main")
fn main() -> i64
{{
    matching({literal(a)}, {literal(b)})
}}
""".encode()


def invoke(compiler, verb, path):
    return subprocess.run(
        [str(compiler), verb, str(path)], capture_output=True, timeout=120
    )


def digest(path):
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def run(compiler, scratch):
    if (
        not compiler.is_absolute()
        or not compiler.is_file()
        or not scratch.is_absolute()
        or not scratch.is_dir()
    ):
        raise ValueError(
            "compiler must be an absolute file and scratch an existing absolute directory"
        )
    compiler_pin = digest(compiler)
    cases = [(0, 1 << (8 * i)) for i in range(7)] + [(0, -(1 << 63))]
    # Negative nonmultiples exercise the floor correction after truncation.
    cases += [(-1, -1 - (1 << (8 * i))) for i in range(8)]
    rows = []
    with tempfile.TemporaryDirectory(dir=scratch, prefix="prefix-execution-") as temp:
        path = Path(temp) / "case.spx"
        for a, b in cases:
            data = source(a, b, True, False)
            path.write_bytes(data)
            result = invoke(compiler, "run", path)
            if path.read_bytes() != data:
                raise ValueError("execution input drift")
            want = expected(a, b)
            if (
                result.returncode != 0
                or result.stdout != f"{want}\n".encode()
                or result.stderr
            ):
                raise ValueError(
                    f"position {want} execution failed: {result.returncode} {result.stderr[:1000]!r} {result.stdout[:300]!r}"
                )
            rows.append(
                {
                    "a": str(a),
                    "b": str(b),
                    "result": want,
                    "source_sha256": hashlib.sha256(data).hexdigest(),
                }
            )
        for repaired, want_failure in [(False, False), (True, True)]:
            data = source(0, 256, repaired, True)
            path.write_bytes(data)
            checked = invoke(compiler, "check", path)
            if checked.returncode != 0:
                raise ValueError(
                    f"wrong-body source did not check: {checked.stderr[:1000]!r}"
                )
            outcome = invoke(compiler, "run", path)
            if path.read_bytes() != data:
                raise ValueError("negative control input drift")
            if want_failure:
                diagnostic = outcome.stderr.decode("utf-8", "replace")
                if (
                    outcome.returncode != 1
                    or outcome.stdout
                    or "semaprax.contract.v1" not in diagnostic
                    or "postcondition was false" not in diagnostic
                ):
                    raise ValueError(
                        f"expected postcondition failure: {outcome.returncode} {outcome.stderr[:1000]!r}"
                    )
            elif outcome.returncode != 0 or outcome.stdout != b"0\n" or outcome.stderr:
                raise ValueError(
                    f"weak contract did not admit zero: {outcome.returncode} {outcome.stderr[:1000]!r}"
                )
            rows.append(
                {
                    "a": "0",
                    "b": "256",
                    "actual": expected(0, 256),
                    "body_result": 0,
                    "contract": "maximal" if repaired else "weak",
                    "outcome": "postcondition_failed" if repaired else "returned",
                    "source_sha256": hashlib.sha256(data).hexdigest(),
                }
            )
    if digest(compiler) != compiler_pin:
        raise ValueError("compiler drift")
    return {
        "schema": "semaprax.prefix-execution.v1",
        "compiler_sha256": compiler_pin,
        "cases": rows,
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    parser.add_argument("--compiler", type=Path, required=True)
    parser.add_argument("--scratch", type=Path, required=True)
    args = parser.parse_args()
    try:
        print(
            json.dumps(
                run(args.compiler, args.scratch), sort_keys=True, separators=(",", ":")
            )
        )
    except (OSError, ValueError, subprocess.SubprocessError) as exc:
        print(f"prefix-execution: {exc}", file=sys.stderr)
        return 2
    return 0


if __name__ == "__main__":
    sys.exit(main())
