"""Read one benchmark expression from stdin. Emit only a checked canonical file."""

import argparse
from pathlib import Path
import sys

sys.path.insert(0, str(Path(__file__).resolve().parent))
import compare as bank  # noqa: E402


def candidate(compiler, scratch, task, raw):
    bank.require(
        compiler.is_absolute()
        and compiler.is_file()
        and scratch.is_absolute()
        and scratch.is_dir(),
        "absolute compiler and scratch required",
    )
    bank.require(0 < len(raw) <= 4096, "expected one expression of at most 4096 bytes")
    source = bank.assemble(task, raw.decode("utf8"))
    bank.require(source, "invalid expression")
    text = bank.spx_fmt(compiler, scratch, task, source)
    bank.require(text, "compiler refused formatting")
    project, _ = bank.suite.project(task)
    outcome = bank.base.phase(
        compiler, scratch, project | {bank.base.CANDIDATE: text.encode()}
    )
    bank.require(outcome == "passed", f"public checks {outcome}")
    return text.encode()


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--compiler", required=True, type=Path)
    parser.add_argument("--scratch", required=True, type=Path)
    parser.add_argument("--task", required=True, choices=bank.suite.TASKS)
    args = parser.parse_args()
    try:
        sys.stdout.buffer.write(
            candidate(
                args.compiler, args.scratch, args.task, sys.stdin.buffer.read(4097)
            )
        )
    except (ValueError, OSError, TimeoutError) as error:
        print(f"candidate refused: {error}", file=sys.stderr)
        raise SystemExit(2)
