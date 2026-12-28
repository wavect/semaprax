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

    # Freeze both earlier predicates independently of the current rule.
    # All shortcut variants use the same whole-list context validation.
    def literal_only(term):
        return z3.is_false(term) or (z3.is_not(term) and z3.is_true(term.arg(0)))

    def reflexive(term):
        if not (z3.is_not(term) and z3.is_eq(term.arg(0))):
            return literal_only(term)
        equality = term.arg(0)
        left, right = equality.arg(0), equality.arg(1)
        scalar = z3.is_bool(left) or (z3.is_bv(left) and left.size() == 64)
        return scalar and z3.eq(left, right)

    def run():
        with patch.object(z3, "Solver", wraps=z3.Solver) as solver:
            rows = [body_proof.prove(nodes[key]) for key in sorted(nodes)]
        return review.encode(rows), solver.call_count

    with patch.object(body_proof, "_check", body_proof._solve):
        oracle, fresh = run()
    # Freeze all three historical predicates, including the #3150 result.
    with patch.object(body_proof, "_negates_premise", return_value=False):
        with patch.object(body_proof, "_obviously_false", literal_only):
            before, old = run()
        with patch.object(body_proof, "_obviously_false", reflexive):
            previous, prior = run()
        after, current = run()
    live, count = run()
    require(oracle == before == previous == after == live, "complete proof rows differ")
    require(count == current, "unexpected premise shortcut on the identity trial")
    return after, fresh, old, prior, current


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
        wire, fresh, old, prior, current = measure(nodes)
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
        require(old - prior == (9 if case == "unchanged" else 8), "#3123 count drift")
        # Each body block and each equality contributes a literal safety
        # pair. The weakened guarantee is a single literal instead.
        require(prior - current == (17 if case == "weaken" else 18), "#3150 count drift")
        require(current == len(nodes) + int(case == "break"), "unexpected solver work")
        cases[case] = dict(
            source=info["source"],
            graph=info["graph"],
            proofs=review.digest(wire),
            functions=len(rows),
            refuted=[row["id"] for row in rows if row["status"] == "refuted"],
            fresh=fresh,
            literal_only=old,
            reflexive=prior,
            literal_pair=current,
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
