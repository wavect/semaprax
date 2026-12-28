#!/usr/bin/env python3
"""Choose a complete edit request from an explicit local base and a plan on stdin."""

import argparse
from pathlib import Path
import sys

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import check  # noqa: E402

sys.path.insert(0, str(HERE.parents[1] / "benchmarks/cross-language-v1/repair_context"))
from common import CheckedFailure, PINNED_TOKENIZERS, TokenCounter  # noqa: E402


def main():
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    parser.add_argument("--base", type=Path, required=True)
    parser.add_argument("--tokenizer", choices=PINNED_TOKENIZERS, required=True)
    parser.add_argument(
        "--syntax-v1", action="store_true",
        help="also consider the S encoding when the receiver supports it",
    )
    args = parser.parse_args()
    try:
        base = check.resident.read_base(args.base)
        plan = sys.stdin.buffer.read(check.resident.MAX_INPUT + 1)
        counter = TokenCounter()
        check.require(
            counter.identity(args.tokenizer)["package_version"] == "0.12.0",
            "tokenizer version",
        )
        request = check.encode(
            base, plan, counter, args.tokenizer, syntax_v1=args.syntax_v1
        )
        check.require(check.resident.read_base(args.base) == base, "base changed")
        sys.stdout.buffer.write(request)
        return 0
    except (ValueError, OSError, RecursionError, CheckedFailure) as error:
        print(f"source request refused: {error}", file=sys.stderr)
        return 2


if __name__ == "__main__":
    raise SystemExit(main())
