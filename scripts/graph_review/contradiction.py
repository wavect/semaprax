"""Explain impossible scalar preconditions with a safe subset-minimal core."""

import argparse
from pathlib import Path
import subprocess
import sys
import tempfile

sys.path.insert(0, str(Path(__file__).resolve().parent))
import prove_body
import regression
import review
from regression import require


def explain(node):
    import z3
    import body_proof
    import body_terms

    try:
        terms = body_terms.lower(node)
        clauses = node["requires_graph"]
        require(
            len(clauses) == len(terms.pre) and len(clauses) <= body_proof.MAX_CLAUSES,
            "invalid requirements",
        )
        ids = [clause["id"] for clause in clauses]
        require(
            all(type(i) is str and i for i in ids) and len(set(ids)) == len(ids),
            "invalid clause identities",
        )

        def subset(indices):
            assumptions = []
            for i in indices:
                value, safe = terms.pre[i]
                state, _ = body_proof._check(assumptions + [z3.Not(safe)], terms.args)
                if state != "unsat":
                    return "inconclusive", None
                assumptions.extend([safe, value])
            return body_proof._check(assumptions, terms.args)

        core = list(range(len(clauses)))
        state, _ = subset(core)
        if state == "sat":
            return {"status": "satisfiable"}
        if state != "unsat":
            return {"status": "inconclusive"}
        for index in list(core):
            candidate = [i for i in core if i != index]
            state, _ = subset(candidate)
            if state == "unsat":
                core = candidate
            elif state != "sat":
                return {"status": "inconclusive"}
        # Recheck the selected set and each deletion independently, including
        # ordered evaluation safety, rather than trusting the reduction pass.
        if subset(core)[0] != "unsat":
            return {"status": "inconclusive"}
        necessity = []
        for index in core:
            state, model = subset([i for i in core if i != index])
            if state != "sat" or model is None:
                return {"status": "inconclusive"}
            necessity.append(dict(index=index, id=ids[index], arguments=model))
        return dict(
            status="explained",
            core=[dict(index=i, id=ids[i]) for i in core],
            necessity=necessity,
        )
    except (
        ValueError,
        TypeError,
        KeyError,
        AttributeError,
        RecursionError,
        z3.Z3Exception,
    ):
        return {"status": "inconclusive"}


def generate(compiler, source, root):
    driver = Path(__file__).resolve()
    driver_hash = regression.file_digest(driver)
    data = review.read(source, review.MAX_SOURCE)
    proof, _, checked = prove_body._generate(compiler, source, None)
    require(proof["source"] == review.digest(data), "source drift")
    node = checked[1].get(root)
    require(
        node is not None and node.get("persistent") is True,
        "persistent target required",
    )
    row = next((r for r in proof["rows"] if r["id"] == root), None)
    require(row is not None, "missing target proof")
    domain = next(o for o in row["obligations"] if o["phase"] == "domain")
    if (
        domain["reason"] == "impossible preconditions"
        and domain["status"] == "incomplete"
    ):
        explanation = explain(node)
        if explanation["status"] == "satisfiable":
            explanation = {"status": "inconclusive"}
    elif domain["status"] == "proved":
        explanation = {"status": "satisfiable"}
    else:
        explanation = {"status": "inconclusive"}
    require(
        review.read(source, review.MAX_SOURCE) == data
        and regression.file_digest(driver) == driver_hash
        and regression.file_digest(compiler) == proof["compiler"]
        and prove_body.tool_ids() == proof["tools"],
        "input or tool drift",
    )
    return dict(
        schema="semaprax.contradiction.v1",
        authority="none",
        driver=driver_hash,
        root=root,
        proof=proof,
        explanation=explanation,
    )


def render(report, compact, budget, prior=None):
    raw = review.encode(report)
    require(
        len(raw) <= review.MAX_REPORT and (prior is None or prior == raw),
        "stale or oversized receipt",
    )
    out = (
        raw
        if not compact
        else review.encode(
            dict(
                schema="semaprax.compact-contradiction.v1",
                authority="none",
                full=review.digest(raw),
                root=report["root"],
                explanation=report["explanation"],
            )
        )
    )
    require(
        type(budget) is int and len(out) <= budget <= review.MAX_REPORT,
        "response limit",
    )
    return out


def main():
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    for name in ("compiler", "source", "scratch", "verify"):
        parser.add_argument("--" + name, type=Path, required=name != "verify")
    parser.add_argument("--root", required=True)
    parser.add_argument("--compact", action="store_true")
    parser.add_argument("--max-bytes", type=int, default=review.MAX_REPORT)
    args = parser.parse_args()
    saved = tempfile.tempdir
    try:
        require(
            args.scratch.is_absolute() and args.scratch.is_dir(),
            "absolute scratch required",
        )
        require(0 < args.max_bytes <= review.MAX_REPORT, "invalid budget")
        tempfile.tempdir = str(args.scratch)
        prior = review.read(args.verify, review.MAX_REPORT) if args.verify else None
        report = generate(args.compiler, args.source, args.root)
        sys.stdout.buffer.write(render(report, args.compact, args.max_bytes, prior))
        return {"explained": 0, "satisfiable": 0}.get(
            report["explanation"]["status"], 4
        )
    except (
        OSError,
        ValueError,
        TypeError,
        KeyError,
        AttributeError,
        ArithmeticError,
        ImportError,
        RecursionError,
        subprocess.SubprocessError,
    ) as error:
        print(f"Contradiction explanation refused. {error}", file=sys.stderr)
        return 2
    finally:
        tempfile.tempdir = saved


if __name__ == "__main__":
    raise SystemExit(main())
