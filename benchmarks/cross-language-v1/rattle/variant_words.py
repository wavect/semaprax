"""Measure unique and ambiguous tagged word-result proof receipts."""

import argparse
import hashlib
import json
from pathlib import Path
import subprocess
import sys
import tempfile

HERE = Path(__file__).resolve().parent
REPO = HERE.parents[2]
SOURCE = REPO / "scripts/graph_review/variant-words.spx"
CLI = REPO / "scripts/graph_review/verify_contracts.py"
sys.path.insert(0, str(HERE.parent))
from repair_context.common import CheckedFailure, TokenCounter  # noqa: E402

REMOVE = b"""    ensures match result {
        WordResult::Some { value: n } => n == i64_bit_and(x, 255),
        WordResult::None {} => false,
    }
"""


def require(condition, reason):
    if not condition:
        raise ValueError(reason)


def digest(data):
    return "sha256:" + hashlib.sha256(data).hexdigest()


def measure(compiler, proof_python, scratch):
    require(
        all(p.is_absolute() for p in (compiler, proof_python, scratch))
        and scratch.is_dir(),
        "absolute compiler, proof interpreter and scratch directory required",
    )
    exact = SOURCE.read_bytes()
    require(exact.count(REMOVE) == 1, "unexpected fixture")
    weak = exact.replace(REMOVE, b"", 1)
    counter = TokenCounter()
    rows = {}
    with tempfile.TemporaryDirectory(dir=scratch) as name:
        work = Path(name)
        tools = None
        compiler_id = None
        for label, source, status, expected in (
            ("exact", exact, 0, "unique"),
            ("weak", weak, 3, "ambiguous"),
        ):
            path = work / (label + ".spx")
            path.write_bytes(source)
            formatter = subprocess.run(
                [compiler, "fmt", path],
                cwd=work,
                stdin=subprocess.DEVNULL,
                capture_output=True,
                timeout=30,
            )
            require(
                formatter.returncode == 0
                and not formatter.stderr
                and path.read_bytes() == source,
                "expected canonical source",
            )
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
                "word.low_byte",
            ]

            def invoke(extra):
                proc = subprocess.run(
                    [*argv, *extra],
                    cwd=work,
                    stdin=subprocess.DEVNULL,
                    capture_output=True,
                    timeout=120,
                )
                require(
                    proc.returncode == status and not proc.stderr,
                    f"{label}: exit {proc.returncode}: {proc.stderr[:250]!r}",
                )
                return proc.stdout, json.loads(proc.stdout)

            full, report = invoke([])
            unique = report["uniqueness"]
            require(
                set(unique) == {"id", "status", "witness"}
                and unique["id"] == "word.low_byte"
                and unique["status"] == expected
                and ((unique["witness"] is not None) == (expected == "ambiguous"))
                and report["input"]["source"] == digest(source)
                and report["engine"] == "variant_calls"
                and report["status"] == ("proved" if status == 0 else "refuted")
                and {r["id"]: r["status"] for r in report["functions"]}
                == {"word.low_byte": "proved", "app.main": "proved"},
                "unexpected proof",
            )
            witness = unique["witness"]
            if witness is not None:
                (arg,) = witness["args"]
                low = int(arg) & 255

                def some(n):
                    return {
                        "variant": "word.result",
                        "case": "word.some",
                        "fields": {"word.value": str(n)},
                    }

                require(
                    low != 0
                    and witness["actual"] == some(low)
                    and witness["alternative"] == some(0),
                    "invalid alternate payload",
                )
            if tools is None:
                tools, compiler_id = report["tools"], report["input"]["compiler"]
            require(
                report["tools"] == tools and report["input"]["compiler"] == compiler_id,
                "tool drift",
            )
            receipt = work / (label + ".json")
            receipt.write_bytes(full)
            verdict, brief = invoke(
                ["--verify", receipt, "--verdict", "--max-bytes", "512"]
            )
            require(
                len(verdict) <= 512
                and brief["full"] == digest(full)
                and brief["items"][0]["uniqueness"]
                == {"id": "word.low_byte", "status": expected},
                "invalid verified verdict",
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
                    o200k_base=counter.count(data, "o200k_base"),
                )

            rows[label] = dict(
                graph=report["input"]["graph"],
                witness=witness,
                source=info(source),
                full=info(full),
                verdict=info(verdict),
                uniqueness=expected,
            )
        require(SOURCE.read_bytes() == exact, "fixture drift")
    return dict(
        schema="semaprax.variant-words-measurement.v1", compiler=compiler_id, rows=rows
    )


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    for key in ("compiler", "proof-python", "scratch"):
        parser.add_argument("--" + key, type=Path, required=True)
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
