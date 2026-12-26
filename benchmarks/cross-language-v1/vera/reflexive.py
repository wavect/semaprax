"""Count fresh Z3 solvers for three cold CLI graphs, without a preview worker.

Use a private TMPDIR and run python3 -I -B reflexive.py --compiler /path/to/semaprax
with the graph review Z3 wheel. This measures solver construction, not latency
or contract compatibility. The weakened guarantee is intentionally vacuous.
"""

import argparse
from pathlib import Path
import sys
from unittest.mock import patch

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import incremental_trial  # noqa: E402

sys.path.insert(0, str(HERE.parents[2] / "scripts/graph_review"))
import prove_body  # noqa: E402
import review  # noqa: E402
from regression import require  # noqa: E402


def measure(nodes):
    import body_proof
    import z3

    # Restore just the pre-#3123 predicate. Keep full context validation,
    # fresh solver settings, lowering and all ordered obligations identical.
    def literal_only(term):
        return z3.is_false(term) or (z3.is_not(term) and z3.is_true(term.arg(0)))

    def run():
        with patch.object(z3, "Solver", wraps=z3.Solver) as solver:
            rows = [body_proof.prove(nodes[key]) for key in sorted(nodes)]
        return review.encode(rows), solver.call_count

    with patch.object(body_proof, "_obviously_false", literal_only):
        before, old_calls = run()
    after, new_calls = run()
    require(before == after, "complete proof rows differ")
    return after, old_calls, new_calls


def trial(compiler):
    # Load and identify the same bundled Z3 library as the body checker.
    tools = prove_body.tool_ids()
    sources = incremental_trial.sources("semaprax")
    names = {"app.main", *(f"probe.score{i}" for i in range(8))}
    cases = {}
    binary = None
    for case in ("unchanged", "break", "weaken"):
        info, nodes = prove_body.snapshot(compiler, sources[case])
        require(binary is None or binary == info["compiler"], "compiler changed")
        binary = info["compiler"]
        require(set(nodes) == names, "unexpected function inventory")
        wire, old, new = measure(nodes)
        rows = review.decode(wire)
        require([row["id"] for row in rows] == sorted(names), "proof inventory drift")
        for row in rows:
            broken = case == "break" and row["id"] == "probe.score6"
            require(row["status"] == ("refuted" if broken else "proved"), "verdict drift")
            if broken:
                failure = row["obligations"][-1]
                require(
                    failure["phase"] == "ensures"
                    and failure["reason"] == "postcondition"
                    and failure["status"] == "refuted"
                    and len(failure["args"]) == 1
                    and int(failure["args"][0]) != 0,
                    "missing nonzero counterexample",
                )
        # Eight independent identities plus main, except the changed score6.
        require(old - new == (9 if case == "unchanged" else 8), "solver count drift")
        cases[case] = dict(
            source=info["source"],
            graph=info["graph"],
            proofs=review.digest(wire),
            functions=len(rows),
            refuted=[row["id"] for row in rows if row["status"] == "refuted"],
            literal_only=old,
            reflexive=new,
        )
    require(prove_body.tool_ids() == tools, "tool drift")
    return dict(
        authority="none",
        compiler=binary,
        solver=tools["solver"],
        tools=review.digest(review.encode(tools)),
        driver=review.digest(Path(__file__).read_bytes()),
        cases=cases,
    )


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--compiler", required=True, type=Path)
    sys.stdout.buffer.write(review.encode(trial(parser.parse_args().compiler)))
