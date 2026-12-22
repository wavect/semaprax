"""Read the four validation tasks as JSON and return one checked SPX bundle."""

import argparse
import hashlib
import json
from pathlib import Path
import subprocess
import sys

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent))
import compare as c  # noqa: E402

MAX_INPUT = 65536
TASKS = tuple(c.suite.TASKS)
MODES = ("raw", "format-preview", "expressions")


def decode(raw, expressions):
    c.require(0 < len(raw) <= MAX_INPUT, "invalid response size")
    try:
        tasks = json.loads(raw.decode("utf8"), object_pairs_hook=c.base.unique)
    except RecursionError as exc:
        raise ValueError("nesting limit") from exc
    c.require(
        type(tasks) is dict and tasks.keys() == set(TASKS), "expected four named tasks"
    )
    limit = 4096 if expressions else 8192
    for task, text in tasks.items():
        c.require(
            type(text) is str and text.strip() and len(text.encode()) <= limit,
            f"{task}: invalid source size or type",
        )
    return tasks


def source(compiler, scratch, task, text, mode):
    if mode == "expressions":
        text = c.assemble(task, text)
    if not text or not c.suite.tokens(task, text):
        return None
    if mode == "raw":
        return text
    return c.spx_fmt(compiler, scratch, task, text)


def fingerprint(compiler):
    with compiler.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def prepare(compiler, scratch, raw, mode):
    c.require(
        compiler.is_absolute()
        and compiler.is_file()
        and scratch.is_absolute()
        and scratch.is_dir()
        and mode in MODES,
        "invalid compiler, scratch or mode",
    )
    tasks = decode(raw, mode == "expressions")
    identity = fingerprint(compiler)
    files = {}
    for task in TASKS:
        text = source(compiler, scratch, task, tasks[task], mode)
        c.require(text, f"{task}: invalid candidate")
        project, _ = c.suite.project(task)
        result = c.base.phase(
            compiler, scratch, project | {c.base.CANDIDATE: text.encode()}
        )
        c.require(result == "passed", f"{task}: public checks {result}")
        files[task] = dict(source=text, sha256=c.digest(text.encode()))
    c.require(identity == fingerprint(compiler), "compiler drift")
    return c.suite.render(
        dict(
            schema="semaprax.validation-bundle.v1",
            mode=mode,
            compiler_sha256=identity,
            input_sha256=c.digest(raw),
            files=files,
        ),
        None,
    )


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--compiler", required=True, type=Path)
    parser.add_argument("--scratch", required=True, type=Path)
    parser.add_argument("--mode", choices=MODES, default="raw")
    args = parser.parse_args()
    try:
        sys.stdout.buffer.write(
            prepare(
                args.compiler,
                args.scratch,
                sys.stdin.buffer.read(MAX_INPUT + 1),
                args.mode,
            )
        )
    except (OSError, ValueError, subprocess.TimeoutExpired) as exc:
        print(f"bundle refused: {exc}", file=sys.stderr)
        raise SystemExit(2)
