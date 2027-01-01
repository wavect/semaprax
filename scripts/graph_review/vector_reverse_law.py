"""Prove that one checked Vec<i64> swap loop reverses, or replay a wrong order."""

import argparse
import importlib.metadata
from pathlib import Path
import subprocess
import sys
import tempfile

ROOT = Path(__file__).resolve().parent
sys.path.insert(0, str(ROOT))
import z3  # noqa: E402
import regression  # noqa: E402
import review  # noqa: E402
from regression import require  # noqa: E402
import vector_reverse_shape as shape  # noqa: E402

Z3_PIN = "5.5.0.0"
MAX_LENGTH = 16_777_216
USIZE_MAX = (1 << 32) - 1  # sufficient on both 32- and 64-bit targets
TIMEOUT_MS = 5000
RESOURCE_LIMIT = 2_000_000
MAX_WITNESS = 8  # lengths and elements stay single decimal digits
SAMPLES = ([], [7], [2, 2, 3], [1, 2, 3, 4])
EXIT = {"proved": 0, "refuted": 3, "incomplete": 4}
ASSUMPTIONS = [
    "checked_graph_and_backends_implement_vec_len_get_set",
    "vec_set_preserves_length_and_other_elements",
    "compiler_ownership_and_cleanup_checks",
    "input_allocation_succeeded",
    "sufficient_execution_fuel",
]


def obligations(loop):
    """State each fact as premises and a claim over an arbitrary index `k`.

    The element invariant holds for every index. A step uses it at three
    indices only, so those instances replace a quantifier.
    """
    n, low, high, size, k = z3.Ints("n low high size k")
    word = z3.BitVecSort(64)
    before, now = (z3.Array(x, z3.IntSort(), word) for x in ("before", "now"))
    domain = z3.And(n >= 0, n <= MAX_LENGTH)

    def within(j):
        return z3.And(j >= 0, j < n)

    def bounds(lo, hi, length):
        return z3.And(lo >= 0, lo <= hi, lo + hi == n, length == n)

    def element(vector, lo, hi, j):
        swapped = z3.Or(j < lo, j >= hi)
        wanted = z3.If(swapped, before[n - 1 - j], before[j])
        return z3.Implies(within(j), vector[j] == wanted)

    invariant = bounds(low, high, size)
    guard = low + 1 < high
    top, after_low = high - loop.high_step, low + loop.low_step
    running = [domain, invariant, guard]
    swapped = z3.Store(z3.Store(now, low, now[top]), top, now[low])
    hypotheses = [element(now, low, high, j) for j in (k, low, top)]
    once, twice = (z3.Array(x, z3.IntSort(), word) for x in ("once", "twice"))
    once_size, twice_size = z3.Ints("once_size twice_size")
    return [
        ("empty", [n == 0], z3.Not(loop.start + 1 < n)),
        (
            "init",
            [domain],
            z3.And(bounds(loop.start, n, n), element(before, loop.start, n, k)),
        ),
        (
            "usize",
            [domain, invariant],
            z3.And(
                low + 1 <= USIZE_MAX,
                z3.Implies(guard, after_low <= USIZE_MAX),
            ),
        ),
        ("subtract", running, high >= loop.high_step),
        (
            "index",
            running,
            z3.And(low >= 0, low < size, top >= 0, top < size),
        ),
        (
            "step",
            [*running, *hypotheses],
            z3.And(bounds(after_low, top, size), element(swapped, after_low, top, k)),
        ),
        (
            "decrease",
            running,
            z3.And(top - after_low >= 0, top - after_low < high - low),
        ),
        ("length", [domain, invariant, z3.Not(guard)], size == n),
        (
            "reverse",
            [domain, invariant, z3.Not(guard), hypotheses[0], within(k)],
            now[k] == before[n - 1 - k],
        ),
        (
            "twice",
            # Two applications of the proved facts, without the loop body.
            [
                domain,
                once_size == n,
                twice_size == once_size,
                z3.Implies(within(n - 1 - k), once[n - 1 - k] == before[k]),
                z3.Implies(within(k), twice[k] == once[once_size - 1 - k]),
            ],
            z3.And(twice_size == n, z3.Implies(within(k), twice[k] == before[k])),
        ),
    ]


def prove(loop):
    rows = []
    for name, premises, claim in obligations(loop):
        solver = z3.Solver()
        solver.set(timeout=TIMEOUT_MS, rlimit=RESOURCE_LIMIT, random_seed=0)
        solver.add(*premises, z3.Not(claim))
        state = solver.check()
        status = (
            "proved"
            if state == z3.unsat
            else "failed"
            if state == z3.sat
            else "unknown"
        )
        rows.append(dict(name=name, status=status))
    return rows


def execute(loop, values):
    """Run the inspected loop on a concrete list, with checked indices."""
    out = list(values)
    low, high = loop.start, len(out)
    while low + 1 < high:
        high -= loop.high_step
        require(0 <= low < len(out) and 0 <= high < len(out), "model index failure")
        out[low], out[high] = out[high], out[low]
        low += loop.low_step
    return out


def find_witness(loop):
    """Prefer a short input that the loop really rearranges over a no-op."""
    fallback = None
    for size in range(MAX_WITNESS + 1):
        values = list(range(1, size + 1))
        found = execute(loop, values)
        if found != values[::-1]:
            if found != values:
                return values
            fallback = fallback or values
    return fallback


def packed(values):
    """The length digit followed by every element digit."""
    return int("".join(map(str, [len(values), *values])))


def expressions(value):
    stack = [value]
    while stack:
        item = stack.pop()
        if type(item) is list:
            stack.extend(reversed(item))
        elif type(item) is dict:
            if "kind" in item:
                yield item
            stack.extend(reversed(item.values()))


def replay(compiler, binary, data, nodes, instance, name, values, expected):
    """Observe the length and all elements through the live interpreter."""
    require(name.isascii() and name.isidentifier(), "unsupported function name")
    suffix = review.digest(data + review.encode([instance["id"], values]))[7:23]
    selector = "proof.reverse.replay." + suffix
    require(selector not in nodes, "replay identity collision")
    lines = [
        f"let values = vec_of<i64>({', '.join(map(str, values))});",
        f"let turned = {name}<i64>(values);",
        "let code0 = i64_from_usize(vec_len<i64>(turned));",
    ]
    for at in range(len(values)):
        lines.append(
            f"let code{at + 1} = code{at} * 10 + vec_get<i64>(turned, {at}usize);"
        )
    lines.append(f"code{len(values)}")
    body = "\n    ".join(lines)
    probe = (
        data
        + f'\n@id("{selector}")\nfn spxReverse{suffix}() -> i64\n{{\n    {body}\n}}\n'.encode()
    )
    wire, _ = review.compile_snapshot(compiler, probe, binary)
    graph = review.decode(wire)
    indexed = {n["id"]: n for n in graph["nodes"]}
    require(
        len(indexed) == len(graph["nodes"])
        and all(
            review.encode(indexed.get(key)) == review.encode(node)
            for key, node in nodes.items()
        ),
        "replay changed the checked graph",
    )
    call = indexed[selector]["body"]["statements"][1]["value"]
    require(
        call["kind"] == "call_instance" and call["instance"] == instance["instance"],
        "replay selected another instance",
    )
    with tempfile.TemporaryDirectory(prefix="vector-reverse-") as directory:
        work = Path(directory)
        source = work / "probe.spx"
        source.write_bytes(probe)
        command = [compiler, "interpret", "probe.spx", "--function", selector]
        code, raw = regression.run(work, [*command, "--contract-trace"])
        require(
            source.read_bytes() == probe
            and regression.file_digest(compiler) == binary,
            "replay input drift",
        )
    require(code == 0, "replay did not return")
    trace = review.decode(raw, regression.LIMIT)
    require(
        trace["schema"] == "semaprax.contract-trace.v1"
        and trace["source"] == regression.framed(b"semaprax.interpret.source.v1", probe)
        and trace["function"] == selector
        and trace["revision"] == graph["revision"]
        and review.encode(trace["outcome"])
        == review.encode(dict(kind="returned", value=packed(expected))),
        "interpreter disagrees with the inspected loop",
    )
    return dict(
        mode="interpreter_trace",
        input=values,
        observed=expected,
        probe=review.digest(probe),
        trace=review.digest(raw),
    )


def analyze(compiler, binary, data, raw, template):
    graph = review.decode(raw)
    require(graph["view"] == {"kind": "module"}, "expected one module graph")
    nodes = {n["id"]: n for n in graph["nodes"]}
    require(len(nodes) == len(graph["nodes"]), "duplicate graph identity")
    require(not shape.BUILTINS & set(nodes), "ambiguous builtin identity")
    declaration = nodes.get(template)
    require(
        declaration is not None and declaration["kind"] == "function_template",
        "expected the stable ID of a generic function",
    )
    report = dict(
        graph=review.digest(raw),
        revision=graph["revision"],
        template=template,
        type_arguments=["i64"],
        scope=dict(
            laws=["length", "every_output_index", "twice_is_identity"],
            max_length=MAX_LENGTH,
            assumptions=ASSUMPTIONS,
            whole_program_verified=False,
        ),
    )
    key = shape.instance_key(template)
    found = [n for n in graph["nodes"] if n.get("instance") == key]
    if len(found) != 1:
        return dict(report, status="incomplete", reason="missing i64 instance")
    instance = found[0]
    report.update(
        instance=key,
        instance_digest=review.digest(review.encode(instance)),
        sites=[
            dict(caller=node["id"], site=item["id"])
            for node in graph["nodes"]
            if node["kind"] in ("function", "function_instance")
            for item in expressions(
                [node["requires_graph"], node["body"], node["ensures_graph"]]
            )
            if item["kind"] == "call_instance" and item["instance"] == key
        ],
    )
    try:
        loop = shape.inspect(instance, template)
    except ValueError as error:
        return dict(report, status="incomplete", reason=str(error))
    rows = prove(loop)
    report.update(loop=loop._asdict(), obligations=rows)

    def observe(values):
        result = execute(loop, values)
        name = declaration["name"]
        return replay(compiler, binary, data, nodes, instance, name, values, result)

    if all(row["status"] == "proved" for row in rows):
        samples = [observe(values) for values in SAMPLES]
        require(
            all(s["observed"] == s["input"][::-1] for s in samples),
            "proof disagrees with execution",
        )
        return dict(report, status="proved", samples=samples)
    # A failed invariant alone refutes nothing. Only an observed run does.
    values = find_witness(loop)
    if values is None:
        unknown = any(row["status"] == "unknown" for row in rows)
        reason = "solver_unknown" if unknown else "failed_induction"
        return dict(report, status="incomplete", reason=reason)
    witness = observe(values)
    result, wanted = witness["observed"], values[::-1]
    witness.update(
        expected=wanted,
        wrong_indices=[i for i, v in enumerate(result) if v != wanted[i]],
        length_preserved=len(result) == len(values),
        ends_reversed=[result[0], result[-1]] == [wanted[0], wanted[-1]],
        ends_unchanged=[result[0], result[-1]] == [values[0], values[-1]],
    )
    return dict(report, status="refuted", reason="element_order", witness=witness)


def checker_files():
    """Bind every loaded module of this directory, not only this one."""
    paths = {
        Path(module.__file__).resolve()
        for module in list(sys.modules.values())
        if getattr(module, "__file__", None)
    }
    return {
        path.name: regression.file_digest(path)
        for path in sorted(paths)
        if path.parent == ROOT
    }


def generate(compiler, source, template):
    require(
        importlib.metadata.version("z3-solver") == Z3_PIN,
        "expected z3-solver==" + Z3_PIN,
    )
    tools = checker_files()
    data = review.read(source, review.MAX_SOURCE)
    raw, binary = review.compile_snapshot(compiler, data)
    result = dict(
        schema="semaprax.vector-reverse-law.v1",
        authority="none",
        source=review.digest(data),
        tools=dict(
            compiler=binary,
            python=sys.version,
            z3=Z3_PIN,
            z3_library=z3.get_version_string(),
            checker=tools,
        ),
        **analyze(compiler, binary, data, raw, template),
    )
    require(
        review.read(source, review.MAX_SOURCE) == data
        and regression.file_digest(compiler) == binary
        and checker_files() == tools,
        "source or tool changed during the check",
    )
    return review.encode(result), EXIT[result["status"]]


def main():
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    parser.add_argument("source", type=Path)
    parser.add_argument("--template", required=True, help="stable ID to inspect")
    parser.add_argument("--compiler", required=True, type=Path)
    parser.add_argument("--scratch", required=True, type=Path)
    parser.add_argument("--replay", type=Path, help="require this exact prior report")
    args = parser.parse_args()
    try:
        require(
            args.scratch.is_absolute() and args.scratch.is_dir(),
            "supply an existing absolute scratch directory",
        )
        tempfile.tempdir = str(args.scratch)
        # The receipt is compared as bytes and never parsed or trusted.
        prior = review.read(args.replay, review.MAX_REPORT) if args.replay else None
        output, status = generate(args.compiler, args.source, args.template)
        require(prior is None or prior == output, "stale receipt")
    except (
        ValueError,
        OSError,
        KeyError,
        IndexError,
        TypeError,
        AttributeError,
        RecursionError,
        subprocess.TimeoutExpired,
        importlib.metadata.PackageNotFoundError,
        z3.Z3Exception,
    ) as error:
        print(f"vector reverse law refused: {error}", file=sys.stderr)
        return 2
    sys.stdout.buffer.write(output)
    return status


if __name__ == "__main__":
    sys.exit(main())
