#!/usr/bin/env python3
"""Preview a static extension registry, then write an approved copy of a locked Project."""

import argparse
import hashlib
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import tomllib

sys.path.insert(0, str(Path(__file__).resolve().parent / "package_proposals"))
from extensions import (
    MAX_SELECTION_BYTES,
    parse_selection,
    render_registry,
    resolve_hooks,
)  # noqa: E402
from snapshot import digest, encode, read, require, snapshot  # noqa: E402
from workflow import Runner  # noqa: E402

MODULE = "src/extensions.spx"
SCHEMA = "semaprax.extension-review.v1"


def inspect(run, project):
    report = json.loads(
        run("package", "inspect", project, "--json", "--max-bytes", "1048576")
    )
    require(
        report["schema"] == "semaprax.package-inspect.v1", "unknown package inventory"
    )
    imports = [
        {
            "package": row["name"],
            "version": row["version"],
            "id": alias["id"],
            "sha256": row["subject_digest"],
            "capabilities": row["capabilities"],
        }
        for row in report["packages"]
        for alias in row["aliases"]
        if alias["module"] == "app.extensions"
    ]
    return report["lock_digest"], imports


def fingerprint(compiler):
    with compiler.open("rb") as stream:
        return "sha256:" + hashlib.file_digest(stream, "sha256").hexdigest()


HEADER = b"// semaprax.extensions.v1 "


def generated(run, scratch, hooks):
    # Reconstruct the prior projection as well as the new one. Never discard
    # a manual edit to this module, even when the project was relocked.
    path = scratch / "registry.spx"
    path.write_bytes(render_registry(hooks))
    # Scratch is outside the manifest. Request the Project spelling explicitly.
    run("fmt", "--explicit", path)
    canonical = read(path, 65536)
    if not hooks:
        return canonical
    selection = encode({"schema": "semaprax.extensions.v1", "hooks": hooks})
    return HEADER + selection + canonical


def prepare(args):
    source = args.project.absolute()
    compiler = args.compiler
    require(
        compiler.is_absolute() and compiler.is_file(),
        "select an absolute compiler path",
    )
    require(
        (args.out is None) == (args.approve is None),
        "supply --out and --approve together",
    )
    raw = read(args.selection, MAX_SELECTION_BYTES)
    selected = parse_selection(raw)
    compiler_id = fingerprint(compiler)
    parent = args.out.absolute().parent if args.out else Path(tempfile.gettempdir())
    require(
        not parent.resolve().is_relative_to(source.resolve()),
        "scratch or output inside project",
    )
    if args.out:
        require(not os.path.lexists(args.out), "destination already exists")

    with tempfile.TemporaryDirectory(prefix="extensions-", dir=parent) as scratch:
        work = Path(scratch).resolve()
        project = work / "project"
        before = snapshot(source, project)
        manifest = tomllib.loads(read(project / "semaprax.toml", 1048576).decode())
        require(MODULE in manifest["modules"]["sources"], "declare src/extensions.spx")
        module = project / MODULE
        prior = read(module, 65536)
        run = Runner(compiler, work)
        # One inspection per selected provider plus two inventories, two
        # canonical module projections and one lock write.
        run.remaining = len(selected) + 5
        old_lock, prior_imports = inspect(run, project)
        previous = []
        if prior.startswith(HEADER):
            previous = parse_selection(prior[len(HEADER) :].split(b"\n", 1)[0])
        require(prior == generated(run, work, previous), "edited registry module")
        hooks = resolve_hooks(selected, project, run)
        module.write_bytes(generated(run, work, selected))
        run("lock", project, "--write")
        new_lock, imports = inspect(run, project)
        require(
            sorted((h["package"], h["id"], h["sha256"]) for h in hooks)
            == sorted((i["package"], i["id"], i["sha256"]) for i in imports),
            "compiled imports differ from the selected hooks",
        )
        review = {
            "schema": SCHEMA,
            "compiler": compiler_id,
            "input": before,
            "selection": digest(raw),
            "contract": "(i64, i64) -> i64",
            "effects": [],
            "previous": {
                "lock": old_lock,
                "module": digest(prior),
                "imports": prior_imports,
                "hooks": previous,
            },
            "hooks": hooks,
            "lock": new_lock,
            "module": digest(read(module, 65536)),
            "candidate": snapshot(project),
        }
        pin = digest(encode(review))
        if args.out:
            require(args.approve == pin, "stale review")
            require(
                snapshot(source) == before
                and read(args.selection, MAX_SELECTION_BYTES) == raw,
                "input changed during review",
            )
            require(
                fingerprint(compiler) == compiler_id, "compiler changed during review"
            )
            require(not os.path.lexists(args.out), "destination already exists")
            project.rename(args.out)
        return {**review, "review": pin, "published": args.out is not None}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("compiler", "project", "selection"):
        parser.add_argument("--" + name, type=Path, required=True)
    parser.add_argument("--out", type=Path)
    parser.add_argument("--approve")
    args = parser.parse_args()
    try:
        receipt = prepare(args)
    except (OSError, KeyError, TypeError, RecursionError, subprocess.SubprocessError):
        print("refused: invalid project or unavailable tool", file=sys.stderr)
        return 1
    except ValueError as error:
        print(f"refused: {error}", file=sys.stderr)
        return 1
    sys.stdout.buffer.write(encode(receipt))
    return 0


if __name__ == "__main__":
    sys.exit(main())
