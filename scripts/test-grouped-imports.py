#!/usr/bin/env python3
"""Exercise grouped imports with --compiler PATH --scratch DIR."""

import argparse
import json
from pathlib import Path
import subprocess
import tempfile

MANIFEST = """schema = "semaprax.manifest.v1"

[package]
name = "grouped"
version = "0.1.0"

[modules]
entry = "app.main"
sources = ["src/app.spx", "src/lib.spx", "src/tests.spx"]
tests = ["app.tests"]

[exports]
web = ["app.main", "lib.first"]
"""
PROVIDER = """module app.lib;
@id("lib.first") fn first(x: i64) -> i64 { x + 1 }
@id("lib.second") fn second(x: i64) -> i64 { x * 2 }
"""
GROUPED = """module app.main;
// retained group comment
use function from app.lib { "lib.first" as next, // retained member comment
    "lib.second" as twice, };
@id("app.main") fn main() -> i64 { twice(next(20)) }
"""
TESTS = 'module app.tests; @id("app.tests.main") fn main() -> i64 { 0 }\n'


def rename(daemon, root):
    with subprocess.Popen(
        [
            daemon,
            "--stdio",
            "--manifest-path",
            root / "semaprax.toml",
            "--allow-project-rename",
        ],
        cwd=root,
        stdin=subprocess.PIPE,
        stdout=subprocess.PIPE,
        text=True,
    ) as worker:

        def call(index, method, params=None):
            request = {"jsonrpc": "2.0", "id": index, "method": method}
            if params is not None:
                request["params"] = params
            worker.stdin.write(json.dumps(request) + "\n")
            worker.stdin.flush()
            response = json.loads(worker.stdout.readline())
            assert "result" in response, response
            return response["result"]

        try:
            opened = call(1, "workspace/open")
            subject = {k: opened[k] for k in ("project_revision", "workspace_revision")}
            preview = call(
                2,
                "rename/preview",
                {
                    **subject,
                    "target_id": "lib.first",
                    "from": "first",
                    "to": "successor",
                },
            )["preview"]
            applied = call(
                3,
                "rename/apply",
                {**subject, "preview_digest": preview["preview_digest"]},
            )
            assert applied["applied"] is True
        finally:
            worker.stdin.close()
            try:
                worker.wait(timeout=10)
            except subprocess.TimeoutExpired:
                worker.kill()
                raise
    assert "fn successor(" in (root / "src/lib.spx").read_text()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--compiler", type=Path, required=True)
    parser.add_argument("--scratch", type=Path, required=True)
    parser.add_argument("--daemon", type=Path, required=True)
    args = parser.parse_args()
    if (
        not args.daemon.is_absolute()
        or not args.daemon.is_file()
        or not args.compiler.is_absolute()
        or not args.compiler.is_file()
        or not args.scratch.is_absolute()
        or not args.scratch.is_dir()
    ):
        parser.error(
            "compiler must be an absolute file and scratch an existing absolute directory"
        )
    with tempfile.TemporaryDirectory(
        prefix="grouped-import-", dir=args.scratch
    ) as work:
        root = Path(work)
        (root / "src").mkdir()
        (root / "semaprax.toml").write_text(MANIFEST)
        app = root / "src/app.spx"
        app.write_text(GROUPED)
        (root / "src/lib.spx").write_text(PROVIDER)
        (root / "src/tests.spx").write_text(TESTS)

        def run(*command, success=True):
            out = subprocess.run(
                [str(args.compiler), *command],
                cwd=root,
                capture_output=True,
                timeout=120,
            )
            if (out.returncode == 0) != success:
                raise AssertionError((command, out.returncode, out.stdout, out.stderr))
            return out

        run("fmt", ".")
        formatted = app.read_text()
        assert 'use function @id("lib.first") from app.lib as next;' in formatted
        assert 'use function @id("lib.second") from app.lib as twice;' in formatted
        assert (
            formatted.count("// retained group comment")
            == formatted.count("// retained member comment")
            == 1
        )
        run("fmt", ".", "--check")
        run("check", ".")
        assert run("run", ".").stdout == b"42\n"
        graph = json.loads(run("graph", "semaprax.toml").stdout)
        wire = json.dumps(graph)
        assert "lib.first" in wire and "lib.second" in wire
        references = json.loads(
            run(
                "query", "semaprax.toml", "references", "--id", "lib.first", "--json"
            ).stdout
        )
        assert "lib.first" in json.dumps(references) and "src/app.spx" in json.dumps(
            references
        )

        offset = formatted.index("next(20)")
        at = json.loads(
            run(
                "query",
                "semaprax.toml",
                "references",
                "--at",
                "src/app.spx",
                str(offset),
                "--json",
            ).stdout
        )
        assert "lib.first" in json.dumps(at), at
        rename(args.daemon, root)
        assert app.read_text() == formatted
        assert run("run", ".").stdout == b"42\n"
        assert "lib.first" in run("graph", "semaprax.toml").stdout.decode()

        mixed = GROUPED.replace(
            ' // retained member comment\n    "lib.second" as twice, };',
            ' };\nuse function @id("lib.second") from app.lib as twice;',
        )
        assert mixed != GROUPED
        app.write_text(mixed)
        run("fmt", ".")
        run("check", ".")
        assert run("run", ".").stdout == b"42\n"

        for bad in [
            GROUPED.replace('"lib.second" as twice', '"lib.absent" as twice'),
            GROUPED.replace('"lib.second" as twice', '"lib.second" as next'),
        ]:
            app.write_text(bad)
            run("fmt", ".")
            denied = run("check", ".", success=False)
            assert b"SPX-G" in denied.stderr, denied.stderr
            assert b"src/app.spx:5:1" in denied.stderr
            if "as next," in bad and '"lib.second" as next' in bad:
                assert b"earlier import at 3:1" in denied.stderr
        for malformed in ("", ", ".join(f'"lib.{i}" as f{i}' for i in range(65))):
            app.write_text(
                f"module app.main; use function from app.lib {{ {malformed} }};"
            )
            assert b"SPX-G170" in run("fmt", ".", success=False).stderr
        app.write_text(GROUPED.replace('"lib.second" as twice', '"lib.second"'))
        denied = run("fmt", ".", success=False)
        assert b"SPX-G170" in denied.stderr, denied.stderr
    print("Grouped import checks passed")


if __name__ == "__main__":
    main()
