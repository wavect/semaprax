"""Score actual Vera and SEMAPRAX executions against three integer inventories."""

import argparse
import contextlib
import io
from itertools import combinations
from pathlib import Path
import subprocess
import sys
import tempfile
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parent))
import measure as m

sys.path.insert(0, str(m.ROOT / "scripts/graph_review"))
import pair_coverage
import pair_trials
import review
import trial_map
from regression import require

LIMIT = 16
BOUNDARY = {
    "semaprax": [-(1 << 63), -1, 0, 1, (1 << 63) - 1],
    "vera": [0, 1, -1, 2, -2, 10, -10, 100, -100],
    "shared": [-1, 0, 1],
}


def fixtures(equal):
    # Vera indexes repeated slot types from the most recent binding.
    vp = "@Int.3 == @Int.2" if equal else "true"
    sp = "x == y" if equal else "true"
    vera = f"""public fn score(@Int, @Int, @Int, @Int -> @Int)
  requires({vp})
  ensures(@Int.result == 0)
  effects(pure)
{{
  0
}}
"""
    semaprax = f"""module probe;
@id("probe.score") fn score(x: i64, y: i64, z: i64, w: i64) -> i64 requires {sp} ensures result == 0 {{ 0 }}
@id("app.main") fn main() -> i64 ensures result == 0 {{ 0 }}
"""
    return vera.encode(), semaprax.encode()


def score(samples, equal):
    require(
        samples
        and all(
            len(args) == 4
            and all(type(v) is int and -(1 << 63) <= v < 1 << 63 for v in args)
            and (not equal or args[0] == args[1])
            for args in samples
        ),
        "invalid input vector",
    )
    measures = {}
    for name, bounds in BOUNDARY.items():
        singles = {
            (i, x) for args in samples for i, x in enumerate(args) if x in bounds
        }
        pairs = {
            (i, j, args[i], args[j])
            for args in samples
            for i, j in combinations(range(4), 2)
            if args[i] in bounds and args[j] in bounds
        }
        n = len(bounds)
        total = 6 * n * n - (n * n - n if equal else 0)
        measures[name] = dict(
            singles=len(singles),
            pairs=len(pairs),
            feasible_pairs=total,
            gaps=total - len(pairs),
            outside=sum(any(v not in bounds for v in args) for args in samples),
        )
    return dict(
        executions=len(samples),
        distinct=len(set(map(tuple, samples))),
        inventories=measures,
    )


def vera_test(path, equal):
    import vera.cli
    import vera.tester

    require(
        vera.tester._BOUNDARY_INT == BOUNDARY["vera"]
        and vera.tester._I64_BOUND == 2**53,
        "Vera bounds changed",
    )
    executions = []
    run = vera.tester._run_trials

    def observe(compiled, name, inputs, *rest):
        before = [list(args) for args in inputs]
        results = run(compiled, name, inputs, *rest)
        require(
            name == "score"
            and len(results) == len(before)
            and all(r.status == "pass" for r in results),
            "unexpected Wasm observation",
        )
        executions.extend(before)
        return results

    out, err = io.StringIO(), io.StringIO()
    with (
        patch.object(vera.tester, "_run_trials", observe),
        contextlib.redirect_stdout(out),
        contextlib.redirect_stderr(err),
    ):
        code = vera.cli.cmd_test(
            str(path), as_json=True, trials=LIMIT, fn_name="score", distrust=True
        )
    reply = m.decode(out.getvalue().encode())
    require(
        code == 0
        and not err.getvalue()
        and reply["distrust"] is True
        and reply["ok"] is True
        and len(reply["functions"]) == 1,
        "Vera refused",
    )
    f = reply["functions"][0]
    require(
        f["name"] == "score"
        and f["trials_passed"] == f["trials_run"] == len(executions) >= LIMIT
        and len(executions) <= 36,
        "Vera counts disagree",
    )
    return dict(
        requested=LIMIT,
        reported=f["trials_run"],
        arguments=executions,
        first=score(executions[:LIMIT], equal),
        all=score(executions, equal),
    )


def verify_map(doc, compact, encoded, packed):
    raw = review.encode(doc)
    short = m.decode(compact)
    summary = m.decode(encoded)
    require(
        short["receipt"] == summary["receipt"] == review.digest(raw)
        and summary["status"] == short["status"] == doc["status"],
        "coverage binding",
    )
    for row, brief, record in zip(
        doc["rows"], short["rows"], summary["rows"], strict=True
    ):
        identity, status, count, signature, digits = record
        require(
            identity == row["id"] == brief["id"]
            and status == row["status"] == brief["status"]
            and count == len(row["trials"]) == brief["samples"],
            "map identity",
        )
        states = trial_map.unpack(signature, digits)
        gaps = []
        for i, ((assignment, state, hit), target) in enumerate(
            zip(states, row["targets"], strict=True)
        ):
            require(
                assignment == target["target"]
                and state == target["status"]
                and hit == bool(target["covered_by"]),
                "target mismatch",
            )
            if packed:
                require(target["queried"] == (digits[i] in "1246"), "query mismatch")
            if not hit and state in ("unknown", "unattempted"):
                gaps.append([i, state] if packed else target)
        require(
            gaps == brief["gaps"]
            and {s: sum(r[1] == s for r in states) for s in trial_map.STATES}
            == brief["counts"],
            "compact gap drift",
        )


def trial(compiler, path, work, packed, equal, counter):
    doc = pair_trials.generate(compiler, path, work, packed=packed)
    raw = review.encode(doc)
    compact = pair_trials.render(doc, True, review.MAX_REPORT, raw)
    encoded = trial_map.render(doc)
    verify_map(doc, compact, encoded, packed)
    row = next(r for r in doc["rows"] if r["id"] == "probe.score")
    work_counts = pair_coverage.summarize(row)
    samples = [list(map(int, t["arguments"])) for t in row["trials"]]
    require(
        all(
            t["outcome"]["value"] == "0" and t["outcome"]["type"] == "i64"
            for t in row["trials"]
        ),
        "unexpected result",
    )
    observed = score(samples, equal)
    ours = observed["inventories"]["semaprax"]
    require(
        observed["executions"] == LIMIT
        and work_counts["pair_hits"] == ours["pairs"]
        and work_counts["covered"] == 1 + ours["singles"] + ours["pairs"],
        "independent coverage mismatch",
    )
    if packed:
        require(
            work_counts["covered"] == (106 if equal else 117), "packing bound missed"
        )
    return dict(
        arguments=samples,
        work=work_counts,
        observed=observed,
        projection=m.decode(encoded),
        costs={
            name: m.k.cost(counter, wire)
            for name, wire in [("full", raw), ("compact", compact), ("map", encoded)]
        },
    )


def run(compiler, scratch):
    require(
        scratch.is_absolute() and scratch.is_dir() and compiler.is_absolute(),
        "absolute paths required",
    )

    def pins():
        return dict(
            compiler=m.file_hash(compiler),
            engine=pair_trials.tool_ids(),
            vera=m.vera_identity(),
            drivers={
                p.name: m.file_hash(p)
                for p in (
                    Path(__file__).resolve(),
                    Path(pair_coverage.__file__),
                    Path(trial_map.__file__),
                    Path(m.__file__),
                    Path(m.k.__file__),
                )
            },
        )

    tools = pins()
    counter = m.k.TokenCounter()
    tokens = [counter.identity(t) for t in m.k.PINNED_TOKENIZERS]
    require(
        tokens
        == m.decode((Path(__file__).parent / "edit-local.json").read_bytes())[
            "tokenizers"
        ],
        "tokenizer drift",
    )
    cases = {}
    with tempfile.TemporaryDirectory(dir=scratch) as root:
        work = Path(root)
        for name, equal in [("independent", False), ("correlated", True)]:
            v, s = fixtures(equal)
            vp, sp = work / "probe.vera", work / "probe.spx"
            vp.write_bytes(v)
            sp.write_bytes(s)
            cases[name] = dict(
                sources=dict(vera=review.digest(v), semaprax=review.digest(s)),
                vera=vera_test(vp, equal),
                ordinary=trial(compiler, sp, work, False, equal, counter),
                packed=trial(compiler, sp, work, True, equal, counter),
            )
            require(vp.read_bytes() == v and sp.read_bytes() == s, "source drift")
    require(tools == pins(), "tool drift")
    return dict(
        schema="semaprax.vera-integer-trial.v1",
        authority="none",
        tools=tools,
        tokenizers=tokens,
        boundaries=BOUNDARY,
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
        print("Integer trial refused.", exc, file=sys.stderr)
        return 2
    finally:
        tempfile.tempdir = saved


if __name__ == "__main__":
    raise SystemExit(main())
