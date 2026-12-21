"""Two-byte maximality experiment on the same checked SEMAPRAX inputs."""

import argparse
import hashlib
import json
from pathlib import Path
import statistics
import subprocess
import sys
import tempfile
import time

HERE = Path(__file__).resolve().parent
CLI = HERE.parents[2] / "scripts" / "graph_review" / "refinement.py"
sys.path.insert(0, str(HERE.parent))
from repair_context.common import TokenCounter  # noqa: E402

LOOSE = b"""module counts;

@id("counts.low")
fn low(word: i64) -> i64
    requires word >= 0
    ensures result >= 0
    ensures result < 256
{
    word % 256
}

@id("counts.match")
fn matching(a: i64, b: i64) -> i64
    requires a >= 0
    requires b >= 0
    requires a <= 65535
    requires b <= 65535
    requires a != b
    ensures result >= 0
    ensures result < 2
    ensures result == 0 || low(a) == low(b)
{
    if low(a) == low(b) { 1 } else { 0 }
}

@id("app.main")
fn main() -> i64 { matching(0, 256) }
"""
EXACT = LOOSE.replace(
    b"    ensures result == 0 || low(a) == low(b)\n",
    b"    ensures result == 0 || low(a) == low(b)\n    ensures result == 1 || low(a) != low(b)\n",
)


def require(ok, message):
    if not ok:
        raise ValueError(message)


def digest(data):
    return "sha256:" + hashlib.sha256(data).hexdigest()


def validate(name, doc):
    if name == "comparison":
        queries = {q["name"]: q for q in doc["queries"]}
        require(
            doc["status"] == "breaking"
            and doc["violations"] == ["added_result"]
            and queries["before_ambiguous"]["status"] == "unsat"
            and queries["after_ambiguous"]["status"] == "sat"
            and queries["changed_return"]["status"] == "unsat"
            and doc["snapshots"]["before"]["source"] == digest(EXACT)
            and doc["snapshots"]["after"]["source"] == digest(LOOSE),
            "incorrect comparison",
        )
        return
    require(
        doc["snapshot"]["source"] == digest(LOOSE)
        and doc["status"] == "ambiguous"
        and doc["query"]["value"] == "0"
        and doc["query"]["checks"]["actual"] == "1",
        "expected two distinct permitted answers",
    )
    a, b = map(int, doc["query"]["arguments"])
    require(
        0 <= a <= 65535 and 0 <= b <= 65535 and a != b and a % 256 == b % 256,
        "invalid low-byte witness",
    )
    if name == "second_body":
        second = doc["second"]
        require(
            (a, b) == (0, 256)
            and second["changed_elsewhere"] == "unsat"
            and second["proof"]["status"] == "proved"
            and second["observation"]["evidence"]["outcome"]["value"] == "0",
            "expected verified private variant",
        )


def measure(compiler, scratch):
    require(compiler.is_absolute() and scratch.is_absolute(), "absolute paths required")
    with tempfile.TemporaryDirectory(dir=scratch) as root:
        work = Path(root)
        loose, exact = work / "loose.spx", work / "exact.spx"
        loose.write_bytes(LOOSE)
        exact.write_bytes(EXACT)
        base = [
            sys.executable,
            "-I",
            "-B",
            CLI,
            "--compiler",
            compiler,
            "--scratch",
            work,
            "--root",
            "counts.match",
        ]
        commands = {
            "single": ["--source", loose],
            "comparison": ["--calls", "--before", exact, "--after", loose],
            "second_body": [
                "--source",
                loose,
                "--arg",
                "0",
                "--arg",
                "256",
                "--answer",
                "0",
                "--demonstrate",
            ],
        }

        def invoke(options, expected=3):
            start = time.perf_counter_ns()
            p = subprocess.run(
                [*base, *options], cwd=work, capture_output=True, timeout=120
            )
            ms = (time.perf_counter_ns() - start) / 1e6
            require(
                p.returncode == expected and not p.stderr,
                f"exit {p.returncode} {p.stderr[:250]!r}",
            )
            return p.stdout, ms

        repaired = json.loads(invoke(["--source", exact], 0)[0])
        require(
            repaired["status"] == "unique"
            and repaired["snapshot"]["source"] == digest(EXACT),
            "repair must be unique",
        )
        names = list(commands)
        rows = {}
        for i in range(3):
            for name in names[i:] + names[:i]:
                wire, ms = invoke(commands[name])
                doc = json.loads(wire)
                validate(name, doc)
                require(doc["tools"] == repaired["tools"], "toolchain drift")
                path = work / (name + ".json")
                path.write_bytes(wire)
                brief, replay_ms = invoke(
                    [*commands[name], "--verify", path, "--max-bytes", "2048"]
                )
                view = json.loads(brief)
                require(
                    len(brief) <= 2048
                    and view["evidence"] == digest(wire)
                    and view.get("omitted", 0) == 0
                    and view["status"] == doc["status"],
                    "missing or unbound evidence",
                )
                row = rows.setdefault(
                    name, dict(wire=wire, brief=brief, generate_ms=[], replay_ms=[])
                )
                require((wire, brief) == (row["wire"], row["brief"]), "unstable bytes")
                row["generate_ms"].append(ms)
                row["replay_ms"].append(replay_ms)
        require(
            loose.read_bytes() == LOOSE and exact.read_bytes() == EXACT, "source drift"
        )

    count = TokenCounter()
    for row in rows.values():
        for key in ("generate_ms", "replay_ms"):
            row[key] = round(statistics.median(row[key]), 2)
        for key in ("wire", "brief"):
            wire = row.pop(key)
            row[key] = dict(bytes=len(wire), o200k_base=count.count(wire, "o200k_base"))
    return dict(medians_of=3, rows=rows)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    parser.add_argument("--compiler", type=Path, required=True)
    parser.add_argument("--scratch", type=Path, required=True)
    args = parser.parse_args()
    print(json.dumps(measure(args.compiler, args.scratch), sort_keys=True))
