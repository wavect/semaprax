"""Replay all search decisions from Go's pinned RE2 search fixtures."""

import argparse
from collections import defaultdict
import hashlib
import json
from pathlib import Path
import subprocess
import sys
import tempfile

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parents[3] / "scripts/json_schema"))
from admission import Refusal  # noqa: E402
import runtime_session  # noqa: E402
import re2_compiler  # noqa: E402
from table import encode, digest  # noqa: E402

FIXTURE = "b6876d87b65a31a3d909f58f7100d9f7b501dfd4c79c3e6a73c50868de434c9d"


def replay(args):
    with args.fixture.open("rb") as stream:
        raw = stream.read(65536)
    if hashlib.sha256(raw).hexdigest() != FIXTURE:
        raise ValueError("unexpected RE2 fixture revision")
    oracle = subprocess.run(
        [args.oracle], input=raw, check=True, timeout=30, capture_output=True
    ).stdout
    groups = defaultdict(list)
    for line in oracle.splitlines():
        case = json.loads(line)
        groups[case["Pattern"]].append(case)
    if len(groups) != 552 or sum(map(len, groups.values())) != 1888:
        raise ValueError("unexpected search count")
    rejected = []
    matched = []
    errors = []
    differences = []
    with tempfile.TemporaryDirectory(dir=args.scratch) as root:
        work = Path(root)
        patterns = list(groups)
        for start in range(0, len(patterns), 128):
            compiler = re2_compiler.Compiler(args.re2_compiler, args.re2_pin)
            with runtime_session.engine_factory(
                args.engine, args.engine_pin, work, compiler
            ) as prepare:
                for pattern in patterns[start : start + 128]:
                    cases = groups[pattern]
                    lines = [r["Line"] for r in cases]
                    try:
                        session = prepare(encode({"pattern": pattern}), work)
                    except Refusal as exc:
                        if exc.code == "re2-syntax" and all(
                            c["Skip"] == "unsupported-Go-syntax" for c in cases
                        ):
                            rejected.extend(lines)
                        else:
                            errors.append(
                                dict(lines=lines, code=exc.code, path=exc.path)
                            )
                        continue
                    for i in range(0, len(cases), 32):
                        batch = cases[i : i + 32]
                        docs = [encode(c["Text"]).removesuffix(b"\n") for c in batch]
                        for case, words in zip(batch, session.run(docs), strict=True):
                            if case["Match"] != case["FixtureMatch"]:
                                differences.append(case["Line"])
                            expected = [0] if case["Match"] else [3 * 4096, 0]
                            if case["Skip"] or words != expected:
                                errors.append(
                                    dict(
                                        line=case["Line"],
                                        expected=expected,
                                        words=words,
                                    )
                                )
                            else:
                                matched.append(case["Line"])
    success = (
        len(matched) == 1808 and len(rejected) == 80 and not errors and not differences
    )
    return dict(
        fixture=FIXTURE,
        oracle_output=digest(oracle),
        engine=args.engine_pin,
        compiler=args.re2_pin,
        patterns=len(groups),
        selected=1888,
        matched=len(matched),
        matched_lines_digest=digest(encode(sorted(matched))),
        syntax_refused=len(rejected),
        refused_lines=sorted(rejected),
        go_fixture_differences=differences,
        errors=errors,
        success=success,
    )


if __name__ == "__main__":
    parser = argparse.ArgumentParser(allow_abbrev=False)
    for key in ("engine", "re2-compiler", "oracle", "fixture", "scratch"):
        parser.add_argument("--" + key, type=Path, required=True)
    parser.add_argument("--engine-pin", required=True)
    parser.add_argument("--re2-pin", required=True)
    args = parser.parse_args()
    if not all(p.is_absolute() for p in vars(args).values() if isinstance(p, Path)):
        parser.error("absolute paths required")
    report = replay(args)
    print(json.dumps(report, indent=2, sort_keys=True))
    sys.exit(0 if report["success"] else 1)
