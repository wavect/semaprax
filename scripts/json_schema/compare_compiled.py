#!/usr/bin/env python3
"""Compare shared compiled-schema decisions with the existing live validator.

The language integration test consumes the same cases.json and checks compiled
schema decisions on each admitted backend. This driver checks the reference
validator independently against those cases; it does not treat an unavailable
reference as an invalid document.
"""

import argparse
import json
from pathlib import Path

from admission import Refusal
from validate_document import validate

HERE = Path(__file__).resolve().parent
CASES = HERE.parent.parent / "benchmarks/cross-language-v1/ailang/compiled-schema/cases.json"


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--compiler", type=Path, required=True)
    parser.add_argument("--scratch", type=Path, required=True)
    args = parser.parse_args()
    if not args.compiler.is_absolute() or not args.compiler.is_file():
        parser.error("--compiler must name an absolute compiler file")
    if not args.scratch.is_absolute() or not args.scratch.is_dir():
        parser.error("--scratch must name an existing absolute directory")
    shared = json.loads(CASES.read_text(encoding="utf-8"))
    schema = shared["schema"].encode("utf-8")
    for index, case in enumerate(shared["cases"]):
        try:
            _, failed = validate(schema, case["document"].encode("utf-8"), args.compiler, args.scratch)
        except (Refusal, OSError, ValueError) as error:
            raise SystemExit(f"reference unavailable at case {index}: {type(error).__name__}") from None
        expected_failed = case["expected"].startswith("invalid ")
        if case["expected"] != "valid" and not expected_failed:
            raise SystemExit(f"unrecognized expected decision at case {index}")
        if failed != expected_failed:
            raise SystemExit(f"reference decision differs at case {index}")
    print(f"matched {len(shared['cases'])} compiled-schema cases")


if __name__ == "__main__":
    main()
