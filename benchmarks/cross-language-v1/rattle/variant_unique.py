"""Measure checked variant uniqueness receipts with the cached tokenizer."""

import argparse
import hashlib
import json
from pathlib import Path
import subprocess
import sys
import tempfile

HERE = Path(__file__).resolve().parent
REPO = HERE.parents[2]
SOURCE = REPO / "scripts/graph_review/variant-calls.spx"
CLI = REPO / "scripts/graph_review/verify_contracts.py"
sys.path.insert(0, str(HERE.parent))
from repair_context.common import CheckedFailure, TokenCounter  # noqa: E402


def require(condition, reason):
    if not condition:
        raise ValueError(reason)


def digest(data):
    return "sha256:" + hashlib.sha256(data).hexdigest()


def measure(compiler, scratch, proof_python):
    require(
        proof_python.is_absolute()
        and compiler.is_absolute()
        and scratch.is_absolute()
        and scratch.is_dir(),
        "absolute proof interpreter, compiler and scratch directory required",
    )
    weak = SOURCE.read_bytes()
    old = b"Choice::Some { value: n } => n == x, Choice::None {} => x == 0,"
    new = b"Choice::Some { value: n } => n == x && x != 0, Choice::None {} => x == 0,"
    require(weak.count(old) == 1, "unexpected fixture")
    exact = weak.replace(old, new, 1)
    counter = TokenCounter()
    binary = None
    with tempfile.TemporaryDirectory(dir=scratch) as name:
        work = Path(name)
        rows = {}
        tools = None
        for label, source, status, expected in (
            ("weak", weak, 3, "ambiguous"),
            ("exact", exact, 0, "unique"),
        ):
            path = work / (label + ".spx")
            path.write_bytes(source)
            argv = [
                proof_python,
                "-I",
                "-B",
                CLI,
                "--compiler",
                compiler,
                "--scratch",
                work,
                "--source",
                path,
                "--unique-result",
                "choice.make",
            ]

            def invoke(extra):
                result = subprocess.run(
                    [*argv, *extra],
                    cwd=work,
                    stdin=subprocess.DEVNULL,
                    capture_output=True,
                    timeout=120,
                )
                require(
                    result.returncode == status and not result.stderr,
                    f"{label}: exit {result.returncode}: {result.stderr[:250]!r}",
                )
                return result.stdout, json.loads(result.stdout)

            full, report = invoke([])
            unique = report["uniqueness"]
            require(
                set(unique) == {"id", "status", "witness"}
                and unique["id"] == "choice.make"
                and unique["status"] == expected
                and ((unique["witness"] is not None) == (expected == "ambiguous")),
                "unexpected uniqueness result",
            )
            require(report["input"]["source"] == digest(source), "source mismatch")
            if tools is None:
                tools = report["tools"]
                binary = report["input"]["compiler"]
            require(
                report["tools"] == tools and report["input"]["compiler"] == binary,
                "tool drift",
            )
            receipt = work / (label + ".json")
            receipt.write_bytes(full)
            verdict, projected = invoke(
                ["--verify", receipt, "--verdict", "--max-bytes", "512"]
            )
            require(
                len(verdict) <= 512
                and projected["full"] == digest(full)
                and projected["items"][0]["uniqueness"]
                == {"id": "choice.make", "status": expected},
                "unexpected verified verdict",
            )
            require(
                path.read_bytes() == source and receipt.read_bytes() == full,
                "input drift",
            )

            def info(data):
                return dict(
                    bytes=len(data),
                    sha256=digest(data),
                    cl100k_base=counter.count(data, "cl100k_base"),
                )

            rows[label] = dict(
                source=info(source),
                full=info(full),
                verdict=info(verdict),
                uniqueness=expected,
            )
        require(SOURCE.read_bytes() == weak, "fixture drift")
    return dict(
        schema="semaprax.variant-uniqueness-measurement.v1", compiler=binary, rows=rows
    )


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    parser.add_argument("--proof-python", type=Path, default=Path(sys.executable))
    parser.add_argument("--compiler", type=Path, required=True)
    parser.add_argument("--scratch", type=Path, required=True)
    try:
        print(
            json.dumps(
                measure(**vars(parser.parse_args())),
                sort_keys=True,
                separators=(",", ":"),
            )
        )
    except (CheckedFailure, ValueError, OSError, subprocess.SubprocessError) as error:
        sys.exit(str(error))
