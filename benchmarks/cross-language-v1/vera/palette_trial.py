"""Rescore new live trials with exactly the released Vera integer seed list."""

import argparse
from itertools import combinations, product
from pathlib import Path
import subprocess
import sys
import tempfile

sys.path.insert(0, str(Path(__file__).resolve().parent))
import integer_trial as first
import palette_trials
from regression import require
import review


def check(report, equal):
    values = first.BOUNDARY["vera"]
    require(
        report["values"] == values
        and report["target"] == "probe.score"
        and report["arity"] == 4
        and report["authority"] == "none",
        "wrong target or values",
    )
    trials = report["trials"]
    require(
        len(trials) == 16 and 16 <= report["valid"] <= report["candidates"] <= 625,
        "trial budget",
    )
    vectors = [list(map(int, t["arguments"])) for t in trials]
    scored = first.score(vectors, equal)
    require(
        scored["distinct"] == 16
        and scored["inventories"]["vera"]["outside"] == 0
        and all(
            t["outcome"]["kind"] == "returned" and t["outcome"]["value"] == "0"
            for t in trials
        ),
        "runtime outcome",
    )
    coverage = report["coverage"]
    for size, kind in [(1, "single"), (2, "pair")]:
        expected = [
            (idx, vs)
            for idx in combinations(range(4), size)
            for vs in product(values, repeat=size)
        ]
        gaps = [
            i
            for i, (idx, vs) in enumerate(expected)
            if not any(tuple(args[j] for j in idx) == vs for args in vectors)
        ]
        require(
            coverage[kind + "s"] == len(expected)
            and coverage[kind + "_hits"] == len(expected) - len(gaps)
            and coverage[kind + "_gaps"] == gaps,
            "coverage mismatch",
        )
    return dict(
        observed=scored,
        arguments=vectors,
        full=review.digest(review.encode(report)),
        candidates=report["candidates"],
        valid=report["valid"],
    )


def run(compiler, scratch):
    require(
        scratch.is_absolute() and scratch.is_dir() and compiler.is_absolute(),
        "absolute paths required",
    )

    def pins():
        return dict(
            compiler=first.m.file_hash(compiler),
            engine=palette_trials.tool_ids(),
            vera=first.m.vera_identity(),
            drivers={
                p.name: first.m.file_hash(p)
                for p in (
                    Path(__file__).resolve(),
                    Path(first.__file__),
                    Path(first.m.__file__),
                )
            },
        )

    tools = pins()
    cases = {}
    with tempfile.TemporaryDirectory(dir=scratch) as root:
        work = Path(root)
        for name, equal in [("independent", False), ("correlated", True)]:
            v, s = first.fixtures(equal)
            vp, sp = work / "probe.vera", work / "probe.spx"
            vp.write_bytes(v)
            sp.write_bytes(s)
            vera = first.vera_test(vp, equal)
            result = palette_trials.generate(
                compiler, sp, work, "probe.score", list(first.BOUNDARY["vera"])
            )
            require(
                result["compiler"] == tools["compiler"]
                and result["source"] == review.digest(s)
                and result["tools"] == tools["engine"],
                "driver drift",
            )
            cases[name] = dict(
                sources=dict(vera=review.digest(v), semaprax=review.digest(s)),
                vera=vera,
                palette=check(result, equal),
            )
            require(vp.read_bytes() == v and sp.read_bytes() == s, "source drift")
    require(tools == pins(), "tool drift")
    return dict(
        schema="semaprax.vera-palette-trial.v1",
        authority="none",
        tools=tools,
        boundaries=first.BOUNDARY,
        cases=cases,
    )


def main():
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    for name in ("compiler", "scratch", "verify"):
        parser.add_argument("--" + name, type=Path, required=name != "verify")
    args = parser.parse_args()
    saved = tempfile.tempdir
    try:
        tempfile.tempdir = str(args.scratch)
        prior = review.read(args.verify, review.MAX_REPORT) if args.verify else None
        raw = review.encode(run(args.compiler, args.scratch))
        require(
            len(raw) <= review.MAX_REPORT
            and (
                prior is None
                or prior == raw == review.read(args.verify, review.MAX_REPORT)
            ),
            "stale or oversized trial",
        )
        sys.stdout.buffer.write(raw)
        return 0
    except (
        OSError,
        ValueError,
        TypeError,
        KeyError,
        AttributeError,
        ArithmeticError,
        ImportError,
        RuntimeError,
        subprocess.SubprocessError,
    ) as exc:
        print("Palette trial refused.", exc, file=sys.stderr)
        return 2
    finally:
        tempfile.tempdir = saved


if __name__ == "__main__":
    raise SystemExit(main())
