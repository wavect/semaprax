#!/usr/bin/env python3
"""Opt-in source-only interface-boundary comparison regression."""

import argparse
import json
from pathlib import Path
import subprocess
import tempfile

HOST = """module test.host;
@id("owner.regex") resource Regex { @id("owner.regex.drop") drop trivial; }
@id("owner.host") interface RegexHost permits { } {
    @id("owner.matches") import rust fn matches(regex: own Regex, value: i64) -> bool from "fixture::matches"
        effects { } failure infallible;
}
@id("owner.main") fn main() -> i64 { 0 }
"""
PROTOCOL = """module demo.proto;
@id("demo.shape") protocol Shape {
    @id("demo.shape.area") fn area(self: Shape) -> i64;
    @id("demo.shape.label") fn label(self: Self) -> bool;
}
@id("demo.main") fn main() -> i64 { 0 }
"""
BOUND = """module demo.bound;
@id("shape.point") record Point { @id("shape.point.x") x: i64, }
@id("shape.protocol") protocol Shape {
    @id("shape.area") fn area(self: Self) -> i64;
}
@id("shape.first") fn first(self: Point) -> i64 { self.x }
@id("shape.second") fn second(self: Point) -> i64 { 0 }
@id("shape.impl") impl "shape.protocol" for "shape.point" {
    "shape.area" = "shape.first";
}
@id("demo.main") fn main() -> i64 { 0 }
"""
DROP = """module demo.cleanup;
@id("io.file") resource File { @id("io.drop") drop import "io.finish"; }
@id("io.host") interface Host permits { } {
    @id("io.finish") import fn finish(file: own File) -> unit
        effects { } failure infallible consumes file always;
    @id("io.close") import fn close(file: own File) -> unit
        effects { } failure infallible consumes file always;
}
@id("demo.main") fn main() -> i64 { 0 }
"""
SELECTED = """module test.selected;
@id("host.api") interface Host permits { } {
    @id("host.call") import rust selected fn call from "fixture::call" effects { } failure infallible;
}
@id("app.main") fn main() -> i64 { 0 }
"""


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--compiler", required=True, type=Path)
    parser.add_argument("--scratch", required=True, type=Path)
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
        prefix="interface-boundary-", dir=args.scratch
    ) as work:
        root = Path(work)
        before, after = root / "before.spx", root / "after.spx"

        def compare(old, new, *extra, code=0):
            before.write_text(old)
            after.write_text(new)
            out = subprocess.run(
                [str(args.compiler), "doc", "--diff", str(before), str(after), *extra],
                cwd=root,
                capture_output=True,
                timeout=60,
            )
            assert out.returncode == code, (out.stdout, out.stderr)
            return json.loads(out.stdout)

        report = compare(HOST, HOST)
        assert report["verdict"] == "unchanged", report
        digest = report["before_digest"]
        assert compare(HOST, HOST, "--expect-before", digest)["verdict"] == "unchanged"
        assert (
            compare(HOST + "\n", HOST, "--expect-before", digest, code=1)["verdict"]
            == "unavailable"
        )
        ownership = HOST.replace("regex: own Regex", "regex: borrow Regex")
        refused = compare(HOST, ownership, code=1)
        assert refused["verdict"] == "unavailable" and refused["reason"] == "SPX-B107"
        # An opaque resource crosses the same i64 boundary as a value handle.
        changed = compare(HOST, HOST.replace("regex: own Regex", "regex: i64"))
        assert changed["verdict"] in ("breaking", "review"), changed
        assert any(
            row["id"] == "owner.matches" and "parameters_changed" in row["reasons"]
            for row in changed["changes"]
        ), changed
        effects = HOST.replace("permits { }", "permits { host.extra }").replace(
            "effects { }", "effects { host.extra }"
        )
        changed = compare(HOST, effects)
        assert changed["verdict"] == "breaking", changed
        assert any(
            row["id"] == "owner.matches" and "effect_added" in row["reasons"]
            for row in changed["changes"]
        ), changed
        assert compare(PROTOCOL, PROTOCOL)["verdict"] == "unchanged"
        changed = compare(PROTOCOL, PROTOCOL.replace("-> bool", "-> i64"))
        assert changed["verdict"] in ("breaking", "review"), changed
        assert any(row["id"] == "demo.shape" for row in changed["changes"]), changed
        for source, old, new, identity in (
            (HOST, "failure infallible", 'failure status "rust.v1"', "owner.matches"),
            (BOUND, '= "shape.first"', '= "shape.second"', "shape.impl"),
            (DROP, 'import "io.finish"', 'import "io.close"', "io.file"),
        ):
            changed = compare(source, source.replace(old, new))
            assert changed["verdict"] in ("breaking", "review"), changed
            assert any(row["id"] == identity for row in changed["changes"]), changed
        unavailable = compare(SELECTED, SELECTED, code=1)
        assert unavailable["verdict"] == "unavailable", unavailable
    print("Interface boundary comparisons passed")


if __name__ == "__main__":
    main()
