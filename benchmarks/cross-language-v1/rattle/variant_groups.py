"""Compare grouped variant arms with a deterministic explicit expansion."""

import argparse
import hashlib
import json
from pathlib import Path
import subprocess
import sys
import tempfile

HERE = Path(__file__).resolve().parent
REPO = HERE.parents[2]
SOURCE = REPO / "scripts/graph_review/variant-groups.spx"
CLI = REPO / "scripts/graph_review/verify_contracts.py"
sys.path.insert(0, str(HERE.parent))
from repair_context.common import CheckedFailure, TokenCounter  # noqa: E402

GROUP = b"Kind::Red {} | Kind::Green {} | Kind::Blue {} if enabled => 1,"
EXPANDED = b" ".join(
    b"Kind::" + case + b" {} if enabled => 1," for case in (b"Red", b"Green", b"Blue")
)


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
    grouped = SOURCE.read_bytes()
    require(grouped.count(GROUP) == 1, "unexpected grouped fixture")
    expanded = grouped.replace(GROUP, EXPANDED, 1)
    target = b"Kind::Green {} if enabled => 1,"
    require(expanded.count(target) == 1, "unexpected expanded fixture")
    wrong = expanded.replace(target, target.replace(b"=> 1", b"=> 2"), 1)
    counter = TokenCounter()
    rows = {}
    with tempfile.TemporaryDirectory(dir=scratch) as name:
        work = Path(name)
        tools = None
        compiler_id = None
        for label, source, expected in (
            ("grouped", grouped, 0),
            ("expanded", expanded, 0),
            ("wrong", wrong, 3),
        ):
            path = work / (label + ".spx")
            path.write_bytes(source)
            formatted = subprocess.run(
                [compiler, "fmt", path],
                cwd=work,
                stdin=subprocess.DEVNULL,
                capture_output=True,
                timeout=30,
            )
            require(
                formatted.returncode == 0 and not formatted.stderr,
                "formatter refused input",
            )
            if label == "grouped":
                require(path.read_bytes() == source, "expected canonical fixture")
            source = path.read_bytes()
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
                    result.returncode == expected and not result.stderr,
                    f"{label}: exit {result.returncode}: {result.stderr[:250]!r}",
                )
                return result.stdout, json.loads(result.stdout)

            full, report = invoke([])
            require(
                report["input"]["source"] == digest(source)
                and report["engine"] == "variant_calls"
                and {row["id"] for row in report["functions"]}
                == {"signal.score", "app.main"}
                and all(len(row["obligations"]) == 3 for row in report["functions"])
                and report["status"] == ("proved" if expected == 0 else "refuted"),
                "unexpected proof",
            )
            if tools is None:
                tools, compiler_id = report["tools"], report["input"]["compiler"]
            require(
                report["tools"] == tools and report["input"]["compiler"] == compiler_id,
                "tool drift",
            )
            if label == "wrong":
                row = next(
                    item for item in report["functions"] if item["id"] == "signal.score"
                )
                failure = next(
                    item for item in row["obligations"] if item["status"] == "refuted"
                )
                require(
                    failure["phase"] == "ensures"
                    and failure["args"]
                    and failure["args"][0]["case"] == "signal.green"
                    and failure["args"][1] == "true"
                    and failure["replay"]["mode"] == "interpreter_wrapper",
                    "wrong body was not replayed",
                )
            receipt = work / (label + ".json")
            receipt.write_bytes(full)
            verdict, brief = invoke(
                ["--verify", receipt, "--verdict", "--max-bytes", "512"]
            )
            require(
                len(verdict) <= 512
                and brief["full"] == digest(full)
                and brief["status"] == report["status"],
                "invalid verdict",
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
                source=info(source),
                full=info(full),
                verdict=info(verdict),
            )
        require(SOURCE.read_bytes() == grouped, "fixture drift")
    return dict(
        schema="semaprax.variant-groups-measurement.v1", compiler=compiler_id, rows=rows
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
