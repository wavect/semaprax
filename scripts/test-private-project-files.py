#!/usr/bin/env python3
"""Opt-in regression for explicitly authorised private project test files."""

import argparse
from concurrent.futures import ThreadPoolExecutor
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
    p.error("absolute --compiler and existing --scratch required")
with tempfile.TemporaryDirectory(prefix="private-project-", dir=a.scratch) as work:
    root = Path(work)
    project, parent = root / "project", root / "cases"
    (project / "src").mkdir(parents=True)
    parent.mkdir(mode=0o700)
    (project / "semaprax.toml").write_text("""schema = "semaprax.manifest.v1"

[package]
name = "demo"
version = "0.1.0"

[modules]
entry = "demo.app"
sources = ["src/app.spx", "src/tests.spx"]
tests = ["demo.tests"]

[exports]
web = ["demo.main"]
""")
    (project / "src/app.spx").write_text("""module demo.app;
@id("demo.main") fn main() -> i64 { 0 }
""")
    (project / "src/tests.spx").write_text("""module demo.tests;
permit { fs.read, fs.write }
@id("demo.tests.main") fn main() -> i64 { 0 }
@id("demo.test.pure") fn test_pure() -> i64 { 0 }
@id("demo.test.one") fn test_one() -> i64 uses { fs.write } {
    let name = "same";
    let data = "hello";
    let path = str_as_bytes(string_as_str(name));
    let bytes = str_as_bytes(string_as_str(data));
    let written = file_write_new(path, byte_len(path), bytes, byte_len(bytes));
    if written == 5usize { 0 } else { 1 }
}
@id("demo.test.two") fn test_two() -> i64 uses { fs.write } {
    let name = "same";
    let data = "hello";
    let path = str_as_bytes(string_as_str(name));
    let bytes = str_as_bytes(string_as_str(data));
    let written = file_write_new(path, byte_len(path), bytes, byte_len(bytes));
    if written == 5usize { 0 } else { 1 }
}
@id("demo.test.escape") fn test_escape() -> i64 uses { fs.write } {
    let name = "../escape";
    let data = "hello";
    let path = str_as_bytes(string_as_str(name));
    let bytes = str_as_bytes(string_as_str(data));
    let written = file_write_new(path, byte_len(path), bytes, byte_len(bytes));
    if written == 5usize { 0 } else { 1 }
}
@id("demo.test.roundtrip") fn test_roundtrip() -> i64 uses { fs.read, fs.write } {
    let count = test_one();
    let name = "same";
    let data = file_read_text(string_as_str(name));
    if count == 0 && data == "hello" { 0 } else { 1 }
}
@id("demo.test.loop") fn test_loop() -> i64 uses { fs.write } {
    let count = test_one();
    while true { 0 }
    count
}
""")
    fmt = subprocess.run(
        [str(a.compiler), "fmt", str(project)], capture_output=True, timeout=120
    )
    assert fmt.returncode == 0, (fmt.stdout, fmt.stderr)
    pure = subprocess.run(
        [str(a.compiler), "test", str(project), "--case", "demo.test.pure", "--json"],
        capture_output=True,
        timeout=120,
    )
    assert pure.returncode == 0, (pure.stdout, pure.stderr)

    def run(case, access="write", timeout="10000"):
        return subprocess.run(
            [
                str(a.compiler),
                "test",
                str(project),
                "--private-files",
                str(parent),
                "--private-access",
                access,
                "--private-timeout-ms",
                timeout,
                "--case",
                case,
                "--json",
            ],
            capture_output=True,
            timeout=120,
        )

    for case in ("demo.test.one", "demo.test.two", "demo.test.one"):
        result = run(case)
        assert result.returncode == 0 and json.loads(result.stdout)["passed"], (
            result.stdout,
            result.stderr,
        )
        assert not list(parent.iterdir())
    reread = run("demo.test.roundtrip", "read-write")
    assert reread.returncode == 0 and json.loads(reread.stdout)["passed"], (
        reread.stdout,
        reread.stderr,
    )
    assert not list(parent.iterdir())
    with ThreadPoolExecutor(max_workers=2) as pool:
        results = list(pool.map(run, ["demo.test.one", "demo.test.two"]))
    assert all(r.returncode == 0 for r in results), [
        (r.stdout, r.stderr) for r in results
    ]
    assert not list(parent.iterdir())
    for result in (
        run("demo.test.escape"),
        run("demo.test.one", "read"),
        run("demo.test.loop", timeout="1"),
    ):
        assert result.returncode == 1, (result.stdout, result.stderr)
        assert not json.loads(result.stdout)["passed"]
        assert not list(parent.iterdir())
    assert json.loads(result.stdout)["tests"][0]["outcome"] == "deadline"
    assert not (root / "escape").exists() and not (project / "same").exists()
    bad = run("demo.test.missing")
    assert bad.returncode == 2 and not list(parent.iterdir())
    alias = root / "link"
    alias.symlink_to(parent, target_is_directory=True)
    denied = subprocess.run(
        [
            str(a.compiler),
            "test",
            str(project),
            "--private-files",
            str(alias),
            "--private-access",
            "write",
            "--private-timeout-ms",
            "1000",
            "--case",
            "demo.test.one",
        ],
        capture_output=True,
        timeout=120,
    )
    assert denied.returncode == 2
    parent.chmod(0o755)
    denied = run("demo.test.one")
    assert denied.returncode == 2
    parent.chmod(0o700)
    assert not list(parent.iterdir())
