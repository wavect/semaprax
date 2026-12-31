#!/usr/bin/env python3
"""Check bundled Option callback behavior: --compiler PATH --scratch DIR."""

import argparse
import json
from pathlib import Path
import shutil
import subprocess
import tempfile

MANIFEST = """schema = "semaprax.manifest.v1"

[package]
name = "consumer"
version = "0.1.0"

[modules]
entry = "consumer.app"
sources = ["src/app.spx", "src/tests.spx"]
tests = ["consumer.tests"]

[exports]
web = ["consumer.main"]

[dependencies]
std.option = "^0.1.0"
"""
APP = """module consumer.app;
use function @id("std.option.map") from std.option as map_option;
use function @id("std.option.flat_map") from std.option as flat_map;
use function @id("std.option.filter") from std.option as filter;
use function @id("std.option.get_or_else") from std.option as get_or_else;
@id("consumer.positive") fn positive(x: i64) -> bool { x > 0 }
@id("consumer.keep") fn keep(x: bool) -> bool { x }
@id("consumer.number") fn number(x: bool) -> Option<i64> {
    if x { Option<i64>::Some { value: 42 } } else { Option<i64>::None {} }
}
@id("consumer.explode") fn explode(x: i64) -> i64 { 1 / x }
@id("consumer.main") fn main() -> i64 {
    let yes = map_option(Some(3), positive);
    let kept = filter(yes, keep);
    let answer = flat_map(kept, number);
    let skipped = map_option(None, explode);
    let dropped = filter(Some(false), keep);
    if get_or_else<i64>(skipped, 7) == 7 && !get_or_else<bool>(dropped, false) {
        get_or_else<i64>(answer, 0)
    } else { 0 }
}
"""
TESTS = 'module consumer.tests; @id("consumer.tests.main") fn main() -> i64 { 0 }\n'
WASM = """import {readFile} from 'node:fs/promises';
import {instantiateBytes, semanticStatus} from './semaprax.js';
const {instance} = await instantiateBytes(await readFile('./app.wasm'));
for (let i = 0; i < 3; i++) {
  try { console.log(String(instance.exports.semaprax_main())); }
  catch (e) { const status = semanticStatus(e); if (!status) throw e;
    console.log(status.domain_id + ':' + status.code); }
}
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
    node = shutil.which("node")
    with tempfile.TemporaryDirectory(
        prefix="option-callbacks-", dir=args.scratch
    ) as work:
        root = Path(work)
        (root / "src").mkdir()
        (root / "semaprax.toml").write_text(MANIFEST)
        source = root / "src/app.spx"
        source.write_text(APP)
        (root / "src/tests.spx").write_text(TESTS)

        def run(*command, success=True, cwd=root):
            result = subprocess.run(
                list(map(str, command)), cwd=cwd, capture_output=True, timeout=120
            )
            if (result.returncode == 0) != success:
                raise AssertionError(
                    (command, result.returncode, result.stdout, result.stderr)
                )
            return result

        def web(label, expected):
            if not node:
                print("Node unavailable: Web execution skipped")
                return
            site = root / label
            run(args.compiler, "build", ".", "--target", "web", "-o", site)
            (site / "probe.mjs").write_text(WASM)
            out = run(node, "probe.mjs", cwd=site)
            assert out.stdout == (expected + "\n").encode() * 3, out.stdout

        run(args.compiler, "fmt", ".")
        canonical = source.read_bytes()
        assert b"map_option(Option<i64>::Some { value: 3 }, positive)" in canonical
        assert b"map_option(Option<i64>::None {}, explode)" in canonical
        assert b"filter(Option<bool>::Some { value: false }, keep)" in canonical
        run(args.compiler, "fmt", ".", "--check")
        assert source.read_bytes() == canonical
        run(args.compiler, "check", ".")
        graph_args = (args.compiler, "graph", "--joined", ".")
        raw = run(*graph_args).stdout
        assert raw == run(*graph_args).stdout
        joined = json.loads(raw)
        assert joined["schema"] == "semaprax.joined-project-graph.v1"
        assert (
            joined["project"] == "consumer" and joined["scope"] == "all_joined_modules"
        )
        assert (
            joined["source_authority"] is False and joined["target_execution"] is False
        )
        graph = joined["graph"]
        wire = json.dumps(graph)
        pairs = {
            (r["template_id"], r["callback_id"]): r for r in graph["option_instances"]
        }
        assert set(pairs) == {
            ("std.option.map", "consumer.positive"),
            ("std.option.map", "consumer.explode"),
            ("std.option.flat_map", "consumer.number"),
            ("std.option.filter", "consumer.keep"),
        }, pairs
        assert pairs["std.option.map", "consumer.positive"]["type_arguments"] == [
            "i64",
            "bool",
        ]
        assert pairs["std.option.flat_map", "consumer.number"]["type_arguments"] == [
            "bool",
            "i64",
        ]
        assert all(wire.count(row["instance_id"]) >= 2 for row in pairs.values())
        assert "std.option.get_or_else" in wire and "consumer.tests.main" in wire
        assert run(args.compiler, "run", ".").stdout == b"42\n"
        assert run(args.compiler, "run", ".", "--native").stdout == b"42\n"
        web("good-web", "42")

        failing = APP.replace("None, explode", "Some(0), explode")
        assert failing != APP
        source.write_text(failing)
        run(args.compiler, "fmt", ".")
        for extra in ((), ("--native",)):
            out = run(args.compiler, "run", ".", *extra, success=False)
            assert out.returncode == 1 and out.stdout == b"", (out.stdout, out.stderr)
            assert b"arithmetic" in out.stderr.lower(), out.stderr
        web("fault-web", "semaprax.arithmetic.v1:4")

        alternate = (
            APP.replace("positive(x: i64)", "different(x: i64)")
            .replace("consumer.positive", "consumer.different")
            .replace("), positive);", "), different);")
        )
        source.write_text(alternate)
        run(args.compiler, "fmt", ".")
        updated = json.loads(run(*graph_args).stdout)
        assert updated["revision"] != joined["revision"]
        assert any(
            row["callback_id"] == "consumer.different"
            for row in updated["graph"]["option_instances"]
        )
        invalid = APP.replace("), positive);", "), missing);")
        mismatch = APP.replace("map_option(Some", "map_option<i64, i64>(Some")
        effectful = APP.replace(
            '@id("consumer.positive")',
            'permit { process.stdout.write }\n@id("consumer.positive")',
            1,
        ).replace(
            "fn positive(x: i64) -> bool { x > 0 }",
            'fn positive(x: i64) -> bool uses { process.stdout.write } { println("x"); x > 0 }',
        )
        shadow = APP.replace("let yes =", "let positive = 3; let yes =")
        for bad in (invalid, mismatch, effectful, shadow):
            assert bad != APP
            source.write_text(bad)
            run(args.compiler, "fmt", ".")
            refused = run(*graph_args, success=False)
            assert not refused.stdout and b"SPX-T287" in refused.stderr, refused.stderr
        source.write_text(APP.replace("Some(3)", "Some(false)"))
        run(args.compiler, "fmt", ".")
        mismatch_error = run(*graph_args, success=False)
        assert not mismatch_error.stdout and b"SPX-T" in mismatch_error.stderr, (
            mismatch_error.stderr
        )

        # A caller's own binding of None is still evaluated as a variable.
        source.write_text(
            APP.replace(
                "let skipped =",
                "let None = Option<i64>::Some { value: 1 }; let skipped =",
            )
        )
        run(args.compiler, "fmt", ".")
        assert "map_option(None, explode)" in source.read_text()
        assert run(args.compiler, "run", ".").stdout == b"0\n"

        library = Path(__file__).resolve().parents[1] / "std/option/src/option.spx"
        raw_check = run(args.compiler, "check", library, success=False)
        assert b"SPX-T105" in raw_check.stderr and b"SPX-T2" not in raw_check.stderr, (
            raw_check.stderr
        )
        standalone = root / "single.spx"
        combined = (
            library.read_text()
            + "\n"
            + APP[APP.index('@id("consumer.positive")') :].replace("map_option", "map")
        )
        standalone.write_text(combined)
        run(args.compiler, "fmt", standalone)
        run(args.compiler, "fmt", standalone, "--check")
        single = json.loads(run(args.compiler, "graph", standalone).stdout)
        assert single["option_instances"] == graph["option_instances"]
        assert run(args.compiler, "run", standalone).stdout == b"42\n"
        for duplicate in (
            '@id("std.option.map") record Clash { @id("clash.x") x: i64, }',
        ):
            standalone.write_text(combined + duplicate + "\n")
            refused = run(args.compiler, "graph", standalone, success=False)
            assert not refused.stdout and b"SPX-T287" in refused.stderr, refused.stderr
        standalone.unlink()
        source.write_bytes(canonical)
        assert run(*graph_args).stdout == raw
        assert not run(
            args.compiler, "graph", "--joined", "src/app.spx", success=False
        ).stdout
        assert not run(
            args.compiler, "graph", "--joined", ".", "extra", success=False
        ).stdout
    print("Option callback checks passed")


if __name__ == "__main__":
    main()
