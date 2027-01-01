#!/usr/bin/env python3
"""Opt-in bounded variant/Result property sampling regression."""

import argparse
import json
from pathlib import Path
import subprocess
import tempfile

SOURCE = """module property.variants;
@id("p.payload") record Payload { @id("p.payload.n") n: i64, }
@id("p.choice") variant Choice {
    @id("p.choice.empty") Empty,
    @id("p.choice.value") Value { @id("p.choice.payload") payload: Payload, },
}
@id("p.chain") variant Chain {
    @id("p.chain.end") End,
    @id("p.chain.next") Next { @id("p.chain.rest") rest: Chain, },
}
@id("p.unsupported.type") variant Unsupported { @id("p.unsupported.value") Value { @id("p.unsupported.number") number: f64, }, }
@id("p.unsupported") fn unsupported(input: Unsupported) -> i64 { 0 }
@id("p.ok") fn ok(input: Result<i64, bool>) -> i64 ensures result == 0 {
    match input { Result::Ok { value: x } => 1, Result::Err { error: e } => 0, }
}
@id("p.err") fn err(input: Result<i64, bool>) -> i64 ensures result == 0 {
    match input { Result::Ok { value: x } => 0, Result::Err { error: e } => 1, }
}
@id("p.choice_case") fn choice_case(input: Choice) -> i64 ensures result == 0 {
    match input { Choice::Empty => 0, Choice::Value { payload: p } => 1, }
}
@id("p.recursive") fn recursive(input: Chain) -> i64 ensures result == 0 {
    match input { Chain::End => 0, Chain::Next { rest: r } => 1, }
}
@id("p.main") fn main() -> i64 { 0 }
"""


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--compiler", type=Path, required=True)
    parser.add_argument("--scratch", type=Path, required=True)
    args = parser.parse_args()
    if (
        not args.compiler.is_absolute()
        or not args.compiler.is_file()
        or not args.scratch.is_absolute()
        or not args.scratch.is_dir()
    ):
        parser.error(
            "compiler must be an absolute file and scratch an existing absolute directory"
        )
    with tempfile.TemporaryDirectory(
        prefix="property-variant-", dir=args.scratch
    ) as work:
        source = Path(work) / "input.spx"
        source.write_text(SOURCE)
        command = [
            str(args.compiler),
            "properties",
            str(source),
            "--seed",
            "7",
            "--max-cases",
            "64",
            "--strict",
        ]
        first = subprocess.run(command, cwd=work, capture_output=True, timeout=120)
        assert first.returncode == 1, (first.stdout, first.stderr)
        report = json.loads(first.stdout)
        for name, constructor in (
            ("ok", "Ok"),
            ("err", "Err"),
            ("choice_case", "Choice::Value"),
            ("recursive", "Chain::Next"),
        ):
            entry = next(row for row in report["functions"] if row["name"] == name)
            assert entry["outcome"] == "analyzed", entry
            counterexample = entry["counterexample"]
            assert counterexample["index"] == 0, counterexample
            assert constructor in counterexample["arguments"][0]["value"], (
                counterexample
            )
        unsupported = next(
            row for row in report["functions"] if row["name"] == "unsupported"
        )
        assert unsupported["outcome"] == "deferred", unsupported
        assert b"deferred" in first.stderr
        again = subprocess.run(command, cwd=work, capture_output=True, timeout=120)
        assert (again.returncode, again.stdout) == (first.returncode, first.stdout)
    print("Variant property sampling checks passed")


if __name__ == "__main__":
    main()
