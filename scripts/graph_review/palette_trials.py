"""Generate and replay bounded pair trials over an explicit integer palette."""

import argparse
from itertools import combinations
from pathlib import Path
import subprocess
import sys
import tempfile

sys.path.insert(0, str(Path(__file__).resolve().parent))
import z3
import body_proof
import body_terms
import conflict_sets
import pair_trials
import prove_body
import regression
import review
from regression import require


def validate(values):
    require(
        type(values) is list
        and 1 <= len(values) <= 9
        and all(type(v) is int and body_terms.LO <= v <= body_terms.HI for v in values)
        and len(set(values)) == len(values),
        "expected a palette of 1–9 distinct signed i64 values",
    )
    return values.copy()


def integer(token):
    require(0 < len(token) <= 20, "invalid signed decimal")
    value = int(token)
    require(
        str(value) == token and body_terms.LO <= value <= body_terms.HI,
        "invalid signed decimal",
    )
    return value


def vectors(width, values):
    """Use a quadratic schedule plus a variant for each pair of equal columns."""
    values = validate(values)
    require(type(width) is int and 1 <= width <= 4, "expected 1–4 i64 arguments")
    n = len(values)
    candidates = {}
    for collapsed in [None, *combinations(range(width), 2)]:
        for shift in range(n):
            for i in range(n):
                # For nine entries all four columns are permutations within a
                # shift. The first two shifts give fresh pairs in every column.
                positions = [i, i + shift, 2 * i + shift, 4 * i + shift]
                if collapsed is not None:
                    left, right = collapsed
                    positions[right] = positions[left]
                candidate = tuple(values[k % n] for k in positions[:width])
                candidates[candidate] = None
    for v in values:
        candidates[(v,) * width] = None
    require(len(candidates) <= 625, "candidate limit")
    return list(candidates)


def _hits(width, indices):
    """Separate the single and pair inventories, both in palette order."""
    n = len(indices)
    for i, index in enumerate(indices):
        yield ("single", i * width + index)
    for k, (i, j) in enumerate(combinations(range(n), 2)):
        yield ("pair", (k * width + indices[i]) * width + indices[j])


def plan(terms, values):
    values = validate(values)
    arity = len(terms.args)
    require(
        1 <= arity <= 4
        and all(z3.is_bv(a) and a.size() == 64 for a in terms.args)
        and len(terms.pre) <= body_proof.MAX_CLAUSES,
        "expected 1–4 pure i64 inputs and bounded preconditions",
    )
    candidates = vectors(arity, values)
    gains = {
        row: set(_hits(len(values), [values.index(v) for v in row]))
        for row in candidates
        if pair_trials._allowed(terms, row)
    }
    valid = len(gains)
    samples = []
    while gains and len(samples) < 16:
        choice = max(gains, key=lambda row: len(gains[row]))
        selected = gains.pop(choice)
        if not selected:
            break
        witness = list(map(str, choice))
        conflict_sets.concrete(terms, range(len(terms.pre)), witness)
        samples.append(witness)
        for remaining in gains.values():
            remaining.difference_update(selected)
    return dict(candidates=len(candidates), valid=valid, samples=samples)


def coverage(arity, values, arguments):
    # Reconstruct the complement from actual inputs, independently of planner gains.
    palette = list(map(str, values))
    singles = [(i, v) for i in range(arity) for v in palette]
    pairs = [
        (i, j, x, y)
        for i, j in combinations(range(arity), 2)
        for x in palette
        for y in palette
    ]
    missing = [
        k
        for k, (i, v) in enumerate(singles)
        if not any(row[i] == v for row in arguments)
    ]
    joint = [
        k
        for k, (i, j, x, y) in enumerate(pairs)
        if not any((row[i], row[j]) == (x, y) for row in arguments)
    ]
    return dict(
        singles=len(singles),
        pairs=len(pairs),
        single_hits=len(singles) - len(missing),
        pair_hits=len(pairs) - len(joint),
        single_gaps=missing,
        pair_gaps=joint,
    )


def tool_ids():
    return dict(
        pair_trials.tool_ids(),
        palette_trials=regression.file_digest(Path(__file__).resolve()),
    )


def generate(compiler, source, scratch, target, values):
    palette = validate(values)
    require(
        scratch.is_absolute() and scratch.is_dir(),
        "absolute scratch directory required",
    )
    require(type(target) is str and 0 < len(target.encode()) <= 4096, "invalid target")
    tools = tool_ids()
    data = review.read(source, review.MAX_SOURCE)
    info, nodes = prove_body.snapshot(compiler, data)
    require(
        target in nodes and nodes[target].get("persistent") is True,
        "unknown or unstable target",
    )
    node = nodes[target]
    terms = body_terms.lower(node)
    arity = len(terms.args)
    chosen = plan(terms, palette)
    trials = []
    with tempfile.TemporaryDirectory(prefix="spx-palette-", dir=scratch) as root:
        work = Path(root)
        (work / "probe.spx").write_bytes(data)
        for args in chosen.pop("samples"):
            result = regression.evaluate(compiler, work, data, info, node, args)
            trials.append(
                dict(
                    arguments=args,
                    outcome=result["outcome"],
                    interpreter=result["interpreter"],
                )
            )
    require(
        review.read(source, review.MAX_SOURCE) == data
        and tool_ids() == tools
        and regression.file_digest(compiler) == info["compiler"]
        and validate(values) == palette,
        "source, palette or tool drift",
    )
    counts = coverage(arity, palette, [t["arguments"] for t in trials])
    status = "incomplete" if counts["single_gaps"] or counts["pair_gaps"] else "sampled"
    if any(t["outcome"]["kind"] != "returned" for t in trials):
        status = "failure"
    return dict(
        schema="semaprax.palette-trials.v1",
        authority="none",
        tools=tools,
        compiler=info["compiler"],
        source=info["source"],
        graph=info["graph"],
        revision=info["revision"],
        target=target,
        values=palette,
        arity=arity,
        trials=trials,
        coverage=counts,
        status=status,
        **chosen,
    )


def render(result, limit, prior):
    wire = review.encode(result)
    require(
        type(limit) is int and 0 < limit <= review.MAX_REPORT and len(wire) <= limit,
        "report limit",
    )
    require(prior is None or prior == wire, "stale palette evidence")
    return wire


def main():
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    for name in ("compiler", "source", "scratch", "verify"):
        parser.add_argument("--" + name, type=Path, required=name != "verify")
    parser.add_argument("--target", required=True)
    parser.add_argument("--value", action="append", required=True, type=integer)
    parser.add_argument("--max-bytes", type=int, default=review.MAX_REPORT)
    args = parser.parse_args()
    saved = tempfile.tempdir
    try:
        require(
            args.scratch.is_absolute() and args.scratch.is_dir(),
            "absolute scratch directory required",
        )
        require(0 < args.max_bytes <= review.MAX_REPORT, "report limit")
        tempfile.tempdir = str(args.scratch)
        prior = review.read(args.verify, review.MAX_REPORT) if args.verify else None
        result = generate(
            args.compiler, args.source, args.scratch, args.target, args.value
        )
        wire = render(result, args.max_bytes, prior)
        require(
            prior is None or review.read(args.verify, review.MAX_REPORT) == prior,
            "receipt drift",
        )
        sys.stdout.buffer.write(wire)
        return {"sampled": 0, "failure": 3, "incomplete": 4}[result["status"]]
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
        z3.Z3Exception,
    ) as exc:
        print("Palette trials refused:", exc, file=sys.stderr)
        return 2
    finally:
        tempfile.tempdir = saved


if __name__ == "__main__":
    raise SystemExit(main())
