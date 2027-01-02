#!/usr/bin/env python3
"""Focused adjacent-example CLI regression; requires an explicit compiler."""

import argparse
import hashlib
import json
from pathlib import Path
import subprocess
import tempfile

p = argparse.ArgumentParser()
p.add_argument("--compiler", type=Path, required=True)
p.add_argument("--scratch", type=Path, required=True)
a = p.parse_args()
if (
    not a.compiler.is_absolute()
    or not a.scratch.is_absolute()
    or not a.scratch.is_dir()
):
    p.error("--compiler and --scratch must be absolute; scratch must exist")

with tempfile.TemporaryDirectory(prefix="adjacent-examples-", dir=a.scratch) as work:
    source = Path(work) / "examples.spx"
    original = """module demo;
@id("demo.increment") fn increment(x: i64) -> i64 { x + 1 }
// example: (2) => 3
// example: (-1) => 0
@id("demo.enabled") fn enabled(x: bool) -> bool { !x }
// example: (true) => false
@id("demo.main") fn main() -> i64 { 0 }
"""

    def run(text, *args):
        source.write_text(text)
        result = subprocess.run(
            [str(a.compiler), "test", str(source), *args],
            cwd=work,
            capture_output=True,
            timeout=120,
        )
        assert source.read_text() == text
        return result

    def command(*args, expected=0):
        proc = subprocess.run(
            [str(a.compiler), *map(str, args)],
            cwd=work,
            capture_output=True,
            timeout=120,
        )
        assert proc.returncode == expected, (args, proc.stdout[:800], proc.stderr[:800])
        return proc.stdout

    passed = run(original, "--json")
    assert passed.returncode == 0, (passed.stdout, passed.stderr)
    rows = json.loads(passed.stdout)["tests"]
    assert sorted((r["stable_id"], r["passed"]) for r in rows) == sorted(
        [
            ("demo.increment.example1", True),
            ("demo.increment.example2", True),
            ("demo.enabled.example1", True),
        ]
    )
    assert {r["example"]["id"] for r in rows} == {r["stable_id"] for r in rows}
    command("fmt", source)
    canonical = source.read_bytes()
    command("fmt", source)
    assert source.read_bytes() == canonical
    current = json.loads(command("graph", "--examples", source))
    assert current["source"] == "sha256:" + hashlib.sha256(canonical).hexdigest()
    assert current["graph"] == json.loads(command("graph", source))
    assert len(current["examples"]) == 3 and current["examples"][1]["inputs"] == ["-1"]
    assert not any(
        n.get("id", "").startswith("demo.increment.example")
        for n in current["graph"]["nodes"]
    )
    patch = Path(work) / "change.spatch"
    patch.write_text(
        f"base {current['graph']['revision']}\nrename demo.increment to plus_one\nrequire no-new-effects\n"
    )
    command("patch", source, patch)
    assert "fn plus_one(" in source.read_text()
    assert (
        json.loads(command("graph", "--examples", source))["examples"]
        == current["examples"]
    )
    assert json.loads(command("test", source, "--json"))["passed"]
    bad = run(original.replace("(2) => 3", "(2) => 4"), "--json")
    assert bad.returncode == 1, (bad.stdout, bad.stderr)
    failures = [
        r["stable_id"] for r in json.loads(bad.stdout)["tests"] if not r["passed"]
    ]
    assert failures == ["demo.increment.example1"], failures
    replay = json.loads(
        command("test", source, "--case", failures[0], "--json", expected=1)
    )
    assert (
        len(replay["tests"]) == 1 and replay["tests"][0]["example"]["expected"] == "4"
    )
    assert command("run", source).strip() == b"0"
    good = json.loads(
        command("test", source, "--case", "demo.increment.example2", "--json")
    )
    assert good["passed"] and len(good["tests"]) == 1
    assert b"SPX-P131" in command(
        "test", source, "--case", "demo.missing", "--json", expected=1
    )
    malformed = run(original.replace("(2) => 3", "(false) => 3"))
    assert malformed.returncode == 1 and b"SPX-P131" in malformed.stderr, (
        malformed.stdout,
        malformed.stderr,
    )
    checked = subprocess.run(
        [str(a.compiler), "check", str(source)],
        cwd=work,
        capture_output=True,
        timeout=120,
    )
    assert checked.returncode != 0, (checked.stdout, checked.stderr)
    source.write_text(original.replace("(2) => 3", "(2) => 4"))
    checked = subprocess.run(
        [str(a.compiler), "check", str(source)],
        cwd=work,
        capture_output=True,
        timeout=120,
    )
    assert checked.returncode == 0, (checked.stdout, checked.stderr)
    misplaced = run(
        original.replace("// example: (2) => 3", "// example: (2) => 3\n// unrelated")
    )
    assert misplaced.returncode == 1 and b"SPX-P131" in misplaced.stderr, (
        misplaced.stdout,
        misplaced.stderr,
    )
    for text in (
        original.replace("(2) => 3", "(2) => true"),
        original.replace("(2) => 3", "(2) => main()"),
        original.replace("(2) => 3", "(2) => 3\n" + "// example: (2) => 3\n" * 32),
        original.replace("module demo;", "module demo; permit { fs.read }").replace(
            "-> i64 { x", "-> i64 uses { fs.read } { x"
        ),
    ):
        result = run(text)
        assert result.returncode == 1 and b"SPX-P131" in result.stderr, (
            result.stdout,
            result.stderr,
        )
    print("Adjacent scalar examples, graph, formatting, rename and selection passed")

    # A failing author example must have no effect on a production export.
    outputs = []
    for index, text in enumerate(
        (
            original.replace("(2) => 3", "(2) => 4"),
            "".join(
                line
                for line in original.splitlines(keepends=True)
                if not line.startswith("// example:")
            ),
        )
    ):
        source.write_text(text)
        output = Path(work) / f"case{index}.wasm"
        command(
            "build",
            source,
            "--target",
            "wasm",
            "--export",
            "demo.increment",
            "-o",
            output,
        )
        outputs.append((output / "app.wasm").read_bytes())
    assert outputs[0] == outputs[1]
    print("Production Wasm export unchanged")
