"""Compare live boundary-pair trials with Vera's released test generator."""

import argparse
import contextlib
import io
from pathlib import Path
import sys
import tempfile

sys.path.insert(0, str(Path(__file__).resolve().parent))
import measure as m

sys.path.insert(0, str(m.ROOT / "scripts/graph_review"))
import pair_trials
import review
from regression import require


def fixtures(correlated):
    vpre = "@Bool.0 == @Bool.1" if correlated else "true"
    spre = "x == y" if correlated else "true"
    vera = f"public fn score(@Bool, @Bool -> @Int)\n  requires({vpre})\n  ensures(@Int.result == 0)\n  effects(pure)\n{{\n  0\n}}\n".encode()
    spx = f'module probe;\n@id("probe.score") fn score(x: bool, y: bool) -> i64 requires {spre} ensures result == 0 {{ 0 }}\n@id("app.main") fn main() -> i64 ensures result == 0 {{ 0 }}\n'.encode()
    return vera, spx


def validate(row, correlated):
    require(row["status"] == "sampled", "incomplete pair coverage")
    targets = row["targets"]
    expected = (
        [[]]
        + [[[i, v]] for i in range(2) for v in (False, True)]
        + [[[0, a], [1, b]] for a in (False, True) for b in (False, True)]
    )
    require(
        review.encode([r["target"] for r in targets]) == review.encode(expected),
        "target inventory drift",
    )
    observed = [r["arguments"] for r in row["trials"]]
    require(
        len(observed) == len(set(map(tuple, observed))) == (2 if correlated else 4),
        "unexpected witness count",
    )
    for t in targets:
        impossible = (
            correlated
            and len(t["target"]) == 2
            and t["target"][0][1] != t["target"][1][1]
        )
        require(
            t["status"] == ("unreachable" if impossible else "sampled"),
            "wrong target classification",
        )
        hits = [
            i
            for i, vector in enumerate(observed)
            if all((vector[j] == "true") == v for j, v in t["target"])
        ]
        require(
            review.encode(hits) == review.encode(t["covered_by"]),
            "wrong incidental coverage",
        )
        if not impossible:
            index = t["sample"]
            require(
                type(index) is int and 0 <= index < len(row["trials"]),
                "invalid witness index",
            )
            trial = row["trials"][index]
            args = trial["arguments"]
            require(
                len(args) == 2 and all(x in ("true", "false") for x in args),
                "invalid witness",
            )
            require(
                all((args[i] == "true") == value for i, value in t["target"]),
                "witness misses target",
            )
            require(not correlated or args[0] == args[1], "precondition violated")
            require(trial["outcome"]["kind"] == "returned", "interpreter failure")
    return {
        "samples": len(row["trials"]),
        "targets": len(targets),
        "sampled": sum(r["status"] == "sampled" for r in targets),
        "unreachable": sum(r["status"] == "unreachable" for r in targets),
        "unknown": 0,
        "unattempted": 0,
    }


def vera_test(path):
    import vera.cli
    import vera.tester

    captured = []
    original = vera.tester._run_trials

    def record(compiled, name, inputs, types, decl, alias_env):
        outcomes = original(compiled, name, inputs, types, decl, alias_env)
        require(
            name == "score" and len(outcomes) == len(inputs), "unexpected Vera trial"
        )
        for args, result in zip(inputs, outcomes, strict=True):
            require(
                len(args) == 2
                and all(type(x) in (bool, int) and x in (0, 1) for x in args),
                "unexpected Vera argument",
            )
            captured.append(
                {"arguments": [bool(x) for x in args], "status": result.status}
            )
        return outcomes

    vera.tester._run_trials = record
    out, err = io.StringIO(), io.StringIO()
    try:
        with contextlib.redirect_stdout(out), contextlib.redirect_stderr(err):
            status = vera.cli.cmd_test(
                str(path), as_json=True, trials=100, fn_name="score", distrust=True
            )
    finally:
        vera.tester._run_trials = original
    reply = m.decode(out.getvalue().encode())
    require(
        status == 0
        and not err.getvalue()
        and reply.get("ok") is True
        and len(reply["functions"]) == 1,
        "Vera test refused",
    )
    f = reply["functions"][0]
    require(
        f["trials_run"] == len(captured)
        and f["trials_passed"] == len(captured)
        and captured
        and all(r["status"] == "pass" for r in captured),
        "Vera observation mismatch",
    )
    return {
        "reported_trials": f["trials_run"],
        "executions": sorted(captured, key=lambda x: x["arguments"]),
    }


def run(compiler, scratch):
    require(
        compiler.is_absolute() and scratch.is_absolute() and scratch.is_dir(),
        "absolute compiler and scratch required",
    )
    tool = m.file_hash(compiler)
    vera_identity = m.vera_identity()

    def pins():
        return {
            p.name: m.file_hash(p)
            for p in (Path(__file__).resolve(), Path(m.__file__), Path(m.k.__file__))
        }

    files = pins()
    tools = pair_trials.tool_ids()
    cases = {}
    with tempfile.TemporaryDirectory(dir=scratch) as root:
        work = Path(root)
        for name, correlated in [("independent", False), ("correlated", True)]:
            vera, spx = fixtures(correlated)
            vp, sp = work / "probe.vera", work / "probe.spx"
            vp.write_bytes(vera)
            sp.write_bytes(spx)
            vr = vera_test(vp)
            require(
                all(
                    not correlated or x["arguments"][0] == x["arguments"][1]
                    for x in vr["executions"]
                ),
                "Vera precondition violation",
            )
            report = pair_trials.generate(compiler, sp, work)
            row = next(r for r in report["rows"] if r["id"] == "probe.score")
            summary = validate(row, correlated)
            require(vp.read_bytes() == vera and sp.read_bytes() == spx, "source drift")
            cases[name] = {
                "sources": {"vera": m.k.sha256(vera), "semaprax": m.k.sha256(spx)},
                "vera": vr,
                "semaprax": {"counts": summary, "row": row},
            }
    require(
        m.file_hash(compiler) == tool
        and m.vera_identity() == vera_identity
        and pins() == files
        and pair_trials.tool_ids() == tools,
        "tool drift",
    )
    return {
        "schema": "semaprax.vera-pair-trial.v1",
        "authority": "none",
        "compiler": tool,
        "drivers": files,
        "vera_release": vera_identity,
        "semaprax_tools": tools,
        "scope": "Vera distrust mode reports executions of score. Arguments and statuses come from its released Wasm trial runner. SEMAPRAX counts boundary targets separately from executions. Both are local observations.",
        "cases": cases,
    }


def main():
    p = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    p.add_argument("--compiler", type=Path, required=True)
    p.add_argument("--scratch", type=Path, required=True)
    p.add_argument("--verify", type=Path)
    args = p.parse_args()
    try:
        prior = review.read(args.verify, review.MAX_REPORT) if args.verify else None
        wire = review.encode(run(args.compiler, args.scratch))
        require(
            len(wire) <= review.MAX_REPORT
            and (
                prior is None
                or (
                    prior == wire
                    and review.read(args.verify, review.MAX_REPORT) == prior
                )
            ),
            "stale or oversized receipt",
        )
        sys.stdout.buffer.write(wire)
        return 0
    except (OSError, ValueError, TypeError, KeyError, AttributeError, ImportError) as e:
        print("Pair comparison refused:", e, file=sys.stderr)
        return 1


if __name__ == "__main__":
    raise SystemExit(main())
