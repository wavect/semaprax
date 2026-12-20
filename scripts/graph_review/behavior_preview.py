"""Compare two proved scalar bodies on their shared input domain."""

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


def symbolic(before, after):
    import z3
    import body_proof
    import body_terms

    try:
        left, right = body_terms.lower(before), body_terms.lower(after)
        # Both lowerings must have bound the exact same positional symbols.
        if len(left.args) != len(right.args) or any(
            not a.eq(b) for a, b in zip(left.args, right.args, strict=True)
        ):
            return {"status": "unsupported"}
        premises = [z3.And(safe, value) for value, safe in left.pre + right.pre]
        solver = z3.Solver()
        solver.set(
            timeout=body_proof.TIMEOUT_MS,
            rlimit=body_proof.RESOURCE_LIMIT,
            random_seed=0,
        )
        solver.add(*premises)
        state = solver.check()
        if state == z3.unsat:
            return {"status": "disjoint"}
        if state != z3.sat:
            return {"status": "unknown"}
        solver = z3.Solver()
        solver.set(
            timeout=body_proof.TIMEOUT_MS,
            rlimit=body_proof.RESOURCE_LIMIT,
            random_seed=0,
        )
        solver.add(
            *premises, left.body[1], right.body[1], left.body[0] != right.body[0]
        )
        state = solver.check()
        if state == z3.unsat:
            return {"status": "no_difference_found"}
        if state != z3.sat:
            return {"status": "unknown"}
        model = solver.model()

        def value(term):
            v = model.eval(term, model_completion=True)
            if z3.is_bool(term) and (z3.is_true(v) or z3.is_false(v)):
                return "true" if z3.is_true(v) else "false"
            if z3.is_bv(term) and term.size() == 64 and z3.is_bv_value(v):
                n = v.as_long()
                return str(n if n < 2**63 else n - 2**64)
            raise ValueError("unsupported model")

        return {
            "status": "difference",
            "arguments": [value(a) for a in left.args],
            "predicted": [value(left.body[0]), value(right.body[0])],
        }
    except (
        ValueError,
        TypeError,
        KeyError,
        AttributeError,
        RecursionError,
        z3.Z3Exception,
    ):
        return {"status": "unsupported"}


def generate(compiler, before, after, root):
    driver = Path(__file__).resolve()
    driver_hash = regression.file_digest(driver)
    sources = [review.read(p, review.MAX_SOURCE) for p in (before, after)]
    results = [prove_body._generate(compiler, p, None) for p in (before, after)]
    reports = [r[0] for r in results]
    require(
        reports[0]["tools"] == reports[1]["tools"]
        and reports[0]["compiler"] == reports[1]["compiler"],
        "tool drift",
    )
    require(
        [r["source"] for r in reports] == [review.digest(s) for s in sources],
        "source drift",
    )
    nodes = [r[2][1].get(root) for r in results]
    require(
        all(n is not None and n.get("persistent") is True for n in nodes),
        "persistent target required",
    )
    rows = [
        next((row for row in r["rows"] if row["id"] == root), None) for r in reports
    ]
    require(all(row is not None for row in rows), "missing target proof")

    def signature(node):
        return (
            [p["type_id"] for p in node["params"]],
            node["return_type_id"],
            [p["ownership_mode"] for p in node["params"]],
        )

    require(signature(nodes[0]) == signature(nodes[1]), "target signature changed")
    if any(row["status"] != "proved" for row in rows):
        comparison = {"status": "unproved"}
    else:
        comparison = symbolic(*nodes)
    if comparison["status"] == "difference":
        observations = []
        with tempfile.TemporaryDirectory(prefix="spx-behavior-") as tmp:
            work = Path(tmp)
            for source, report, node, predicted in zip(
                sources, reports, nodes, comparison["predicted"], strict=True
            ):
                (work / "probe.spx").write_bytes(source)
                observation = regression.evaluate(
                    compiler,
                    work,
                    source,
                    {"revision": report["revision"]},
                    node,
                    comparison["arguments"],
                )
                outcome = observation["outcome"]
                require(
                    outcome["kind"] == "returned" and outcome["value"] == predicted,
                    "symbolic result did not replay",
                )
                observations.append(observation)
        require(
            comparison["predicted"][0] != comparison["predicted"][1],
            "identical results",
        )
        comparison["observations"] = observations
    require(
        [review.read(p, review.MAX_SOURCE) for p in (before, after)] == sources
        and regression.file_digest(driver) == driver_hash
        and regression.file_digest(compiler) == reports[0]["compiler"]
        and prove_body.tool_ids() == reports[0]["tools"],
        "input or tool drift",
    )
    return dict(
        schema="semaprax.behavior-preview.v1",
        authority="none",
        driver=driver_hash,
        root=root,
        proofs=reports,
        comparison=comparison,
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
                schema="semaprax.compact-behavior-preview.v1",
                authority="none",
                full=review.digest(raw),
                root=report["root"],
                comparison=report["comparison"],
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
    for name in ("compiler", "before", "after", "scratch", "verify"):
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
        report = generate(args.compiler, args.before, args.after, args.root)
        sys.stdout.buffer.write(render(report, args.compact, args.max_bytes, prior))
        return {"difference": 3, "no_difference_found": 0}.get(
            report["comparison"]["status"], 4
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
        print(f"Behavior preview refused. {error}", file=sys.stderr)
        return 2
    finally:
        tempfile.tempdir = saved


if __name__ == "__main__":
    raise SystemExit(main())
