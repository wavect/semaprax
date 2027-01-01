#!/usr/bin/env python3
"""Opt-in nested-record and pair property sampling regression."""

import argparse
import json
from pathlib import Path
import subprocess
import tempfile

SOURCE = """module samples;
@id("samples.inner") record Inner { @id("samples.inner.x") x: i64, @id("samples.inner.y") y: bool, }
@id("samples.outer") record Outer { @id("samples.outer.inner") inner: Inner, @id("samples.outer.flag") flag: bool, }
@id("samples.wide") record Wide { @id("w.a") a: bool, @id("w.b") b: bool, @id("w.c") c: bool, @id("w.d") d: bool, @id("w.e") e: bool, @id("w.f") f: bool, @id("w.g") g: bool, @id("w.h") h: bool, @id("w.i") i: bool, }
@id("samples.unsupported") fn unsupported(item: Wide) -> bool { item.a }
@id("samples.nested") fn nested(item: Outer) -> i64
    requires item.inner.x >= 0
    ensures result == 0
{ if item.inner.x == 1 { 1 } else { 0 } }
@id("samples.mixed_first") fn mixed_first(item: Outer, n: i64) -> i64
    requires item.inner.x >= 0 && n >= 0
    ensures result >= 0
    ensures result == 0
{ item.inner.x + n }
@id("samples.mixed_last") fn mixed_last(n: i64, item: Outer) -> i64
    requires item.inner.x >= 0 && n >= 0
    ensures result >= 0
    ensures result == 0
{ item.inner.x + n }
@id("samples.pair") fn pair(item: (i64, bool)) -> i64
    ensures result == 0
{ if item.0 == 1 { 1 } else { 0 } }
@id("samples.main") fn main() -> i64 { 0 }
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
        prefix="property-composed-", dir=args.scratch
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
        for name in ("nested", "pair"):
            item = next(item for item in report["functions"] if item["name"] == name)
            assert item["outcome"] == "analyzed", item
            witness = item["counterexample"]
            assert witness and witness["arguments"][0]["name"] == "item", item
            assert "1" in witness["arguments"][0]["value"]
        pair = next(item for item in report["functions"] if item["name"] == "pair")
        assert pair["counterexample"]["arguments"][0]["value"].startswith("(")
        for name, order in (
            ("mixed_first", ["item", "n"]),
            ("mixed_last", ["n", "item"]),
        ):
            item = next(item for item in report["functions"] if item["name"] == name)
            assert item["outcome"] == "analyzed", item
            witness = item["counterexample"]
            assert witness["index"] == 1, witness
            assert [arg["name"] for arg in witness["arguments"]] == order
        unsupported = next(
            item for item in report["functions"] if item["name"] == "unsupported"
        )
        assert unsupported["outcome"] == "deferred", unsupported
        again = subprocess.run(command, cwd=work, capture_output=True, timeout=120)
        assert (again.returncode, again.stdout) == (first.returncode, first.stdout)
    print("Composed property sampling checks passed")


if __name__ == "__main__":
    main()
