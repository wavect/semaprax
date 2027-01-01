"""Measure receipts for a bounded word-prefix refinement example."""

import argparse
import hashlib
import json
from pathlib import Path
import subprocess
import sys
import tempfile

HERE = Path(__file__).resolve().parent
CLI = HERE.parents[2] / "scripts" / "graph_review" / "refinement.py"
SOURCE = HERE / "word-prefix.spx"


def require(condition, message):
    if not condition:
        raise ValueError(message)


def digest(data):
    return "sha256:" + hashlib.sha256(data).hexdigest()


def measure(compiler, scratch, *, tokens=False):
    require(
        compiler.is_absolute() and scratch.is_absolute() and scratch.is_dir(),
        "absolute compiler and scratch directory required",
    )
    exact = SOURCE.read_bytes()
    matching = [
        line
        for line in exact.splitlines(keepends=True)
        if line.startswith(b"    ensures differs(")
    ]
    require(
        len(matching) == 1
        and matching[0].endswith(b"\n")
        and not matching[0].endswith(b"\r\n"),
        "expected one LF-terminated differs guarantee",
    )
    weak = exact.replace(matching[0], b"", 1)
    with tempfile.TemporaryDirectory(dir=scratch) as directory:
        work = Path(directory)
        before, after = work / "exact.spx", work / "weak.spx"
        before.write_bytes(exact)
        after.write_bytes(weak)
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
            "prefix.match",
            "--bitwise",
        ]

        def invoke(options, expected):
            p = subprocess.run(
                [*base, *options], cwd=work, capture_output=True, timeout=120
            )
            require(
                p.returncode == expected and not p.stderr,
                f"exit {p.returncode}: {p.stderr[:250]!r}",
            )
            return p.stdout, json.loads(p.stdout)

        exact_wire, exact_doc = invoke(["--source", before], 0)
        require(
            exact_doc["status"] == "unique"
            and exact_doc["snapshot"]["source"] == digest(exact),
            "exact contract is not unique",
        )
        compare_wire, compare = invoke(
            ["--calls", "--before", before, "--after", after], 3
        )
        queries = {item["name"]: item for item in compare["queries"]}
        require(
            compare["status"] == "breaking"
            and compare["violations"] == ["added_result"]
            and queries["changed_return"]["status"] == "unsat"
            and compare["snapshots"]["before"]["source"] == digest(exact)
            and compare["snapshots"]["after"]["source"] == digest(weak),
            "unexpected comparison",
        )
        # Independently check the solver's proposed weaker answer using
        # byte arrays. No symbolic masks or shifts enter this comparison.
        added = queries["added_result"]
        a, b = [int(x).to_bytes(8, "little", signed=True) for x in added["arguments"]]
        longest = next((i for i in range(8) if a[i] != b[i]), 8)
        require(
            0 <= int(added["value"]) < longest < 8
            and all(
                int(added["checks"][side]["actual"]) == longest
                for side in ("before", "after")
            ),
            "invalid shorter prefix",
        )
        demonstration = [
            "--source",
            after,
            "--arg",
            "0",
            "--arg=-9223372036854775808",
            "--answer",
            "0",
            "--demonstrate",
        ]
        demo_wire, demo = invoke(demonstration, 3)
        require(
            demo["status"] == "ambiguous"
            and demo["snapshot"]["source"] == digest(weak)
            and demo["query"]["arguments"] == ["0", "-9223372036854775808"]
            and demo["query"]["value"] == "0"
            and demo["query"]["checks"]["actual"] == "7"
            and demo["second"]["changed_elsewhere"] == "unsat"
            and demo["second"]["proof"]["status"] == "proved"
            and demo["second"]["observation"]["evidence"]["outcome"]["value"] == "0",
            "unexpected demonstration",
        )
        require(
            exact_doc["tools"] == compare["tools"] == demo["tools"], "toolchain drift"
        )
        receipt = work / "demonstration.json"
        receipt.write_bytes(demo_wire)
        brief_wire, brief = invoke(
            [*demonstration, "--verify", receipt, "--max-bytes", "2048"], 3
        )
        require(
            len(brief_wire) <= 2048
            and brief["evidence"] == digest(demo_wire)
            and brief["status"] == demo["status"],
            "invalid compact verified receipt",
        )
        require(
            SOURCE.read_bytes() == exact
            and before.read_bytes() == exact
            and after.read_bytes() == weak
            and receipt.read_bytes() == demo_wire,
            "input drift",
        )

        counter = None
        if tokens:
            sys.path.insert(0, str(HERE.parent))
            from repair_context.common import TokenCounter

            counter = TokenCounter()

        def info(data):
            row = dict(bytes=len(data), sha256=digest(data))
            if counter:
                row["o200k_base"] = counter.count(data, "o200k_base")
            return row

        return dict(
            source=info(exact),
            weakened_source=info(weak),
            exact=info(exact_wire),
            comparison=info(compare_wire),
            demonstration=info(demo_wire),
            verified_compact=info(brief_wire),
        )


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    parser.add_argument("--compiler", type=Path, required=True)
    parser.add_argument("--scratch", type=Path, required=True)
    parser.add_argument(
        "--tokens",
        action="store_true",
        help="count with the pinned local o200k_base tokenizer",
    )
    try:
        print(
            json.dumps(
                measure(**vars(parser.parse_args())),
                sort_keys=True,
                separators=(",", ":"),
            )
        )
    except (ValueError, OSError, RuntimeError, subprocess.SubprocessError) as exc:
        sys.exit(str(exc))
