"""Independently cross-check retained Kōdo and SEMAPRAX evidence receipts."""

import argparse
import json
import math
from pathlib import Path
import re
import sys

sys.path.insert(0, str(Path(__file__).resolve().parent))

from collections_spx.check import PROMPT_COUNTS, TASKS as COLLECTION_TASKS  # noqa: E402
from native_pairs import ALL_TASKS, inputs  # noqa: E402
from verify import FUNCTIONS, HERE, PIN, TASKS, file_sha, prompt_cases, require, sha  # noqa: E402

HASH = re.compile(r"sha256:[0-9a-f]{64}\Z")
CALL = re.compile(r"([a-z][a-z0-9_]*)\((-?[0-9]+(?:, -?[0-9]+)*)\)\Z")


def identical(a, b):
    # JSON booleans and numeric zero/one must never compare equal.
    return json.dumps(a, sort_keys=True, allow_nan=False) == json.dumps(
        b, sort_keys=True, allow_nan=False
    )


def decode(raw):
    def unique(pairs):
        obj = {}
        for key, value in pairs:
            require(key not in obj, "duplicate key")
            obj[key] = value
        return obj

    require(len(raw) <= 4 * 1024 * 1024, "oversized receipt")
    return json.loads(raw.decode("utf-8"), object_pairs_hook=unique)


def valid_hash(value):
    return isinstance(value, str) and HASH.fullmatch(value) is not None


def scalar_value(call, function):
    match = CALL.fullmatch(call)
    require(match is not None and match[1] == function, "scalar call shape")
    values = [int(x) for x in match[2].split(", ")]
    require(
        len(values)
        == dict(zip(FUNCTIONS, (1, 3, 2, 2, 2, 1, 1, 2, 2, 1), strict=True))[function],
        "arity",
    )
    require(all(-(2**63) <= x < 2**63 for x in values), "argument outside i64")
    if function == "factorial":
        require(0 <= values[0] <= 12, "factorial domain")
    if function == "fib":
        require(0 <= values[0] <= 92, "fib domain")
    if function == "power":
        require(0 <= values[0] <= 10 and 0 <= values[1] <= 18, "power domain")
    if function == "abs_val":
        return abs(values[0])
    if function == "clamp":
        return min(max(values[0], values[1]), values[2])
    if function == "max_two":
        return max(values)
    if function == "bounded_add":
        return values[0] + values[1]
    if function == "safe_div":
        require(values[1] != 0, "zero divisor")
        sign = -1 if (values[0] < 0) != (values[1] < 0) else 1
        return sign * (abs(values[0]) // abs(values[1]))
    if function == "factorial":
        return math.factorial(values[0])
    if function == "fib":
        left, right = 0, 1
        for _ in range(values[0]):
            left, right = right, left + right
        return left
    if function == "gcd":
        return math.gcd(*values)
    if function == "power":
        return values[0] ** values[1]
    if function == "isqrt":
        return math.isqrt(values[0])
    raise ValueError("unknown scalar function")


def collection_value(task, args):
    if task == "v011":
        return sum(args[0])
    if task == "v012":
        return min(args[0])
    if task == "v013":
        return max(args[0])
    if task in ("v014", "v018"):
        return next((i for i, item in enumerate(args[0]) if item == args[1]), -1)
    if task == "v015":
        return sum(1 for item in args[0] if item > 0)
    if task == "v016":
        return max(args[0], args[1])
    if task == "v017":
        return args[0][args[1]]
    if task == "v019":
        return sorted(args[0])
    if task == "v020":
        return sorted(args[0] + args[1])
    raise ValueError("unknown collection task")


def audit(repo, baseline, scalar, collections, cases):
    require(
        baseline.get("schema") == "semaprax.kodo-native-baseline.v1"
        and baseline.get("kodo_commit") == PIN,
        "baseline identity",
    )
    require(
        scalar.get("schema") == "semaprax.kodo-vericoding-check.v1"
        and scalar.get("kodo_commit") == PIN,
        "scalar identity",
    )
    require(
        collections.get("schema") == "semaprax.kodo-collection-check.v1",
        "collection identity",
    )
    tools = baseline.get("tools")
    require(
        type(tools) is dict
        and {"kodoc", "kodo_runtime"} <= set(tools)
        and all(valid_hash(v) for v in tools.values()),
        "native tool identities",
    )
    require(
        valid_hash(scalar.get("compiler_sha256"))
        and scalar["compiler_sha256"] == collections.get("compiler_sha256"),
        "compiler identity mismatch",
    )
    baseline_rows, scalar_rows, collection_rows = (
        baseline.get("cases"),
        scalar.get("cases"),
        collections.get("cases"),
    )
    require(
        type(baseline_rows) is list
        and [row.get("case") for row in baseline_rows]
        == [task[:4] for task in ALL_TASKS],
        "baseline inventory",
    )
    require(
        type(scalar_rows) is list
        and [row.get("case") for row in scalar_rows] == [task[:4] for task in TASKS],
        "scalar inventory",
    )
    require(
        type(collection_rows) is list
        and [row.get("case") for row in collection_rows] == list(COLLECTION_TASKS),
        "collection inventory",
    )
    require(
        type(cases) is dict and list(cases) == [task[:4] for task in TASKS],
        "scalar vectors inventory",
    )
    require(
        scalar["cases_sha256"] == file_sha(HERE / "cases.json")
        and identical(cases, decode((HERE / "cases.json").read_bytes())),
        "scalar cases changed",
    )
    prompts = 0
    for i, (task, baseline_row) in enumerate(
        zip(ALL_TASKS, baseline_rows, strict=True)
    ):
        spec, source, expected, identity = inputs(repo, task)
        key = task[:4]
        require(
            all(baseline_row.get(k) == v for k, v in identity.items()),
            f"{key} pinned task identity",
        )
        native = baseline_row.get("kodo")
        require(
            type(native) is dict
            and native.get("outcome") == "matched"
            and identical(native.get("build_status"), 0)
            and identical(native.get("run_status"), 0)
            and native.get("stderr") == "",
            f"{key} native outcome",
        )
        require(
            native.get("stdout") == expected.decode("ascii")
            and native.get("expected") == expected.decode("ascii"),
            f"{key} pinned output",
        )
        require(
            native.get("source_sha256") == sha(source)
            and valid_hash(native.get("binary_sha256"))
            and type(native.get("binary_bytes")) is int
            and native["binary_bytes"] > 0,
            f"{key} native identity",
        )
        if i < 10:
            row = scalar_rows[i]
            examples = prompt_cases(spec, FUNCTIONS[i])
            vectors = cases[key]
            require(
                type(vectors) is list
                and vectors[: len(examples)] == [list(pair) for pair in examples],
                f"{key} prompt vectors",
            )
            require(
                row.get("task_sha256") == identity["task_sha256"]
                and row.get("kodo_solution_sha256") == identity["solution_sha256"],
                f"{key} scalar upstream identity",
            )
            require(
                row.get("source_sha256") == file_sha(HERE / (key + ".spx"))
                and valid_hash(row.get("graph_sha256")),
                f"{key} scalar fixture identity",
            )
            require(
                row.get("prompt_calls") == len(examples)
                and identical(
                    row.get("checked_calls"),
                    [{"call": call, "value": value} for call, value in vectors],
                ),
                f"{key} observations",
            )
            require(
                all(
                    type(value) is int and scalar_value(call, FUNCTIONS[i]) == value
                    for call, value in vectors
                ),
                f"{key} independent scalar oracle",
            )
            prompts += len(examples)
        else:
            row = collection_rows[i - 10]
            slug, vectors = COLLECTION_TASKS[key]
            require(
                slug == task and row.get("task_sha256") == identity["task_sha256"],
                f"{key} collection upstream identity",
            )
            require(
                row.get("source") == key + ".spx"
                and row.get("fixture_sha256")
                == file_sha(HERE / "collections_spx" / (key + ".spx")),
                f"{key} collection fixture",
            )
            outputs = [collection_value(key, args) for args in vectors]
            prompt = [
                value
                for result in outputs[: PROMPT_COUNTS[key]]
                for value in (result if isinstance(result, list) else [result])
            ]
            require(
                ("\n".join(map(str, prompt)) + "\n").encode("ascii") == expected
                and identical(row.get("prompt_values"), prompt),
                f"{key} prompt oracle",
            )
            observations = [
                {
                    "input": json.loads(json.dumps(args)),
                    "output": value if isinstance(value, list) else [value],
                }
                for args, value in zip(vectors, outputs, strict=True)
            ]
            require(
                identical(row.get("vectors"), observations),
                f"{key} independent collection oracle",
            )
            prompts += PROMPT_COUNTS[key]
    return {
        "schema": "semaprax.kodo-evidence-audit.v1",
        "kodo_commit": PIN,
        "native_cases": len(baseline_rows),
        "scalar_cases": len(scalar_rows),
        "collection_cases": len(collection_rows),
        "prompt_vectors": prompts,
        "compiler_sha256": scalar["compiler_sha256"],
        "tools": tools,
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    parser.add_argument("--kodo", type=Path, required=True)
    parser.add_argument(
        "--verify", type=Path, help="require a byte-identical retained summary"
    )
    args = parser.parse_args()
    require(
        args.kodo.is_absolute() and args.kodo.is_dir(),
        "absolute Kōdo checkout required",
    )
    files = [
        HERE / name
        for name in (
            "local-baseline.json",
            "local-check.json",
            "local-collections.json",
            "cases.json",
        )
    ]
    raw = [path.read_bytes() for path in files]
    data = [decode(item) for item in raw]
    result = audit(args.kodo, *data)
    result["receipts"] = {
        path.name: sha(item) for path, item in zip(files, raw, strict=True)
    }
    require(
        all(path.read_bytes() == item for path, item in zip(files, raw, strict=True)),
        "receipt changed during audit",
    )
    wire = (json.dumps(result, sort_keys=True, indent=2) + "\n").encode()
    if args.verify:
        require(args.verify.read_bytes() == wire, "retained audit differs")
    sys.stdout.buffer.write(wire)


if __name__ == "__main__":
    main()
