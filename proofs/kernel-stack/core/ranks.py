"""Generate optional call-height certificates for reified Kernel-0 tables."""

from graphlib import CycleError, TopologicalSorter


def check_index(index, count):
    if type(index) is not int or not 0 <= index < count:
        raise ValueError("invalid rank table index")


def callees(fn, count):
    """Mirror Kernel0.callTargets, including skipped branches, call arguments and contracts."""
    pending = [fn["body"], *fn["requires"], *fn["ensures"]]
    targets = set()
    while pending:
        match pending.pop():
            case ("i" | "b" | "var", _):
                continue
            case ("neg" | "not", child):
                pending.append(child)
            case ("arith" | "cmp", _, a, b) | ("and" | "or" | "letIn", a, b):
                pending.extend((a, b))
            case ("ite", test, yes, no):
                pending.extend((test, yes, no))
            case ("call", target, args) if type(args) in (tuple, list):
                check_index(target, count)
                targets.add(target)
                pending.extend(args)
            case _:
                raise ValueError("invalid rank expression")
    return targets


def witness(program, main):
    """Emit ranks in function order. Lean rechecks them against the actual AST."""
    count = len(program)
    check_index(main, count)
    edges = {i: callees(fn, count) for i, fn in enumerate(program)}
    ranks = [0] * count
    try:
        # Callees precede their callers. Only the longest chain consumes
        # simultaneous frames, even if a body calls the same function twice.
        for i in TopologicalSorter(edges).static_order():
            ranks[i] = max((1 + ranks[j] for j in edges[i]), default=0)
    except CycleError:
        return ""
    # The reset wrapper does not count as a frame, but main itself does.
    if ranks[main] >= 256:
        return ""
    return (
        f"def ranks : List Nat := {ranks}\n"
        f"theorem ranked : Bridge.Budgeted program {main} ranks := by decide"
    )
