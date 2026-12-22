"""Replay v5 against every expected validity and the v4 first-failure codes."""

import argparse
from pathlib import Path
import sys

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import annotations as corpus  # noqa: E402

suite = corpus.suite


def replay(compiler, scratch):
    baseline = (HERE / "local-annotations.json").read_bytes()
    reference = corpus.check(baseline)
    matched = {}

    def live(key, start, raw, chunk):
        codes = suite.execute(compiler, scratch, raw, chunk, diagnostics=True)
        previous = reference["groups"][key]["codes"][start : start + len(chunk)]
        suite.require(codes == previous, (key, start, previous, codes))
        matched.setdefault(key, []).extend(codes)
        return codes

    result = corpus.measure(live)
    suite.require(result == reference, "incomplete comparison")
    return dict(
        profile="semaprax.schema.v5",
        revision=suite.REVISION,
        baseline=suite.g.digest(baseline),
        groups=len(matched),
        documents=sum(map(len, matched.values())),
        codes=suite.g.digest(suite.g.encode(matched)),
    )


def main():
    parser = argparse.ArgumentParser(allow_abbrev=False)
    parser.add_argument("--compiler", required=True, type=Path)
    parser.add_argument("--scratch", required=True, type=Path)
    parser.add_argument("--verify", type=Path)
    args = parser.parse_args()
    suite.require(args.compiler.is_absolute() and args.compiler.is_file(), "compiler")
    suite.require(args.scratch.is_absolute() and args.scratch.is_dir(), "scratch")
    raw = suite.g.encode(replay(args.compiler, args.scratch))
    if args.verify:
        suite.require(raw == args.verify.read_bytes(), "capture drift")
    sys.stdout.buffer.write(raw)


if __name__ == "__main__":
    main()
