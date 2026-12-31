"""Induction obligations for bounded vector map/filter output lengths.

This proves only the arithmetic model supplied by the caller's authenticated
loop inspection. Callback evaluation is assumed to complete normally.
"""

import z3
import body_proof

MAX_LENGTH = 16_777_216
USIZE_MAX = (1 << 32) - 1  # sufficient on both 32- and 64-bit targets


def prove(operation, pushes):
    """Prove length and safety obligations, or return incomplete.

    ``pushes`` is the number of appends on an accepted path. Map accepts
    every input; filter may reject any input. This is not a replayed witness.
    """
    if (
        operation not in ("map", "filter")
        or type(pushes) is not int
        or pushes not in (0, 1, 2)
    ):
        raise ValueError("unsupported list law")

    n, i, out = z3.Ints("list_length list_index output_length")
    accepted = z3.Bool("list_callback_accepts")
    advance = pushes if operation == "map" else z3.If(accepted, pushes, 0)
    after = out + advance
    domain = z3.And(n >= 0, n <= MAX_LENGTH)

    def inv(index, written):
        relation = written == index if operation == "map" else written <= index
        return z3.And(index >= 0, index <= n, written >= 0, written <= n, relation)

    invariant = inv(i, out)
    running = z3.And(domain, invariant, i < n)
    checks = [
        ("init", [domain], z3.And(inv(0, 0), n <= MAX_LENGTH)),
        ("get", [running], z3.And(i >= 0, i < n)),
        ("capacity", [running], z3.And(after >= 0, after <= n)),
        ("step", [running], inv(i + 1, after)),
        (
            "exit",
            [domain, invariant, i >= n],
            out == n if operation == "map" else out <= n,
        ),
        (
            "decrease",
            [running],
            z3.And(n - i > 0, n - (i + 1) >= 0, n - (i + 1) < n - i),
        ),
        (
            "usize",
            [running],
            z3.And(n <= USIZE_MAX, i + 1 <= USIZE_MAX, after <= USIZE_MAX),
        ),
    ]
    obligations = []
    reason = None
    for name, assumptions, claim in checks:
        try:
            solver = z3.Solver()
            solver.set(
                timeout=body_proof.TIMEOUT_MS,
                rlimit=body_proof.RESOURCE_LIMIT,
                random_seed=0,
            )
            solver.add(*assumptions, z3.Not(claim))
            result = solver.check()
            if result == z3.unsat:
                status = "proved"
            elif result == z3.unknown:
                status = "incomplete"
                reason = "solver_unknown"
            else:
                status = "incomplete"
                reason = reason or "failed_induction"
        except (z3.Z3Exception, TypeError, ValueError):
            status = "incomplete"
            reason = "solver_unknown"
        obligations.append({"name": name, "status": status})
    report = {
        "status": "incomplete" if reason else "proved",
        "obligations": obligations,
        "assumptions": ["callback_completes_normally"],
    }
    if reason:
        report["reason"] = reason
    return report
