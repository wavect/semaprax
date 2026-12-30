"""Measure recursive tagged-result uniqueness with a private weakened contract."""

import argparse
import hashlib
import json
from pathlib import Path
import subprocess
import sys
import tempfile

HERE = Path(__file__).resolve().parent
REPO = HERE.parents[2]
SOURCE = REPO / "scripts/graph_review/variant-bit-countdown.spx"
CLI = REPO / "scripts/graph_review/verify_contracts.py"
sys.path.insert(0, str(HERE.parent))
from repair_context.common import CheckedFailure, TokenCounter  # noqa: E402

OLD = b"Clock::Idle {} => false,"
NEW = b"Clock::Idle {} => true,"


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
    require(exact.count(OLD) == 1, "unexpected fixture")
    weak = exact.replace(OLD, NEW, 1)
    counter = TokenCounter()
    rows = {}
    with tempfile.TemporaryDirectory(dir=scratch) as name:
        work = Path(name)
        tools = compiler_id = None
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
                "--variant-induction",
                "--unique-result",
                "clock.down",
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
                report["engine"] == "variant_induction"
                and report["status"] == ("proved" if status == 0 else "refuted")
                and len(report["functions"]) == 2
                and {row["id"]: row["status"] for row in report["functions"]}
                == {"clock.down": "proved", "app.main": "proved"}
                and report["input"]["source"] == digest(source)
                and set(unique) == {"id", "status", "witness"}
                and unique["id"] == "clock.down"
                and unique["status"] == expected,
                "unexpected proof",
            )
            witness = unique["witness"]
            if expected == "unique":
                require(witness is None, "unexpected unique witness")
            else:
                idle = {"variant": "clock.type", "case": "clock.idle", "fields": {}}
                tick = {
                    "variant": "clock.type",
                    "case": "clock.tick",
                    "fields": {"clock.count": "0"},
                }
                require(
                    type(witness) is dict
                    and set(witness) == {"args", "answers"}
                    and witness["args"] == [idle]
                    and len(witness["answers"]) == 2
                    and sorted(
                        json.dumps(x, sort_keys=True) for x in witness["answers"]
                    )
                    == sorted(json.dumps(x, sort_keys=True) for x in (idle, tick)),
                    "unexpected ambiguous witness",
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
                and len(brief["items"]) == 1
                and brief["items"][0]["unproved"] == []
                and brief["items"][0]["status"] == report["status"]
                and brief["items"][0]["uniqueness"]
                == {"id": "clock.down", "status": expected},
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
        schema="semaprax.recursive-answers-measurement.v1",
        compiler=compiler_id,
        rows=rows,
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
