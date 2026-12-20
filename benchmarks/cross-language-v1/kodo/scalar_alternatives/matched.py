"""Rebuild one complete executable per language for each fixed scalar input."""

import argparse
import json
from pathlib import Path
import sys
import tempfile

HERE = Path(__file__).resolve().parent
PARENT = HERE.parent
sys.path.insert(0, str(PARENT))
from audit_pairs import scalar_value  # noqa: E402
from collection_pairs import observe  # noqa: E402
from measure_source import PINNED_TOKENIZERS, TokenCounter, cost  # noqa: E402
from native_pairs import entry, inputs  # noqa: E402
from verify import FUNCTIONS, PIN, TASKS, call, file_sha, require, sha, source_for  # noqa: E402

# Four per task like the collection pairs. Keep recursive fib bounded, use
# only common safe inputs and include a known ten-step sqrt counterexample.
INPUTS = {
    "abs_val": [(-5,), (7,), (0,), (-9223372036854775807,)],
    "clamp": [(3, 1, 10), (-5, 0, 100), (200, 0, 100), (5, 5, 5)],
    "max_two": [(3, 7), (10, 4), (-5, -5), (-8, -3)],
    "bounded_add": [(3, 4), (0, 99), (0, 0), (9223372036854775807, 0)],
    "safe_div": [(20, 4), (7, 2), (-7, 2), (0, -1)],
    "factorial": [(0,), (5,), (10,), (12,)],
    "fib": [(0,), (1,), (10,), (2,)],
    "gcd": [(12, 8), (100, 75), (1, 1), (17, 13)],
    "power": [(2, 10), (3, 4), (0, 0), (10, 18)],
    "isqrt": [(0,), (9,), (144,), (1000000,)],
}
ARMS = ("kodo", "semaprax")
METRICS = ("bytes", *PINNED_TOKENIZERS)


def totals(rows):
    return {
        arm: {key: sum(row[arm][key] for row in rows) for key in METRICS}
        for arm in ARMS
    }


def fixtures(kodo):
    require(tuple(INPUTS) == FUNCTIONS, "function drift")
    for slug, name in zip(TASKS, FUNCTIONS, strict=True):
        task = slug[:4]
        path = (HERE if task == "v010" else PARENT) / (task + ".spx")
        source = path.read_bytes()
        _, ko, _, identity = inputs(kodo, slug)
        require(len(INPUTS[name]) == len(set(INPUTS[name])) == 4, "input count")
        for index, arguments in enumerate(INPUTS[name]):
            expr = name + "(" + ", ".join(map(str, arguments)) + ")"
            expected = scalar_value(expr, name)
            require(-(2**63) <= expected < 2**63, "out of range")
            spx = source_for(source, expr)
            yield (
                dict(
                    task=task,
                    index=index,
                    call=expr,
                    expected=expected,
                    fixture=sha(source),
                    upstream_source=identity,
                ),
                entry(ko, expr),
                spx,
            )
        require(source == path.read_bytes(), "source drift")


def tools(args):
    targets = {
        k: getattr(args, k) for k in ("compiler", "kodoc", "runtime", "z3_library")
    }
    require(
        all(v.is_absolute() and v.is_file() for v in targets.values()),
        "absolute artifacts",
    )
    return {k: file_sha(v) for k, v in targets.items()}


def run(args):
    bindings = tools(args)
    require(args.scratch.is_absolute() and args.scratch.is_dir(), "absolute scratch")
    tempfile.tempdir = str(args.scratch)
    counter = TokenCounter()
    pins = [counter.identity(t) for t in PINNED_TOKENIZERS]
    require(all(p["package_version"] == "0.12.0" for p in pins), "tokenizer version")
    rows = []
    with tempfile.TemporaryDirectory(prefix="scalar-") as directory:
        work = Path(directory)
        probe = work / "case.spx"
        for case, ko, spx in fixtures(args.kodo):
            expected = case["expected"]
            probe.write_bytes(spx)
            output = call([args.compiler, "run", probe.name], work)
            require(
                output == f"{expected}\n".encode() and probe.read_bytes() == spx,
                "interpreter mismatch",
            )
            row = dict(**case, interpreter_stdout_sha256=sha(output))
            for arm, source in zip(ARMS, (ko, spx), strict=True):
                values, program = observe(args, arm, source, [expected])
                require(
                    program["source_sha256"] == sha(source), "execution source drift"
                )
                require(
                    values == [expected] or (arm == "kodo" and case["task"] == "v010"),
                    f"unexpected {arm} result for {case['call']}",
                )
                row[arm] = cost(counter, source)
                row[arm + "_native"] = program
                row[arm + "_value"] = values[0]
            row["outcome"] = (
                "equal" if row["kodo_value"] == expected else "kodo_floor_mismatch"
            )
            rows.append(row)
    require(len(rows) == 40 and bindings == tools(args), "inventory or artifact drift")
    return dict(
        schema="semaprax.kodo-scalar-rematch.v1",
        upstream=PIN,
        bindings=bindings,
        tokenizers=pins,
        rows=rows,
        totals=totals(rows),
    )


def parser_for(description):
    parser = argparse.ArgumentParser(description=description)
    for name in ("compiler", "kodo", "kodoc", "runtime", "z3-library", "scratch"):
        parser.add_argument("--" + name, type=Path, required=True)
    return parser


if __name__ == "__main__":
    print(json.dumps(run(parser_for(__doc__).parse_args()), sort_keys=True, indent=2))
