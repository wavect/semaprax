#!/usr/bin/env python3
"""Solver-backed audit of an eight-byte low-prefix contract model."""

import argparse
import json
from pathlib import Path
import sys

import z3

MASK = (1 << 64) - 1


def count_prefix(a, b):
    """Independent concrete reference: count equal bytes from least significant."""
    if not (0 <= a <= MASK and 0 <= b <= MASK and a != b):
        raise ValueError("expected distinct unsigned 64-bit words")
    for i in range(8):
        if ((a >> (8 * i)) & 255) != ((b >> (8 * i)) & 255):
            return i
    raise AssertionError("distinct words must differ in some byte")


def formulas():
    a, b = z3.BitVecs("a b", 64)
    result = z3.Int("result")
    equal = [
        z3.Extract(8 * i + 7, 8 * i, a) == z3.Extract(8 * i + 7, 8 * i, b)
        for i in range(8)
    ]
    weak = [a != b, result >= 0, result < 8]
    weak += [z3.Implies(result > i, equal[i]) for i in range(8)]
    maximal = [z3.Implies(result == i, z3.Not(equal[i])) for i in range(8)]
    actual = z3.Sum([z3.If(z3.And(*equal[: i + 1]), 1, 0) for i in range(8)])
    return a, b, result, weak, maximal, actual


def check(constraints, expected):
    solver = z3.Solver()
    solver.set(timeout=30000)
    solver.add(*constraints)
    status = str(solver.check())
    if status != expected:
        raise RuntimeError(f"expected {expected}, solver returned {status}")
    return status


def audit():
    a, b, result, weak, maximal, actual = formulas()
    claims = {
        "weak_never_exceeds_prefix": check(weak + [result > actual], "unsat"),
        "maximal_equals_prefix": check(weak + maximal + [result != actual], "unsat"),
        "maximal_has_answer": check(
            [
                a != b,
                z3.Not(
                    z3.And(
                        *[
                            z3.substitute(c, (result, actual))
                            for c in weak[1:] + maximal
                        ]
                    )
                ),
            ],
            "unsat",
        ),
    }
    cases = []
    for i in range(8):
        left, right = 0, 1 << (8 * i)
        assert count_prefix(left, right) == i
        fixed = [a == left, b == right]
        check(weak + maximal + fixed + [result == i], "sat")
        check(weak + maximal + fixed + [result != i], "unsat")
        row = {
            "first_difference": i,
            "a": str(left),
            "b": str(right),
            "actual": i,
            "maximal": "unique",
        }
        if i:
            # Removing the previous-position maximality clause admits a shorter answer.
            alternative = i - 1
            reduced = maximal[:alternative] + maximal[alternative + 1 :]
            check(weak + reduced + fixed + [result == alternative], "sat")
            check(weak + maximal + fixed + [result == alternative], "unsat")
            row["weakened"] = {"removed_clause": alternative, "answer": alternative}
        cases.append(row)
    return {
        "schema": "semaprax.prefix-eight.v1",
        "solver": z3.get_full_version(),
        "domain": "distinct unsigned 64-bit words",
        "claims": claims,
        "cases": cases,
    }


def encoded(report):
    return (json.dumps(report, sort_keys=True, separators=(",", ":")) + "\n").encode()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--verify", type=Path, help="recompute and compare a saved receipt"
    )
    args = parser.parse_args()
    try:
        if args.verify:
            raw = args.verify.read_bytes()
            if len(raw) > 65536:
                raise ValueError("receipt exceeds 65536 bytes")
            saved = json.loads(raw)
        report = audit()
        if args.verify and saved != report:
            raise ValueError("receipt does not match replay")
        sys.stdout.buffer.write(encoded(report))
    except (OSError, ValueError, RuntimeError, z3.Z3Exception) as exc:
        print(f"prefix-eight: {exc}", file=sys.stderr)
        return 2
    return 0


if __name__ == "__main__":
    sys.exit(main())
