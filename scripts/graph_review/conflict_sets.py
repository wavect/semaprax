"""Find all minimal contradictions and safe domain relaxations in one scalar proof."""

import argparse
from itertools import combinations
from pathlib import Path
import subprocess
import sys
import tempfile
import time

sys.path.insert(0, str(Path(__file__).resolve().parent))
import prove_body
import regression
import review
from regression import require

SEARCH_SECONDS = 20


def concrete(terms, indices, arguments):
    """Check the emitted argument spellings against every retained requirement."""
    import z3

    substitutions = []
    for arg, text in zip(terms.args, arguments, strict=True):
        require(type(text) is str and len(text) <= 20, "bad argument")
        if z3.is_bool(arg):
            require(text in ("true", "false"), "bad boolean")
            value = z3.BoolVal(text == "true")
        else:
            n = int(text)
            require(
                z3.is_bv(arg)
                and arg.size() == 64
                and str(n) == text
                and -(1 << 63) <= n < 1 << 63,
                "bad integer",
            )
            value = z3.BitVecVal(n, 64)
        substitutions.append((arg, value))
    for index in indices:
        predicate, safe = terms.pre[index]
        for condition in (safe, predicate):
            expr = (
                z3.substitute(condition, *substitutions) if substitutions else condition
            )
            require(z3.is_true(z3.simplify(expr)), "unconfirmed witness")


def minimal(items):
    # Ordered safety is not monotone under deletion. Check every smaller set,
    # including those separated by an unsafe intermediate set.
    accepted = []
    for item in sorted(items, key=lambda x: (len(x), x)):
        if not any(set(other).issubset(item) for other in accepted):
            accepted.append(item)
    return accepted


def projection(node, keep):
    """Recheck the hypothetical requirements with body and postconditions intact."""
    import body_proof

    candidate = dict(node, requires_graph=[node["requires_graph"][i] for i in keep])
    row = body_proof.prove(candidate)
    failure = None
    for part in row["obligations"]:
        if part["status"] == "proved":
            continue
        require(
            part["phase"] in ("body", "ensures") and part["status"] == "refuted",
            "inconclusive projection",
        )
        failure = {k: part[k] for k in ("phase", "index", "reason", "args")}
        break
    require(
        row["status"]
        == (
            "refuted"
            if failure
            else "proved"
            if node["ensures_graph"]
            else "incomplete"
        ),
        "inconsistent projection",
    )
    return dict(status=row["status"], failure=failure)


def search(node):
    import z3
    import body_proof
    import body_terms

    deadline = time.monotonic() + SEARCH_SECONDS

    def budget():
        require(time.monotonic() < deadline, "search limit")

    terms = body_terms.lower(node)
    ids = [r["id"] for r in node["requires_graph"]]
    require(
        len(terms.pre) == len(ids) <= body_proof.MAX_CLAUSES
        and all(type(i) is str and i for i in ids)
        and len(ids) == len(set(ids)),
        "invalid requirements",
    )
    all_indices = tuple(range(len(ids)))
    states = {}
    models = {}
    for size in range(len(ids) + 1):
        for keep in combinations(all_indices, size):
            # Each ordered prefix was already checked as its own subset.
            # An unreachable suffix cannot affect the first failure.
            budget()
            conditions = []
            if keep:
                prefix = keep[:-1]
                if states[prefix] != "sat":
                    states[keep] = states[prefix]
                    continue
                for i in prefix:
                    value, safe = terms.pre[i]
                    conditions.extend((safe, value))
                value, safe = terms.pre[keep[-1]]
                state, _ = body_proof._check(conditions + [z3.Not(safe)], terms.args)
                if state == "sat":
                    states[keep] = "unsafe"
                    continue
                require(state == "unsat", "unknown safety")
                conditions.extend((safe, value))
            budget()
            state, args = body_proof._check(conditions, terms.args)
            require(state in ("sat", "unsat"), "unknown domain")
            states[keep] = state
            if state == "sat":
                models[keep] = args

    require(states[all_indices] == "unsat" and () in models, "domain mismatch")
    conflicts = minimal(k for k, s in states.items() if s == "unsat")

    def complement(group):
        return tuple(i for i in all_indices if i not in group)

    choices = []
    for removed in minimal(complement(keep) for keep in models):
        budget()
        keep = complement(removed)
        args = models[keep]
        concrete(terms, keep, args)
        result = projection(node, keep)
        budget()
        choices.append(dict(remove=list(removed), arguments=args, projection=result))
    counts = dict(
        satisfiable=len(models),
        conflicting=sum(s == "unsat" for s in states.values()),
        unsafe=sum(s == "unsafe" for s in states.values()),
    )
    return dict(
        status="explained",
        clauses=ids,
        counts=counts,
        conflicts=[list(c) for c in conflicts],
        choices=choices,
        minimum_deletions=len(choices[0]["remove"]),
    )


def analyze(node):
    import z3

    try:
        return search(node)
    except (
        ValueError,
        KeyError,
        TypeError,
        AttributeError,
        RecursionError,
        z3.Z3Exception,
    ):
        return dict(status="inconclusive")


def generate(compiler, source, root):
    driver = Path(__file__).resolve()
    pin = regression.file_digest(driver)
    data = review.read(source, review.MAX_SOURCE)
    proof, _, checked = prove_body._generate(compiler, source, None)
    require(proof["source"] == review.digest(data), "source drift")
    node = checked[1].get(root)
    require(
        node is not None and node.get("persistent") is True,
        "persistent target required",
    )
    row = next((r for r in proof["rows"] if r["id"] == root), None)
    require(row is not None, "missing proof")
    domain = next(o for o in row["obligations"] if o["phase"] == "domain")
    if (
        domain["status"] == "incomplete"
        and domain["reason"] == "impossible preconditions"
    ):
        analysis = analyze(node)
    elif domain["status"] == "proved":
        analysis = dict(status="satisfiable")
    else:
        analysis = dict(status="inconclusive")
    require(
        review.read(source, review.MAX_SOURCE) == data
        and regression.file_digest(driver) == pin
        and regression.file_digest(compiler) == proof["compiler"]
        and prove_body.tool_ids() == proof["tools"],
        "tool or input drift",
    )
    return dict(
        schema="semaprax.conflict-sets.v1",
        authority="none",
        driver=pin,
        proof=proof,
        root=root,
        search_seconds=SEARCH_SECONDS,
        analysis=analysis,
    )


def render(report, compact, budget, prior=None):
    raw = review.encode(report)
    require(
        len(raw) <= review.MAX_REPORT and (prior is None or prior == raw),
        "stale or oversized receipt",
    )
    out = raw
    if compact:
        analysis = report["analysis"]
        if analysis["status"] == "explained":
            analysis = dict(
                status="explained",
                conflicts=analysis["conflicts"],
                minimum_deletions=analysis["minimum_deletions"],
                counts=analysis["counts"],
                choices=[
                    dict(remove=c["remove"], projection=c["projection"]["status"])
                    for c in analysis["choices"]
                ],
            )
        out = review.encode(
            dict(
                schema="semaprax.compact-conflict-sets.v1",
                authority="none",
                full=review.digest(raw),
                root=report["root"],
                analysis=analysis,
            )
        )
    require(
        type(budget) is int and len(out) <= budget <= review.MAX_REPORT,
        "response limit",
    )
    return out


def main():
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    for name in ("source", "compiler", "scratch", "verify"):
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
        wire = render(report, args.compact, args.max_bytes, prior)
        require(
            prior is None or prior == review.read(args.verify, review.MAX_REPORT),
            "receipt drift",
        )
        sys.stdout.buffer.write(wire)
        return 0 if report["analysis"]["status"] in ("explained", "satisfiable") else 4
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
        print(f"Conflict analysis refused. {error}", file=sys.stderr)
        return 2
    finally:
        tempfile.tempdir = saved


if __name__ == "__main__":
    raise SystemExit(main())
